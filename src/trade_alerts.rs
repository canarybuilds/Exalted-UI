use anyhow::{anyhow, Context, Result};
use cairo::{Context as CairoCtx, Format, ImageSurface};
use pango::WrapMode;
use regex::Regex;
use std::cell::RefCell;
use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::os::fd::AsRawFd;
use std::sync::{mpsc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
#[cfg(target_os = "linux")]
use x11rb::connection::Connection;
#[cfg(target_os = "linux")]
use x11rb::protocol::shape::SK as ShapeKind;
#[cfg(target_os = "linux")]
use x11rb::protocol::xfixes::ConnectionExt as XFixesExt;
#[cfg(target_os = "linux")]
use x11rb::protocol::xproto::{
    ColormapAlloc, ConfigureWindowAux, ConnectionExt, CreateGCAux, CreateWindowAux, EventMask,
    ImageFormat, InputFocus, StackMode, VisualClass, Visualid, Window, WindowClass,
};
#[cfg(target_os = "linux")]
use x11rb::protocol::Event;
#[cfg(target_os = "linux")]
use x11rb::rust_connection::RustConnection;
#[cfg(target_os = "linux")]
use x11rb::wrapper::ConnectionExt as _;
#[cfg(target_os = "linux")]
use x11rb::CURRENT_TIME;

#[cfg(target_os = "linux")]
use crate::capture::find_game_window_x11;
#[cfg(target_os = "windows")]
use crate::capture::find_game_window_win32;
use crate::capture::GameWindowInfo;
use crate::theme::{
    draw_card_surface, draw_divider, draw_header_band, draw_section_header, draw_window_frame,
    rounded_rect, ButtonTone, Rgb, ThemePalette,
};

const DIALOG_W: i32 = 368;
const MINI_PILL_MIN_W: i32 = 122;
const MINI_PILL_MAX_W: i32 = 238;
const MINI_PILL_H: i32 = 28;
const MINI_STACK_GAP: i32 = 8;
const WATCH_CARD_W: i32 = 320;
const WATCH_CARD_H: i32 = 88;
const MAX_ACTIVE_DEALS: usize = 24;

/// Compute neatly stacked bottom-right coordinates for minimized pills, automatically wrapping
/// into a second/third column to the left if there are more pills than fit vertically!
#[cfg_attr(not(test), allow(dead_code))]
fn compute_minimized_stack_pos(
    anchor: Option<GameWindowInfo>,
    sw: i32,
    sh: i32,
    w: i32,
    h: i32,
    min_stack_idx: usize,
) -> (i32, i32) {
    let (left_bound, top_bound, right_edge, bottom_edge) = if let Some(a) = anchor {
        (
            a.x as i32 + 8,
            a.y as i32 + 64,
            a.x as i32 + a.width as i32 - 18,
            a.y as i32 + a.height as i32 - 18,
        )
    } else {
        (8, 64, sw - 20, sh - 20)
    };
    let step_y = MINI_PILL_H + MINI_STACK_GAP;
    let avail_h = (bottom_edge - top_bound).max(step_y * 6);
    let max_per_col = (avail_h / step_y).max(6) as usize;
    let col = (min_stack_idx / max_per_col) as i32;
    let row = (min_stack_idx % max_per_col) as i32;
    let col_stride = MINI_PILL_MAX_W + 10;
    let x = (right_edge - w - col * col_stride).max(left_bound);
    let y = (bottom_edge - h - row * step_y).max(top_bound);
    (x, y)
}

/// Compute stacked bottom-right coordinates for mixed-height minimized trade pills (`28px`) and
/// `[WATCH]` live search sniper cards (`88px`), wrapping columns to the left with zero overlap.
fn plan_bottom_right_stack(
    anchor: Option<GameWindowInfo>,
    sw: i32,
    sh: i32,
    items: &[(u64, i32, i32)],
) -> HashMap<u64, (i32, i32)> {
    let (left_bound, top_bound, right_edge, bottom_edge) = if let Some(a) = anchor {
        (
            a.x as i32 + 8,
            a.y as i32 + 64,
            a.x as i32 + a.width as i32 - 18,
            a.y as i32 + a.height as i32 - 18,
        )
    } else {
        (8, 64, sw - 20, sh - 20)
    };
    let mut out = HashMap::with_capacity(items.len());
    let mut col_right = right_edge;
    let mut col_max_w = 0i32;
    let mut cursor_bottom = bottom_edge;
    for &(id, w, h) in items {
        if cursor_bottom - h < top_bound && col_max_w > 0 {
            col_right = (col_right - col_max_w - 10).max(left_bound + w);
            col_max_w = 0;
            cursor_bottom = bottom_edge;
        }
        let x = (col_right - w).max(left_bound);
        let y = (cursor_bottom - h).max(top_bound);
        out.insert(id, (x, y));
        col_max_w = col_max_w.max(w);
        cursor_bottom = y - MINI_STACK_GAP;
    }
    out
}
const MAX_DORMANT_DEALS: usize = 16;
const MAX_MESSAGES_PER_DEAL: usize = 100;
const CHAT_SECTION_HEADER_H: f64 = 19.0;
const CHAT_MIN_VIEW_H: f64 = 96.0;
const CHAT_MAX_VIEW_H: f64 = 224.0;
const CHAT_SCROLLBAR_W: f64 = 6.0;

thread_local! {
    static TRADE_FONT_CACHE: RefCell<HashMap<String, pango::FontDescription>> =
        RefCell::new(HashMap::new());
}

fn cached_font(font: &str) -> pango::FontDescription {
    TRADE_FONT_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if let Some(fd) = map.get(font) {
            return fd.clone();
        }
        #[cfg(target_os = "windows")]
        let resolved = font
            .replace("Cantarell", "Segoe UI")
            .replace("JetBrains Mono", "Consolas");
        #[cfg(not(target_os = "windows"))]
        let resolved = font.to_string();
        let fd = pango::FontDescription::from_string(&resolved);
        map.insert(font.to_string(), fd.clone());
        fd
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TradeDirection {
    /// Another player whispered you to buy your listed item (`@From`).
    Selling,
    /// You whispered another player to buy their listed item (`@To`).
    Buying,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DealStatus {
    Pending,
    Invited,
    PartyInvite,
    FriendRequest,
    Arrived,
    Traded,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerPresence {
    Online,
    Afk,
    Offline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageKind {
    Outgoing,
    Incoming,
    PartyEvent,
    FriendEvent,
    System,
    SystemError,
}

#[derive(Debug, Clone)]
pub struct DealMessage {
    pub kind: MessageKind,
    pub text: String,
    pub timestamp: String,
    pub at: Instant,
}

fn local_hhmm() -> String {
    chrono::Local::now().format("%H:%M").to_string()
}

fn extract_log_hhmm(line: &str) -> Option<String> {
    let b = line.as_bytes();
    if b.len() >= 19
        && b[4] == b'/'
        && b[7] == b'/'
        && b[10] == b' '
        && b[13] == b':'
        && b[16] == b':'
        && b[11].is_ascii_digit()
        && b[12].is_ascii_digit()
        && b[14].is_ascii_digit()
        && b[15].is_ascii_digit()
    {
        return Some(line[11..16].to_string());
    }
    None
}

fn strip_whisper_target_prefix(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('@') {
        if let Some(sp) = rest.find(char::is_whitespace) {
            return rest[sp..].trim().to_string();
        }
    }
    trimmed.to_string()
}

fn player_names_match(deal_player: &str, candidate: &str) -> bool {
    let a = deal_player.trim();
    let b = candidate.trim();
    if a.eq_ignore_ascii_case(b) {
        return true;
    }
    let a_base = a.split('#').next().unwrap_or(a).trim();
    let b_base = b.split('#').next().unwrap_or(b).trim();
    !a_base.is_empty() && a_base.eq_ignore_ascii_case(b_base)
}

fn normalize_ws_lower(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Customizable 1-click trade whisper / command macro (`1 click = 1 server action`, 100% PoE2 ToS safe).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TradeQuickMacro {
    pub label: String,
    pub template: String,
    pub auto_dismiss: bool,
    pub is_command: bool,
}

impl Default for TradeQuickMacro {
    fn default() -> Self {
        Self {
            label: "Thanks".to_string(),
            template: "Thanks, GL!".to_string(),
            auto_dismiss: false,
            is_command: false,
        }
    }
}

impl From<&crate::widgets::TradeQuickMacro> for TradeQuickMacro {
    fn from(m: &crate::widgets::TradeQuickMacro) -> Self {
        Self {
            label: m.label.clone(),
            template: m.template.clone(),
            auto_dismiss: m.auto_dismiss,
            is_command: m.is_command,
        }
    }
}

impl From<crate::widgets::TradeQuickMacro> for TradeQuickMacro {
    fn from(m: crate::widgets::TradeQuickMacro) -> Self {
        Self {
            label: m.label,
            template: m.template,
            auto_dismiss: m.auto_dismiss,
            is_command: m.is_command,
        }
    }
}

impl From<&TradeQuickMacro> for crate::widgets::TradeQuickMacro {
    fn from(m: &TradeQuickMacro) -> Self {
        Self {
            label: m.label.clone(),
            template: m.template.clone(),
            auto_dismiss: m.auto_dismiss,
            is_command: m.is_command,
        }
    }
}

/// Default customizable quick macros for **Selling** trade cards.
pub fn default_selling_quick_macros() -> Vec<TradeQuickMacro> {
    vec![
        TradeQuickMacro {
            label: "Wait".to_string(),
            template: "1m, in map!".to_string(),
            auto_dismiss: false,
            is_command: false,
        },
        TradeQuickMacro {
            label: "Sold".to_string(),
            template: "Sold, sorry!".to_string(),
            auto_dismiss: true,
            is_command: false,
        },
        TradeQuickMacro {
            label: "Still?".to_string(),
            template: "Still interested in {item} ({price})?".to_string(),
            auto_dismiss: false,
            is_command: false,
        },
        TradeQuickMacro {
            label: "Thanks".to_string(),
            template: "Thanks, GL!".to_string(),
            auto_dismiss: false,
            is_command: false,
        },
    ]
}

/// Default customizable quick macros for **Buying** trade cards (including 1-click `Leave` = `/leave`).
pub fn default_buying_quick_macros() -> Vec<TradeQuickMacro> {
    vec![
        TradeQuickMacro {
            label: "Hideout".to_string(),
            template: "/hideout {player}".to_string(),
            auto_dismiss: false,
            is_command: true,
        },
        TradeQuickMacro {
            label: "Trade".to_string(),
            template: "/tradewith {player}".to_string(),
            auto_dismiss: false,
            is_command: true,
        },
        TradeQuickMacro {
            label: "Thanks".to_string(),
            template: "Thanks, GL!".to_string(),
            auto_dismiss: false,
            is_command: false,
        },
        TradeQuickMacro {
            label: "Leave".to_string(),
            template: "/leave".to_string(),
            auto_dismiss: false,
            is_command: true,
        },
    ]
}

impl TradeQuickMacro {
    /// Expand `{player}`, `{item}`, `{price}`, and `{tab}` placeholders into a strictly single-line,
    /// 1-server-action PoE2 chat command or `@Player` whisper.
    pub fn expand_for_deal(&self, deal: &TradeDeal) -> String {
        let price_val = deal.price.as_deref().unwrap_or("listed price");
        let tab_val = deal.stash_tab.as_deref().unwrap_or("stash");
        let expanded = self
            .template
            .replace("{player}", &deal.player)
            .replace("{item}", &deal.item_name)
            .replace("{price}", price_val)
            .replace("{tab}", tab_val);
        // Strictly take the first non-empty line so custom templates can never chain multiple actions.
        let single_line = expanded
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("");
        if single_line.is_empty() {
            return String::new();
        }
        if single_line.starts_with('/') {
            if matches!(
                single_line.to_ascii_lowercase().as_str(),
                "/invite" | "/tradewith" | "/hideout" | "/kick" | "/whois"
            ) {
                format!("{single_line} {}", deal.player)
            } else {
                single_line.to_string()
            }
        } else if self.is_command {
            format!("/{single_line}")
        } else if single_line.starts_with('@') {
            single_line.to_string()
        } else {
            crate::clipboard::format_whisper_message(&deal.player, single_line)
        }
    }

    pub fn is_thanks_macro(&self) -> bool {
        let low = self.label.trim().to_ascii_lowercase();
        low == "thanks" || low == "ty" || low == "thx"
    }
}

/// Format a Unix epoch second timestamp deterministically in **Perth time (AWST, UTC+8)**.
pub fn format_epoch_awst(epoch_s: u64) -> String {
    let awst = chrono::FixedOffset::east_opt(8 * 3600).expect("valid +08:00 AWST offset");
    let dt = chrono::DateTime::<chrono::Utc>::from_timestamp(epoch_s as i64, 0)
        .unwrap_or_else(chrono::Utc::now)
        .with_timezone(&awst);
    dt.format("%Y-%m-%d %H:%M:%S AWST").to_string()
}

fn current_epoch_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub const MAX_TRADE_HISTORY_ENTRIES: usize = 100;

/// Single completed trade record persisted to `trade_history.json` (Perth AWST timestamp, cap 100).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct CompletedTradeRecord {
    pub epoch_s: u64,
    pub timestamp_awst: String,
    pub direction: String,
    pub player: String,
    pub item_name: String,
    pub price: Option<String>,
    pub stash_tab: Option<String>,
    pub stash_pos: Option<(u32, u32)>,
    pub price_tamper_flagged: bool,
}

/// Bounded persistent trade history ledger (`trade_history.json`, capped at 100 entries).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TradeHistoryLedger {
    pub entries: Vec<CompletedTradeRecord>,
}

impl TradeHistoryLedger {
    pub fn history_path() -> std::path::PathBuf {
        crate::config::config_dir().join("trade_history.json")
    }

    pub fn load_from_path(path: &std::path::Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let mut ledger: Self = serde_json::from_str(&raw).unwrap_or_default();
        if ledger.entries.len() > MAX_TRADE_HISTORY_ENTRIES {
            let drop_n = ledger.entries.len() - MAX_TRADE_HISTORY_ENTRIES;
            ledger.entries.drain(0..drop_n);
        }
        ledger
    }

    pub fn load_persisted() -> Self {
        Self::load_from_path(&Self::history_path())
    }

    pub fn save_to_path(&self, path: &std::path::Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json)?;
        Ok(())
    }

    pub fn save_persisted(&self) {
        let _ = crate::config::ensure_dirs();
        let _ = self.save_to_path(&Self::history_path());
    }

    pub fn record_completed_deal(
        &mut self,
        deal: &TradeDeal,
        epoch_s: u64,
    ) -> CompletedTradeRecord {
        let dir_str = match deal.direction {
            TradeDirection::Selling => "Selling",
            TradeDirection::Buying => "Buying",
        };
        let rec = CompletedTradeRecord {
            epoch_s,
            timestamp_awst: format_epoch_awst(epoch_s),
            direction: dir_str.to_string(),
            player: deal.player.clone(),
            item_name: deal.item_name.clone(),
            price: deal.price.clone(),
            stash_tab: deal.stash_tab.clone(),
            stash_pos: deal.stash_pos,
            price_tamper_flagged: deal.price_tamper_listed.is_some(),
        };
        self.entries.push(rec.clone());
        if self.entries.len() > MAX_TRADE_HISTORY_ENTRIES {
            let overflow = self.entries.len() - MAX_TRADE_HISTORY_ENTRIES;
            self.entries.drain(0..overflow);
        }
        rec
    }

    /// Return completed trades ordered newest-first for `Market -> History`.
    #[allow(dead_code)]
    pub fn newest_first(&self) -> Vec<&CompletedTradeRecord> {
        self.entries.iter().rev().collect()
    }
}

fn format_20_stack_expr(qty: u64) -> String {
    let stacks = qty / 20;
    let rem = qty % 20;
    if rem == 0 {
        format!("{stacks}×20")
    } else {
        format!("{stacks}×20 + {rem}")
    }
}

/// Fast (`<2 µs`, zero-regex) fractional Divine->Exalt & 20-stack currency breakdown helper.
/// Examples:
/// - `compute_currency_split("1.5 div", 288.0)` -> `Some("1.5 div → 1 div + 144 ex (7×20 + 4)")`
/// - `compute_currency_split("0.5 div", 288.0)` -> `Some("0.5 div → 144 ex (7×20 + 4)")`
/// - `compute_currency_split("340 ex", 288.0)`  -> `Some("340 ex → 17×20 ex")`
pub fn compute_currency_split(price_str: &str, div_to_ex: f64) -> Option<String> {
    let trimmed = price_str.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut split_it = trimmed.split_whitespace();
    let amt_raw = split_it.next()?;
    let unit_raw = split_it.next()?;
    let amt: f64 = amt_raw.parse().ok()?;
    if !amt.is_finite() || amt <= 0.0 {
        return None;
    }

    let unit_low = unit_raw.to_ascii_lowercase();
    let is_div = unit_low == "div" || unit_low.starts_with("divine");
    let short_label = shorten_price(&format!("{amt_raw} {unit_raw}"));

    if is_div {
        let whole_div = amt.floor() as u64;
        let frac = amt - (whole_div as f64);
        if frac > 1e-4 && div_to_ex.is_finite() && div_to_ex > 1.0 {
            let ex_rem = (frac * div_to_ex).round().max(0.0) as u64;
            if ex_rem == 0 {
                return None;
            }
            match (whole_div > 0, ex_rem >= 20) {
                (true, true) => {
                    let stacks = format_20_stack_expr(ex_rem);
                    return Some(format!(
                        "{short_label} → {whole_div} div + {ex_rem} ex ({stacks})"
                    ));
                }
                (true, false) => {
                    return Some(format!("{short_label} → {whole_div} div + {ex_rem} ex"));
                }
                (false, true) => {
                    let stacks = format_20_stack_expr(ex_rem);
                    return Some(format!("{short_label} → {ex_rem} ex ({stacks})"));
                }
                (false, false) => {
                    return Some(format!("{short_label} → {ex_rem} ex"));
                }
            }
        }
        return None;
    }

    // Whole 20-stackable currencies (Exalted, Chaos, Regal, Vaal, Alchemy, Annulment) when > 20 units.
    let stack_unit = if unit_low == "ex" || unit_low.starts_with("exalt") {
        Some("ex")
    } else if unit_low == "c" || unit_low.starts_with("chaos") {
        Some("c")
    } else if unit_low.starts_with("regal") {
        Some("regal")
    } else if unit_low.starts_with("vaal") {
        Some("vaal")
    } else if unit_low == "alch" || unit_low.starts_with("alchemy") {
        Some("alch")
    } else if unit_low.starts_with("annul") {
        Some("annul")
    } else {
        None
    }?;

    if (amt - amt.round()).abs() <= 1e-4 {
        let total = amt.round() as u64;
        if total > 20 {
            let stacks = format_20_stack_expr(total);
            return Some(format!("{short_label} → {stacks} {stack_unit}"));
        }
    }
    None
}

fn canonicalize_price_for_compare(raw: &str) -> Option<(u64, String)> {
    let short = shorten_price(raw);
    let mut it = short.split_whitespace();
    let amt: f64 = it.next()?.parse().ok()?;
    let unit = it.next()?.to_ascii_lowercase();
    if !amt.is_finite() || amt < 0.0 {
        return None;
    }
    Some(((amt * 10_000.0).round() as u64, unit))
}

fn prices_equivalent(a: &str, b: &str) -> bool {
    match (
        canonicalize_price_for_compare(a),
        canonicalize_price_for_compare(b),
    ) {
        (Some(pa), Some(pb)) => pa == pb,
        _ => a.trim().eq_ignore_ascii_case(b.trim()),
    }
}

fn extract_tab_buyout_price(tab_name: &str) -> Option<String> {
    let trimmed = tab_name.trim();
    let low = trimmed.to_ascii_lowercase();
    for prefix in ["~b/o ", "~price "] {
        if let Some(rest) = low.strip_prefix(prefix) {
            let orig_rest = &trimmed[prefix.len()..];
            if let Some(hint) = extract_currency_hint(orig_rest).or_else(|| extract_currency_hint(rest)) {
                return Some(hint);
            }
        }
    }
    None
}

/// Persistent trade overlay preferences (per-tab `12×12` vs `24×24` Quad stash grid mode).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TradeOverlayState {
    /// Per-stash-tab Quad (`24×24`) mode overrides keyed by lowercased tab name.
    pub quad_tabs: HashMap<String, bool>,
    /// Fallback Quad mode when a trade whisper has no stash tab name.
    pub default_quad: bool,
}

impl TradeOverlayState {
    fn state_path() -> std::path::PathBuf {
        crate::config::config_dir().join("trade_overlay_state.json")
    }

    pub fn load_persisted() -> Self {
        let path = Self::state_path();
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save_persisted(&self) {
        let _ = crate::config::ensure_dirs();
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::state_path(), json);
        }
    }

    pub fn is_quad_for(&self, tab: Option<&str>, pos: Option<(u32, u32)>) -> bool {
        if let Some(name) = tab.map(str::trim).filter(|s| !s.is_empty()) {
            let key = name.to_lowercase();
            if let Some(&saved) = self.quad_tabs.get(&key) {
                return saved;
            }
            if pos.is_some_and(|(x, y)| x > 12 || y > 12) {
                return true;
            }
            if key.contains("quad") {
                return true;
            }
            return self.default_quad;
        }
        if pos.is_some_and(|(x, y)| x > 12 || y > 12) {
            return true;
        }
        self.default_quad
    }

    pub fn toggle_quad_for(&mut self, tab: Option<&str>, pos: Option<(u32, u32)>) -> bool {
        let next = !self.is_quad_for(tab, pos);
        if let Some(name) = tab.map(str::trim).filter(|s| !s.is_empty()) {
            self.quad_tabs.insert(name.to_lowercase(), next);
        } else {
            self.default_quad = next;
        }
        next
    }
}

/// Live Search Sniper watch alert payload rendered directly inside the bottom-right pill stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveWatchHit {
    pub watch_label: String,
    pub item_name: String,
    pub price: String,
    pub seller: String,
    pub whisper: Option<String>,
    pub hideout_token: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TradeDeal {
    pub id: u64,
    pub direction: TradeDirection,
    pub player: String,
    pub item_name: String,
    pub price: Option<String>,
    pub stash_tab: Option<String>,
    pub stash_pos: Option<(u32, u32)>,
    pub status: DealStatus,
    pub presence: PlayerPresence,
    pub minimized: bool,
    pub created_at: Instant,
    pub last_activity: Instant,
    pub unread_count: u32,
    pub messages: Vec<DealMessage>,
    pub watch_hit: Option<LiveWatchHit>,
    /// True after `Thanks` has been clicked on this deal, morphing the slot into `Kick` (Selling) or `Leave` (Buying).
    pub thanked: bool,
    /// Non-`None` when an incoming whisper altered the previously listed price for `(stash_tab, left, top)`.
    pub price_tamper_listed: Option<String>,
    /// Pre-formatted fractional / 20-stack currency split (`"1.5 div → 1 div + 144 ex (7×20 + 4)"`).
    pub currency_split_hint: Option<String>,
    /// Optional user-configured quick macros overriding defaults for this deal's direction.
    pub custom_macros: Option<Vec<TradeQuickMacro>>,
}

impl TradeDeal {
    pub fn age_label(&self) -> String {
        let secs = self.created_at.elapsed().as_secs();
        if secs < 60 {
            format!("{secs}s")
        } else if secs < 3600 {
            format!("{}m", secs / 60)
        } else {
            format!("{}h", secs / 3600)
        }
    }

    pub fn stash_search_query(&self) -> String {
        let clean = self.item_name.trim();
        let trimmed = clean.split(" (").next().unwrap_or(clean).trim();
        let chars: Vec<char> = trimmed.chars().collect();
        if chars.len() > 42 {
            chars[..42].iter().collect()
        } else {
            trimmed.to_string()
        }
    }

    fn push_message(
        &mut self,
        kind: MessageKind,
        text: String,
        timestamp: Option<String>,
        count_unread: bool,
    ) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        let now = Instant::now();
        let ts = timestamp.unwrap_or_else(local_hhmm);
        let norm_new = normalize_ws_lower(trimmed);

        // Deduplicate immediate echo when Exalted-UI sends a message and Client.txt logs it right after.
        if let Some(last) = self.messages.last_mut() {
            if last.kind == kind && last.at.elapsed() < Duration::from_secs(10) {
                if normalize_ws_lower(&last.text) == norm_new {
                    last.timestamp = ts;
                    return;
                }
                // If an earlier fallback stub ("WTB ...") was just added and the real full whisper
                // arrives from Client.txt within seconds, upgrade it in place so the exact chat text shows!
                if kind == MessageKind::Outgoing
                    && last.text.starts_with("WTB ")
                    && trimmed.len() > last.text.len()
                {
                    last.text = trimmed.to_string();
                    last.timestamp = ts;
                    last.at = now;
                    return;
                }
            }
        }
        self.messages.push(DealMessage {
            kind,
            text: trimmed.to_string(),
            timestamp: ts,
            at: now,
        });
        if self.messages.len() > MAX_MESSAGES_PER_DEAL {
            let overflow = self.messages.len() - MAX_MESSAGES_PER_DEAL;
            self.messages.drain(0..overflow);
        }
        self.last_activity = now;
        if count_unread
            && matches!(
                kind,
                MessageKind::Incoming
                    | MessageKind::PartyEvent
                    | MessageKind::FriendEvent
                    | MessageKind::System
            )
        {
            self.unread_count = self.unread_count.saturating_add(1);
        }
    }
}

/// Structured deal opened directly when clicking `Whisper Seller (In-Game)` (works in 100% of languages!).
#[derive(Debug, Clone)]
pub struct DirectTradeDeal {
    pub direction: TradeDirection,
    pub player: String,
    pub item_name: String,
    pub price: Option<String>,
    pub stash_tab: Option<String>,
    pub stash_pos: Option<(u32, u32)>,
    /// Exact whisper message written to PoE2 chat (e.g. `@Seller Hi, I would like to buy...`).
    pub raw_whisper: Option<String>,
    /// Seller online / AFK / offline state known from Trade2 listing (updates live from Client.txt).
    pub presence: PlayerPresence,
}

/// Events extracted strictly from Path of Exile 2 `Client.txt` lines.
/// Global (`#`), Trade channel (`$`), Party (`%`), Guild (`&`), and local chatter are ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TradeLogEvent {
    TradeWhisper {
        direction: TradeDirection,
        player: String,
        item_name: String,
        price: Option<String>,
        stash_tab: Option<String>,
        stash_pos: Option<(u32, u32)>,
        extra_note: Option<String>,
        raw_message: String,
        timestamp: Option<String>,
    },
    /// Ordinary whisper — only attached if `player` already has an active or recent trade deal!
    WhisperMessage {
        from_me: bool,
        player: String,
        message: String,
        timestamp: Option<String>,
    },
    /// Trade contact invited you to party, joined party, or spoke in party chat (only matched for active/recent trade contacts!).
    PartyNotification {
        player: String,
        message: String,
        is_chat_message: bool,
        timestamp: Option<String>,
    },
    /// Trade contact sent a friend request or added you as a friend (only matched for active/recent trade contacts!).
    FriendNotification {
        player: String,
        message: String,
        timestamp: Option<String>,
    },
    PlayerJoinedArea {
        player: String,
        timestamp: Option<String>,
    },
    PlayerLeftArea {
        player: String,
        timestamp: Option<String>,
    },
    TradeAccepted {
        timestamp: Option<String>,
    },
    TradeCancelled {
        timestamp: Option<String>,
    },
    WhisperFailed {
        player: Option<String>,
        reason: String,
        timestamp: Option<String>,
    },
}

/// Manages independent per-user trade conversations strictly isolated from all public/unrelated chat.
/// Each player owns their own independent floating chat window or minimized stacked pill (no tabs!).
#[derive(Debug)]
pub struct TradeDealBook {
    pub deals: Vec<TradeDeal>,
    pub dormant_deals: Vec<TradeDeal>,
    next_id: u64,
    pub last_active_id: Option<u64>,
    pending_arrived_highlights: Vec<(String, u32, u32)>,
    /// Tracks `(lowercased_tab, left_col, top_row) -> shortened_listed_price` to flag whisper price-tamper scams.
    pub recent_cell_prices: HashMap<(String, u32, u32), String>,
    /// Bounded 100-entry completed trade ledger (`trade_history.json`, Perth AWST timestamps).
    pub history_ledger: TradeHistoryLedger,
    persist_history_to_disk: bool,
    pub divine_to_exalted: f64,
    pub selling_quick_macros: Option<Vec<TradeQuickMacro>>,
    pub buying_quick_macros: Option<Vec<TradeQuickMacro>>,
}

impl Default for TradeDealBook {
    fn default() -> Self {
        Self {
            deals: Vec::new(),
            dormant_deals: Vec::new(),
            next_id: 0,
            last_active_id: None,
            pending_arrived_highlights: Vec::new(),
            recent_cell_prices: HashMap::new(),
            history_ledger: TradeHistoryLedger::default(),
            persist_history_to_disk: false,
            divine_to_exalted: 300.0,
            selling_quick_macros: None,
            buying_quick_macros: None,
        }
    }
}

impl TradeDealBook {
    #[allow(dead_code)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn new_with_persisted_history() -> Self {
        Self {
            history_ledger: TradeHistoryLedger::load_persisted(),
            persist_history_to_disk: true,
            ..Self::default()
        }
    }

    /// Update live `divine_to_exalted` exchange rate and recompute fractional currency splits (`<5 µs`).
    #[allow(dead_code)]
    pub fn set_divine_to_exalted(&mut self, div_to_ex: f64) {
        if !div_to_ex.is_finite() || div_to_ex <= 1.0 {
            return;
        }
        self.divine_to_exalted = div_to_ex;
        for d in self.deals.iter_mut().chain(self.dormant_deals.iter_mut()) {
            d.currency_split_hint = d
                .price
                .as_deref()
                .and_then(|p| compute_currency_split(p, div_to_ex));
        }
    }

    /// Configure custom Selling & Buying quick macros across active and future trade cards.
    #[allow(dead_code)]
    pub fn set_quick_macros(
        &mut self,
        selling: Option<Vec<TradeQuickMacro>>,
        buying: Option<Vec<TradeQuickMacro>>,
    ) {
        self.selling_quick_macros = selling.filter(|v| !v.is_empty());
        self.buying_quick_macros = buying.filter(|v| !v.is_empty());
        for d in self.deals.iter_mut().chain(self.dormant_deals.iter_mut()) {
            d.custom_macros = match d.direction {
                TradeDirection::Selling => self.selling_quick_macros.clone(),
                TradeDirection::Buying => self.buying_quick_macros.clone(),
            };
        }
    }

    /// Seed an authoritative listed cell price (e.g. from `My Tabs Value` / `Wealth` listed-tab sync)
    /// so any altered incoming whisper for `(tab, col, row)` triggers `"⚠ Listed X?"`.
    #[allow(dead_code)]
    pub fn seed_listed_cell_price(&mut self, tab: &str, col: u32, row: u32, listed_price: &str) {
        let tab_key = tab.trim().to_lowercase();
        let price_clean = shorten_price(listed_price);
        if !tab_key.is_empty() && !price_clean.is_empty() {
            self.recent_cell_prices
                .insert((tab_key, col, row), price_clean);
        }
    }

    fn verify_and_track_cell_price(
        &mut self,
        direction: TradeDirection,
        stash_tab: Option<&str>,
        stash_pos: Option<(u32, u32)>,
        whisper_price: Option<&str>,
    ) -> Option<String> {
        if direction != TradeDirection::Selling {
            return None;
        }
        let tab = stash_tab.map(str::trim).filter(|s| !s.is_empty())?;
        let (col, row) = stash_pos?;
        let raw_wp = whisper_price.map(str::trim).filter(|s| !s.is_empty())?;
        if raw_wp.eq_ignore_ascii_case("Offer") {
            return None;
        }
        let short_wp = shorten_price(raw_wp);
        let key = (tab.to_lowercase(), col, row);

        if let Some(prev_listed) = self.recent_cell_prices.get(&key) {
            if !prices_equivalent(prev_listed, &short_wp) {
                return Some(prev_listed.clone());
            }
            return None;
        }

        // First whisper seen for `(tab, col, row)`: also cross-check `~price X` / `~b/o X` public tab headers!
        if let Some(tab_bo) = extract_tab_buyout_price(tab) {
            self.recent_cell_prices.insert(key, tab_bo.clone());
            if !prices_equivalent(&tab_bo, &short_wp) {
                return Some(tab_bo);
            }
            return None;
        }

        self.recent_cell_prices.insert(key, short_wp);
        None
    }

    fn macros_for_direction(&self, direction: TradeDirection) -> Option<Vec<TradeQuickMacro>> {
        match direction {
            TradeDirection::Selling => self.selling_quick_macros.clone(),
            TradeDirection::Buying => self.buying_quick_macros.clone(),
        }
    }

    fn alloc_id(&mut self) -> u64 {
        self.next_id = self.next_id.saturating_add(1);
        self.next_id
    }

    pub fn deal_by_id(&self, id: u64) -> Option<&TradeDeal> {
        self.deals.iter().find(|d| d.id == id)
    }

    pub fn deal_by_id_mut(&mut self, id: u64) -> Option<&mut TradeDeal> {
        self.deals.iter_mut().find(|d| d.id == id)
    }

    pub fn any_expanded(&self) -> bool {
        self.deals.iter().any(|d| d.watch_hit.is_none() && !d.minimized)
    }

    pub fn drain_arrived_highlights(
        &mut self,
        state: &TradeOverlayState,
    ) -> Vec<TradeOverlayExtraEffect> {
        self.pending_arrived_highlights
            .drain(..)
            .map(|(tab_name, col, row)| {
                let tab_opt = (!tab_name.trim().is_empty()).then_some(tab_name.as_str());
                let is_quad = state.is_quad_for(tab_opt, Some((col, row)));
                TradeOverlayExtraEffect::HighlightStashCell {
                    tab_name,
                    col,
                    row,
                    is_quad,
                }
            })
            .collect()
    }

    /// Push or refresh a `[WATCH]` Live Search Sniper alert inside the existing bottom-right stack.
    pub fn push_live_watch_hit(&mut self, hit: LiveWatchHit) -> u64 {
        let now = Instant::now();
        if let Some(existing) = self.deals.iter_mut().find(|d| {
            d.watch_hit.as_ref().is_some_and(|w| {
                w.seller.eq_ignore_ascii_case(&hit.seller)
                    && w.item_name.eq_ignore_ascii_case(&hit.item_name)
                    && w.price.eq_ignore_ascii_case(&hit.price)
            })
        }) {
            existing.last_activity = now;
            existing.watch_hit = Some(hit);
            return existing.id;
        }
        let id = self.alloc_id();
        self.evict_one_for_capacity();
        self.deals.push(TradeDeal {
            id,
            direction: TradeDirection::Buying,
            player: hit.seller.clone(),
            item_name: hit.item_name.clone(),
            price: Some(hit.price.clone()),
            stash_tab: None,
            stash_pos: None,
            status: DealStatus::Pending,
            presence: PlayerPresence::Online,
            minimized: true,
            created_at: now,
            last_activity: now,
            unread_count: 0,
            messages: Vec::new(),
            watch_hit: Some(hit),
            thanked: false,
            price_tamper_listed: None,
            currency_split_hint: None,
            custom_macros: None,
        });
        id
    }

    #[cfg(test)]
    pub fn total_unread(&self) -> u32 {
        self.deals.iter().map(|d| d.unread_count).sum()
    }

    pub fn clear_unread_for(&mut self, id: u64) {
        if let Some(d) = self.deal_by_id_mut(id) {
            d.unread_count = 0;
        }
    }

    pub fn set_minimized(&mut self, id: u64, minimized: bool) {
        if let Some(d) = self.deal_by_id_mut(id) {
            d.minimized = minimized;
            if !minimized {
                d.unread_count = 0;
                self.last_active_id = Some(id);
            }
        }
    }

    fn store_dormant(&mut self, mut deal: TradeDeal) {
        deal.unread_count = 0;
        if let Some(pos) = self
            .dormant_deals
            .iter()
            .position(|d| d.player.eq_ignore_ascii_case(&deal.player))
        {
            self.dormant_deals.remove(pos);
        }
        if self.dormant_deals.len() >= MAX_DORMANT_DEALS {
            self.dormant_deals.remove(0);
        }
        self.dormant_deals.push(deal);
    }

    fn evict_one_for_capacity(&mut self) {
        if self.deals.len() < MAX_ACTIVE_DEALS {
            return;
        }
        // Prefer evicting the oldest Offline or Traded deal before touching active Online chats!
        let evict_idx = self
            .deals
            .iter()
            .position(|d| d.presence == PlayerPresence::Offline && d.unread_count == 0)
            .or_else(|| self.deals.iter().position(|d| d.status == DealStatus::Traded))
            .unwrap_or(0);
        let evicted = self.deals.remove(evict_idx);
        self.store_dormant(evicted);
    }

    fn wake_dormant_for_player(&mut self, player: &str, open_minimized: bool) -> Option<usize> {
        let pos = self
            .dormant_deals
            .iter()
            .rposition(|d| player_names_match(&d.player, player))?;
        let mut deal = self.dormant_deals.remove(pos);
        deal.id = self.alloc_id();
        deal.unread_count = 0;
        deal.minimized = open_minimized;
        self.evict_one_for_capacity();
        self.deals.push(deal);
        Some(self.deals.len() - 1)
    }

    /// Silently index recent trade conversations from `Client.txt` on startup so live replies
    /// preserve complete session chat history without ever auto-popping old deals on launch!
    pub fn ingest_dormant_history(&mut self, lines: &[String]) {
        let mut scratch = TradeDealBook {
            persist_history_to_disk: false,
            divine_to_exalted: self.divine_to_exalted,
            ..Self::default()
        };
        for line in lines {
            let _ = scratch.ingest_log_line(line);
        }
        for deal in scratch.deals {
            self.store_dormant(deal);
        }
    }

    /// Open or refresh a player's independent chat window directly from Exalted-UI's `Whisper Seller` action.
    pub fn open_direct_deal(&mut self, direct: DirectTradeDeal) -> bool {
        let now = Instant::now();
        let raw_body = direct
            .raw_whisper
            .as_deref()
            .map(strip_whisper_target_prefix)
            .filter(|s| !s.is_empty());
        let parsed_body = raw_body.as_deref().and_then(parse_trade_whisper_body);
        let stash_tab = direct
            .stash_tab
            .or_else(|| parsed_body.as_ref().and_then(|p| p.stash_tab.clone()));
        let stash_pos = direct
            .stash_pos
            .or_else(|| parsed_body.as_ref().and_then(|p| p.stash_pos));

        let initial_line = raw_body.unwrap_or_else(|| match (&direct.price, direct.direction) {
            (Some(p), TradeDirection::Buying) => format!("WTB {} ({p})", direct.item_name),
            (None, TradeDirection::Buying) => format!("WTB {}", direct.item_name),
            (Some(p), TradeDirection::Selling) => format!("Wants {} ({p})", direct.item_name),
            (None, TradeDirection::Selling) => format!("Wants {}", direct.item_name),
        });
        let msg_kind = if direct.direction == TradeDirection::Buying {
            MessageKind::Outgoing
        } else {
            MessageKind::Incoming
        };
        let split_hint = direct
            .price
            .as_deref()
            .and_then(|p| compute_currency_split(p, self.divine_to_exalted));
        let custom_macros = self.macros_for_direction(direct.direction);
        let tamper = self.verify_and_track_cell_price(
            direct.direction,
            stash_tab.as_deref(),
            stash_pos,
            direct.price.as_deref(),
        );

        let existing_pos = self
            .deals
            .iter()
            .position(|d| d.watch_hit.is_none() && player_names_match(&d.player, &direct.player))
            .or_else(|| self.wake_dormant_for_player(&direct.player, false));

        if let Some(pos) = existing_pos {
            let deal = &mut self.deals[pos];
            deal.direction = direct.direction;
            deal.item_name = direct.item_name;
            deal.presence = direct.presence;
            deal.thanked = false;
            deal.price_tamper_listed = tamper;
            deal.custom_macros = custom_macros;
            if direct.price.is_some() {
                deal.price = direct.price;
                deal.currency_split_hint = split_hint;
            }
            if stash_tab.is_some() {
                deal.stash_tab = stash_tab;
            }
            if stash_pos.is_some() {
                deal.stash_pos = stash_pos;
            }
            if matches!(deal.status, DealStatus::Traded | DealStatus::Left) {
                deal.status = DealStatus::Pending;
            }
            // Start / bring back trade chat OPEN (not minimized!) so user immediately sees it.
            deal.minimized = false;
            deal.unread_count = 0;
            deal.push_message(msg_kind, initial_line, None, false);
            self.last_active_id = Some(deal.id);
            return true;
        }

        let id = self.alloc_id();
        let mut deal = TradeDeal {
            id,
            direction: direct.direction,
            player: direct.player,
            item_name: direct.item_name,
            price: direct.price,
            stash_tab,
            stash_pos,
            status: DealStatus::Pending,
            presence: direct.presence,
            minimized: false,
            created_at: now,
            last_activity: now,
            unread_count: 0,
            messages: Vec::new(),
            watch_hit: None,
            thanked: false,
            price_tamper_listed: tamper,
            currency_split_hint: split_hint,
            custom_macros,
        };
        deal.push_message(msg_kind, initial_line, None, false);
        self.evict_one_for_capacity();
        self.deals.push(deal);
        self.last_active_id = Some(id);
        true
    }

    /// Feed a single raw `Client.txt` line. Returns `true` if visible deal state changed.
    pub fn ingest_log_line(&mut self, line: &str) -> bool {
        let Some(ev) = parse_trade_log_line(line) else {
            return false;
        };
        self.apply_event(ev)
    }

    pub fn apply_event(&mut self, ev: TradeLogEvent) -> bool {
        let now = Instant::now();
        match ev {
            TradeLogEvent::TradeWhisper {
                direction,
                player,
                item_name,
                price,
                stash_tab,
                stash_pos,
                extra_note: _,
                raw_message,
                timestamp,
            } => {
                let msg_kind = if direction == TradeDirection::Buying {
                    MessageKind::Outgoing
                } else {
                    MessageKind::Incoming
                };
                let split_hint = price
                    .as_deref()
                    .and_then(|p| compute_currency_split(p, self.divine_to_exalted));
                let custom_macros = self.macros_for_direction(direction);
                let tamper = self.verify_and_track_cell_price(
                    direction,
                    stash_tab.as_deref(),
                    stash_pos,
                    price.as_deref(),
                );
                let tamper_sys_note = tamper.as_ref().map(|listed| {
                    format!(
                        "Price tamper alert: whisper says {}, cell was listed for {listed}!",
                        price.as_deref().unwrap_or("?")
                    )
                });
                // New trade chats start OPEN (not minimized) so every trade is immediately visible!
                let existing_pos = self
                    .deals
                    .iter()
                    .position(|d| d.watch_hit.is_none() && player_names_match(&d.player, &player))
                    .or_else(|| self.wake_dormant_for_player(&player, false));

                if let Some(pos) = existing_pos {
                    let deal = &mut self.deals[pos];
                    if direction == TradeDirection::Buying {
                        deal.unread_count = 0;
                    }
                    let count_unread = msg_kind == MessageKind::Incoming;
                    deal.direction = direction;
                    deal.item_name = item_name;
                    deal.last_activity = now;
                    deal.thanked = false;
                    deal.price_tamper_listed = tamper;
                    deal.custom_macros = custom_macros;
                    if price.is_some() {
                        deal.price = price;
                        deal.currency_split_hint = split_hint;
                    }
                    if stash_tab.is_some() {
                        deal.stash_tab = stash_tab;
                    }
                    if stash_pos.is_some() {
                        deal.stash_pos = stash_pos;
                    }
                    if matches!(deal.status, DealStatus::Traded | DealStatus::Left) {
                        deal.status = DealStatus::Pending;
                    }
                    if direction == TradeDirection::Selling {
                        deal.presence = PlayerPresence::Online;
                    }
                    if !deal.minimized {
                        self.last_active_id = Some(deal.id);
                    }
                    deal.push_message(msg_kind, raw_message, timestamp.clone(), count_unread);
                    if let Some(warn_msg) = tamper_sys_note {
                        deal.push_message(MessageKind::SystemError, warn_msg, timestamp, false);
                    }
                    return true;
                }

                let id = self.alloc_id();
                let mut deal = TradeDeal {
                    id,
                    direction,
                    player,
                    item_name,
                    price,
                    stash_tab,
                    stash_pos,
                    status: DealStatus::Pending,
                    presence: PlayerPresence::Online,
                    minimized: false,
                    created_at: now,
                    last_activity: now,
                    unread_count: if direction == TradeDirection::Selling { 1 } else { 0 },
                    messages: Vec::new(),
                    watch_hit: None,
                    thanked: false,
                    price_tamper_listed: tamper,
                    currency_split_hint: split_hint,
                    custom_macros,
                };
                deal.push_message(msg_kind, raw_message, timestamp.clone(), false);
                if let Some(warn_msg) = tamper_sys_note {
                    deal.push_message(MessageKind::SystemError, warn_msg, timestamp, false);
                }
                self.evict_one_for_capacity();
                self.deals.push(deal);
                self.last_active_id = Some(id);
                true
            }
            TradeLogEvent::WhisperMessage {
                from_me,
                player,
                message,
                timestamp,
            } => {
                // STRICT TRADE-ONLY RULE: only keep whispers belonging to an active or recent trade deal!
                let pos = match self
                    .deals
                    .iter()
                    .rposition(|d| d.watch_hit.is_none() && player_names_match(&d.player, &player))
                    .or_else(|| self.wake_dormant_for_player(&player, false))
                {
                    Some(p) => p,
                    None => return false,
                };
                let kind = if from_me {
                    MessageKind::Outgoing
                } else {
                    MessageKind::Incoming
                };
                let deal = &mut self.deals[pos];
                // Always increment unread when the other player replies so unread indicator is visible
                // whether minimized OR open while fighting in-game!
                let count_unread = !from_me;
                if !from_me {
                    deal.presence = PlayerPresence::Online;
                } else {
                    deal.unread_count = 0;
                    self.last_active_id = Some(deal.id);
                }
                deal.push_message(kind, message, timestamp, count_unread);
                true
            }
            TradeLogEvent::PartyNotification {
                player,
                message,
                is_chat_message,
                timestamp,
            } => {
                // STRICT TRADE-ONLY RULE: only trigger for players who already have an active or recent trade deal!
                let pos = match self
                    .deals
                    .iter()
                    .rposition(|d| d.watch_hit.is_none() && player_names_match(&d.player, &player))
                    .or_else(|| self.wake_dormant_for_player(&player, false))
                {
                    Some(p) => p,
                    None => return false,
                };
                let deal = &mut self.deals[pos];
                deal.presence = PlayerPresence::Online;
                if !matches!(deal.status, DealStatus::Arrived | DealStatus::Traded) {
                    deal.status = DealStatus::PartyInvite;
                }
                deal.last_activity = now;
                let kind = if is_chat_message {
                    MessageKind::Incoming
                } else {
                    MessageKind::PartyEvent
                };
                deal.push_message(kind, message, timestamp, true);
                true
            }
            TradeLogEvent::FriendNotification {
                player,
                message,
                timestamp,
            } => {
                // STRICT TRADE-ONLY RULE: only trigger for players who already have an active or recent trade deal!
                let pos = match self
                    .deals
                    .iter()
                    .rposition(|d| d.watch_hit.is_none() && player_names_match(&d.player, &player))
                    .or_else(|| self.wake_dormant_for_player(&player, false))
                {
                    Some(p) => p,
                    None => return false,
                };
                let deal = &mut self.deals[pos];
                deal.presence = PlayerPresence::Online;
                if !matches!(deal.status, DealStatus::Arrived | DealStatus::Traded) {
                    deal.status = DealStatus::FriendRequest;
                }
                deal.last_activity = now;
                deal.push_message(MessageKind::FriendEvent, message, timestamp, true);
                true
            }
            TradeLogEvent::PlayerJoinedArea { player, timestamp } => {
                let mut changed = false;
                for deal in &mut self.deals {
                    if deal.watch_hit.is_none()
                        && player_names_match(&deal.player, &player)
                        && deal.status != DealStatus::Traded
                    {
                        let was_arrived = deal.status == DealStatus::Arrived;
                        deal.status = DealStatus::Arrived;
                        deal.presence = PlayerPresence::Online;
                        deal.last_activity = now;
                        deal.push_message(
                            MessageKind::System,
                            format!("{player} joined the area"),
                            timestamp.clone(),
                            false,
                        );
                        if !was_arrived && deal.direction == TradeDirection::Selling {
                            if let Some((col, row)) = deal.stash_pos {
                                self.pending_arrived_highlights.push((
                                    deal.stash_tab.clone().unwrap_or_default(),
                                    col,
                                    row,
                                ));
                            }
                        }
                        changed = true;
                    }
                }
                changed
            }
            TradeLogEvent::PlayerLeftArea { player, timestamp } => {
                let mut changed = false;
                for deal in &mut self.deals {
                    if deal.watch_hit.is_none()
                        && player_names_match(&deal.player, &player)
                        && matches!(
                            deal.status,
                            DealStatus::Arrived
                                | DealStatus::Invited
                                | DealStatus::PartyInvite
                                | DealStatus::FriendRequest
                        )
                    {
                        deal.status = DealStatus::Left;
                        deal.last_activity = now;
                        deal.push_message(
                            MessageKind::System,
                            format!("{player} left the area"),
                            timestamp.clone(),
                            false,
                        );
                        changed = true;
                    }
                }
                changed
            }
            TradeLogEvent::TradeAccepted { timestamp } => {
                let target = self
                    .deals
                    .iter()
                    .rposition(|d| d.watch_hit.is_none() && d.status == DealStatus::Arrived)
                    .or_else(|| {
                        self.last_active_id.and_then(|lid| {
                            self.deals
                                .iter()
                                .position(|d| d.watch_hit.is_none() && d.id == lid)
                        })
                    })
                    .or_else(|| self.deals.iter().rposition(|d| d.watch_hit.is_none()));
                if let Some(pos) = target {
                    let should_complete = self.deals[pos].status != DealStatus::Traded;
                    if should_complete {
                        let deal_snapshot = {
                            let deal = &mut self.deals[pos];
                            deal.status = DealStatus::Traded;
                            deal.last_activity = now;
                            deal.push_message(
                                MessageKind::System,
                                "Trade accepted".to_string(),
                                timestamp,
                                false,
                            );
                            deal.clone()
                        };
                        if let (TradeDirection::Selling, Some(ref tab), Some((col, row))) = (
                            deal_snapshot.direction,
                            &deal_snapshot.stash_tab,
                            deal_snapshot.stash_pos,
                        ) {
                            let key = (tab.trim().to_lowercase(), col, row);
                            self.recent_cell_prices.remove(&key);
                        }
                        self.history_ledger
                            .record_completed_deal(&deal_snapshot, current_epoch_s());
                        if self.persist_history_to_disk {
                            self.history_ledger.save_persisted();
                        }
                        return true;
                    }
                }
                false
            }
            TradeLogEvent::TradeCancelled { timestamp } => {
                let target = self
                    .deals
                    .iter()
                    .rposition(|d| {
                        d.watch_hit.is_none()
                            && matches!(d.status, DealStatus::Arrived | DealStatus::PartyInvite)
                    })
                    .or_else(|| {
                        self.last_active_id.and_then(|lid| {
                            self.deals
                                .iter()
                                .position(|d| d.watch_hit.is_none() && d.id == lid)
                        })
                    });
                if let Some(pos) = target {
                    let deal = &mut self.deals[pos];
                    deal.last_activity = now;
                    deal.push_message(
                        MessageKind::System,
                        "Trade cancelled".to_string(),
                        timestamp,
                        false,
                    );
                    return true;
                }
                false
            }
            TradeLogEvent::WhisperFailed {
                player,
                reason,
                timestamp,
            } => {
                let target_pos = if let Some(ref p) = player {
                    self.deals
                        .iter()
                        .rposition(|d| d.watch_hit.is_none() && d.player.eq_ignore_ascii_case(p))
                } else {
                    self.last_active_id
                        .and_then(|lid| {
                            self.deals
                                .iter()
                                .position(|d| d.watch_hit.is_none() && d.id == lid)
                        })
                        .or_else(|| self.deals.iter().rposition(|d| d.watch_hit.is_none()))
                        .filter(|&i| self.deals[i].last_activity.elapsed() < Duration::from_secs(12))
                };
                if let Some(pos) = target_pos {
                    let deal = &mut self.deals[pos];
                    let low_r = reason.to_ascii_lowercase();
                    if low_r.contains("not online")
                        || low_r.contains("offline")
                        || low_r.contains("does not exist")
                        || low_r.contains("not logged in")
                    {
                        deal.presence = PlayerPresence::Offline;
                    } else if low_r.contains("afk") || low_r.contains("dnd") {
                        deal.presence = PlayerPresence::Afk;
                    }
                    deal.push_message(MessageKind::SystemError, reason, timestamp, false);
                    return true;
                }
                false
            }
        }
    }

    pub fn record_local_reply_for(&mut self, id: u64, text: String) {
        if let Some(d) = self.deal_by_id_mut(id) {
            d.push_message(MessageKind::Outgoing, text, None, false);
            d.unread_count = 0;
            self.last_active_id = Some(id);
        }
    }

    pub fn dismiss_by_id(&mut self, id: u64) {
        if let Some(idx) = self.deals.iter().position(|d| d.id == id) {
            let removed = self.deals.remove(idx);
            if removed.watch_hit.is_none() {
                self.store_dormant(removed);
            }
            if self.last_active_id == Some(id) {
                self.last_active_id = self
                    .deals
                    .iter()
                    .rev()
                    .find(|d| d.watch_hit.is_none())
                    .map(|d| d.id);
            }
        }
    }

    pub fn mark_invited_for(&mut self, id: u64) {
        if let Some(d) = self.deal_by_id_mut(id) {
            if d.status == DealStatus::Pending {
                d.status = DealStatus::Invited;
            }
            self.last_active_id = Some(id);
        }
    }

    pub fn mark_thanked_for(&mut self, id: u64) {
        if let Some(d) = self.deal_by_id_mut(id) {
            d.thanked = true;
            self.last_active_id = Some(id);
        }
    }

    pub fn load_demo_deals(&mut self) {
        self.deals.clear();
        let now = Instant::now();
        let sell_macros = self.macros_for_direction(TradeDirection::Selling);
        let buy_macros = self.macros_for_direction(TradeDirection::Buying);
        let id1 = self.alloc_id();
        self.deals.push(TradeDeal {
            id: id1,
            direction: TradeDirection::Selling,
            player: "IronVanguard".to_string(),
            item_name: "Grim Edge Expert Greatsword".to_string(),
            price: Some("70 ex".to_string()),
            stash_tab: Some("Sell 1".to_string()),
            stash_pos: Some((4, 2)),
            status: DealStatus::Arrived,
            presence: PlayerPresence::Online,
            minimized: false,
            created_at: now - Duration::from_secs(74),
            last_activity: now - Duration::from_secs(4),
            unread_count: 0,
            messages: vec![
                DealMessage {
                    kind: MessageKind::Incoming,
                    text: r#"Hi, I would like to buy your Grim Edge Expert Greatsword listed for 70 exalted in Conquerors of Wraeclast (stash tab "Sell 1"; position: left 4, top 2)"#.to_string(),
                    timestamp: "16:10".to_string(),
                    at: now - Duration::from_secs(74),
                },
                DealMessage {
                    kind: MessageKind::Incoming,
                    text: "65 ex ok? on my way".to_string(),
                    timestamp: "16:10".to_string(),
                    at: now - Duration::from_secs(48),
                },
                DealMessage {
                    kind: MessageKind::Outgoing,
                    text: "65 ex deal, inviting now".to_string(),
                    timestamp: "16:11".to_string(),
                    at: now - Duration::from_secs(24),
                },
                DealMessage {
                    kind: MessageKind::System,
                    text: "IronVanguard joined the area".to_string(),
                    timestamp: "16:11".to_string(),
                    at: now - Duration::from_secs(4),
                },
            ],
            watch_hit: None,
            thanked: false,
            price_tamper_listed: None,
            currency_split_hint: compute_currency_split("70 ex", self.divine_to_exalted),
            custom_macros: sell_macros,
        });
        let id2 = self.alloc_id();
        self.deals.push(TradeDeal {
            id: id2,
            direction: TradeDirection::Buying,
            player: "ArcaneTrader".to_string(),
            item_name: "Plague Edge Ironhead Spear".to_string(),
            price: Some("1 aug".to_string()),
            stash_tab: Some("~price 1 aug".to_string()),
            stash_pos: Some((1, 4)),
            status: DealStatus::Pending,
            presence: PlayerPresence::Online,
            minimized: true,
            created_at: now - Duration::from_secs(32),
            last_activity: now - Duration::from_secs(6),
            unread_count: 1,
            messages: vec![
                DealMessage {
                    kind: MessageKind::Outgoing,
                    text: r#"Hi, I would like to buy your Plague Edge Ironhead Spear listed for 1 aug in Conquerors of Wraeclast (stash tab "~price 1 aug"; position: left 1, top 4)"#.to_string(),
                    timestamp: "16:11".to_string(),
                    at: now - Duration::from_secs(32),
                },
                DealMessage {
                    kind: MessageKind::Incoming,
                    text: "1 sec finishing boss, will invite right after".to_string(),
                    timestamp: "16:11".to_string(),
                    at: now - Duration::from_secs(12),
                },
                DealMessage {
                    kind: MessageKind::Outgoing,
                    text: "np take your time!".to_string(),
                    timestamp: "16:12".to_string(),
                    at: now - Duration::from_secs(6),
                },
            ],
            watch_hit: None,
            thanked: false,
            price_tamper_listed: None,
            currency_split_hint: None,
            custom_macros: buy_macros.clone(),
        });
        let id3 = self.alloc_id();
        self.deals.push(TradeDeal {
            id: id3,
            direction: TradeDirection::Buying,
            player: "ShadowBlade".to_string(),
            item_name: "Viper Coil Sapphire Ring".to_string(),
            price: Some("12 ex".to_string()),
            stash_tab: Some("Rings".to_string()),
            stash_pos: Some((3, 5)),
            status: DealStatus::Pending,
            presence: PlayerPresence::Offline,
            minimized: true,
            created_at: now - Duration::from_secs(95),
            last_activity: now - Duration::from_secs(30),
            unread_count: 0,
            messages: vec![
                DealMessage {
                    kind: MessageKind::Outgoing,
                    text: r#"Hi, I would like to buy your Viper Coil Sapphire Ring listed for 12 exalted in Conquerors of Wraeclast (stash tab "Rings"; position: left 3, top 5)"#.to_string(),
                    timestamp: "16:09".to_string(),
                    at: now - Duration::from_secs(95),
                },
                DealMessage {
                    kind: MessageKind::SystemError,
                    text: "That player is not online.".to_string(),
                    timestamp: "16:09".to_string(),
                    at: now - Duration::from_secs(94),
                },
            ],
            watch_hit: None,
            thanked: false,
            price_tamper_listed: None,
            currency_split_hint: None,
            custom_macros: buy_macros,
        });
        self.last_active_id = Some(id1);
    }
}

/// Extract strictly trade-relevant events from a raw Path of Exile 2 `Client.txt` line.
/// Returns `None` for Global (`#`), Trade channel (`$`), Party (`%`), Guild (`&`), local chat,
/// combat/system logs, and all non-trade clutter.
pub fn parse_trade_log_line(line: &str) -> Option<TradeLogEvent> {
    let timestamp = extract_log_hhmm(line);
    let bracket_idx = line.find("] ")?;
    let payload = line[bracket_idx + 2..].trim();
    if payload.is_empty() {
        return None;
    }

    // 1) Area join / leave / trade accepted / party / whisper error notifications start with `: `
    if let Some(sys_msg) = payload.strip_prefix(": ") {
        let s = sys_msg.trim();
        if s.eq_ignore_ascii_case("Trade accepted.") {
            return Some(TradeLogEvent::TradeAccepted { timestamp });
        }
        if s.eq_ignore_ascii_case("Trade cancelled.") {
            return Some(TradeLogEvent::TradeCancelled { timestamp });
        }
        if let Some(rest) = s.strip_prefix("Failed to send whisper to ") {
            if let Some((who, reason)) = rest.split_once(" because: ") {
                let player = who.trim();
                let reason = reason.trim();
                if !player.is_empty() && !reason.is_empty() {
                    return Some(TradeLogEvent::WhisperFailed {
                        player: Some(player.to_string()),
                        reason: format!("Whisper failed: {reason}"),
                        timestamp,
                    });
                }
            }
        }
        if s.eq_ignore_ascii_case("That player is not online.")
            || s.eq_ignore_ascii_case("That character is not online.")
            || s.eq_ignore_ascii_case("The specified character is not online.")
            || s.starts_with("This player is AFK")
            || s.starts_with("This player is in DND")
        {
            return Some(TradeLogEvent::WhisperFailed {
                player: None,
                reason: s.to_string(),
                timestamp,
            });
        }
        // Real PoE2 offline line: `: <PlayerName> is not online.`
        if let Some(name) = s.strip_suffix(" is not online.") {
            let player = name.trim();
            if !player.is_empty() && !player.contains(' ') {
                return Some(TradeLogEvent::WhisperFailed {
                    player: Some(player.to_string()),
                    reason: format!("{player} is not online."),
                    timestamp,
                });
            }
        }
        // Party invite / party request / party join system notifications
        for suffix in [
            " has invited you to a party.",
            " has invited you to join their party.",
            " invited you to a party.",
            " wants to join your party.",
            " has requested to join your party.",
            " requested to join your party.",
        ] {
            if let Some(name) = s.strip_suffix(suffix) {
                let (_g, player) = split_guild_and_player(name.trim());
                if !player.is_empty() && !player.contains(' ') {
                    let msg = if suffix.contains("join your party") {
                        format!("{player} requested to join your party!")
                    } else {
                        format!("{player} invited you to a party!")
                    };
                    return Some(TradeLogEvent::PartyNotification {
                        player,
                        message: msg,
                        is_chat_message: false,
                        timestamp,
                    });
                }
            }
        }
        if let Some(rest) = s
            .strip_prefix("You have been invited to join ")
            .and_then(|r| r.strip_suffix("'s party."))
        {
            let (_g, player) = split_guild_and_player(rest.trim());
            if !player.is_empty() && !player.contains(' ') {
                return Some(TradeLogEvent::PartyNotification {
                    player: player.clone(),
                    message: format!("{player} invited you to a party!"),
                    is_chat_message: false,
                    timestamp,
                });
            }
        }
        if let Some(name) = s.strip_suffix(" has joined the party.") {
            let (_g, player) = split_guild_and_player(name.trim());
            if !player.is_empty() && !player.contains(' ') {
                return Some(TradeLogEvent::PartyNotification {
                    player: player.clone(),
                    message: format!("{player} joined the party"),
                    is_chat_message: false,
                    timestamp,
                });
            }
        }
        if let Some(rest) = s
            .strip_prefix("You have joined ")
            .and_then(|r| r.strip_suffix("'s party."))
        {
            let (_g, player) = split_guild_and_player(rest.trim());
            if !player.is_empty() && !player.contains(' ') {
                return Some(TradeLogEvent::PartyNotification {
                    player: player.clone(),
                    message: format!("Joined {player}'s party"),
                    is_chat_message: false,
                    timestamp,
                });
            }
        }
        // Friend request / friend invite / friend add notifications
        for suffix in [
            " has sent you a friend request.",
            " sent you a friend request.",
            " has invited you to be friends.",
            " wants to add you as a friend.",
            " would like to add you as a friend.",
            " has added you as a friend.",
            " accepted your friend request.",
            " is now your friend.",
        ] {
            if let Some(name) = s.strip_suffix(suffix) {
                let (_g, player) = split_guild_and_player(name.trim());
                if !player.is_empty() && !player.contains(' ') {
                    let msg = if suffix.contains("accepted") || suffix.contains("now your friend") {
                        format!("{player} is now your friend")
                    } else if suffix.contains("added you") {
                        format!("{player} added you as a friend!")
                    } else {
                        format!("{player} sent you a friend request!")
                    };
                    return Some(TradeLogEvent::FriendNotification {
                        player,
                        message: msg,
                        timestamp,
                    });
                }
            }
        }
        for prefix in [
            "You have received a friend request from ",
            "Friend request from ",
        ] {
            if let Some(rest) = s.strip_prefix(prefix) {
                let trimmed = rest.trim_end_matches('.').trim();
                let (_g, player) = split_guild_and_player(trimmed);
                if !player.is_empty() && !player.contains(' ') {
                    return Some(TradeLogEvent::FriendNotification {
                        player: player.clone(),
                        message: format!("{player} sent you a friend request!"),
                        timestamp,
                    });
                }
            }
        }
        if let Some(name) = s.strip_suffix(" has joined the area.") {
            let player = name.trim();
            if !player.is_empty() && !player.contains(' ') {
                return Some(TradeLogEvent::PlayerJoinedArea {
                    player: player.to_string(),
                    timestamp,
                });
            }
        }
        if let Some(name) = s.strip_suffix(" has left the area.") {
            let player = name.trim();
            if !player.is_empty() && !player.contains(' ') {
                return Some(TradeLogEvent::PlayerLeftArea {
                    player: player.to_string(),
                    timestamp,
                });
            }
        }
        return None;
    }

    // 2) Party chat (`%Player: msg`) — ONLY attached in `TradeDealBook::apply_event` if `Player`
    //    already has an active or recent trade deal (unrelated party chatter is strictly ignored!).
    if let Some(rest) = payload.strip_prefix('%') {
        let colon_idx = rest.find(": ")?;
        let raw_sender = rest[..colon_idx].trim();
        let message = rest[colon_idx + 2..].trim();
        if raw_sender.is_empty() || message.is_empty() {
            return None;
        }
        let (_guild, player) = split_guild_and_player(raw_sender);
        if player.is_empty() {
            return None;
        }
        return Some(TradeLogEvent::PartyNotification {
            player,
            message: format!("[Party] {message}"),
            is_chat_message: true,
            timestamp,
        });
    }

    // 3) Explicitly ignore Global (#), Trade channel ($), Guild (&), and local chat!
    if !payload.starts_with('@') {
        return None;
    }

    let (direction, rest) = parse_whisper_prefix(payload)?;
    let colon_idx = rest.find(": ")?;
    let raw_sender = rest[..colon_idx].trim();
    let message = rest[colon_idx + 2..].trim();
    if raw_sender.is_empty() || message.is_empty() {
        return None;
    }

    let (_guild, player) = split_guild_and_player(raw_sender);
    if player.is_empty() {
        return None;
    }

    if let Some(parsed) = parse_trade_whisper_body(message) {
        return Some(TradeLogEvent::TradeWhisper {
            direction,
            player,
            item_name: parsed.item_name,
            price: parsed.price,
            stash_tab: parsed.stash_tab,
            stash_pos: parsed.stash_pos,
            extra_note: parsed.extra_note,
            raw_message: message.to_string(),
            timestamp,
        });
    }

    Some(TradeLogEvent::WhisperMessage {
        from_me: direction == TradeDirection::Buying,
        player,
        message: message.to_string(),
        timestamp,
    })
}

fn parse_whisper_prefix(payload: &str) -> Option<(TradeDirection, &str)> {
    const INCOMING: &[&str] = &[
        "@From ",
        "@От кого ",
        "@De ",
        "@Von ",
        "@수신 ",
        "@来自 ",
        "@來自 ",
        "@จาก ",
    ];
    const OUTGOING: &[&str] = &[
        "@To ",
        "@Кому ",
        "@Para ",
        "@An ",
        "@À ",
        "@발신 ",
        "@向 ",
        "@ถึง ",
    ];
    for p in INCOMING {
        if let Some(rest) = payload.strip_prefix(p) {
            return Some((TradeDirection::Selling, rest.trim_start()));
        }
    }
    for p in OUTGOING {
        if let Some(rest) = payload.strip_prefix(p) {
            return Some((TradeDirection::Buying, rest.trim_start()));
        }
    }
    None
}

fn split_guild_and_player(raw: &str) -> (Option<String>, String) {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('<') {
        if let Some(end) = rest.find('>') {
            let guild = rest[..end].trim().to_string();
            let player = rest[end + 1..].trim().to_string();
            return (
                if guild.is_empty() { None } else { Some(guild) },
                player,
            );
        }
    }
    (None, trimmed.to_string())
}

struct ParsedTradeBody {
    item_name: String,
    price: Option<String>,
    stash_tab: Option<String>,
    stash_pos: Option<(u32, u32)>,
    extra_note: Option<String>,
}

fn parse_trade_whisper_body(msg: &str) -> Option<ParsedTradeBody> {
    static EN_LISTED_RE: OnceLock<Regex> = OnceLock::new();
    static EN_UNPRICED_RE: OnceLock<Regex> = OnceLock::new();
    static EN_BULK_RE: OnceLock<Regex> = OnceLock::new();
    static UNIVERSAL_STASH_RE: OnceLock<Regex> = OnceLock::new();

    // 1) Standard PoE2 English item whisper (with price + optional stash tab/pos + optional note)
    let en_listed = EN_LISTED_RE.get_or_init(|| {
        Regex::new(
            r#"(?i)^Hi,\s+I\s+(?:would|'d)\s+like\s+to\s+buy\s+your\s+(.+?)\s+listed\s+for\s+(.+?)\s+in\s+([^\(\r\n]+)(?:\(\s*stash\s+tab\s+"([^"]+)";\s*position:\s*left\s+(\d+),\s*top\s+(\d+)[^)]*\)\s*(.*))?$"#,
        )
        .unwrap()
    });
    if let Some(c) = en_listed.captures(msg) {
        let item_name = c.get(1)?.as_str().trim().to_string();
        let price = Some(shorten_price(c.get(2)?.as_str().trim()));
        let stash_tab = c.get(4).map(|m| m.as_str().trim().to_string());
        let stash_pos = match (
            c.get(5).and_then(|m| m.as_str().parse::<u32>().ok()),
            c.get(6).and_then(|m| m.as_str().parse::<u32>().ok()),
        ) {
            (Some(x), Some(y)) => Some((x, y)),
            _ => None,
        };
        let extra_note = c
            .get(7)
            .map(|m| m.as_str().trim().trim_start_matches('.').trim().to_string())
            .filter(|s| !s.is_empty());
        return Some(ParsedTradeBody {
            item_name,
            price,
            stash_tab,
            stash_pos,
            extra_note,
        });
    }

    // 2) Bulk / currency exchange whisper
    let en_bulk = EN_BULK_RE.get_or_init(|| {
        Regex::new(
            r#"(?i)^Hi,\s+I(?:'d|\s+would)\s+like\s+to\s+buy\s+your\s+(.+?)\s+for\s+my\s+(.+?)\s+in\s+([^\(\r\n]+?)\.?\s*$"#,
        )
        .unwrap()
    });
    if let Some(c) = en_bulk.captures(msg) {
        return Some(ParsedTradeBody {
            item_name: c.get(1)?.as_str().trim().to_string(),
            price: Some(shorten_price(c.get(2)?.as_str().trim())),
            stash_tab: None,
            stash_pos: None,
            extra_note: None,
        });
    }

    // 3) English item whisper without listed price
    let en_unpriced = EN_UNPRICED_RE.get_or_init(|| {
        Regex::new(
            r#"(?i)^Hi,\s+I\s+(?:would|'d)\s+like\s+to\s+buy\s+your\s+(.+?)\s+in\s+([^\(\r\n]+)\(\s*stash\s+tab\s+"([^"]+)";\s*position:\s*left\s+(\d+),\s*top\s+(\d+)[^)]*\)\s*(.*)$"#,
        )
        .unwrap()
    });
    if let Some(c) = en_unpriced.captures(msg) {
        let stash_pos = match (
            c.get(4).and_then(|m| m.as_str().parse::<u32>().ok()),
            c.get(5).and_then(|m| m.as_str().parse::<u32>().ok()),
        ) {
            (Some(x), Some(y)) => Some((x, y)),
            _ => None,
        };
        let extra_note = c
            .get(6)
            .map(|m| m.as_str().trim().trim_start_matches('.').trim().to_string())
            .filter(|s| !s.is_empty());
        return Some(ParsedTradeBody {
            item_name: c.get(1)?.as_str().trim().to_string(),
            price: Some("Offer".to_string()),
            stash_tab: c.get(3).map(|m| m.as_str().trim().to_string()),
            stash_pos,
            extra_note,
        });
    }

    // 4) Universal multi-language PoE2 trade2 whisper matcher (Thai แท็บ, Russian секция, German
    //    Truhenfach, French onglet de réserve, Spanish pestaña, Portuguese aba, Korean 보관함,
    //    Chinese 倉庫頁/仓库页, Japanese スタッシュタブ — ANY language ending with
    //    `(... "<TAB>" ... <X> ... <Y>)`!)
    let univ = UNIVERSAL_STASH_RE.get_or_init(|| {
        Regex::new(r#"\([^()"]*"([^"]+)"[^()]*?(\d+)[^()\d]+(\d+)[^()]*\)\s*(.*)$"#).unwrap()
    });
    if let Some(c) = univ.captures(msg) {
        let stash_tab = c.get(1).map(|m| m.as_str().trim().to_string());
        let stash_pos = match (
            c.get(2).and_then(|m| m.as_str().parse::<u32>().ok()),
            c.get(3).and_then(|m| m.as_str().parse::<u32>().ok()),
        ) {
            (Some(x), Some(y)) => Some((x, y)),
            _ => None,
        };
        let extra_note = c
            .get(4)
            .map(|m| m.as_str().trim().to_string())
            .filter(|s| !s.is_empty());
        let item_name = extract_intl_item_name(msg);
        let price = extract_currency_hint(msg)
            .or_else(|| stash_tab.as_deref().and_then(extract_currency_hint));
        return Some(ParsedTradeBody {
            item_name,
            price,
            stash_tab,
            stash_pos,
            extra_note,
        });
    }

    None
}

/// Extract clean item name from international trade whispers (e.g. Thai/German/Russian/Korean/etc.).
fn extract_intl_item_name(msg: &str) -> String {
    let before_paren = msg.split('(').next().unwrap_or(msg).trim();
    // Many localized PoE2 whispers wrap the item name in single quotes `'Headhunter'` or keep the
    // English item title right inside the localized sentence (e.g. Thai `ซื้อ The Biting Gale Full Plate ที่คุณ...`)!
    if let Some(start) = before_paren.find('\'') {
        if let Some(end) = before_paren[start + 1..].find('\'') {
            let quoted = before_paren[start + 1..start + 1 + end].trim();
            if quoted.len() >= 3 {
                return quoted.to_string();
            }
        }
    }
    // Extract the longest ASCII English item-name span if embedded inside non-Latin text (Thai/KR/CN/JP/RU).
    if !before_paren.is_ascii() {
        let mut best = String::new();
        let mut cur = String::new();
        for ch in before_paren.chars() {
            if ch.is_ascii_alphabetic() || ch == ' ' || ch == '\'' || ch == '-' {
                cur.push(ch);
            } else {
                let t = cur.trim();
                if t.len() > best.len() && !is_currency_or_league_only(t) {
                    best = t.to_string();
                }
                cur.clear();
            }
        }
        let t = cur.trim();
        if t.len() > best.len() && !is_currency_or_league_only(t) {
            best = t.to_string();
        }
        if best.len() >= 4 {
            return best;
        }
    }
    let fallback: String = before_paren.chars().take(48).collect();
    if fallback.is_empty() {
        "Trade Item".to_string()
    } else {
        fallback
    }
}

fn is_currency_or_league_only(s: &str) -> bool {
    let l = s.to_lowercase();
    matches!(
        l.as_str(),
        "exalted"
            | "divine"
            | "chaos"
            | "regal"
            | "alch"
            | "aug"
            | "vaal"
            | "transmute"
            | "standard"
            | "hardcore"
            | "conquerors of wraeclast"
            | "hc conquerors of wraeclast"
    )
}

fn extract_currency_hint(msg: &str) -> Option<String> {
    static CURR_RE: OnceLock<Regex> = OnceLock::new();
    let re = CURR_RE.get_or_init(|| {
        Regex::new(r"(?i)(\d+(?:\.\d+)?)\s*(divine|exalted|chaos|regal|alchemy|alch|vaal|annul|mirror|chance|aug|augmentation|transmute)\b")
            .unwrap()
    });
    re.captures(msg)
        .map(|c| shorten_price(&format!("{} {}", &c[1], &c[2])))
}

pub fn shorten_price(raw: &str) -> String {
    let trimmed = raw.trim();
    let lower = trimmed.to_lowercase();
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    if parts.len() >= 2 {
        let amt = parts[0];
        let unit = if lower.contains("divine") {
            Some("div")
        } else if lower.contains("exalted") {
            Some("ex")
        } else if lower.contains("chaos") {
            Some("c")
        } else if lower.contains("alchemy") || parts[1].eq_ignore_ascii_case("alch") {
            Some("alch")
        } else if lower.contains("regal") {
            Some("regal")
        } else if lower.contains("vaal") {
            Some("vaal")
        } else if lower.contains("annul") {
            Some("annul")
        } else if lower.contains("mirror") {
            Some("mir")
        } else if lower.contains("chance") {
            Some("chance")
        } else if lower.contains("gemcutter") {
            Some("gcp")
        } else if lower.contains("augmentation") || parts[1].eq_ignore_ascii_case("aug") {
            Some("aug")
        } else if lower.contains("transmutation") || parts[1].eq_ignore_ascii_case("transmute") {
            Some("transmute")
        } else {
            None
        };
        if let Some(u) = unit {
            return format!("{amt} {u}");
        }
    }
    trimmed.to_string()
}

/// Outgoing 1-action-per-click effects sent from the floating trade dialogue to `main.rs`.
#[derive(Debug, Clone)]
pub enum TradeOverlayEffect {
    RunChatCommand { text: String, send: bool },
    RunStashSearch(String),
}

/// Optional extended effects delivered via [`TradeOverlayHandle::spawn_with_extras`] for stash cell
/// highlighting (`12×12` / `24×24` Quad) and 1-click Live Search Watch hideout teleports.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TradeOverlayExtraEffect {
    HighlightStashCell {
        tab_name: String,
        col: u32,
        row: u32,
        is_quad: bool,
    },
    TeleportWatchHideout {
        hideout_token: String,
        item_name: String,
        seller: String,
    },
}

pub enum TradeOverlayCommand {
    /// Silently index recent trade whispers from startup `Client.txt` tail (never opens window!).
    SeedHistory {
        lines: Vec<String>,
    },
    /// Feed newly appended `Client.txt` lines (never historical startup lines).
    LogLines {
        lines: Vec<String>,
        anchor: Option<GameWindowInfo>,
    },
    /// Directly open a deal card when clicking `Whisper Seller (In-Game)` (100% language-proof!).
    OpenDeal {
        deal: DirectTradeDeal,
        anchor: Option<GameWindowInfo>,
    },
    /// Surface a `[WATCH]` Live Search Sniper hit card directly in the bottom-right pill stack.
    #[allow(dead_code)]
    ShowLiveWatchHit {
        watch_label: String,
        item_name: String,
        price: String,
        seller: String,
        whisper: Option<String>,
        hideout_token: Option<String>,
        anchor: Option<GameWindowInfo>,
    },
    /// Enable or disable the floating trade deal popup.
    SetEnabled(bool),
    /// Switch Dark / Light appearance mode and Aperture accent preset live.
    SetTheme {
        dark: bool,
        accent: crate::theme::ThemeAccent,
    },
    /// Update user-configured Selling & Buying quick macros live from Settings.
    #[allow(dead_code)]
    SetQuickMacros {
        selling: Vec<TradeQuickMacro>,
        buying: Vec<TradeQuickMacro>,
    },
    /// Update live `divine_to_exalted` league rate for exact fractional `Div + Ex` 20-stack splits.
    #[allow(dead_code)]
    SetDivineToExalted(f64),
    /// Pre-seed authoritative `(stash_tab, col, row, listed_price)` records from `My Tabs Value` / `Wealth`.
    #[allow(dead_code)]
    SeedListedStashPrices {
        entries: Vec<(String, u32, u32, String)>,
    },
    /// Show realistic sample deals (for `exalted-ui test-trade-alert` and Settings `Test Trade`).
    ShowDemo {
        anchor: Option<GameWindowInfo>,
    },
    Shutdown,
}

#[cfg(target_os = "linux")]
pub struct TradeOverlayHandle {
    tx: mpsc::Sender<TradeOverlayCommand>,
    wake_write_fd: i32,
    join: Option<thread::JoinHandle<()>>,
}

#[cfg(target_os = "linux")]
impl TradeOverlayHandle {
    pub fn spawn(
        game_window_title: String,
        opacity: f64,
        enabled: bool,
        dark_mode: bool,
        accent: crate::theme::ThemeAccent,
        effect_tx: mpsc::Sender<TradeOverlayEffect>,
    ) -> Result<Self> {
        Self::spawn_with_extras(
            game_window_title,
            opacity,
            enabled,
            dark_mode,
            accent,
            effect_tx,
            None,
        )
    }

    #[allow(dead_code)]
    pub fn spawn_with_extras(
        game_window_title: String,
        opacity: f64,
        enabled: bool,
        dark_mode: bool,
        accent: crate::theme::ThemeAccent,
        effect_tx: mpsc::Sender<TradeOverlayEffect>,
        extra_eff_tx: Option<mpsc::Sender<TradeOverlayExtraEffect>>,
    ) -> Result<Self> {
        let mut pipe_fds = [0i32; 2];
        if unsafe { libc::pipe(pipe_fds.as_mut_ptr()) } != 0 {
            return Err(anyhow!("failed creating trade overlay wakeup pipe"));
        }
        let wake_read_fd = pipe_fds[0];
        let wake_write_fd = pipe_fds[1];
        unsafe {
            let rf = libc::fcntl(wake_read_fd, libc::F_GETFL);
            libc::fcntl(wake_read_fd, libc::F_SETFL, rf | libc::O_NONBLOCK);
            let wf = libc::fcntl(wake_write_fd, libc::F_GETFL);
            libc::fcntl(wake_write_fd, libc::F_SETFL, wf | libc::O_NONBLOCK);
        }

        let (tx, rx) = mpsc::channel::<TradeOverlayCommand>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();

        let join = thread::Builder::new()
            .name("exalted-ui-trade-alerts".to_string())
            .spawn(move || {
                match TradeOverlayRuntime::connect(
                    game_window_title,
                    opacity,
                    enabled,
                    dark_mode,
                    accent,
                    effect_tx,
                    extra_eff_tx,
                ) {
                    Ok(mut rt) => {
                        let _ = ready_tx.send(Ok(()));
                        rt.run_loop(rx, wake_read_fd);
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
                unsafe {
                    libc::close(wake_read_fd);
                }
            })
            .context("failed spawning trade alerts overlay thread")?;

        ready_rx
            .recv_timeout(Duration::from_secs(3))
            .map_err(|_| anyhow!("trade alerts overlay init timed out"))??;

        Ok(Self {
            tx,
            wake_write_fd,
            join: Some(join),
        })
    }

    fn wake(&self) {
        let b: u8 = 1;
        unsafe {
            let _ = libc::write(
                self.wake_write_fd,
                &b as *const u8 as *const libc::c_void,
                1,
            );
        }
    }

    pub fn send(&self, cmd: TradeOverlayCommand) {
        let _ = self.tx.send(cmd);
        self.wake();
    }

    pub fn shutdown(mut self) {
        let _ = self.tx.send(TradeOverlayCommand::Shutdown);
        self.wake();
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
        unsafe {
            libc::close(self.wake_write_fd);
        }
    }
}

#[derive(Debug, Clone)]
enum TradeButtonAction {
    ToggleMinimize,
    DismissDeal,
    FocusReplyInput,
    SendReply,
    ScrollToBottom,
    StashSearch(String),
    HighlightStashCell {
        tab_name: String,
        col: u32,
        row: u32,
    },
    ToggleQuadStash {
        tab_name: Option<String>,
        col: u32,
        row: u32,
    },
    TeleportWatchHideout {
        hideout_token: String,
        item_name: String,
        seller: String,
    },
    ChatAction {
        text: String,
        send: bool,
        mark_invited: bool,
        mark_thanked: bool,
        auto_dismiss: bool,
    },
}

#[derive(Debug, Clone)]
struct HitRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    action: TradeButtonAction,
}

impl HitRect {
    fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

/// Independent X11 overlay window & interaction state for a single player's Trade Chat!
#[cfg(target_os = "linux")]
struct DealWindow {
    win: Window,
    gc: u32,
    visible: bool,
    win_x: i32,
    win_y: i32,
    win_w: i32,
    win_h: i32,
    custom_pos: Option<(i32, i32)>,
    min_pos: Option<(i32, i32)>,
    custom_size: Option<(i32, i32)>,
    reply_draft: String,
    reply_focused: bool,
    reply_selected_all: bool,
    cursor_visible: bool,
    last_cursor_blink: Instant,
    scroll_from_bottom: f64,
    last_max_scroll: f64,
    dragging: bool,
    drag_offset: (i32, i32),
    min_drag: Option<(i32, i32, i32, i32, bool)>,
    resize_drag: Option<(u8, i32, i32, i32, i32)>,
    last_resize_paint: Instant,
    last_header_click: Option<Instant>,
    hover_pos: (f64, f64),
    hitboxes: Vec<HitRect>,
    cached_surface: Option<(i32, i32, ImageSurface)>,
}

#[cfg(target_os = "linux")]
struct TradeOverlayRuntime {
    conn: RustConnection,
    screen_num: usize,
    root: Window,
    depth: u8,
    visual: Visualid,
    colormap: u32,
    game_window_title: String,
    opacity: f64,
    enabled: bool,
    dark_mode: bool,
    accent: crate::theme::ThemeAccent,
    effect_tx: mpsc::Sender<TradeOverlayEffect>,
    extra_eff_tx: Option<mpsc::Sender<TradeOverlayExtraEffect>>,

    book: TradeDealBook,
    overlay_state: TradeOverlayState,
    windows: HashMap<u64, DealWindow>,
    keymap: HashMap<u8, (u32, u32)>,
    anchor: Option<GameWindowInfo>,
}

#[cfg(target_os = "linux")]
impl TradeOverlayRuntime {
    fn connect(
        game_window_title: String,
        opacity: f64,
        enabled: bool,
        dark_mode: bool,
        accent: crate::theme::ThemeAccent,
        effect_tx: mpsc::Sender<TradeOverlayEffect>,
        extra_eff_tx: Option<mpsc::Sender<TradeOverlayExtraEffect>>,
    ) -> Result<Self> {
        let (conn, screen_num) = RustConnection::connect(None)
            .context("cannot connect to X11 DISPLAY for trade alerts")?;
        let screen = &conn.setup().roots[screen_num];
        let root = screen.root;
        let _ = conn.xfixes_query_version(5, 0).ok().and_then(|c| c.reply().ok());

        let (depth, visual, colormap) = match find_argb32_visual(screen) {
            Some(vis) => {
                let cm = conn.generate_id()?;
                conn.create_colormap(ColormapAlloc::NONE, cm, root, vis)?;
                (32u8, vis, cm)
            }
            None => (screen.root_depth, screen.root_visual, screen.default_colormap),
        };
        conn.flush()?;

        let keymap = build_x11_keymap(&conn);

        Ok(Self {
            conn,
            screen_num,
            root,
            depth,
            visual,
            colormap,
            game_window_title,
            opacity,
            enabled,
            dark_mode,
            accent,
            effect_tx,
            extra_eff_tx,
            book: TradeDealBook::new_with_persisted_history(),
            overlay_state: TradeOverlayState::load_persisted(),
            windows: HashMap::new(),
            keymap,
            anchor: None,
        })
    }

    fn emit_extra_effect(&self, eff: TradeOverlayExtraEffect) {
        if let Some(ref tx) = self.extra_eff_tx {
            let _ = tx.send(eff);
        }
    }

    fn create_deal_window(&self) -> Result<DealWindow> {
        let win = self.conn.generate_id()?;
        let aux = CreateWindowAux::new()
            .background_pixel(0)
            .border_pixel(0)
            .override_redirect(1)
            .colormap(self.colormap)
            .event_mask(
                EventMask::EXPOSURE
                    | EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE
                    | EventMask::POINTER_MOTION
                    | EventMask::ENTER_WINDOW
                    | EventMask::LEAVE_WINDOW
                    | EventMask::KEY_PRESS
                    | EventMask::FOCUS_CHANGE,
            );
        self.conn.create_window(
            self.depth,
            win,
            self.root,
            0,
            0,
            DIALOG_W as u16,
            200,
            0,
            WindowClass::INPUT_OUTPUT,
            self.visual,
            &aux,
        )?;
        if let Ok(region) = self.conn.generate_id() {
            let _ = self.conn.xfixes_create_region(region, &[]);
            let _ = self
                .conn
                .xfixes_set_window_shape_region(win, ShapeKind::INPUT, 0, 0, region);
            let _ = self.conn.xfixes_destroy_region(region);
        }
        let gc = self.conn.generate_id()?;
        self.conn.create_gc(gc, win, &CreateGCAux::new())?;
        self.conn.flush()?;

        Ok(DealWindow {
            win,
            gc,
            visible: false,
            win_x: 100,
            win_y: 100,
            win_w: DIALOG_W,
            win_h: 200,
            custom_pos: None,
            min_pos: None,
            custom_size: None,
            reply_draft: String::new(),
            reply_focused: false,
            reply_selected_all: false,
            cursor_visible: true,
            last_cursor_blink: Instant::now(),
            scroll_from_bottom: 0.0,
            last_max_scroll: 0.0,
            dragging: false,
            drag_offset: (0, 0),
            min_drag: None,
            resize_drag: None,
            last_resize_paint: Instant::now(),
            last_header_click: None,
            hover_pos: (-1.0, -1.0),
            hitboxes: Vec::new(),
            cached_surface: None,
        })
    }

    fn set_win_clickable(&self, win: Window, clickable: bool) {
        if clickable {
            let _ = self
                .conn
                .xfixes_set_window_shape_region(win, ShapeKind::INPUT, 0, 0, x11rb::NONE);
        } else if let Ok(region) = self.conn.generate_id() {
            let _ = self.conn.xfixes_create_region(region, &[]);
            let _ = self
                .conn
                .xfixes_set_window_shape_region(win, ShapeKind::INPUT, 0, 0, region);
            let _ = self.conn.xfixes_destroy_region(region);
        }
        let _ = self.conn.sync();
    }

    fn destroy_deal_window(&self, dw: DealWindow) {
        if dw.visible {
            self.set_win_clickable(dw.win, false);
            let _ = self.conn.unmap_window(dw.win);
        }
        let _ = self.conn.free_gc(dw.gc);
        let _ = self.conn.destroy_window(dw.win);
        let _ = self.conn.flush();
    }

    fn hide_all(&mut self) {
        let old: Vec<DealWindow> = self.windows.drain().map(|(_, w)| w).collect();
        for dw in old {
            self.destroy_deal_window(dw);
        }
    }

    fn deal_id_for_window(&self, win: Window) -> Option<u64> {
        self.windows
            .iter()
            .find_map(|(&id, dw)| if dw.win == win { Some(id) } else { None })
    }

    fn any_reply_focused(&self) -> bool {
        self.windows.values().any(|dw| dw.reply_focused)
    }

    fn grab_keyboard_focus(&self, win: Window) {
        let _ = self
            .conn
            .set_input_focus(InputFocus::POINTER_ROOT, win, CURRENT_TIME);
        let _ = self.conn.flush();
    }

    fn focus_game_window(&self) {
        if let Ok(Some(gw)) =
            find_game_window_x11(&self.conn, self.screen_num, &self.game_window_title)
        {
            let _ = self
                .conn
                .set_input_focus(InputFocus::POINTER_ROOT, gw.window as Window, CURRENT_TIME);
            let _ = self.conn.flush();
        }
    }

    fn compute_position_for(
        &self,
        deal: &TradeDeal,
        dw: &DealWindow,
        w: i32,
        h: i32,
        stack_pos: Option<(i32, i32)>,
        exp_stack_idx: usize,
    ) -> (i32, i32) {
        let screen = &self.conn.setup().roots[self.screen_num];
        let sw = screen.width_in_pixels as i32;
        let sh = screen.height_in_pixels as i32;
        if deal.watch_hit.is_some() || deal.minimized {
            if let Some((mx, my)) = dw.min_pos {
                return (
                    mx.clamp(8, (sw - w - 8).max(8)),
                    my.clamp(8, (sh - h - 8).max(8)),
                );
            }
            if let Some((sx, sy)) = stack_pos {
                return (sx, sy);
            }
            return compute_minimized_stack_pos(self.anchor, sw, sh, w, h, 0);
        }
        if let Some((cx, cy)) = dw.custom_pos {
            return (
                cx.clamp(8, (sw - w - 8).max(8)),
                cy.clamp(8, (sh - h - 8).max(8)),
            );
        }
        // Gently cascade multiple expanded user windows so they stay cleanly distinguishable!
        let cx_off = (exp_stack_idx as i32) * 26;
        let cy_off = (exp_stack_idx as i32) * 30;
        if let Some(a) = self.anchor {
            let min_x = a.x as i32 + 12;
            let max_x = (a.x as i32 + a.width as i32 - w - 12).max(min_x);
            let min_y = a.y as i32 + 12;
            let max_y = (a.y as i32 + a.height as i32 - h - 12).max(min_y);
            let x = (a.x as i32 + a.width as i32 - w - 20 - cx_off).clamp(min_x, max_x);
            let y = (a.y as i32 + a.height as i32 - h - 98 - cy_off).clamp(min_y, max_y);
            (x, y)
        } else {
            (
                (sw - w - 22 - cx_off).max(8),
                (sh - h - 104 - cy_off).max(8),
            )
        }
    }

    fn sync_and_redraw_all(&mut self) {
        let active_ids: Vec<u64> = self
            .book
            .deals
            .iter()
            .filter(|d| self.enabled || d.watch_hit.is_some())
            .map(|d| d.id)
            .collect();
        if active_ids.is_empty() {
            self.hide_all();
            return;
        }

        // 1) Destroy windows for any dismissed/evicted/hidden deals
        let stale_ids: Vec<u64> = self
            .windows
            .keys()
            .copied()
            .filter(|id| !active_ids.contains(id))
            .collect();
        for sid in stale_ids {
            if let Some(dw) = self.windows.remove(&sid) {
                self.destroy_deal_window(dw);
            }
        }

        // 2) Create independent X11 windows for any newly opened user deals / watch hits
        for &id in &active_ids {
            if !self.windows.contains_key(&id) {
                if let Ok(dw) = self.create_deal_window() {
                    self.windows.insert(id, dw);
                }
            }
        }

        // 3) Plan unified bottom-right stack for minimized pills + [WATCH] cards, plus cascade for expanded deals
        let screen = &self.conn.setup().roots[self.screen_num];
        let sw = screen.width_in_pixels as i32;
        let sh = screen.height_in_pixels as i32;
        let mut stack_items: Vec<(u64, i32, i32)> = Vec::new();
        let mut exp_stack_idx = 0usize;
        let mut exp_slots: HashMap<u64, usize> = HashMap::new();
        for d in self
            .book
            .deals
            .iter()
            .filter(|d| self.enabled || d.watch_hit.is_some())
        {
            if d.watch_hit.is_some() || d.minimized {
                let has_custom = self
                    .windows
                    .get(&d.id)
                    .and_then(|dw| dw.min_pos)
                    .is_some();
                if !has_custom {
                    let (pw, ph) = measure_trade_window_size(d);
                    stack_items.push((d.id, pw, ph));
                }
            } else {
                let has_custom = self
                    .windows
                    .get(&d.id)
                    .and_then(|dw| dw.custom_pos)
                    .is_some();
                exp_slots.insert(d.id, exp_stack_idx);
                if !has_custom {
                    exp_stack_idx += 1;
                }
            }
        }
        let stack_positions = plan_bottom_right_stack(self.anchor, sw, sh, &stack_items);

        for id in active_ids {
            let s_pos = stack_positions.get(&id).copied();
            let e_slot = exp_slots.get(&id).copied().unwrap_or(0);
            self.redraw_deal_window(id, s_pos, e_slot);
        }
    }

    fn redraw_deal_window(
        &mut self,
        deal_id: u64,
        stack_pos: Option<(i32, i32)>,
        exp_stack_idx: usize,
    ) {
        let Some(deal) = self.book.deal_by_id(deal_id).cloned() else {
            return;
        };
        let Some(mut dw) = self.windows.remove(&deal_id) else {
            return;
        };

        let (desired_w, desired_h) = if deal.watch_hit.is_some() || deal.minimized {
            measure_trade_window_size(&deal)
        } else if let Some((cw, ch)) = dw.custom_size {
            (cw.clamp(310, 560), ch.clamp(210, 540))
        } else {
            measure_trade_window_size(&deal)
        };
        let (x, y) = self.compute_position_for(&deal, &dw, desired_w, desired_h, stack_pos, exp_stack_idx);

        let was_visible = dw.visible;
        let size_changed = dw.win_w != desired_w || dw.win_h != desired_h;
        let moved_or_resized = !was_visible || dw.win_x != x || dw.win_y != y || size_changed;
        dw.win_x = x;
        dw.win_y = y;
        dw.win_w = desired_w;
        dw.win_h = desired_h;

        if size_changed && dw.visible && dw.resize_drag.is_none() {
            let _ = self.conn.unmap_window(dw.win);
            dw.visible = false;
        }

        if moved_or_resized {
            let _ = self.conn.configure_window(
                dw.win,
                &ConfigureWindowAux::new()
                    .x(x)
                    .y(y)
                    .width(dw.win_w as u32)
                    .height(dw.win_h as u32)
                    .stack_mode(StackMode::ABOVE),
            );
        }

        if !dw.visible {
            let _ = self.conn.map_window(dw.win);
            dw.visible = true;
            let _ = self
                .conn
                .get_geometry(dw.win)
                .ok()
                .and_then(|c| c.reply().ok());
            self.set_win_clickable(dw.win, true);
            if !was_visible {
                eprintln!(
                    "[trade-deals] showing {:?} independent window '{}' ({}) min={} at ({}, {}) {}x{}",
                    deal.direction, deal.item_name, deal.player, deal.minimized, x, y, dw.win_w, dw.win_h
                );
            }
        }

        let mut surface = match dw.cached_surface.take() {
            Some((cw, ch, s)) if cw == dw.win_w && ch == dw.win_h => s,
            _ => match ImageSurface::create(Format::ARgb32, dw.win_w, dw.win_h) {
                Ok(s) => s,
                Err(_) => {
                    self.windows.insert(deal_id, dw);
                    return;
                }
            },
        };

        let mut hits = Vec::with_capacity(20);
        let mut max_scroll = 0.0f64;
        let is_quad = self
            .overlay_state
            .is_quad_for(deal.stash_tab.as_deref(), deal.stash_pos);
        let render_ok = render_trade_surface_themed(
            &surface,
            &deal,
            &dw.reply_draft,
            dw.reply_focused,
            dw.reply_selected_all,
            dw.cursor_visible,
            dw.scroll_from_bottom,
            dw.win_w,
            dw.win_h,
            self.opacity,
            self.dark_mode,
            self.accent,
            is_quad,
            dw.hover_pos,
            &mut hits,
            &mut max_scroll,
        )
        .is_ok();
        dw.last_max_scroll = max_scroll;
        if dw.scroll_from_bottom > max_scroll {
            dw.scroll_from_bottom = max_scroll;
        }
        if render_ok {
            dw.hitboxes = hits;
            surface.flush();
            if let Ok(data) = surface.data() {
                let w = dw.win_w as u16;
                let h = dw.win_h as usize;
                let stride = (w as usize) * 4;
                let chunk_rows = (200_000 / stride.max(1)).max(1).min(h.max(1));
                let mut row = 0usize;
                while row < h {
                    let take = (h - row).min(chunk_rows);
                    let slice = &data[row * stride..(row + take) * stride];
                    let _ = self.conn.put_image(
                        ImageFormat::Z_PIXMAP,
                        dw.win,
                        dw.gc,
                        w,
                        take as u16,
                        0,
                        row as i16,
                        0,
                        self.depth,
                        slice,
                    );
                    row += take;
                }
                let _ = self.conn.flush();
            }
        }
        dw.cached_surface = Some((dw.win_w, dw.win_h, surface));
        self.windows.insert(deal_id, dw);
    }

    fn send_reply_draft(&mut self, deal_id: u64) {
        let Some(player) = self.book.deal_by_id(deal_id).map(|d| d.player.clone()) else {
            return;
        };
        let msg = match self.windows.get_mut(&deal_id) {
            Some(dw) => {
                let m = dw.reply_draft.trim().to_string();
                dw.reply_draft.clear();
                dw.reply_focused = false;
                dw.reply_selected_all = false;
                dw.scroll_from_bottom = 0.0;
                m
            }
            None => return,
        };
        if msg.is_empty() {
            self.focus_game_window();
            self.sync_and_redraw_all();
            return;
        }
        self.book.record_local_reply_for(deal_id, msg.clone());
        self.sync_and_redraw_all();
        self.focus_game_window();
        let _ = self.effect_tx.send(TradeOverlayEffect::RunChatCommand {
            text: crate::clipboard::format_whisper_message(&player, &msg),
            send: true,
        });
    }

    fn handle_keypress(&mut self, deal_id: u64, keysym: u32, ctrl: bool) {
        let is_min = self
            .book
            .deal_by_id(deal_id)
            .map(|d| d.minimized)
            .unwrap_or(true);
        if is_min {
            return;
        }
        let focused = self
            .windows
            .get(&deal_id)
            .map(|dw| dw.reply_focused)
            .unwrap_or(false);
        if !focused {
            return;
        }
        const XK_ESCAPE: u32 = 0xff1b;
        const XK_BACKSPACE: u32 = 0xff08;
        const XK_DELETE: u32 = 0xffff;
        const XK_RETURN: u32 = 0xff0d;
        const XK_KP_ENTER: u32 = 0xff8d;
        const XK_HOME: u32 = 0xff50;
        const XK_LEFT: u32 = 0xff51;
        const XK_RIGHT: u32 = 0xff53;
        const XK_END: u32 = 0xff57;

        if ctrl {
            let low = (keysym as u8).to_ascii_lowercase();
            if low == b'a' {
                if let Some(dw) = self.windows.get_mut(&deal_id) {
                    dw.reply_selected_all = !dw.reply_draft.is_empty();
                    dw.cursor_visible = true;
                    dw.last_cursor_blink = Instant::now();
                }
                self.sync_and_redraw_all();
            }
            return;
        }

        if keysym == XK_ESCAPE {
            if let Some(dw) = self.windows.get_mut(&deal_id) {
                dw.reply_focused = false;
                dw.reply_selected_all = false;
            }
            self.focus_game_window();
            self.sync_and_redraw_all();
        } else if matches!(keysym, XK_LEFT | XK_RIGHT | XK_HOME | XK_END) {
            if let Some(dw) = self.windows.get_mut(&deal_id) {
                dw.reply_selected_all = false;
                dw.cursor_visible = true;
                dw.last_cursor_blink = Instant::now();
            }
            self.sync_and_redraw_all();
        } else if keysym == XK_RETURN || keysym == XK_KP_ENTER {
            self.send_reply_draft(deal_id);
        } else if keysym == XK_BACKSPACE || keysym == XK_DELETE {
            if let Some(dw) = self.windows.get_mut(&deal_id) {
                if dw.reply_selected_all {
                    dw.reply_draft.clear();
                    dw.reply_selected_all = false;
                } else if keysym == XK_BACKSPACE {
                    dw.reply_draft.pop();
                }
                dw.cursor_visible = true;
                dw.last_cursor_blink = Instant::now();
            }
            self.sync_and_redraw_all();
        } else if (0x20..=0x7e).contains(&keysym) {
            if let Some(dw) = self.windows.get_mut(&deal_id) {
                if dw.reply_selected_all {
                    dw.reply_draft.clear();
                    dw.reply_selected_all = false;
                }
                if dw.reply_draft.len() < 120 {
                    dw.reply_draft.push((keysym as u8) as char);
                    dw.cursor_visible = true;
                    dw.last_cursor_blink = Instant::now();
                }
            }
            self.sync_and_redraw_all();
        }
    }

    fn handle_button_press(
        &mut self,
        deal_id: u64,
        px: f64,
        py: f64,
        root_x: i32,
        root_y: i32,
    ) {
        let Some((is_min, is_watch)) = self
            .book
            .deal_by_id(deal_id)
            .map(|d| (d.minimized, d.watch_hit.is_some()))
        else {
            return;
        };
        if is_watch {
            let clicked = self.windows.get(&deal_id).and_then(|dw| {
                dw.hitboxes
                    .iter()
                    .rev()
                    .find(|h| h.contains(px, py))
                    .map(|h| h.action.clone())
            });
            if let Some(action) = clicked {
                match action {
                    TradeButtonAction::DismissDeal => {
                        self.book.dismiss_by_id(deal_id);
                        if let Some(dw) = self.windows.remove(&deal_id) {
                            self.destroy_deal_window(dw);
                        }
                        self.sync_and_redraw_all();
                    }
                    TradeButtonAction::TeleportWatchHideout {
                        hideout_token,
                        item_name,
                        seller,
                    } => {
                        self.focus_game_window();
                        self.emit_extra_effect(TradeOverlayExtraEffect::TeleportWatchHideout {
                            hideout_token,
                            item_name,
                            seller,
                        });
                    }
                    TradeButtonAction::ChatAction { text, send, .. } => {
                        self.focus_game_window();
                        let _ = self
                            .effect_tx
                            .send(TradeOverlayEffect::RunChatCommand { text, send });
                    }
                    _ => {}
                }
                return;
            }
            if let Some(dw) = self.windows.get_mut(&deal_id) {
                dw.min_drag = Some((root_x, root_y, dw.win_x, dw.win_y, false));
            }
            return;
        }
        if is_min {
            let clicked_dismiss = self.windows.get(&deal_id).is_some_and(|dw| {
                dw.hitboxes
                    .iter()
                    .rev()
                    .find(|h| px >= h.x && px <= h.x + h.w && py >= h.y && py <= h.y + h.h)
                    .is_some_and(|h| matches!(h.action, TradeButtonAction::DismissDeal))
            });
            if clicked_dismiss {
                self.book.dismiss_by_id(deal_id);
                self.sync_and_redraw_all();
                return;
            }
            if let Some(dw) = self.windows.get_mut(&deal_id) {
                dw.min_drag = Some((root_x, root_y, dw.win_x, dw.win_y, false));
            }
            return;
        }

        // Clicking anywhere inside an expanded Trade Chat acknowledges unread replies.
        let had_unread = self
            .book
            .deal_by_id(deal_id)
            .is_some_and(|d| d.unread_count > 0);
        if had_unread {
            self.book.clear_unread_for(deal_id);
        }

        // Bottom-right corner or right/bottom edge drag-resize when expanded
        if let Some(dw) = self.windows.get_mut(&deal_id) {
            let wf = dw.win_w as f64;
            let hf = dw.win_h as f64;
            let in_corner = px >= wf - 16.0 && py >= hf - 16.0;
            let on_right = px >= wf - 6.0 && py > 26.0;
            let on_bottom = py >= hf - 6.0;
            if in_corner || on_right || on_bottom {
                let edge = if in_corner { 3u8 } else if on_right { 1u8 } else { 2u8 };
                dw.resize_drag = Some((edge, root_x, root_y, dw.win_w, dw.win_h));
                if had_unread {
                    self.sync_and_redraw_all();
                }
                return;
            }
        }

        let clicked = self.windows.get(&deal_id).and_then(|dw| {
            dw.hitboxes
                .iter()
                .rev()
                .find(|h| h.contains(px, py))
                .map(|h| h.action.clone())
        });

        if let Some(action) = clicked {
            match action {
                TradeButtonAction::ToggleMinimize => {
                    let next_min = !is_min;
                    self.book.set_minimized(deal_id, next_min);
                    if let Some(dw) = self.windows.get_mut(&deal_id) {
                        dw.reply_focused = false;
                    }
                    if next_min {
                        self.focus_game_window();
                    }
                    self.sync_and_redraw_all();
                }
                TradeButtonAction::DismissDeal => {
                    self.book.dismiss_by_id(deal_id);
                    if let Some(dw) = self.windows.remove(&deal_id) {
                        self.destroy_deal_window(dw);
                    }
                    if !self.book.any_expanded() {
                        self.focus_game_window();
                    }
                    self.sync_and_redraw_all();
                }
                TradeButtonAction::FocusReplyInput => {
                    for (&oid, odw) in &mut self.windows {
                        if oid != deal_id {
                            odw.reply_focused = false;
                        }
                    }
                    let target_win = self.windows.get_mut(&deal_id).map(|dw| {
                        dw.reply_focused = true;
                        dw.reply_selected_all = false;
                        dw.cursor_visible = true;
                        dw.last_cursor_blink = Instant::now();
                        dw.win
                    });
                    self.book.clear_unread_for(deal_id);
                    self.book.last_active_id = Some(deal_id);
                    if let Some(w) = target_win {
                        self.grab_keyboard_focus(w);
                    }
                    self.sync_and_redraw_all();
                }
                TradeButtonAction::SendReply => {
                    self.send_reply_draft(deal_id);
                }
                TradeButtonAction::ScrollToBottom => {
                    if let Some(dw) = self.windows.get_mut(&deal_id) {
                        dw.scroll_from_bottom = 0.0;
                    }
                    self.sync_and_redraw_all();
                }
                TradeButtonAction::StashSearch(query) => {
                    if let Some(dw) = self.windows.get_mut(&deal_id) {
                        dw.reply_focused = false;
                    }
                    self.focus_game_window();
                    let _ = self
                        .effect_tx
                        .send(TradeOverlayEffect::RunStashSearch(query));
                }
                TradeButtonAction::HighlightStashCell { tab_name, col, row } => {
                    if let Some(dw) = self.windows.get_mut(&deal_id) {
                        dw.reply_focused = false;
                    }
                    let tab_opt = (!tab_name.trim().is_empty()).then_some(tab_name.as_str());
                    let is_quad = self.overlay_state.is_quad_for(tab_opt, Some((col, row)));
                    self.focus_game_window();
                    self.emit_extra_effect(TradeOverlayExtraEffect::HighlightStashCell {
                        tab_name,
                        col,
                        row,
                        is_quad,
                    });
                }
                TradeButtonAction::ToggleQuadStash { tab_name, col, row } => {
                    if let Some(dw) = self.windows.get_mut(&deal_id) {
                        dw.reply_focused = false;
                    }
                    let is_quad = self
                        .overlay_state
                        .toggle_quad_for(tab_name.as_deref(), Some((col, row)));
                    self.overlay_state.save_persisted();
                    self.sync_and_redraw_all();
                    self.emit_extra_effect(TradeOverlayExtraEffect::HighlightStashCell {
                        tab_name: tab_name.unwrap_or_default(),
                        col,
                        row,
                        is_quad,
                    });
                }
                TradeButtonAction::TeleportWatchHideout {
                    hideout_token,
                    item_name,
                    seller,
                } => {
                    self.focus_game_window();
                    self.emit_extra_effect(TradeOverlayExtraEffect::TeleportWatchHideout {
                        hideout_token,
                        item_name,
                        seller,
                    });
                }
                TradeButtonAction::ChatAction {
                    text,
                    send,
                    mark_invited,
                    mark_thanked,
                    auto_dismiss,
                } => {
                    if let Some(dw) = self.windows.get_mut(&deal_id) {
                        dw.reply_focused = false;
                    }
                    if mark_invited {
                        self.book.mark_invited_for(deal_id);
                    }
                    if mark_thanked {
                        self.book.mark_thanked_for(deal_id);
                    }
                    if send && text.trim_start().starts_with('@') {
                        let body = strip_whisper_target_prefix(&text);
                        if !body.is_empty() {
                            self.book.record_local_reply_for(deal_id, body);
                            if let Some(dw) = self.windows.get_mut(&deal_id) {
                                dw.scroll_from_bottom = 0.0;
                            }
                        }
                    }
                    if auto_dismiss {
                        self.book.dismiss_by_id(deal_id);
                        if let Some(dw) = self.windows.remove(&deal_id) {
                            self.destroy_deal_window(dw);
                        }
                    }
                    self.sync_and_redraw_all();
                    self.focus_game_window();
                    if !text.is_empty() {
                        let _ = self
                            .effect_tx
                            .send(TradeOverlayEffect::RunChatCommand { text, send });
                    }
                }
            }
            return;
        }

        // Click on empty title bar: double-click resets position & size, drag moves ONLY this user's window!
        if (0.0..=26.0).contains(&py) {
            let mut reset = false;
            if let Some(dw) = self.windows.get_mut(&deal_id) {
                let is_double = dw
                    .last_header_click
                    .map(|t| t.elapsed() < Duration::from_millis(340))
                    .unwrap_or(false);
                if is_double {
                    dw.custom_pos = None;
                    dw.custom_size = None;
                    dw.last_header_click = None;
                    dw.dragging = false;
                    reset = true;
                } else {
                    dw.last_header_click = Some(Instant::now());
                    dw.dragging = true;
                    dw.drag_offset = (root_x - dw.win_x, root_y - dw.win_y);
                    let _ = self.conn.configure_window(
                        dw.win,
                        &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
                    );
                    let _ = self.conn.flush();
                }
            }
            if reset {
                self.sync_and_redraw_all();
            }
        } else if let Some(dw) = self.windows.get_mut(&deal_id) {
            if dw.reply_focused {
                dw.reply_focused = false;
                self.focus_game_window();
                self.sync_and_redraw_all();
            }
        }
    }

    fn run_loop(&mut self, rx: mpsc::Receiver<TradeOverlayCommand>, wake_read_fd: i32) {
        let x_fd = self.conn.stream().as_raw_fd();
        let mut last_tick = Instant::now();

        loop {
            let mut need_redraw = false;
            let mut quit = false;
            while let Ok(cmd) = rx.try_recv() {
                match cmd {
                    TradeOverlayCommand::Shutdown => {
                        quit = true;
                        break;
                    }
                    TradeOverlayCommand::SetEnabled(en) => {
                        self.enabled = en;
                        need_redraw = true;
                    }
                    TradeOverlayCommand::SetTheme { dark, accent } => {
                        if self.dark_mode != dark || self.accent != accent {
                            self.dark_mode = dark;
                            self.accent = accent;
                            if !self.windows.is_empty() {
                                need_redraw = true;
                            }
                        }
                    }
                    TradeOverlayCommand::SeedHistory { lines } => {
                        self.book.ingest_dormant_history(&lines);
                    }
                    TradeOverlayCommand::SetQuickMacros { selling, buying } => {
                        self.book.set_quick_macros(Some(selling), Some(buying));
                        if !self.windows.is_empty() {
                            need_redraw = true;
                        }
                    }
                    TradeOverlayCommand::SetDivineToExalted(rate) => {
                        self.book.set_divine_to_exalted(rate);
                        if !self.windows.is_empty() {
                            need_redraw = true;
                        }
                    }
                    TradeOverlayCommand::SeedListedStashPrices { entries } => {
                        for (tab, col, row, price) in entries {
                            self.book.seed_listed_cell_price(&tab, col, row, &price);
                        }
                    }
                    TradeOverlayCommand::ShowDemo { anchor } => {
                        if anchor.is_some() {
                            self.anchor = anchor;
                        }
                        self.enabled = true;
                        self.hide_all();
                        self.book.load_demo_deals();
                        need_redraw = true;
                    }
                    TradeOverlayCommand::OpenDeal { deal, anchor } => {
                        if anchor.is_some() {
                            self.anchor = anchor;
                        }
                        if self.enabled && self.book.open_direct_deal(deal) {
                            if let Some(lid) = self.book.last_active_id {
                                if let Some(dw) = self.windows.get_mut(&lid) {
                                    dw.scroll_from_bottom = 0.0;
                                }
                            }
                            need_redraw = true;
                        }
                    }
                    TradeOverlayCommand::ShowLiveWatchHit {
                        watch_label,
                        item_name,
                        price,
                        seller,
                        whisper,
                        hideout_token,
                        anchor,
                    } => {
                        if anchor.is_some() {
                            self.anchor = anchor;
                        }
                        self.book.push_live_watch_hit(LiveWatchHit {
                            watch_label,
                            item_name,
                            price,
                            seller,
                            whisper,
                            hideout_token,
                        });
                        need_redraw = true;
                    }
                    TradeOverlayCommand::LogLines { lines, anchor } => {
                        if anchor.is_some() {
                            self.anchor = anchor;
                        }
                        if self.enabled {
                            let mut changed = false;
                            for l in &lines {
                                if self.book.ingest_log_line(l) {
                                    changed = true;
                                }
                            }
                            for eff in self.book.drain_arrived_highlights(&self.overlay_state) {
                                self.emit_extra_effect(eff);
                            }
                            if changed {
                                need_redraw = true;
                            }
                        }
                    }
                }
            }
            if quit {
                self.hide_all();
                break;
            }

            while let Ok(Some(ev)) = self.conn.poll_for_event() {
                match ev {
                    Event::Expose(ex) => {
                        if self.deal_id_for_window(ex.window).is_some() {
                            need_redraw = true;
                        }
                    }
                    Event::EnterNotify(en) => {
                        if let Some(did) = self.deal_id_for_window(en.event) {
                            let is_game_focused = self
                                .conn
                                .get_input_focus()
                                .ok()
                                .and_then(|c| c.reply().ok())
                                .map(|r| r.focus)
                                .is_some_and(|f| {
                                    self.anchor.is_some_and(|a| a.window as Window == f)
                                });
                            if is_game_focused {
                                if let Some(w) = self.windows.get(&did).map(|dw| dw.win) {
                                    self.grab_keyboard_focus(w);
                                }
                            }
                        }
                    }
                    Event::ButtonPress(bp) => {
                        if let Some(did) = self.deal_id_for_window(bp.event) {
                            if let Some(w) = self.windows.get(&did).map(|dw| dw.win) {
                                self.grab_keyboard_focus(w);
                            }
                            let is_min = self
                                .book
                                .deal_by_id(did)
                                .map(|d| d.minimized)
                                .unwrap_or(true);
                            if bp.detail == 1 {
                                self.handle_button_press(
                                    did,
                                    bp.event_x as f64,
                                    bp.event_y as f64,
                                    bp.root_x as i32,
                                    bp.root_y as i32,
                                );
                            } else if !is_min && bp.detail == 4 {
                                if let Some(dw) = self.windows.get_mut(&did) {
                                    if dw.last_max_scroll > 0.5 {
                                        let next = (dw.scroll_from_bottom + 38.0)
                                            .min(dw.last_max_scroll);
                                        if (next - dw.scroll_from_bottom).abs() > 0.2 {
                                            dw.scroll_from_bottom = next;
                                            need_redraw = true;
                                        }
                                    }
                                }
                            } else if !is_min && bp.detail == 5 {
                                if let Some(dw) = self.windows.get_mut(&did) {
                                    if dw.scroll_from_bottom > 0.0 {
                                        let next = (dw.scroll_from_bottom - 38.0).max(0.0);
                                        if (next - dw.scroll_from_bottom).abs() > 0.2 {
                                            dw.scroll_from_bottom = next;
                                            need_redraw = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Event::ButtonRelease(br) => {
                        if br.detail == 1 {
                            if let Some(did) = self.deal_id_for_window(br.event) {
                                let mut expand_this = false;
                                if let Some(dw) = self.windows.get_mut(&did) {
                                    dw.dragging = false;
                                    if let Some((_, _, _, _, moved)) = dw.min_drag.take() {
                                        if !moved {
                                            expand_this = true;
                                        }
                                    }
                                    if dw.resize_drag.take().is_some() {
                                        need_redraw = true;
                                    }
                                }
                                if expand_this
                                    && self
                                        .book
                                        .deal_by_id(did)
                                        .is_some_and(|d| d.watch_hit.is_none())
                                {
                                    self.book.set_minimized(did, false);
                                    if let Some(dw) = self.windows.get_mut(&did) {
                                        dw.reply_focused = false;
                                    }
                                    need_redraw = true;
                                }
                            } else {
                                for dw in self.windows.values_mut() {
                                    dw.dragging = false;
                                    dw.min_drag = None;
                                    dw.resize_drag = None;
                                }
                            }
                        }
                    }
                    Event::FocusOut(fo) => {
                        if let Some(did) = self.deal_id_for_window(fo.event) {
                            if let Some(dw) = self.windows.get_mut(&did) {
                                if dw.reply_focused {
                                    dw.reply_focused = false;
                                    need_redraw = true;
                                }
                            }
                        }
                    }
                    Event::KeyPress(kp) => {
                        if let Some(did) = self.deal_id_for_window(kp.event) {
                            let st = u16::from(kp.state);
                            let shift = (st & 1) != 0;
                            let ctrl = (st & 4) != 0;
                            if let Some(&(plain, shifted)) = self.keymap.get(&kp.detail) {
                                let sym = if shift && shifted != 0 { shifted } else { plain };
                                self.handle_keypress(did, sym, ctrl);
                            }
                        }
                    }
                    Event::MotionNotify(m) => {
                        if let Some(did) = self.deal_id_for_window(m.event) {
                            let screen = &self.conn.setup().roots[self.screen_num];
                            let sw = screen.width_in_pixels as i32;
                            let sh = screen.height_in_pixels as i32;
                            if let Some(dw) = self.windows.get_mut(&did) {
                                if let Some((sx, sy, swx, swy, ref mut moved)) = dw.min_drag {
                                    let dx = m.root_x as i32 - sx;
                                    let dy = m.root_y as i32 - sy;
                                    if !*moved && (dx.abs() >= 5 || dy.abs() >= 5) {
                                        *moved = true;
                                    }
                                    if *moved {
                                        let nx =
                                            (swx + dx).clamp(8, (sw - dw.win_w - 8).max(8));
                                        let ny =
                                            (swy + dy).clamp(8, (sh - dw.win_h - 8).max(8));
                                        dw.min_pos = Some((nx, ny));
                                        dw.win_x = nx;
                                        dw.win_y = ny;
                                        let _ = self.conn.configure_window(
                                            dw.win,
                                            &ConfigureWindowAux::new().x(nx).y(ny),
                                        );
                                        let _ = self.conn.flush();
                                    }
                                } else if let Some((edge, sx, sy, s_w, s_h)) = dw.resize_drag {
                                    let dx = m.root_x as i32 - sx;
                                    let dy = m.root_y as i32 - sy;
                                    let nw = if edge == 1 || edge == 3 {
                                        (s_w + dx).clamp(310, 560)
                                    } else {
                                        s_w
                                    };
                                    let nh = if edge == 2 || edge == 3 {
                                        (s_h + dy).clamp(210, 540)
                                    } else {
                                        s_h
                                    };
                                    dw.custom_size = Some((nw, nh));
                                    if dw.last_resize_paint.elapsed() >= Duration::from_millis(16) {
                                        dw.last_resize_paint = Instant::now();
                                        need_redraw = true;
                                    }
                                } else if dw.dragging {
                                    let nx = (m.root_x as i32 - dw.drag_offset.0)
                                        .clamp(8, (sw - dw.win_w - 8).max(8));
                                    let ny = (m.root_y as i32 - dw.drag_offset.1)
                                        .clamp(8, (sh - dw.win_h - 8).max(8));
                                    dw.custom_pos = Some((nx, ny));
                                    dw.win_x = nx;
                                    dw.win_y = ny;
                                    let _ = self.conn.configure_window(
                                        dw.win,
                                        &ConfigureWindowAux::new().x(nx).y(ny),
                                    );
                                    let _ = self.conn.flush();
                                } else {
                                    let new_pos = (m.event_x as f64, m.event_y as f64);
                                    let old_hit = dw
                                        .hitboxes
                                        .iter()
                                        .rposition(|h| h.contains(dw.hover_pos.0, dw.hover_pos.1));
                                    let new_hit = dw
                                        .hitboxes
                                        .iter()
                                        .rposition(|h| h.contains(new_pos.0, new_pos.1));
                                    dw.hover_pos = new_pos;
                                    if old_hit != new_hit {
                                        need_redraw = true;
                                    }
                                }
                            }
                        }
                    }
                    Event::LeaveNotify(ln) => {
                        if let Some(did) = self.deal_id_for_window(ln.event) {
                            if let Some(dw) = self.windows.get_mut(&did) {
                                if dw.hover_pos.0 >= 0.0 {
                                    dw.hover_pos = (-1.0, -1.0);
                                    need_redraw = true;
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }

            let any_exp = self.book.any_expanded();
            for dw in self.windows.values_mut() {
                if dw.visible
                    && dw.reply_focused
                    && dw.last_cursor_blink.elapsed() >= Duration::from_millis(520)
                {
                    dw.cursor_visible = !dw.cursor_visible;
                    dw.last_cursor_blink = Instant::now();
                    need_redraw = true;
                }
            }
            if any_exp && !self.windows.is_empty() && last_tick.elapsed() >= Duration::from_secs(1)
            {
                last_tick = Instant::now();
                need_redraw = true;
            }

            if need_redraw {
                self.sync_and_redraw_all();
                last_tick = Instant::now();
            }

            // 0.0% idle CPU when hidden OR all windows minimized; 520ms blink ONLY while actively typing!
            let timeout_ms = if any_exp && !self.windows.is_empty() {
                if self.any_reply_focused() { 520 } else { 1000 }
            } else {
                -1
            };
            let mut fds = [
                libc::pollfd {
                    fd: x_fd,
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: wake_read_fd,
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            let _ = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout_ms) };
            if (fds[1].revents & libc::POLLIN) != 0 {
                let mut drain = [0u8; 64];
                loop {
                    let n = unsafe {
                        libc::read(
                            wake_read_fd,
                            drain.as_mut_ptr() as *mut libc::c_void,
                            drain.len(),
                        )
                    };
                    if n <= 0 {
                        break;
                    }
                }
            }
        }
    }
}

fn measure_wrapped_text_height(cr: &CairoCtx, text: &str, font: &str, max_w: f64) -> f64 {
    let lay = pangocairo::functions::create_layout(cr);
    lay.set_font_description(Some(&cached_font(font)));
    lay.set_width((max_w.max(24.0) * pango::SCALE as f64) as i32);
    lay.set_wrap(WrapMode::WordChar);
    lay.set_text(text);
    let (_, th) = lay.pixel_size();
    (th as f64).max(13.0)
}

fn measure_single_message_height(cr: &CairoCtx, msg: &DealMessage, card_w: f64) -> f64 {
    match msg.kind {
        MessageKind::Outgoing | MessageKind::Incoming => {
            let body_h = measure_wrapped_text_height(cr, &msg.text, "Cantarell 8.3", card_w - 16.0);
            18.0 + body_h + 5.0
        }
        MessageKind::PartyEvent | MessageKind::FriendEvent => {
            let txt = format!("★ {} · {}", msg.timestamp, msg.text);
            let body_h = measure_wrapped_text_height(cr, &txt, "Cantarell Bold 7.8", card_w - 16.0);
            body_h + 10.0
        }
        MessageKind::System => 20.0,
        MessageKind::SystemError => {
            let txt = format!("⚠ {} · {}", msg.timestamp, msg.text);
            let body_h = measure_wrapped_text_height(cr, &txt, "Cantarell Bold 7.8", card_w - 16.0);
            body_h + 10.0
        }
    }
}

fn measure_chat_layout_for_view(
    cr: &CairoCtx,
    deal: &TradeDeal,
    chat_w: f64,
    max_view_h: f64,
) -> (f64, f64, bool) {
    let pad_v = 6.0;
    let gap = 5.0;
    if deal.messages.is_empty() {
        return (max_view_h.max(CHAT_MIN_VIEW_H), 28.0, false);
    }

    let calc = |card_w: f64| -> f64 {
        let mut total = pad_v * 2.0;
        for (idx, m) in deal.messages.iter().enumerate() {
            if idx > 0 {
                total += gap;
            }
            total += measure_single_message_height(cr, m, card_w);
        }
        total
    };

    let content_no_sb = calc(chat_w - 12.0);
    if content_no_sb > max_view_h {
        let content_sb = calc(chat_w - 12.0 - CHAT_SCROLLBAR_W);
        (max_view_h, content_sb, true)
    } else {
        (max_view_h, content_no_sb, false)
    }
}

fn measure_chat_layout(cr: &CairoCtx, deal: &TradeDeal, chat_w: f64) -> (f64, f64, bool) {
    let pad_v = 6.0;
    let gap = 5.0;
    if deal.messages.is_empty() {
        return (CHAT_MIN_VIEW_H, 28.0, false);
    }

    let calc = |card_w: f64| -> f64 {
        let mut total = pad_v * 2.0;
        for (idx, m) in deal.messages.iter().enumerate() {
            if idx > 0 {
                total += gap;
            }
            total += measure_single_message_height(cr, m, card_w);
        }
        total
    };

    let content_no_sb = calc(chat_w - 12.0);
    if content_no_sb > CHAT_MAX_VIEW_H {
        let content_sb = calc(chat_w - 12.0 - CHAT_SCROLLBAR_W);
        (CHAT_MAX_VIEW_H, content_sb, true)
    } else {
        (
            content_no_sb.clamp(CHAT_MIN_VIEW_H, CHAT_MAX_VIEW_H),
            content_no_sb,
            false,
        )
    }
}

fn measure_minimized_pill_width(deal: &TradeDeal) -> i32 {
    let arrived = deal.status == DealStatus::Arrived;
    let party_inv = deal.status == DealStatus::PartyInvite;
    let friend_req = deal.status == DealStatus::FriendRequest;
    let name_w = ImageSurface::create(Format::ARgb32, 1, 1)
        .ok()
        .and_then(|s| CairoCtx::new(&s).ok())
        .map(|cr| {
            let lay = pangocairo::functions::create_layout(&cr);
            lay.set_font_description(Some(&cached_font("Cantarell Bold 8.5")));
            lay.set_text(&deal.player);
            lay.pixel_size().0 as f64
        })
        .unwrap_or(78.0);

    let right_extra = if arrived {
        30.0
    } else if party_inv {
        44.0
    } else if friend_req {
        48.0
    } else if deal.unread_count > 0 {
        26.0
    } else {
        match deal.presence {
            PlayerPresence::Online => 28.0,
            PlayerPresence::Afk => 32.0,
            PlayerPresence::Offline => 49.0, // `[Off]` badge + direct `×` close button
        }
    };
    // 6px left pad + 18px [B]/[S] badge + 14px presence dot area + player name + gap + right status badge + 10px pad
    let total = 6.0 + 18.0 + 14.0 + name_w + 8.0 + right_extra + 8.0;
    (total.ceil() as i32).clamp(MINI_PILL_MIN_W, MINI_PILL_MAX_W)
}

fn deal_has_price_meta_strip(deal: &TradeDeal) -> bool {
    deal.currency_split_hint.is_some() || deal.price_tamper_listed.is_some()
}

/// Resolved 1-click bottom action bar entry (`1 click = 1 server action`, 100% PoE2 ToS compliant).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedDealActionBtn {
    pub label: String,
    pub tone: ButtonTone,
    /// Single PoE2 chat command or `@Player` whisper (`None` when button is pure `DismissDeal`).
    pub chat_text: Option<String>,
    pub mark_invited: bool,
    pub mark_thanked: bool,
    pub auto_dismiss: bool,
}

/// Build the exact action bar buttons for `deal`, honoring customizable `TradeQuickMacro` templates
/// AND the 100% ToS-safe progressive button morph (`Thanks` highlighted on `DealStatus::Traded`,
/// morphing in-place into `Kick` on Selling or `Leave` = `/leave` on Buying once `deal.thanked == true`).
pub fn resolve_deal_action_buttons(deal: &TradeDeal) -> Vec<ResolvedDealActionBtn> {
    let arrived = deal.status == DealStatus::Arrived;
    let traded = deal.status == DealStatus::Traded;

    match deal.direction {
        TradeDirection::Selling => {
            let macros = deal
                .custom_macros
                .clone()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(default_selling_quick_macros);
            let inv_lbl = if deal.status == DealStatus::Invited {
                "✓Inv"
            } else {
                "Invite"
            };
            let mut out = Vec::with_capacity(macros.len() + 2);
            out.push(ResolvedDealActionBtn {
                label: inv_lbl.to_string(),
                tone: ButtonTone::AccentSoft,
                chat_text: Some(format!("/invite {}", deal.player)),
                mark_invited: true,
                mark_thanked: false,
                auto_dismiss: false,
            });
            out.push(ResolvedDealActionBtn {
                label: "Trade".to_string(),
                tone: if arrived {
                    ButtonTone::GoodSolid
                } else {
                    ButtonTone::GoodSoft
                },
                chat_text: Some(format!("/tradewith {}", deal.player)),
                mark_invited: false,
                mark_thanked: false,
                auto_dismiss: false,
            });

            let mut saw_thanks_slot = false;
            for m in &macros {
                if m.is_thanks_macro() && !saw_thanks_slot {
                    saw_thanks_slot = true;
                    if deal.thanked {
                        // Progressive 1-click=1-action morph: `Thanks` -> `Kick` in the exact same slot!
                        out.push(ResolvedDealActionBtn {
                            label: "Kick".to_string(),
                            tone: if traded {
                                ButtonTone::WarnSoft
                            } else {
                                ButtonTone::BadSoft
                            },
                            chat_text: Some(format!("/kick {}", deal.player)),
                            mark_invited: false,
                            mark_thanked: false,
                            auto_dismiss: traded || m.auto_dismiss,
                        });
                    } else {
                        out.push(ResolvedDealActionBtn {
                            label: m.label.clone(),
                            tone: if traded {
                                ButtonTone::GoodSolid
                            } else {
                                ButtonTone::Neutral
                            },
                            chat_text: Some(m.expand_for_deal(deal)),
                            mark_invited: false,
                            mark_thanked: true,
                            auto_dismiss: m.auto_dismiss,
                        });
                    }
                } else {
                    let expanded = m.expand_for_deal(deal);
                    let tone = if m.auto_dismiss || m.label.eq_ignore_ascii_case("sold") {
                        ButtonTone::BadSoft
                    } else {
                        ButtonTone::Neutral
                    };
                    out.push(ResolvedDealActionBtn {
                        label: m.label.clone(),
                        tone,
                        chat_text: Some(expanded),
                        mark_invited: false,
                        mark_thanked: false,
                        auto_dismiss: m.auto_dismiss,
                    });
                }
            }
            if !saw_thanks_slot && deal.thanked {
                out.push(ResolvedDealActionBtn {
                    label: "Kick".to_string(),
                    tone: ButtonTone::BadSoft,
                    chat_text: Some(format!("/kick {}", deal.player)),
                    mark_invited: false,
                    mark_thanked: false,
                    auto_dismiss: traded,
                });
            } else if !saw_thanks_slot {
                out.push(ResolvedDealActionBtn {
                    label: "Thanks".to_string(),
                    tone: if traded {
                        ButtonTone::GoodSolid
                    } else {
                        ButtonTone::Neutral
                    },
                    chat_text: Some(crate::clipboard::format_whisper_message(
                        &deal.player,
                        "Thanks, GL!",
                    )),
                    mark_invited: false,
                    mark_thanked: true,
                    auto_dismiss: false,
                });
            }
            out
        }
        TradeDirection::Buying => {
            let macros = deal
                .custom_macros
                .clone()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(default_buying_quick_macros);
            let mut out = Vec::with_capacity(macros.len());
            let mut morphed_thanks_to_leave = false;

            for m in &macros {
                let expanded = m.expand_for_deal(deal);
                if m.is_thanks_macro() && !morphed_thanks_to_leave && deal.thanked {
                    morphed_thanks_to_leave = true;
                    // Progressive 1-click=1-action morph: `Thanks` -> `Leave` (`/leave`) right under cursor!
                    out.push(ResolvedDealActionBtn {
                        label: "Leave".to_string(),
                        tone: if traded {
                            ButtonTone::WarnSoft
                        } else {
                            ButtonTone::BadSoft
                        },
                        chat_text: Some("/leave".to_string()),
                        mark_invited: false,
                        mark_thanked: false,
                        auto_dismiss: traded || m.auto_dismiss,
                    });
                } else if m.is_thanks_macro() && !morphed_thanks_to_leave {
                    out.push(ResolvedDealActionBtn {
                        label: m.label.clone(),
                        tone: if traded {
                            ButtonTone::GoodSolid
                        } else {
                            ButtonTone::Neutral
                        },
                        chat_text: Some(expanded),
                        mark_invited: false,
                        mark_thanked: true,
                        auto_dismiss: m.auto_dismiss,
                    });
                } else if morphed_thanks_to_leave
                    && (expanded.eq_ignore_ascii_case("/leave")
                        || m.label.eq_ignore_ascii_case("leave"))
                {
                    // Avoid duplicate adjacent `Leave` labels while keeping exact slot geometry!
                    out.push(ResolvedDealActionBtn {
                        label: "Close".to_string(),
                        tone: ButtonTone::Neutral,
                        chat_text: None,
                        mark_invited: false,
                        mark_thanked: false,
                        auto_dismiss: true,
                    });
                } else {
                    let low_lbl = m.label.to_ascii_lowercase();
                    let tone = if low_lbl.contains("hideout") || expanded.starts_with("/hideout") {
                        ButtonTone::AccentSoft
                    } else if low_lbl == "trade" || expanded.starts_with("/tradewith") {
                        if arrived {
                            ButtonTone::GoodSolid
                        } else {
                            ButtonTone::GoodSoft
                        }
                    } else if low_lbl == "leave" || expanded.eq_ignore_ascii_case("/leave") {
                        ButtonTone::BadSoft
                    } else {
                        ButtonTone::Neutral
                    };
                    out.push(ResolvedDealActionBtn {
                        label: m.label.clone(),
                        tone,
                        chat_text: Some(expanded),
                        mark_invited: false,
                        mark_thanked: false,
                        auto_dismiss: m.auto_dismiss,
                    });
                }
            }
            out
        }
    }
}

fn measure_trade_window_size(deal: &TradeDeal) -> (i32, i32) {
    if deal.watch_hit.is_some() {
        return (WATCH_CARD_W, WATCH_CARD_H);
    }
    if deal.minimized {
        return (measure_minimized_pill_width(deal), MINI_PILL_H);
    }
    let cw = DIALOG_W as f64 - 18.0;
    let chat_view_h = ImageSurface::create(Format::ARgb32, 1, 1)
        .ok()
        .and_then(|s| CairoCtx::new(&s).ok())
        .map(|cr| measure_chat_layout(&cr, deal, cw).0)
        .unwrap_or(CHAT_MIN_VIEW_H);

    let mut h = 30.0; // compact title bar + divider (independent per-user window, ZERO tabs!)
    h += 23.0; // item name + price badge + optional Stash btn
    if deal_has_price_meta_strip(deal) {
        h += 20.0; // fractional Div+Ex 20-stack breakdown and/or whisper price-tamper alert pill
    }
    if deal.direction == TradeDirection::Selling && deal.stash_pos.is_some() {
        h += 22.0; // clickable stash cell highlight badge + 12x12 / 24x24 Quad toggle pill
    }
    h += CHAT_SECTION_HEADER_H + chat_view_h + 6.0; // formatted scrollable chat history box
    h += 23.0 + 6.0; // direct reply input box + Send
    h += 23.0 + 10.0; // compact 1-click legal action bar + bottom pad
    (DIALOG_W, (h.ceil() as i32).clamp(210, 452))
}

#[allow(clippy::too_many_arguments, dead_code)]
fn render_trade_surface(
    surface: &ImageSurface,
    deal: &TradeDeal,
    reply_draft: &str,
    reply_focused: bool,
    reply_selected_all: bool,
    cursor_visible: bool,
    scroll_from_bottom: f64,
    width: i32,
    height: i32,
    opacity: f64,
    dark_mode: bool,
    hover: (f64, f64),
    hits: &mut Vec<HitRect>,
    out_max_scroll: &mut f64,
) -> Result<()> {
    render_trade_surface_themed(
        surface,
        deal,
        reply_draft,
        reply_focused,
        reply_selected_all,
        cursor_visible,
        scroll_from_bottom,
        width,
        height,
        opacity,
        dark_mode,
        crate::theme::ThemeAccent::Blue,
        false,
        hover,
        hits,
        out_max_scroll,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_live_watch_card(
    cr: &CairoCtx,
    hit: &LiveWatchHit,
    width: i32,
    height: i32,
    opacity: f64,
    pal: &ThemePalette,
    hover: (f64, f64),
    hits: &mut Vec<HitRect>,
) -> Result<()> {
    let w = width as f64;
    let h = height as f64;
    let pad = 8.0;
    let cw = w - pad * 2.0;

    // Clean opaque elevated sniper hit card with crisp teal perimeter (no thick side bar).
    rounded_rect(cr, 1.0, 1.0, w - 2.0, h - 2.0, 4.0);
    cr.set_source_rgba(
        pal.surface.0,
        pal.surface.1,
        pal.surface.2,
        opacity.clamp(0.95, 0.99),
    );
    cr.fill_preserve()?;
    cr.set_source_rgba(pal.teal.0, pal.teal.1, pal.teal.2, 0.95);
    cr.set_line_width(1.25);
    cr.stroke()?;

    // Row 1: `[WATCH]` badge + watch label + dismiss `×`
    let y1 = 8.0;
    let row1_h = 18.0;
    let watch_w = draw_pill(
        cr,
        pad,
        y1,
        row1_h,
        "WATCH",
        pal.teal_soft,
        pal.teal,
        pal.teal,
    )?;
    let close_w = 18.0;
    draw_mini_button(
        cr,
        w - pad - close_w,
        y1,
        close_w,
        row1_h,
        "×",
        ButtonTone::BadSoft,
        pal,
        hover,
        TradeButtonAction::DismissDeal,
        hits,
    )?;
    let label_x = pad + watch_w + 6.0;
    let label_max_w = (w - pad - close_w - 6.0 - label_x).max(40.0);
    draw_text_ellipsized(
        cr,
        label_x,
        y1 + 2.0,
        label_max_w,
        &hit.watch_label,
        "Cantarell Bold 8.0",
        pal.ink_2,
    );

    // Row 2: Focal item name + right-aligned tabular price pill
    let y2 = 31.0;
    let price_w = measure_pill_width(cr, &hit.price, "JetBrains Mono Bold 8.0").max(44.0);
    draw_pill_fixed(
        cr,
        w - pad - price_w,
        y2,
        price_w,
        20.0,
        &hit.price,
        pal.warn_soft,
        pal.warn_line,
        pal.warn,
        "JetBrains Mono Bold 8.0",
    )?;
    draw_text_ellipsized(
        cr,
        pad,
        y2 + 1.5,
        (cw - price_w - 8.0).max(60.0),
        &hit.item_name,
        "Cantarell Bold 9.2",
        pal.ink,
    );

    // Row 3: Seller handle + 1-click Hideout (primary) and/or Whisper action button(s)
    let y3 = 57.0;
    let btn_h = 22.0;
    let mut right_used = 0.0;
    if let Some(ref token) = hit.hideout_token {
        let bw = 66.0;
        draw_mini_button(
            cr,
            w - pad - bw,
            y3,
            bw,
            btn_h,
            "Hideout",
            ButtonTone::GoodSolid,
            pal,
            hover,
            TradeButtonAction::TeleportWatchHideout {
                hideout_token: token.clone(),
                item_name: hit.item_name.clone(),
                seller: hit.seller.clone(),
            },
            hits,
        )?;
        right_used += bw + 6.0;
    }
    if let Some(ref whisper) = hit.whisper {
        let bw = 66.0;
        let tone = if hit.hideout_token.is_some() {
            ButtonTone::Neutral
        } else {
            ButtonTone::GoodSolid
        };
        draw_mini_button(
            cr,
            w - pad - right_used - bw,
            y3,
            bw,
            btn_h,
            "Whisper",
            tone,
            pal,
            hover,
            TradeButtonAction::ChatAction {
                text: whisper.clone(),
                send: true,
                mark_invited: false,
                mark_thanked: false,
                auto_dismiss: false,
            },
            hits,
        )?;
        right_used += bw + 6.0;
    }
    let seller_lbl = if hit.seller.starts_with('@') {
        hit.seller.clone()
    } else {
        format!("@{}", hit.seller)
    };
    draw_text_ellipsized(
        cr,
        pad,
        y3 + 4.0,
        (cw - right_used).max(48.0),
        &seller_lbl,
        "Cantarell 8.0",
        pal.ink_2,
    );

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn render_trade_surface_themed(
    surface: &ImageSurface,
    deal: &TradeDeal,
    reply_draft: &str,
    reply_focused: bool,
    reply_selected_all: bool,
    cursor_visible: bool,
    scroll_from_bottom: f64,
    width: i32,
    height: i32,
    opacity: f64,
    dark_mode: bool,
    accent: crate::theme::ThemeAccent,
    is_quad: bool,
    hover: (f64, f64),
    hits: &mut Vec<HitRect>,
    out_max_scroll: &mut f64,
) -> Result<()> {
    *out_max_scroll = 0.0;
    let pal = ThemePalette::for_theme(dark_mode, accent);
    let cr = CairoCtx::new(surface)?;
    cr.set_operator(cairo::Operator::Source);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.0);
    cr.paint()?;
    cr.set_operator(cairo::Operator::Over);

    // ── LIVE SEARCH SNIPER `[WATCH]` HIT CARD (Reuses Bottom-Right Stack!) ──
    if let Some(ref hit) = deal.watch_hit {
        return render_live_watch_card(&cr, hit, width, height, opacity, &pal, hover, hits);
    }

    // ── MINIMIZED MODE: Independent Stacked Corner Pill `[B] ● PlayerName [On]` ──
    if deal.minimized {
        let unread = deal.unread_count;
        let arrived = deal.status == DealStatus::Arrived;
        let party_inv = deal.status == DealStatus::PartyInvite;
        let friend_req = deal.status == DealStatus::FriendRequest;
        let offline = deal.presence == PlayerPresence::Offline;
        let is_hov = hover.0 >= 0.0
            && hover.0 <= width as f64
            && hover.1 >= 0.0
            && hover.1 <= height as f64;
        let (fill, border, txt_col) = if arrived {
            (pal.good_soft, pal.good, pal.good)
        } else if party_inv {
            // Vivid violet-purple notification when trade partner invites/joins party (distinct from normal orange reply!)
            if pal.is_dark() {
                (
                    if is_hov { (0.31, 0.19, 0.52) } else { (0.24, 0.14, 0.42) },
                    (0.76, 0.56, 1.00),
                    (0.98, 0.96, 1.00),
                )
            } else {
                (
                    if is_hov { (0.89, 0.84, 1.00) } else { (0.94, 0.90, 1.00) },
                    (0.49, 0.25, 0.86),
                    (0.18, 0.08, 0.36),
                )
            }
        } else if friend_req {
            // Vivid cyan-teal notification when trade partner sends a friend request (distinct from orange reply & purple party!)
            if pal.is_dark() {
                (
                    if is_hov { (0.09, 0.31, 0.38) } else { (0.06, 0.24, 0.30) },
                    (0.26, 0.86, 0.96),
                    (0.94, 0.99, 1.00),
                )
            } else {
                (
                    if is_hov { (0.81, 0.95, 0.98) } else { (0.88, 0.97, 0.99) },
                    (0.04, 0.54, 0.66),
                    (0.04, 0.22, 0.28),
                )
            }
        } else if unread > 0 {
            // High-visibility luminous Trade Orange unread reply alert (impossible to miss in combat!)
            if pal.is_dark() {
                (
                    if is_hov { (0.50, 0.24, 0.04) } else { (0.42, 0.19, 0.03) },
                    (1.00, 0.59, 0.15),
                    (1.00, 0.97, 0.92),
                )
            } else {
                (
                    if is_hov { (1.00, 0.85, 0.64) } else { (1.00, 0.90, 0.74) },
                    (0.88, 0.42, 0.03),
                    (0.24, 0.10, 0.01),
                )
            }
        } else if offline {
            // Clearly muted grayish appearance when the player is offline
            if pal.is_dark() {
                (
                    if is_hov { (0.20, 0.205, 0.22) } else { (0.145, 0.15, 0.16) },
                    (0.35, 0.37, 0.40),
                    (0.58, 0.60, 0.64),
                )
            } else {
                (
                    if is_hov { (0.84, 0.85, 0.88) } else { (0.89, 0.90, 0.92) },
                    (0.68, 0.70, 0.74),
                    (0.45, 0.47, 0.51),
                )
            }
        } else if pal.is_dark() {
            // Warm Trade Orange idle online pill (matching PoE2 trade orange aesthetic!)
            (
                if is_hov { (0.27, 0.14, 0.04) } else { (0.20, 0.10, 0.03) },
                if is_hov { (0.98, 0.58, 0.18) } else { (0.86, 0.47, 0.13) },
                (0.98, 0.94, 0.88),
            )
        } else {
            (
                if is_hov { (1.00, 0.92, 0.82) } else { (1.00, 0.96, 0.90) },
                if is_hov { (0.86, 0.44, 0.06) } else { (0.82, 0.46, 0.12) },
                (0.26, 0.12, 0.02),
            )
        };
        let r = 3.0;
        rounded_rect(&cr, 1.0, 1.0, width as f64 - 2.0, height as f64 - 2.0, r);
        cr.set_source_rgba(fill.0, fill.1, fill.2, opacity.clamp(0.94, 0.99));
        cr.fill_preserve()?;
        cr.set_source_rgba(border.0, border.1, border.2, 0.98);
        cr.set_line_width(if arrived || party_inv || friend_req || unread > 0 { 1.75 } else { 1.25 });
        cr.stroke()?;

        // Bold left glow bar on party invites, friend requests & unread replies!
        let has_glow_bar = (party_inv || friend_req || unread > 0) && !arrived;
        if has_glow_bar {
            let bar_col = if party_inv {
                if pal.is_dark() {
                    (0.80, 0.60, 1.00)
                } else {
                    (0.50, 0.24, 0.88)
                }
            } else if friend_req {
                if pal.is_dark() {
                    (0.28, 0.88, 0.98)
                } else {
                    (0.04, 0.56, 0.68)
                }
            } else if pal.is_dark() {
                (1.00, 0.62, 0.16)
            } else {
                (0.90, 0.44, 0.02)
            };
            cr.rectangle(1.5, 2.5, 3.0, height as f64 - 5.0);
            cr.set_source_rgba(bar_col.0, bar_col.1, bar_col.2, 1.0);
            cr.fill()?;
        }

        // Compact `B` (Buy) / `S` (Sell) badge (muted grayish when offline)
        let (badge_lbl, badge_bg, badge_bd, badge_txt) =
            if offline && unread == 0 && !arrived && !party_inv && !friend_req {
                let lbl = match deal.direction {
                    TradeDirection::Buying => "B",
                    TradeDirection::Selling => "S",
                };
                if pal.is_dark() {
                    (lbl, (0.22, 0.23, 0.25), (0.38, 0.40, 0.44), (0.62, 0.64, 0.68))
                } else {
                    (lbl, (0.82, 0.83, 0.86), (0.66, 0.68, 0.72), (0.44, 0.46, 0.50))
                }
            } else {
                match deal.direction {
                    TradeDirection::Buying => ("B", pal.accent_soft, pal.accent_line, pal.accent_strong),
                    TradeDirection::Selling => {
                        if pal.is_dark() {
                            ("S", (0.28, 0.14, 0.03), (0.88, 0.49, 0.14), (1.00, 0.68, 0.28))
                        } else {
                            ("S", (1.00, 0.93, 0.84), (0.86, 0.48, 0.12), (0.72, 0.32, 0.02))
                        }
                    }
                }
            };
        let badge_w = 18.0;
        let badge_h = 17.0;
        let badge_x = if has_glow_bar { 7.5 } else { 6.0 };
        let badge_y = (height as f64 - badge_h) / 2.0;
        draw_pill_fixed(
            &cr,
            badge_x,
            badge_y,
            badge_w,
            badge_h,
            badge_lbl,
            badge_bg,
            badge_bd,
            badge_txt,
            "Cantarell Bold 7.8",
        )?;

        // Base hitbox: clicking anywhere else on the pill expands the chat window.
        // Specific buttons (like offline `×` close) are pushed after so reverse lookup hits them first!
        hits.push(HitRect {
            x: 0.0,
            y: 0.0,
            w: width as f64,
            h: height as f64,
            action: TradeButtonAction::ToggleMinimize,
        });

        // Right compact status badge: HO / PARTY / FRIEND / Unread Count / Presence (`On`, `AFK`, `Off` + `×`)
        let mut right_used = 6.0;
        if arrived {
            let sw = 24.0;
            let sh = 16.0;
            draw_pill_fixed(
                &cr,
                width as f64 - right_used - sw,
                (height as f64 - sh) / 2.0,
                sw,
                sh,
                "HO",
                pal.good_soft,
                pal.good_line,
                pal.good,
                "Cantarell Bold 7.0",
            )?;
            right_used += sw + 6.0;
        } else if party_inv {
            let sw = 38.0;
            let sh = 17.0;
            let (pbg, pbd, ptxt) = if pal.is_dark() {
                ((0.68, 0.44, 0.98), (0.86, 0.72, 1.00), (0.09, 0.04, 0.16))
            } else {
                ((0.48, 0.24, 0.85), (0.38, 0.16, 0.74), (1.00, 1.00, 1.00))
            };
            draw_pill_fixed(
                &cr,
                width as f64 - right_used - sw,
                (height as f64 - sh) / 2.0,
                sw,
                sh,
                "PARTY",
                pbg,
                pbd,
                ptxt,
                "Cantarell Bold 6.8",
            )?;
            right_used += sw + 6.0;
        } else if friend_req {
            let sw = 42.0;
            let sh = 17.0;
            let (fbg, fbd, ftxt) = if pal.is_dark() {
                ((0.20, 0.80, 0.92), (0.58, 0.95, 1.00), (0.02, 0.12, 0.15))
            } else {
                ((0.04, 0.54, 0.66), (0.02, 0.42, 0.52), (1.00, 1.00, 1.00))
            };
            draw_pill_fixed(
                &cr,
                width as f64 - right_used - sw,
                (height as f64 - sh) / 2.0,
                sw,
                sh,
                "FRIEND",
                fbg,
                fbd,
                ftxt,
                "Cantarell Bold 6.6",
            )?;
            right_used += sw + 6.0;
        } else if unread > 0 {
            let ulbl = format!("{unread}");
            let sw = measure_pill_width(&cr, &ulbl, "JetBrains Mono Bold 7.4").max(20.0);
            let sh = 17.0;
            let (ubg, ubd, utxt) = if pal.is_dark() {
                ((0.98, 0.56, 0.12), (1.00, 0.76, 0.36), (0.10, 0.04, 0.00))
            } else {
                ((0.88, 0.42, 0.02), (0.74, 0.33, 0.01), (1.00, 1.00, 1.00))
            };
            draw_pill_fixed(
                &cr,
                width as f64 - right_used - sw,
                (height as f64 - sh) / 2.0,
                sw,
                sh,
                &ulbl,
                ubg,
                ubd,
                utxt,
                "JetBrains Mono Bold 7.4",
            )?;
            right_used += sw + 6.0;
        } else {
            if offline {
                // Direct `×` close button on offline minimized pill (dismisses without opening!)
                let cw_btn = 17.0;
                let ch_btn = 17.0;
                let cx = width as f64 - right_used - cw_btn;
                let cy = (height as f64 - ch_btn) / 2.0;
                let close_hov = hover.0 >= cx
                    && hover.0 <= cx + cw_btn
                    && hover.1 >= cy
                    && hover.1 <= cy + ch_btn;
                let (cbg, cbd, ctxt) = if close_hov {
                    (pal.bad_soft, pal.bad_line, pal.bad)
                } else if pal.is_dark() {
                    ((0.22, 0.23, 0.25), (0.38, 0.40, 0.44), (0.70, 0.72, 0.76))
                } else {
                    ((0.82, 0.83, 0.86), (0.66, 0.68, 0.72), (0.38, 0.40, 0.44))
                };
                draw_pill_fixed(
                    &cr,
                    cx,
                    cy,
                    cw_btn,
                    ch_btn,
                    "×",
                    cbg,
                    cbd,
                    ctxt,
                    "Cantarell Bold 8.4",
                )?;
                hits.push(HitRect {
                    x: cx - 1.0,
                    y: 0.0,
                    w: cw_btn + right_used + 1.0,
                    h: height as f64,
                    action: TradeButtonAction::DismissDeal,
                });
                right_used += cw_btn + 4.0;
            }
            let (plbl, pbg, pbd, ptxt) = match deal.presence {
                PlayerPresence::Online => ("On", pal.good_soft, pal.good_line, pal.good),
                PlayerPresence::Afk => ("AFK", pal.warn_soft, pal.warn_line, pal.warn),
                PlayerPresence::Offline => {
                    if pal.is_dark() {
                        ("Off", (0.22, 0.23, 0.25), (0.38, 0.40, 0.44), (0.62, 0.64, 0.68))
                    } else {
                        ("Off", (0.82, 0.83, 0.86), (0.66, 0.68, 0.72), (0.42, 0.44, 0.48))
                    }
                }
            };
            let sw = measure_pill_width(&cr, plbl, "Cantarell Bold 6.9").max(22.0);
            let sh = 16.0;
            draw_pill_fixed(
                &cr,
                width as f64 - right_used - sw,
                (height as f64 - sh) / 2.0,
                sw,
                sh,
                plbl,
                pbg,
                pbd,
                ptxt,
                "Cantarell Bold 6.9",
            )?;
            right_used += sw + 6.0;
        }

        // Unmistakable Online (green) / AFK (amber) / Offline (gray) status dot right beside `[B]`/`[S]`!
        let dot_cx = badge_x + badge_w + 7.5;
        let dot_cy = height as f64 / 2.0;
        match deal.presence {
            PlayerPresence::Online => {
                cr.new_sub_path();
                cr.arc(dot_cx, dot_cy, 4.6, 0.0, std::f64::consts::TAU);
                cr.set_source_rgba(pal.good.0, pal.good.1, pal.good.2, 0.24);
                cr.fill()?;
                cr.new_sub_path();
                cr.arc(dot_cx, dot_cy, 3.1, 0.0, std::f64::consts::TAU);
                cr.set_source_rgba(pal.good.0, pal.good.1, pal.good.2, 1.0);
                cr.fill()?;
            }
            PlayerPresence::Afk => {
                cr.new_sub_path();
                cr.arc(dot_cx, dot_cy, 3.2, 0.0, std::f64::consts::TAU);
                cr.set_source_rgba(pal.warn_icon.0, pal.warn_icon.1, pal.warn_icon.2, 1.0);
                cr.fill()?;
            }
            PlayerPresence::Offline => {
                let gray = if pal.is_dark() {
                    (0.52, 0.54, 0.58)
                } else {
                    (0.56, 0.58, 0.62)
                };
                cr.new_sub_path();
                cr.arc(dot_cx, dot_cy, 3.0, 0.0, std::f64::consts::TAU);
                cr.set_source_rgba(gray.0, gray.1, gray.2, 0.95);
                cr.fill()?;
            }
        }

        // Player name cleanly displayed beside the presence dot
        let name_x = badge_x + badge_w + 15.0;
        let name_max_w = (width as f64 - name_x - right_used).max(36.0);
        let lay = pangocairo::functions::create_layout(&cr);
        lay.set_font_description(Some(&cached_font("Cantarell Bold 8.5")));
        lay.set_width((name_max_w * pango::SCALE as f64) as i32);
        lay.set_ellipsize(pango::EllipsizeMode::End);
        lay.set_height(-1);
        lay.set_text(&deal.player);
        let (_, th) = lay.pixel_size();
        cr.move_to(name_x, ((height as f64 - th as f64) / 2.0).max(2.0));
        cr.set_source_rgba(txt_col.0, txt_col.1, txt_col.2, 1.0);
        pangocairo::functions::show_layout(&cr, &lay);
        return Ok(());
    }

    // ── EXPANDED MODE: Independent Per-User Private Trade Dialogue (Warm Trade Orange!) ──
    let is_offline = deal.presence == PlayerPresence::Offline;
    let trade_orange = if pal.is_dark() {
        (0.95, 0.54, 0.15)
    } else {
        (0.84, 0.43, 0.06)
    };
    let border_rgb = match deal.status {
        DealStatus::Arrived => Some(pal.good),
        DealStatus::PartyInvite => Some(if pal.is_dark() {
            (0.76, 0.56, 1.00)
        } else {
            (0.49, 0.25, 0.86)
        }),
        DealStatus::FriendRequest => Some(if pal.is_dark() {
            (0.26, 0.86, 0.96)
        } else {
            (0.04, 0.54, 0.66)
        }),
        DealStatus::Traded => Some(pal.good_line),
        _ if is_offline => Some(if pal.is_dark() {
            (0.38, 0.40, 0.44)
        } else {
            (0.66, 0.68, 0.72)
        }),
        _ => Some(trade_orange),
    };
    draw_window_frame(
        &cr,
        width,
        height,
        opacity.clamp(0.88, 0.98),
        &pal,
        border_rgb,
        matches!(
            deal.status,
            DealStatus::Arrived | DealStatus::PartyInvite | DealStatus::FriendRequest
        ) || deal.unread_count > 0,
    )?;
    draw_header_band(&cr, width, 26.0, opacity.clamp(0.88, 0.98), &pal)?;
    // Crisp top accent stripe matching the trade window state (warm Trade Orange by default!)
    let top_accent = border_rgb.unwrap_or(trade_orange);
    cr.rectangle(1.5, 1.0, width as f64 - 3.0, 2.2);
    cr.set_source_rgba(top_accent.0, top_accent.1, top_accent.2, 0.96);
    cr.fill()?;

    let w = width as f64;
    let pad = 9.0;
    let cw = w - pad * 2.0;

    // ── Compact Title Bar (draggable: BUY/SELL badge + Player IGN + Age + Unread + Online/HO/Party/Friend + `−` + `×`) ──
    let (dir_lbl, dir_bg, dir_bd, dir_txt) = match deal.direction {
        TradeDirection::Selling => {
            if pal.is_dark() {
                ("SELL", (0.28, 0.14, 0.03), (0.90, 0.50, 0.14), (1.00, 0.68, 0.28))
            } else {
                ("SELL", (1.00, 0.93, 0.84), (0.86, 0.48, 0.12), (0.72, 0.32, 0.02))
            }
        }
        TradeDirection::Buying => ("BUY", pal.accent_soft, pal.accent_line, pal.accent_strong),
    };
    let mut hx = pad;
    let dw = draw_pill(&cr, hx, 5.5, 16.0, dir_lbl, dir_bg, dir_bd, dir_txt)?;
    hx += dw + 5.0;

    let right_ctrl_w = 44.0;
    let (st_lbl, st_bg, st_bd, st_txt) = if deal.status == DealStatus::Arrived {
        ("● In HO", pal.good_soft, pal.good_line, pal.good)
    } else if deal.status == DealStatus::PartyInvite {
        if pal.is_dark() {
            ("★ Party", (0.28, 0.17, 0.48), (0.76, 0.56, 1.00), (0.92, 0.84, 1.00))
        } else {
            ("★ Party", (0.93, 0.89, 1.00), (0.55, 0.32, 0.90), (0.36, 0.16, 0.72))
        }
    } else if deal.status == DealStatus::FriendRequest {
        if pal.is_dark() {
            ("★ Friend", (0.06, 0.24, 0.30), (0.26, 0.86, 0.96), (0.84, 0.98, 1.00))
        } else {
            ("★ Friend", (0.88, 0.97, 0.99), (0.04, 0.54, 0.66), (0.04, 0.28, 0.36))
        }
    } else if deal.status == DealStatus::Traded {
        ("✓ Traded", pal.good_soft, pal.good_line, pal.good)
    } else {
        match deal.presence {
            PlayerPresence::Online => ("● Online", pal.good_soft, pal.good_line, pal.good),
            PlayerPresence::Afk => ("● AFK", pal.warn_soft, pal.warn_line, pal.warn),
            PlayerPresence::Offline => {
                if pal.is_dark() {
                    ("● Offline", (0.22, 0.23, 0.25), (0.38, 0.40, 0.44), (0.64, 0.66, 0.70))
                } else {
                    ("● Offline", (0.83, 0.84, 0.87), (0.66, 0.68, 0.72), (0.42, 0.44, 0.48))
                }
            }
        }
    };
    let st_w = measure_pill_width(&cr, st_lbl, "Cantarell Bold 7.2");
    let st_x = w - pad - right_ctrl_w - st_w - 4.0;
    draw_pill_fixed(
        &cr,
        st_x,
        5.5,
        st_w,
        16.0,
        st_lbl,
        st_bg,
        st_bd,
        st_txt,
        "Cantarell Bold 7.2",
    )?;
    let mut status_pill_w = st_w + 7.0;

    // Visible bright orange unread pill right in the expanded header whenever a player replies!
    if deal.unread_count > 0 {
        let u_lbl = format!("{} new", deal.unread_count);
        let u_w = measure_pill_width(&cr, &u_lbl, "Cantarell Bold 7.0");
        let u_x = st_x - u_w - 4.0;
        let (ubg, ubd, utxt) = if pal.is_dark() {
            ((0.96, 0.52, 0.10), (1.00, 0.74, 0.34), (0.10, 0.04, 0.00))
        } else {
            ((0.88, 0.42, 0.02), (0.74, 0.33, 0.01), (1.00, 1.00, 1.00))
        };
        draw_pill_fixed(
            &cr,
            u_x,
            5.5,
            u_w,
            16.0,
            &u_lbl,
            ubg,
            ubd,
            utxt,
            "Cantarell Bold 7.0",
        )?;
        status_pill_w += u_w + 4.0;
    }

    let name_max_w = (w - pad - right_ctrl_w - status_pill_w - hx - 6.0).max(54.0);
    let header_name_col = if is_offline {
        if pal.is_dark() {
            (0.62, 0.64, 0.68)
        } else {
            (0.45, 0.47, 0.51)
        }
    } else {
        pal.ink
    };
    draw_text_ellipsized(
        &cr,
        hx,
        6.0,
        name_max_w,
        &format!("{} · {}", deal.player, deal.age_label()),
        "Cantarell Bold 8.8",
        header_name_col,
    );

    // Minimize (`−`) button -> collapses ONLY this player's chat into the bottom-right stack!
    draw_mini_button(
        &cr,
        w - pad - 41.0,
        5.0,
        19.0,
        17.0,
        "−",
        ButtonTone::Neutral,
        &pal,
        hover,
        TradeButtonAction::ToggleMinimize,
        hits,
    )?;
    // Close (`×`) button -> closes ONLY this player's chat window
    draw_mini_button(
        &cr,
        w - pad - 19.0,
        5.0,
        19.0,
        17.0,
        "×",
        ButtonTone::BadSoft,
        &pal,
        hover,
        TradeButtonAction::DismissDeal,
        hits,
    )?;

    draw_divider(&cr, pad, w - pad, 25.5, &pal)?;
    let mut y = 30.0;

    // ── Compact Item + Price + Stash Row ──
    let mut right_used = 0.0;
    if deal.direction == TradeDirection::Selling {
        let sw = 44.0;
        draw_mini_button(
            &cr,
            w - pad - sw,
            y,
            sw,
            19.0,
            "Stash",
            ButtonTone::AccentSoft,
            &pal,
            hover,
            TradeButtonAction::StashSearch(deal.stash_search_query()),
            hits,
        )?;
        right_used += sw + 5.0;
    }
    if let Some(ref p) = deal.price {
        let pw = measure_pill_width(&cr, p, "JetBrains Mono Bold 7.8").max(44.0);
        draw_pill_fixed(
            &cr,
            w - pad - right_used - pw,
            y,
            pw,
            19.0,
            p,
            pal.warn_soft,
            pal.warn_line,
            pal.warn,
            "JetBrains Mono Bold 7.8",
        )?;
        right_used += pw + 6.0;
    }
    let has_stash_locator = deal.direction == TradeDirection::Selling && deal.stash_pos.is_some();
    let item_title = if has_stash_locator {
        deal.item_name.clone()
    } else {
        match (&deal.stash_tab, deal.stash_pos) {
            (Some(tab), Some((gx, gy))) if deal.direction == TradeDirection::Selling => {
                format!("{} · \"{tab}\"({gx},{gy})", deal.item_name)
            }
            _ => deal.item_name.clone(),
        }
    };
    draw_text_ellipsized(
        &cr,
        pad,
        y + 2.0,
        (cw - right_used).max(70.0),
        &item_title,
        "Cantarell Bold 8.7",
        pal.ink,
    );
    y += 23.0;

    // ── Fractional `Div + Ex (N×20 + R)` Stack Breakdown & Whisper Price-Tamper Scam Guard ──
    if deal_has_price_meta_strip(deal) {
        let mut tamper_used = 0.0;
        if let Some(ref listed) = deal.price_tamper_listed {
            let warn_lbl = format!("⚠ Listed {listed}?");
            let ww = measure_pill_width(&cr, &warn_lbl, "Cantarell Bold 7.3").min(cw);
            draw_pill_fixed(
                &cr,
                w - pad - ww,
                y,
                ww,
                17.0,
                &warn_lbl,
                pal.bad_soft,
                pal.bad_line,
                pal.bad,
                "Cantarell Bold 7.3",
            )?;
            tamper_used = ww + 6.0;
        }
        if let Some(ref split_txt) = deal.currency_split_hint {
            let avail_split_w = (cw - tamper_used).max(60.0);
            let sw = measure_pill_width(&cr, split_txt, "JetBrains Mono Bold 7.2")
                .min(avail_split_w);
            let split_bg = if pal.is_dark() {
                pal.bg
            } else {
                pal.surface_subtle
            };
            rounded_rect(&cr, pad, y, sw, 17.0, 2.5);
            cr.set_source_rgba(split_bg.0, split_bg.1, split_bg.2, 0.96);
            cr.fill()?;
            draw_text_ellipsized(
                &cr,
                pad + 6.0,
                y + 2.0,
                (sw - 12.0).max(40.0),
                split_txt,
                "JetBrains Mono Bold 7.2",
                pal.ink_2,
            );
        }
        y += 20.0;
    }

    // ── Clickable Stash Cell Locator Badge + Compact `12×12` / `24×24` Quad Toggle (Selling) ──
    if deal.direction == TradeDirection::Selling {
        if let Some((gx, gy)) = deal.stash_pos {
            let quad_w = 52.0;
            let quad_lbl = if is_quad { "24×24" } else { "12×12" };
            let quad_tone = if is_quad {
                ButtonTone::AccentSoft
            } else {
                ButtonTone::Neutral
            };
            draw_mini_button(
                &cr,
                w - pad - quad_w,
                y,
                quad_w,
                18.0,
                quad_lbl,
                quad_tone,
                &pal,
                hover,
                TradeButtonAction::ToggleQuadStash {
                    tab_name: deal.stash_tab.clone(),
                    col: gx,
                    row: gy,
                },
                hits,
            )?;

            let tab_raw = deal.stash_tab.clone().unwrap_or_default();
            let pos_lbl = if tab_raw.trim().is_empty() {
                format!("Locate Stash ({gx}, {gy})")
            } else {
                format!("Locate \"{}\" ({gx}, {gy})", truncate_chars(tab_raw.trim(), 18))
            };
            let max_pos_w = (cw - quad_w - 6.0).max(96.0);
            let pos_w = measure_pill_width(&cr, &pos_lbl, "Cantarell Bold 8.0").clamp(96.0, max_pos_w);
            draw_mini_button(
                &cr,
                pad,
                y,
                pos_w,
                18.0,
                &pos_lbl,
                ButtonTone::WarnSoft,
                &pal,
                hover,
                TradeButtonAction::HighlightStashCell {
                    tab_name: tab_raw,
                    col: gx,
                    row: gy,
                },
                hits,
            )?;
            y += 22.0;
        }
    }

    // ── Formatted Scrollable Trade Chat History Area (expands cleanly when window is resized!) ──
    let reserved_below = 6.0 + 23.0 + 6.0 + 23.0 + 10.0;
    let avail_view_h = (height as f64 - y - CHAT_SECTION_HEADER_H - reserved_below).max(60.0);
    let (chat_view_h, total_content_h, has_scrollbar) =
        measure_chat_layout_for_view(&cr, deal, cw, avail_view_h);
    let box_h = CHAT_SECTION_HEADER_H + chat_view_h;
    let chat_bg = if pal.is_dark() { pal.bg } else { pal.surface_subtle };
    draw_card_surface(&cr, pad, y, cw, box_h, chat_bg, pal.line, 2.5)?;
    draw_section_header(&cr, pad, y, cw, CHAT_SECTION_HEADER_H, &pal)?;

    let msg_count = deal.messages.len();
    draw_text_ellipsized(
        &cr,
        pad + 7.0,
        y + 3.0,
        cw * 0.56,
        "CHAT HISTORY",
        "Cantarell Bold 7.3",
        pal.ink_2,
    );
    let meta_lbl = if has_scrollbar {
        format!("Scroll ↕ · {msg_count} msgs")
    } else if msg_count == 1 {
        "1 message".to_string()
    } else {
        format!("{msg_count} messages")
    };
    let meta_lay = pangocairo::functions::create_layout(&cr);
    meta_lay.set_font_description(Some(&cached_font("JetBrains Mono 7.0")));
    meta_lay.set_text(&meta_lbl);
    let (mtw, _) = meta_lay.pixel_size();
    cr.move_to(pad + cw - mtw as f64 - 7.0, y + 3.5);
    cr.set_source_rgba(pal.ink_3.0, pal.ink_3.1, pal.ink_3.2, 1.0);
    pangocairo::functions::show_layout(&cr, &meta_lay);

    let vp_x = pad + 1.0;
    let vp_y = y + CHAT_SECTION_HEADER_H + 1.0;
    let vp_w = cw - 2.0;
    let vp_h = (chat_view_h - 2.0).max(24.0);
    let max_scroll = (total_content_h - vp_h).max(0.0);
    *out_max_scroll = max_scroll;
    let eff_scroll = scroll_from_bottom.clamp(0.0, max_scroll);

    let card_x = pad + 6.0;
    let card_w = cw - 12.0 - if has_scrollbar { CHAT_SCROLLBAR_W } else { 0.0 };

    cr.save()?;
    cr.rectangle(vp_x, vp_y, vp_w, vp_h);
    cr.clip();

    if deal.messages.is_empty() {
        draw_text_ellipsized(
            &cr,
            card_x + 4.0,
            vp_y + 10.0,
            card_w - 8.0,
            "Waiting for trade messages...",
            "Cantarell 8.2",
            pal.ink_3,
        );
    } else {
        let mut cy = if total_content_h <= vp_h {
            vp_y + 6.0
        } else {
            vp_y + 6.0 - (max_scroll - eff_scroll)
        };
        for m in &deal.messages {
            let mh = measure_single_message_height(&cr, m, card_w);
            if cy + mh >= vp_y - 4.0 && cy <= vp_y + vp_h + 4.0 {
                draw_formatted_chat_message(&cr, m, &deal.player, card_x, cy, card_w, mh, &pal)?;
            }
            cy += mh + 5.0;
        }
    }
    cr.restore()?;

    // Subtle slim scrollbar track + thumb when chat history exceeds viewport
    if has_scrollbar && max_scroll > 0.5 {
        let track_x = pad + cw - CHAT_SCROLLBAR_W - 1.5;
        let track_y = vp_y + 4.0;
        let track_h = (vp_h - 8.0).max(20.0);
        rounded_rect(&cr, track_x, track_y, 3.5, track_h, 1.8);
        cr.set_source_rgba(pal.line.0, pal.line.1, pal.line.2, 0.55);
        cr.fill()?;

        let ratio = (vp_h / total_content_h).clamp(0.14, 0.92);
        let thumb_h = (track_h * ratio).max(18.0);
        let frac_from_top = 1.0 - (eff_scroll / max_scroll).clamp(0.0, 1.0);
        let thumb_y = track_y + (track_h - thumb_h) * frac_from_top;
        rounded_rect(&cr, track_x, thumb_y, 3.5, thumb_h, 1.8);
        let thumb_col = if pal.is_dark() { pal.line_hover } else { pal.ink_3 };
        cr.set_source_rgba(thumb_col.0, thumb_col.1, thumb_col.2, 0.92);
        cr.fill()?;

        // Floating `↓ Latest` jump button whenever user scrolled up to read older history
        if eff_scroll > 6.0 {
            let jw = 56.0;
            let jh = 17.0;
            let jx = pad + cw - CHAT_SCROLLBAR_W - jw - 6.0;
            let jy = vp_y + vp_h - jh - 4.0;
            draw_mini_button(
                &cr,
                jx,
                jy,
                jw,
                jh,
                "↓ Latest",
                ButtonTone::Primary,
                &pal,
                hover,
                TradeButtonAction::ScrollToBottom,
                hits,
            )?;
        }
    }

    y += box_h + 6.0;

    // ── Built-In Direct Reply Input Bar (sends via native PoE2 chat on Enter!) ──
    let send_w = 46.0;
    let inp_w = cw - send_w - 5.0;
    let inp_h = 23.0;
    let inp_fill = pal.surface;
    let inp_bd = if reply_focused {
        if pal.is_dark() { pal.accent_strong } else { pal.accent }
    } else {
        pal.line_2
    };
    rounded_rect(&cr, pad, y, inp_w, inp_h, 2.5);
    cr.set_source_rgba(inp_fill.0, inp_fill.1, inp_fill.2, 1.0);
    cr.fill_preserve()?;
    cr.set_source_rgba(inp_bd.0, inp_bd.1, inp_bd.2, 1.0);
    cr.set_line_width(if reply_focused { 1.3 } else { 1.0 });
    cr.stroke()?;

    // Reactive text box: clear placeholder completely when focused & draw real blinking caret!
    let text_x = pad + 7.0;
    let text_max_w = inp_w - 14.0;
    if reply_focused {
        let mut caret_x = text_x;
        if !reply_draft.is_empty() {
            let lay = pangocairo::functions::create_layout(&cr);
            lay.set_font_description(Some(&cached_font("Cantarell 8.2")));
            lay.set_width((text_max_w * pango::SCALE as f64) as i32);
            lay.set_ellipsize(pango::EllipsizeMode::Start);
            lay.set_height(-1);
            lay.set_text(reply_draft);
            let (tw, _) = lay.pixel_size();
            if reply_selected_all {
                let sw = (tw as f64 + 4.0).min(text_max_w);
                rounded_rect(&cr, text_x - 2.0, y + 3.5, sw, inp_h - 7.0, 2.0);
                cr.set_source_rgba(
                    pal.accent.0,
                    pal.accent.1,
                    pal.accent.2,
                    if pal.is_dark() { 0.45 } else { 0.26 },
                );
                cr.fill()?;
            }
            cr.move_to(text_x, y + 4.5);
            cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, 1.0);
            pangocairo::functions::show_layout(&cr, &lay);
            caret_x = (text_x + tw as f64 + 1.5).min(pad + inp_w - 6.0);
        }
        if cursor_visible && !reply_selected_all {
            cr.set_source_rgba(pal.accent_strong.0, pal.accent_strong.1, pal.accent_strong.2, 1.0);
            cr.set_line_width(1.5);
            cr.move_to(caret_x, y + 4.5);
            cr.line_to(caret_x, y + inp_h - 4.5);
            cr.stroke()?;
        }
    } else {
        let shown = if reply_draft.is_empty() {
            format!("Reply to {}...", truncate_chars(&deal.player, 14))
        } else {
            reply_draft.to_string()
        };
        draw_text_ellipsized(
            &cr,
            text_x,
            y + 4.5,
            text_max_w,
            &shown,
            "Cantarell 8.2",
            if reply_draft.is_empty() {
                pal.ink_3
            } else {
                pal.ink
            },
        );
    }
    hits.push(HitRect {
        x: pad,
        y,
        w: inp_w,
        h: inp_h,
        action: TradeButtonAction::FocusReplyInput,
    });

    draw_mini_button(
        &cr,
        pad + inp_w + 5.0,
        y,
        send_w,
        inp_h,
        "Send",
        ButtonTone::Primary,
        &pal,
        hover,
        TradeButtonAction::SendReply,
        hits,
    )?;
    y += inp_h + 6.0;

    // ── Compact Bottom 1-Click Legal Action Bar (Strictly 1 Server Action Per Click!) ──
    let btn_h = 23.0;
    let resolved_btns = resolve_deal_action_buttons(deal);
    let n_btns = resolved_btns.len().max(1);
    let gap = if n_btns >= 6 { 3.5 } else { 4.0 };
    let bw = (cw - gap * (n_btns as f64 - 1.0)) / n_btns as f64;
    let mut bx = pad;
    for btn in resolved_btns {
        let act = match btn.chat_text {
            Some(text) => TradeButtonAction::ChatAction {
                text,
                send: true,
                mark_invited: btn.mark_invited,
                mark_thanked: btn.mark_thanked,
                auto_dismiss: btn.auto_dismiss,
            },
            None => TradeButtonAction::DismissDeal,
        };
        draw_mini_button(
            &cr,
            bx,
            y,
            bw,
            btn_h,
            &btn.label,
            btn.tone,
            &pal,
            hover,
            act,
            hits,
        )?;
        bx += bw + gap;
    }

    // Subtle crisp bottom-right resize grip on the expanded Trade Chat window
    let grip_hov = hover.0 >= width as f64 - 16.0 && hover.1 >= height as f64 - 16.0;
    let gcol = if grip_hov { pal.accent_strong } else { pal.line_hover };
    cr.set_source_rgba(gcol.0, gcol.1, gcol.2, if grip_hov { 0.96 } else { 0.65 });
    cr.set_line_width(1.1);
    for step in [4.0f64, 7.5, 11.0] {
        cr.move_to(width as f64 - step, height as f64 - 2.5);
        cr.line_to(width as f64 - 2.5, height as f64 - step);
    }
    cr.stroke()?;

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_formatted_chat_message(
    cr: &CairoCtx,
    msg: &DealMessage,
    other_player: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    pal: &ThemePalette,
) -> Result<()> {
    match msg.kind {
        MessageKind::Outgoing | MessageKind::Incoming => {
            let is_me = msg.kind == MessageKind::Outgoing;
            let (fill, bd, stripe, sender_col) = if pal.is_dark() {
                if is_me {
                    (
                        (0.052, 0.080, 0.125),
                        (0.135, 0.215, 0.340),
                        (0.420, 0.660, 0.980),
                        (0.560, 0.765, 1.000),
                    )
                } else {
                    // Warm PoE2 Trade Orange incoming message styling
                    (
                        (0.112, 0.072, 0.032),
                        (0.360, 0.205, 0.072),
                        (0.970, 0.565, 0.155),
                        (0.995, 0.655, 0.255),
                    )
                }
            } else if is_me {
                (pal.accent_soft, pal.accent_line, pal.accent, pal.accent)
            } else {
                (
                    (1.000, 0.960, 0.910),
                    (0.920, 0.720, 0.500),
                    (0.860, 0.430, 0.045),
                    (0.760, 0.340, 0.020),
                )
            };

            // Message card background & thin crisp border
            rounded_rect(cr, x, y, w, h, 2.5);
            cr.set_source_rgba(fill.0, fill.1, fill.2, 0.99);
            cr.fill_preserve()?;
            cr.set_source_rgba(bd.0, bd.1, bd.2, 0.95);
            cr.set_line_width(0.95);
            cr.stroke()?;

            // Left vertical sender color accent bar
            cr.rectangle(x + 0.5, y + 1.0, 2.5, (h - 2.0).max(4.0));
            cr.set_source_rgba(stripe.0, stripe.1, stripe.2, 0.98);
            cr.fill()?;

            // Right-aligned monospace timestamp (`HH:MM`)
            let ts_lay = pangocairo::functions::create_layout(cr);
            ts_lay.set_font_description(Some(&cached_font("JetBrains Mono 7.0")));
            ts_lay.set_text(&msg.timestamp);
            let (ts_w, _) = ts_lay.pixel_size();
            let ts_x = x + w - 7.0 - ts_w as f64;
            cr.move_to(ts_x, y + 4.5);
            cr.set_source_rgba(pal.ink_3.0, pal.ink_3.1, pal.ink_3.2, 1.0);
            pangocairo::functions::show_layout(cr, &ts_lay);

            // Left-aligned bold sender name (`You` or actual player IGN)
            let sender = if is_me { "You" } else { other_player };
            let sender_max_w = (ts_x - (x + 9.0) - 6.0).max(40.0);
            draw_text_ellipsized(
                cr,
                x + 9.0,
                y + 3.5,
                sender_max_w,
                sender,
                "Cantarell Bold 7.8",
                sender_col,
            );

            // Full word-wrapped chat message body (zero truncation!)
            let body_lay = pangocairo::functions::create_layout(cr);
            body_lay.set_font_description(Some(&cached_font("Cantarell 8.3")));
            body_lay.set_width(((w - 16.0).max(24.0) * pango::SCALE as f64) as i32);
            body_lay.set_wrap(WrapMode::WordChar);
            body_lay.set_text(&msg.text);
            cr.move_to(x + 9.0, y + 17.5);
            cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, 1.0);
            pangocairo::functions::show_layout(cr, &body_lay);
        }
        MessageKind::PartyEvent | MessageKind::FriendEvent => {
            let is_party = msg.kind == MessageKind::PartyEvent;
            let (fill, bd, stripe, txt_col) = if is_party {
                if pal.is_dark() {
                    (
                        (0.19, 0.11, 0.34),
                        (0.68, 0.48, 0.96),
                        (0.80, 0.60, 1.00),
                        (0.95, 0.90, 1.00),
                    )
                } else {
                    (
                        (0.94, 0.90, 1.00),
                        (0.56, 0.34, 0.90),
                        (0.48, 0.24, 0.85),
                        (0.24, 0.10, 0.50),
                    )
                }
            } else if pal.is_dark() {
                (
                    (0.05, 0.20, 0.26),
                    (0.24, 0.82, 0.94),
                    (0.32, 0.90, 1.00),
                    (0.88, 0.99, 1.00),
                )
            } else {
                (
                    (0.88, 0.97, 0.99),
                    (0.08, 0.58, 0.70),
                    (0.04, 0.54, 0.66),
                    (0.04, 0.26, 0.34),
                )
            };

            rounded_rect(cr, x, y, w, h, 2.5);
            cr.set_source_rgba(fill.0, fill.1, fill.2, 0.99);
            cr.fill_preserve()?;
            cr.set_source_rgba(bd.0, bd.1, bd.2, 0.96);
            cr.set_line_width(1.0);
            cr.stroke()?;

            cr.rectangle(x + 0.5, y + 1.0, 2.8, (h - 2.0).max(4.0));
            cr.set_source_rgba(stripe.0, stripe.1, stripe.2, 1.0);
            cr.fill()?;

            let txt = format!("★ {} · {}", msg.timestamp, msg.text);
            let lay = pangocairo::functions::create_layout(cr);
            lay.set_font_description(Some(&cached_font("Cantarell Bold 7.8")));
            lay.set_width(((w - 16.0).max(24.0) * pango::SCALE as f64) as i32);
            lay.set_wrap(WrapMode::WordChar);
            lay.set_text(&txt);
            cr.move_to(x + 9.0, y + 5.0);
            cr.set_source_rgba(txt_col.0, txt_col.1, txt_col.2, 1.0);
            pangocairo::functions::show_layout(cr, &lay);
        }
        MessageKind::System => {
            let is_positive =
                msg.text.contains("joined") || msg.text.to_lowercase().contains("accepted");
            let col = if is_positive { pal.good } else { pal.ink_3 };
            let label = format!("{} · {}", msg.timestamp, msg.text);
            let lay = pangocairo::functions::create_layout(cr);
            lay.set_font_description(Some(&cached_font("Cantarell Bold 7.4")));
            lay.set_text(&label);
            let (tw, th) = lay.pixel_size();
            let tw_f = tw as f64;
            let cx = x + ((w - tw_f) / 2.0).max(4.0);
            let cy = y + ((h - th as f64) / 2.0).max(1.0);
            let line_y = y + h / 2.0;

            // Subtle flanking horizontal hairlines
            if cx - x > 14.0 {
                cr.set_source_rgba(pal.line.0, pal.line.1, pal.line.2, 0.75);
                cr.set_line_width(0.8);
                cr.move_to(x + 4.0, line_y);
                cr.line_to(cx - 6.0, line_y);
                cr.move_to(cx + tw_f + 6.0, line_y);
                cr.line_to(x + w - 4.0, line_y);
                cr.stroke()?;
            }

            cr.move_to(cx, cy);
            cr.set_source_rgba(col.0, col.1, col.2, 0.96);
            pangocairo::functions::show_layout(cr, &lay);
        }
        MessageKind::SystemError => {
            rounded_rect(cr, x, y, w, h, 2.5);
            cr.set_source_rgba(pal.bad_soft.0, pal.bad_soft.1, pal.bad_soft.2, 0.98);
            cr.fill_preserve()?;
            cr.set_source_rgba(pal.bad_line.0, pal.bad_line.1, pal.bad_line.2, 0.96);
            cr.set_line_width(0.95);
            cr.stroke()?;

            cr.rectangle(x + 0.5, y + 1.0, 2.5, (h - 2.0).max(4.0));
            cr.set_source_rgba(pal.bad.0, pal.bad.1, pal.bad.2, 0.98);
            cr.fill()?;

            let txt = format!("⚠ {} · {}", msg.timestamp, msg.text);
            let lay = pangocairo::functions::create_layout(cr);
            lay.set_font_description(Some(&cached_font("Cantarell Bold 7.8")));
            lay.set_width(((w - 16.0).max(24.0) * pango::SCALE as f64) as i32);
            lay.set_wrap(WrapMode::WordChar);
            lay.set_text(&txt);
            cr.move_to(x + 9.0, y + 5.0);
            cr.set_source_rgba(pal.bad.0, pal.bad.1, pal.bad.2, 1.0);
            pangocairo::functions::show_layout(cr, &lay);
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_mini_button(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    label: &str,
    tone: ButtonTone,
    pal: &ThemePalette,
    hover: (f64, f64),
    action: TradeButtonAction,
    hits: &mut Vec<HitRect>,
) -> Result<()> {
    let is_hover = hover.0 >= x && hover.0 <= x + w && hover.1 >= y && hover.1 <= y + h;
    let (fill, bd, txt) = pal.button_colors(tone, is_hover);

    rounded_rect(cr, x, y, w, h, 2.5);
    cr.set_source_rgba(fill.0, fill.1, fill.2, 0.99);
    cr.fill_preserve()?;
    cr.set_source_rgba(bd.0, bd.1, bd.2, 0.98);
    cr.set_line_width(if is_hover { 1.15 } else { 0.95 });
    cr.stroke()?;

    let lay = pangocairo::functions::create_layout(cr);
    lay.set_font_description(Some(&cached_font("Cantarell Bold 8.0")));
    lay.set_text(label);
    let (tw, th) = lay.pixel_size();
    let tx = x + ((w - tw as f64) / 2.0).max(2.0);
    let ty = y + ((h - th as f64) / 2.0).max(1.0);
    cr.move_to(tx, ty);
    cr.set_source_rgba(txt.0, txt.1, txt.2, 1.0);
    pangocairo::functions::show_layout(cr, &lay);

    hits.push(HitRect { x, y, w, h, action });
    Ok(())
}

fn measure_pill_width(cr: &CairoCtx, label: &str, font: &str) -> f64 {
    let lay = pangocairo::functions::create_layout(cr);
    lay.set_font_description(Some(&cached_font(font)));
    lay.set_text(label);
    let (tw, _) = lay.pixel_size();
    tw as f64 + 12.0
}

#[allow(clippy::too_many_arguments)]
fn draw_pill(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    h: f64,
    label: &str,
    bg: Rgb,
    border: Rgb,
    txt: Rgb,
) -> Result<f64> {
    let w = measure_pill_width(cr, label, "Cantarell Bold 7.4");
    draw_pill_fixed(cr, x, y, w, h, label, bg, border, txt, "Cantarell Bold 7.4")?;
    Ok(w)
}

#[allow(clippy::too_many_arguments)]
fn draw_pill_fixed(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    label: &str,
    bg: Rgb,
    border: Rgb,
    txt: Rgb,
    font: &str,
) -> Result<()> {
    rounded_rect(cr, x, y, w, h, 2.5);
    cr.set_source_rgba(bg.0, bg.1, bg.2, 0.98);
    cr.fill_preserve()?;
    cr.set_source_rgba(border.0, border.1, border.2, 0.95);
    cr.set_line_width(0.95);
    cr.stroke()?;

    let lay = pangocairo::functions::create_layout(cr);
    lay.set_font_description(Some(&cached_font(font)));
    lay.set_text(label);
    let (tw, th) = lay.pixel_size();
    cr.move_to(
        x + ((w - tw as f64) / 2.0).max(2.0),
        y + ((h - th as f64) / 2.0).max(1.0),
    );
    cr.set_source_rgba(txt.0, txt.1, txt.2, 1.0);
    pangocairo::functions::show_layout(cr, &lay);
    Ok(())
}

fn draw_text_ellipsized(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    max_w: f64,
    text: &str,
    font: &str,
    rgb: (f64, f64, f64),
) {
    let lay = pangocairo::functions::create_layout(cr);
    lay.set_font_description(Some(&cached_font(font)));
    lay.set_width((max_w.max(20.0) * pango::SCALE as f64) as i32);
    lay.set_wrap(WrapMode::WordChar);
    lay.set_ellipsize(pango::EllipsizeMode::End);
    lay.set_height(-1);
    lay.set_text(text);
    cr.move_to(x, y);
    cr.set_source_rgba(rgb.0, rgb.1, rgb.2, 1.0);
    pangocairo::functions::show_layout(cr, &lay);
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

#[cfg(target_os = "linux")]
fn build_x11_keymap(conn: &RustConnection) -> HashMap<u8, (u32, u32)> {
    let mut map = HashMap::new();
    let min_kc = conn.setup().min_keycode;
    let max_kc = conn.setup().max_keycode;
    let count = max_kc.saturating_sub(min_kc).saturating_add(1);
    if let Ok(cookie) = conn.get_keyboard_mapping(min_kc, count) {
        if let Ok(reply) = cookie.reply() {
            let per = reply.keysyms_per_keycode as usize;
            if per > 0 {
                for offset in 0..(count as usize) {
                    let kc = min_kc.wrapping_add(offset as u8);
                    let row = &reply.keysyms
                        [offset * per..((offset + 1) * per).min(reply.keysyms.len())];
                    let plain = row.first().copied().unwrap_or(0);
                    let shifted = row.get(1).copied().unwrap_or(0);
                    map.insert(kc, (plain, shifted));
                }
            }
        }
    }
    map
}

#[cfg(target_os = "linux")]
fn find_argb32_visual(screen: &x11rb::protocol::xproto::Screen) -> Option<Visualid> {
    for depth in &screen.allowed_depths {
        if depth.depth == 32 {
            for vis in &depth.visuals {
                if vis.class == VisualClass::TRUE_COLOR {
                    return Some(vis.visual_id);
                }
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
mod windows_trade_overlay {
    use super::*;
    use crate::win32_overlay::{
        current_thread_id, drain_win32_events, focus_hwnd, pump_messages, screen_size,
        wait_for_messages, wake_thread, Win32Event, Win32InputMode, Win32LayeredWindow,
    };

    pub struct TradeOverlayHandle {
        tx: mpsc::Sender<TradeOverlayCommand>,
        thread_id: u32,
        join: Option<thread::JoinHandle<()>>,
    }

    impl TradeOverlayHandle {
        pub fn spawn(
            game_window_title: String,
            opacity: f64,
            enabled: bool,
            dark_mode: bool,
            accent: crate::theme::ThemeAccent,
            effect_tx: mpsc::Sender<TradeOverlayEffect>,
        ) -> Result<Self> {
            Self::spawn_with_extras(
                game_window_title,
                opacity,
                enabled,
                dark_mode,
                accent,
                effect_tx,
                None,
            )
        }

        #[allow(dead_code)]
        pub fn spawn_with_extras(
            game_window_title: String,
            opacity: f64,
            enabled: bool,
            dark_mode: bool,
            accent: crate::theme::ThemeAccent,
            effect_tx: mpsc::Sender<TradeOverlayEffect>,
            extra_eff_tx: Option<mpsc::Sender<TradeOverlayExtraEffect>>,
        ) -> Result<Self> {
            let (tx, rx) = mpsc::channel::<TradeOverlayCommand>();
            let (ready_tx, ready_rx) = mpsc::channel::<Result<u32>>();
            let join = thread::Builder::new()
                .name("exalted-ui-win-trade-alerts".to_string())
                .spawn(move || {
                    let tid = current_thread_id();
                    let mut rt = Win32TradeRuntime {
                        game_window_title,
                        opacity,
                        enabled,
                        dark_mode,
                        accent,
                        effect_tx,
                        extra_eff_tx,
                        book: TradeDealBook::new_with_persisted_history(),
                        overlay_state: TradeOverlayState::load_persisted(),
                        windows: HashMap::new(),
                        anchor: None,
                    };
                    let _ = ready_tx.send(Ok(tid));
                    rt.run_loop(rx);
                })
                .context("failed spawning Windows trade alerts thread")?;
            let thread_id = ready_rx
                .recv_timeout(Duration::from_secs(3))
                .map_err(|_| anyhow!("Windows trade alerts init timed out"))??;
            Ok(Self {
                tx,
                thread_id,
                join: Some(join),
            })
        }

        pub fn send(&self, cmd: TradeOverlayCommand) {
            let _ = self.tx.send(cmd);
            wake_thread(self.thread_id);
        }

        pub fn shutdown(mut self) {
            let _ = self.tx.send(TradeOverlayCommand::Shutdown);
            wake_thread(self.thread_id);
            if let Some(j) = self.join.take() {
                let _ = j.join();
            }
        }
    }

    struct Win32DealWindow {
        win: Win32LayeredWindow,
        custom_pos: Option<(i32, i32)>,
        min_pos: Option<(i32, i32)>,
        custom_size: Option<(i32, i32)>,
        reply_draft: String,
        reply_focused: bool,
        reply_selected_all: bool,
        cursor_visible: bool,
        last_cursor_blink: Instant,
        scroll_from_bottom: f64,
        last_max_scroll: f64,
        dragging: bool,
        drag_offset: (i32, i32),
        min_drag: Option<(i32, i32, i32, i32, bool)>,
        resize_drag: Option<(u8, i32, i32, i32, i32)>,
        last_resize_paint: Instant,
        last_header_click: Option<Instant>,
        hover_pos: (f64, f64),
        hitboxes: Vec<HitRect>,
        cached_surface: Option<(i32, i32, ImageSurface)>,
    }

    struct Win32TradeRuntime {
        game_window_title: String,
        opacity: f64,
        enabled: bool,
        dark_mode: bool,
        accent: crate::theme::ThemeAccent,
        effect_tx: mpsc::Sender<TradeOverlayEffect>,
        extra_eff_tx: Option<mpsc::Sender<TradeOverlayExtraEffect>>,
        book: TradeDealBook,
        overlay_state: TradeOverlayState,
        windows: HashMap<u64, Win32DealWindow>,
        anchor: Option<GameWindowInfo>,
    }

    impl Win32TradeRuntime {
        fn emit_extra_effect(&self, eff: TradeOverlayExtraEffect) {
            if let Some(ref tx) = self.extra_eff_tx {
                let _ = tx.send(eff);
            }
        }

        fn hide_all(&mut self) {
            self.windows.clear();
        }

        fn deal_id_for_hwnd(&self, hwnd: isize) -> Option<u64> {
            self.windows
                .iter()
                .find_map(|(&id, dw)| if dw.win.hwnd_id() == hwnd { Some(id) } else { None })
        }

        fn focus_game_window(&self) {
            if let Ok(Some(gw)) = find_game_window_win32(&self.game_window_title) {
                focus_hwnd(gw.window);
            }
        }

        fn compute_position_for(
            &self,
            deal: &TradeDeal,
            dw: &Win32DealWindow,
            w: i32,
            h: i32,
            stack_pos: Option<(i32, i32)>,
            exp_stack_idx: usize,
        ) -> (i32, i32) {
            let (sw, sh) = screen_size();
            if deal.watch_hit.is_some() || deal.minimized {
                if let Some((mx, my)) = dw.min_pos {
                    return (mx.clamp(8, (sw - w - 8).max(8)), my.clamp(8, (sh - h - 8).max(8)));
                }
                if let Some((sx, sy)) = stack_pos {
                    return (sx, sy);
                }
                return compute_minimized_stack_pos(self.anchor, sw, sh, w, h, 0);
            }
            if let Some((cx, cy)) = dw.custom_pos {
                return (cx.clamp(8, (sw - w - 8).max(8)), cy.clamp(8, (sh - h - 8).max(8)));
            }
            let cx_off = (exp_stack_idx as i32) * 26;
            let cy_off = (exp_stack_idx as i32) * 30;
            if let Some(a) = self.anchor {
                let min_x = a.x as i32 + 12;
                let max_x = (a.x as i32 + a.width as i32 - w - 12).max(min_x);
                let min_y = a.y as i32 + 12;
                let max_y = (a.y as i32 + a.height as i32 - h - 12).max(min_y);
                let x = (a.x as i32 + a.width as i32 - w - 20 - cx_off).clamp(min_x, max_x);
                let y = (a.y as i32 + a.height as i32 - h - 98 - cy_off).clamp(min_y, max_y);
                (x, y)
            } else {
                ((sw - w - 22 - cx_off).max(8), (sh - h - 104 - cy_off).max(8))
            }
        }

        fn sync_and_redraw_all(&mut self) {
            let active_ids: Vec<u64> = self
                .book
                .deals
                .iter()
                .filter(|d| self.enabled || d.watch_hit.is_some())
                .map(|d| d.id)
                .collect();
            if active_ids.is_empty() {
                self.hide_all();
                return;
            }
            self.windows.retain(|id, _| active_ids.contains(id));
            for &id in &active_ids {
                if let std::collections::hash_map::Entry::Vacant(slot) = self.windows.entry(id) {
                    if let Ok(win) =
                        Win32LayeredWindow::create(DIALOG_W, 200, Win32InputMode::FullWindow)
                    {
                        slot.insert(Win32DealWindow {
                            win,
                            custom_pos: None,
                            min_pos: None,
                            custom_size: None,
                            reply_draft: String::new(),
                            reply_focused: false,
                            reply_selected_all: false,
                            cursor_visible: true,
                            last_cursor_blink: Instant::now(),
                            scroll_from_bottom: 0.0,
                            last_max_scroll: 0.0,
                            dragging: false,
                            drag_offset: (0, 0),
                            min_drag: None,
                            resize_drag: None,
                            last_resize_paint: Instant::now(),
                            last_header_click: None,
                            hover_pos: (-1.0, -1.0),
                            hitboxes: Vec::new(),
                            cached_surface: None,
                        });
                    }
                }
            }
            let (sw, sh) = screen_size();
            let mut stack_items: Vec<(u64, i32, i32)> = Vec::new();
            let mut exp_idx = 0usize;
            let mut exp_slots: HashMap<u64, usize> = HashMap::new();
            for d in self
                .book
                .deals
                .iter()
                .filter(|d| self.enabled || d.watch_hit.is_some())
            {
                if d.watch_hit.is_some() || d.minimized {
                    let has_custom =
                        self.windows.get(&d.id).and_then(|dw| dw.min_pos).is_some();
                    if !has_custom {
                        let (pw, ph) = measure_trade_window_size(d);
                        stack_items.push((d.id, pw, ph));
                    }
                } else {
                    let has_custom =
                        self.windows.get(&d.id).and_then(|dw| dw.custom_pos).is_some();
                    exp_slots.insert(d.id, exp_idx);
                    if !has_custom {
                        exp_idx += 1;
                    }
                }
            }
            let stack_positions = plan_bottom_right_stack(self.anchor, sw, sh, &stack_items);

            for deal_id in active_ids {
                let Some(deal) = self.book.deal_by_id(deal_id).cloned() else {
                    continue;
                };
                let Some(mut dw) = self.windows.remove(&deal_id) else {
                    continue;
                };
                let (desired_w, desired_h) = if deal.watch_hit.is_some() || deal.minimized {
                    measure_trade_window_size(&deal)
                } else if let Some((cw, ch)) = dw.custom_size {
                    (cw.clamp(310, 560), ch.clamp(210, 540))
                } else {
                    measure_trade_window_size(&deal)
                };
                let s_pos = stack_positions.get(&deal_id).copied();
                let e_slot = exp_slots.get(&deal_id).copied().unwrap_or(0);
                let (x, y) =
                    self.compute_position_for(&deal, &dw, desired_w, desired_h, s_pos, e_slot);
                let mut surface = match dw.cached_surface.take() {
                    Some((cw, ch, s)) if cw == desired_w && ch == desired_h => s,
                    _ => match ImageSurface::create(Format::ARgb32, desired_w, desired_h) {
                        Ok(s) => s,
                        Err(_) => {
                            self.windows.insert(deal_id, dw);
                            continue;
                        }
                    },
                };
                let mut hits = Vec::with_capacity(20);
                let mut max_scroll = 0.0f64;
                let is_quad = self
                    .overlay_state
                    .is_quad_for(deal.stash_tab.as_deref(), deal.stash_pos);
                if render_trade_surface_themed(
                    &surface,
                    &deal,
                    &dw.reply_draft,
                    dw.reply_focused,
                    dw.reply_selected_all,
                    dw.cursor_visible,
                    dw.scroll_from_bottom,
                    desired_w,
                    desired_h,
                    self.opacity,
                    self.dark_mode,
                    self.accent,
                    is_quad,
                    dw.hover_pos,
                    &mut hits,
                    &mut max_scroll,
                )
                .is_ok()
                {
                    dw.last_max_scroll = max_scroll;
                    if dw.scroll_from_bottom > max_scroll {
                        dw.scroll_from_bottom = max_scroll;
                    }
                    dw.hitboxes = hits;
                    surface.flush();
                    if let Ok(data) = surface.data() {
                        let _ = dw.win.blit_argb32(x, y, desired_w, desired_h, &data);
                    }
                }
                dw.cached_surface = Some((desired_w, desired_h, surface));
                self.windows.insert(deal_id, dw);
            }
        }

        fn send_reply_draft(&mut self, deal_id: u64) {
            let Some(player) = self.book.deal_by_id(deal_id).map(|d| d.player.clone()) else {
                return;
            };
            let msg = match self.windows.get_mut(&deal_id) {
                Some(dw) => {
                    let m = dw.reply_draft.trim().to_string();
                    dw.reply_draft.clear();
                    dw.reply_focused = false;
                    dw.reply_selected_all = false;
                    dw.scroll_from_bottom = 0.0;
                    m
                }
                None => return,
            };
            if msg.is_empty() {
                self.focus_game_window();
                self.sync_and_redraw_all();
                return;
            }
            self.book.record_local_reply_for(deal_id, msg.clone());
            self.sync_and_redraw_all();
            self.focus_game_window();
            let _ = self.effect_tx.send(TradeOverlayEffect::RunChatCommand {
                text: crate::clipboard::format_whisper_message(&player, &msg),
                send: true,
            });
        }

        fn handle_keypress(&mut self, deal_id: u64, keysym: u32, ctrl: bool) {
            let is_min = self
                .book
                .deal_by_id(deal_id)
                .map(|d| d.minimized)
                .unwrap_or(true);
            if is_min {
                return;
            }
            let focused = self
                .windows
                .get(&deal_id)
                .map(|dw| dw.reply_focused)
                .unwrap_or(false);
            if !focused {
                return;
            }
            if ctrl {
                let low = (keysym as u8).to_ascii_lowercase();
                if low == b'a' {
                    if let Some(dw) = self.windows.get_mut(&deal_id) {
                        dw.reply_selected_all = !dw.reply_draft.is_empty();
                        dw.cursor_visible = true;
                        dw.last_cursor_blink = Instant::now();
                    }
                    self.sync_and_redraw_all();
                }
                return;
            }
            if keysym == 0xff1b {
                if let Some(dw) = self.windows.get_mut(&deal_id) {
                    dw.reply_focused = false;
                    dw.reply_selected_all = false;
                }
                self.focus_game_window();
                self.sync_and_redraw_all();
            } else if matches!(keysym, 0xff50 | 0xff51 | 0xff53 | 0xff57) {
                if let Some(dw) = self.windows.get_mut(&deal_id) {
                    dw.reply_selected_all = false;
                    dw.cursor_visible = true;
                    dw.last_cursor_blink = Instant::now();
                }
                self.sync_and_redraw_all();
            } else if keysym == 0xff0d {
                self.send_reply_draft(deal_id);
            } else if keysym == 0xff08 || keysym == 0xffff {
                if let Some(dw) = self.windows.get_mut(&deal_id) {
                    if dw.reply_selected_all {
                        dw.reply_draft.clear();
                        dw.reply_selected_all = false;
                    } else if keysym == 0xff08 {
                        dw.reply_draft.pop();
                    }
                    dw.cursor_visible = true;
                    dw.last_cursor_blink = Instant::now();
                }
                self.sync_and_redraw_all();
            } else if (0x20..=0x7e).contains(&keysym) {
                if let Some(dw) = self.windows.get_mut(&deal_id) {
                    if dw.reply_selected_all {
                        dw.reply_draft.clear();
                        dw.reply_selected_all = false;
                    }
                    if dw.reply_draft.len() < 120 {
                        dw.reply_draft.push((keysym as u8) as char);
                        dw.cursor_visible = true;
                        dw.last_cursor_blink = Instant::now();
                    }
                }
                self.sync_and_redraw_all();
            }
        }

        fn handle_button_press(
            &mut self,
            deal_id: u64,
            px: f64,
            py: f64,
            root_x: i32,
            root_y: i32,
        ) {
            let Some((is_min, is_watch)) = self
                .book
                .deal_by_id(deal_id)
                .map(|d| (d.minimized, d.watch_hit.is_some()))
            else {
                return;
            };
            if is_watch {
                let clicked = self.windows.get(&deal_id).and_then(|dw| {
                    dw.hitboxes
                        .iter()
                        .rev()
                        .find(|h| h.contains(px, py))
                        .map(|h| h.action.clone())
                });
                if let Some(action) = clicked {
                    match action {
                        TradeButtonAction::DismissDeal => {
                            self.book.dismiss_by_id(deal_id);
                            self.windows.remove(&deal_id);
                            self.sync_and_redraw_all();
                        }
                        TradeButtonAction::TeleportWatchHideout {
                            hideout_token,
                            item_name,
                            seller,
                        } => {
                            self.focus_game_window();
                            self.emit_extra_effect(TradeOverlayExtraEffect::TeleportWatchHideout {
                                hideout_token,
                                item_name,
                                seller,
                            });
                        }
                        TradeButtonAction::ChatAction { text, send, .. } => {
                            self.focus_game_window();
                            let _ = self
                                .effect_tx
                                .send(TradeOverlayEffect::RunChatCommand { text, send });
                        }
                        _ => {}
                    }
                    return;
                }
                if let Some(dw) = self.windows.get_mut(&deal_id) {
                    dw.min_drag = Some((root_x, root_y, dw.win.x, dw.win.y, false));
                }
                return;
            }
            if is_min {
                let clicked_dismiss = self.windows.get(&deal_id).is_some_and(|dw| {
                    dw.hitboxes
                        .iter()
                        .rev()
                        .find(|h| px >= h.x && px <= h.x + h.w && py >= h.y && py <= h.y + h.h)
                        .is_some_and(|h| matches!(h.action, TradeButtonAction::DismissDeal))
                });
                if clicked_dismiss {
                    self.book.dismiss_by_id(deal_id);
                    self.sync_and_redraw_all();
                    return;
                }
                if let Some(dw) = self.windows.get_mut(&deal_id) {
                    dw.min_drag = Some((root_x, root_y, dw.win.x, dw.win.y, false));
                }
                return;
            }
            let had_unread = self
                .book
                .deal_by_id(deal_id)
                .is_some_and(|d| d.unread_count > 0);
            if had_unread {
                self.book.clear_unread_for(deal_id);
            }
            if let Some(dw) = self.windows.get_mut(&deal_id) {
                let wf = dw.win.w as f64;
                let hf = dw.win.h as f64;
                let in_corner = px >= wf - 16.0 && py >= hf - 16.0;
                let on_right = px >= wf - 6.0 && py > 26.0;
                let on_bottom = py >= hf - 6.0;
                if in_corner || on_right || on_bottom {
                    let edge = if in_corner { 3u8 } else if on_right { 1u8 } else { 2u8 };
                    dw.resize_drag = Some((edge, root_x, root_y, dw.win.w, dw.win.h));
                    if had_unread {
                        self.sync_and_redraw_all();
                    }
                    return;
                }
            }
            let clicked = self.windows.get(&deal_id).and_then(|dw| {
                dw.hitboxes
                    .iter()
                    .rev()
                    .find(|h| h.contains(px, py))
                    .map(|h| h.action.clone())
            });
            if let Some(action) = clicked {
                match action {
                    TradeButtonAction::ToggleMinimize => {
                        let next_min = !is_min;
                        self.book.set_minimized(deal_id, next_min);
                        if let Some(dw) = self.windows.get_mut(&deal_id) {
                            dw.reply_focused = false;
                        }
                        if next_min {
                            self.focus_game_window();
                        }
                        self.sync_and_redraw_all();
                    }
                    TradeButtonAction::DismissDeal => {
                        self.book.dismiss_by_id(deal_id);
                        self.windows.remove(&deal_id);
                        if !self.book.any_expanded() {
                            self.focus_game_window();
                        }
                        self.sync_and_redraw_all();
                    }
                    TradeButtonAction::FocusReplyInput => {
                        for (&oid, odw) in &mut self.windows {
                            if oid != deal_id {
                                odw.reply_focused = false;
                            }
                        }
                        if let Some(dw) = self.windows.get_mut(&deal_id) {
                            dw.reply_focused = true;
                            dw.cursor_visible = true;
                            dw.last_cursor_blink = Instant::now();
                            dw.win.grab_keyboard_focus();
                        }
                        self.book.clear_unread_for(deal_id);
                        self.book.last_active_id = Some(deal_id);
                        self.sync_and_redraw_all();
                    }
                    TradeButtonAction::SendReply => self.send_reply_draft(deal_id),
                    TradeButtonAction::ScrollToBottom => {
                        if let Some(dw) = self.windows.get_mut(&deal_id) {
                            dw.scroll_from_bottom = 0.0;
                        }
                        self.sync_and_redraw_all();
                    }
                    TradeButtonAction::StashSearch(q) => {
                        if let Some(dw) = self.windows.get_mut(&deal_id) {
                            dw.reply_focused = false;
                        }
                        self.focus_game_window();
                        let _ = self.effect_tx.send(TradeOverlayEffect::RunStashSearch(q));
                    }
                    TradeButtonAction::HighlightStashCell { tab_name, col, row } => {
                        if let Some(dw) = self.windows.get_mut(&deal_id) {
                            dw.reply_focused = false;
                        }
                        let tab_opt = (!tab_name.trim().is_empty()).then_some(tab_name.as_str());
                        let is_quad = self.overlay_state.is_quad_for(tab_opt, Some((col, row)));
                        self.focus_game_window();
                        self.emit_extra_effect(TradeOverlayExtraEffect::HighlightStashCell {
                            tab_name,
                            col,
                            row,
                            is_quad,
                        });
                    }
                    TradeButtonAction::ToggleQuadStash { tab_name, col, row } => {
                        if let Some(dw) = self.windows.get_mut(&deal_id) {
                            dw.reply_focused = false;
                        }
                        let is_quad = self
                            .overlay_state
                            .toggle_quad_for(tab_name.as_deref(), Some((col, row)));
                        self.overlay_state.save_persisted();
                        self.sync_and_redraw_all();
                        self.emit_extra_effect(TradeOverlayExtraEffect::HighlightStashCell {
                            tab_name: tab_name.unwrap_or_default(),
                            col,
                            row,
                            is_quad,
                        });
                    }
                    TradeButtonAction::TeleportWatchHideout {
                        hideout_token,
                        item_name,
                        seller,
                    } => {
                        self.focus_game_window();
                        self.emit_extra_effect(TradeOverlayExtraEffect::TeleportWatchHideout {
                            hideout_token,
                            item_name,
                            seller,
                        });
                    }
                    TradeButtonAction::ChatAction {
                        text,
                        send,
                        mark_invited,
                        mark_thanked,
                        auto_dismiss,
                    } => {
                        if let Some(dw) = self.windows.get_mut(&deal_id) {
                            dw.reply_focused = false;
                        }
                        if mark_invited {
                            self.book.mark_invited_for(deal_id);
                        }
                        if mark_thanked {
                            self.book.mark_thanked_for(deal_id);
                        }
                        if send && text.trim_start().starts_with('@') {
                            let body = strip_whisper_target_prefix(&text);
                            if !body.is_empty() {
                                self.book.record_local_reply_for(deal_id, body);
                                if let Some(dw) = self.windows.get_mut(&deal_id) {
                                    dw.scroll_from_bottom = 0.0;
                                }
                            }
                        }
                        if auto_dismiss {
                            self.book.dismiss_by_id(deal_id);
                            self.windows.remove(&deal_id);
                        }
                        self.sync_and_redraw_all();
                        self.focus_game_window();
                        if !text.is_empty() {
                            let _ = self
                                .effect_tx
                                .send(TradeOverlayEffect::RunChatCommand { text, send });
                        }
                    }
                }
                return;
            }
            if (0.0..=26.0).contains(&py) {
                let mut reset = false;
                if let Some(dw) = self.windows.get_mut(&deal_id) {
                    let is_double = dw
                        .last_header_click
                        .map(|t| t.elapsed() < Duration::from_millis(340))
                        .unwrap_or(false);
                    if is_double {
                        dw.custom_pos = None;
                        dw.custom_size = None;
                        dw.last_header_click = None;
                        dw.dragging = false;
                        reset = true;
                    } else {
                        dw.last_header_click = Some(Instant::now());
                        dw.dragging = true;
                        dw.drag_offset = (root_x - dw.win.x, root_y - dw.win.y);
                        dw.win.raise();
                    }
                }
                if reset {
                    self.sync_and_redraw_all();
                }
            } else if let Some(dw) = self.windows.get_mut(&deal_id) {
                if dw.reply_focused {
                    dw.reply_focused = false;
                    self.focus_game_window();
                    self.sync_and_redraw_all();
                }
            }
        }

        fn run_loop(&mut self, rx: mpsc::Receiver<TradeOverlayCommand>) {
            let mut last_tick = Instant::now();
            loop {
                let mut need_redraw = false;
                let mut quit = false;
                while let Ok(cmd) = rx.try_recv() {
                    match cmd {
                        TradeOverlayCommand::Shutdown => {
                            quit = true;
                            break;
                        }
                        TradeOverlayCommand::SetEnabled(en) => {
                            self.enabled = en;
                            need_redraw = true;
                        }
                        TradeOverlayCommand::SetTheme { dark, accent } => {
                            if self.dark_mode != dark || self.accent != accent {
                                self.dark_mode = dark;
                                self.accent = accent;
                                if !self.windows.is_empty() {
                                    need_redraw = true;
                                }
                            }
                        }
                        TradeOverlayCommand::SeedHistory { lines } => {
                            self.book.ingest_dormant_history(&lines);
                        }
                        TradeOverlayCommand::SetQuickMacros { selling, buying } => {
                            self.book.set_quick_macros(Some(selling), Some(buying));
                            if !self.windows.is_empty() {
                                need_redraw = true;
                            }
                        }
                        TradeOverlayCommand::SetDivineToExalted(rate) => {
                            self.book.set_divine_to_exalted(rate);
                            if !self.windows.is_empty() {
                                need_redraw = true;
                            }
                        }
                        TradeOverlayCommand::SeedListedStashPrices { entries } => {
                            for (tab, col, row, price) in entries {
                                self.book.seed_listed_cell_price(&tab, col, row, &price);
                            }
                        }
                        TradeOverlayCommand::ShowDemo { anchor } => {
                            if anchor.is_some() {
                                self.anchor = anchor;
                            }
                            self.enabled = true;
                            self.hide_all();
                            self.book.load_demo_deals();
                            need_redraw = true;
                        }
                        TradeOverlayCommand::OpenDeal { deal, anchor } => {
                            if anchor.is_some() {
                                self.anchor = anchor;
                            }
                            if self.enabled && self.book.open_direct_deal(deal) {
                                if let Some(lid) = self.book.last_active_id {
                                    if let Some(dw) = self.windows.get_mut(&lid) {
                                        dw.scroll_from_bottom = 0.0;
                                    }
                                }
                                need_redraw = true;
                            }
                        }
                        TradeOverlayCommand::ShowLiveWatchHit {
                            watch_label,
                            item_name,
                            price,
                            seller,
                            whisper,
                            hideout_token,
                            anchor,
                        } => {
                            if anchor.is_some() {
                                self.anchor = anchor;
                            }
                            self.book.push_live_watch_hit(LiveWatchHit {
                                watch_label,
                                item_name,
                                price,
                                seller,
                                whisper,
                                hideout_token,
                            });
                            need_redraw = true;
                        }
                        TradeOverlayCommand::LogLines { lines, anchor } => {
                            if anchor.is_some() {
                                self.anchor = anchor;
                            }
                            if self.enabled {
                                let mut changed = false;
                                for l in &lines {
                                    if self.book.ingest_log_line(l) {
                                        changed = true;
                                    }
                                }
                                for eff in self.book.drain_arrived_highlights(&self.overlay_state) {
                                    self.emit_extra_effect(eff);
                                }
                                if changed {
                                    need_redraw = true;
                                }
                            }
                        }
                    }
                }
                if quit {
                    self.hide_all();
                    break;
                }

                pump_messages();
                for (hwnd, ev) in drain_win32_events() {
                    let Some(did) = self.deal_id_for_hwnd(hwnd) else {
                        continue;
                    };
                    match ev {
                        Win32Event::Paint => need_redraw = true,
                        Win32Event::MouseDown {
                            x,
                            y,
                            root_x,
                            root_y,
                            ..
                        } => {
                            self.handle_button_press(did, x as f64, y as f64, root_x, root_y);
                        }
                        Win32Event::MouseUp { .. } => {
                            let mut expand_this = false;
                            if let Some(dw) = self.windows.get_mut(&did) {
                                dw.dragging = false;
                                if let Some((_, _, _, _, moved)) = dw.min_drag.take() {
                                    if !moved {
                                        expand_this = true;
                                    }
                                }
                                if dw.resize_drag.take().is_some() {
                                    need_redraw = true;
                                }
                            }
                            if expand_this
                                && self
                                    .book
                                    .deal_by_id(did)
                                    .is_some_and(|d| d.watch_hit.is_none())
                            {
                                self.book.set_minimized(did, false);
                                if let Some(dw) = self.windows.get_mut(&did) {
                                    dw.reply_focused = false;
                                }
                                need_redraw = true;
                            }
                        }
                        Win32Event::MouseWheel { delta, .. } => {
                            let is_min = self
                                .book
                                .deal_by_id(did)
                                .map(|d| d.minimized)
                                .unwrap_or(true);
                            if !is_min {
                                if let Some(dw) = self.windows.get_mut(&did) {
                                    if delta > 0 && dw.last_max_scroll > 0.5 {
                                        dw.scroll_from_bottom =
                                            (dw.scroll_from_bottom + 38.0).min(dw.last_max_scroll);
                                        need_redraw = true;
                                    } else if delta < 0 && dw.scroll_from_bottom > 0.0 {
                                        dw.scroll_from_bottom =
                                            (dw.scroll_from_bottom - 38.0).max(0.0);
                                        need_redraw = true;
                                    }
                                }
                            }
                        }
                        Win32Event::MouseMove {
                            x,
                            y,
                            root_x,
                            root_y,
                        } => {
                            let (sw, sh) = screen_size();
                            if let Some(dw) = self.windows.get_mut(&did) {
                                if let Some((sx, sy, swx, swy, ref mut moved)) = dw.min_drag {
                                    let dx = root_x - sx;
                                    let dy = root_y - sy;
                                    if !*moved && (dx.abs() >= 5 || dy.abs() >= 5) {
                                        *moved = true;
                                    }
                                    if *moved {
                                        let nx =
                                            (swx + dx).clamp(8, (sw - dw.win.w - 8).max(8));
                                        let ny =
                                            (swy + dy).clamp(8, (sh - dw.win.h - 8).max(8));
                                        dw.min_pos = Some((nx, ny));
                                        dw.win.move_to(nx, ny);
                                    }
                                } else if let Some((edge, sx, sy, s_w, s_h)) = dw.resize_drag {
                                    let dx = root_x - sx;
                                    let dy = root_y - sy;
                                    let nw = if edge == 1 || edge == 3 {
                                        (s_w + dx).clamp(310, 560)
                                    } else {
                                        s_w
                                    };
                                    let nh = if edge == 2 || edge == 3 {
                                        (s_h + dy).clamp(210, 540)
                                    } else {
                                        s_h
                                    };
                                    dw.custom_size = Some((nw, nh));
                                    if dw.last_resize_paint.elapsed() >= Duration::from_millis(16) {
                                        dw.last_resize_paint = Instant::now();
                                        need_redraw = true;
                                    }
                                } else if dw.dragging {
                                    let nx = (root_x - dw.drag_offset.0)
                                        .clamp(8, (sw - dw.win.w - 8).max(8));
                                    let ny = (root_y - dw.drag_offset.1)
                                        .clamp(8, (sh - dw.win.h - 8).max(8));
                                    dw.custom_pos = Some((nx, ny));
                                    dw.win.move_to(nx, ny);
                                } else {
                                    let new_pos = (x as f64, y as f64);
                                    let old_hit = dw
                                        .hitboxes
                                        .iter()
                                        .rposition(|h| h.contains(dw.hover_pos.0, dw.hover_pos.1));
                                    let new_hit = dw
                                        .hitboxes
                                        .iter()
                                        .rposition(|h| h.contains(new_pos.0, new_pos.1));
                                    dw.hover_pos = new_pos;
                                    if old_hit != new_hit {
                                        need_redraw = true;
                                    }
                                }
                            }
                        }
                        Win32Event::MouseLeave => {
                            if let Some(dw) = self.windows.get_mut(&did) {
                                if dw.hover_pos.0 >= 0.0 {
                                    dw.hover_pos = (-1.0, -1.0);
                                    need_redraw = true;
                                }
                            }
                        }
                        Win32Event::FocusOut => {
                            if let Some(dw) = self.windows.get_mut(&did) {
                                if dw.reply_focused {
                                    dw.reply_focused = false;
                                    need_redraw = true;
                                }
                            }
                        }
                        Win32Event::KeySym { keysym, ctrl, .. } => {
                            self.handle_keypress(did, keysym, ctrl);
                        }
                        _ => {}
                    }
                }

                let any_exp = self.book.any_expanded();
                let mut any_focused = false;
                for dw in self.windows.values_mut() {
                    if dw.reply_focused {
                        any_focused = true;
                        if dw.last_cursor_blink.elapsed() >= Duration::from_millis(520) {
                            dw.cursor_visible = !dw.cursor_visible;
                            dw.last_cursor_blink = Instant::now();
                            need_redraw = true;
                        }
                    }
                }
                if any_exp && !self.windows.is_empty() && last_tick.elapsed() >= Duration::from_secs(1) {
                    last_tick = Instant::now();
                    need_redraw = true;
                }
                if need_redraw {
                    self.sync_and_redraw_all();
                    last_tick = Instant::now();
                }

                let timeout_ms = if any_exp && !self.windows.is_empty() {
                    if any_focused { 520 } else { 1000 }
                } else {
                    u32::MAX
                };
                wait_for_messages(timeout_ms);
            }
        }
    }
}

#[cfg(target_os = "windows")]
pub use windows_trade_overlay::TradeOverlayHandle;

#[cfg(test)]
pub(crate) fn export_workbench_trade_specimens(
    out_dir: &std::path::Path,
) -> Vec<serde_json::Value> {
    fn hits_to_json(hits: &[HitRect]) -> Vec<serde_json::Value> {
        hits.iter()
            .map(|h| {
                serde_json::json!({
                    "x": (h.x * 10.0).round() / 10.0,
                    "y": (h.y * 10.0).round() / 10.0,
                    "w": (h.w * 10.0).round() / 10.0,
                    "h": (h.h * 10.0).round() / 10.0,
                    "action": format!("{:?}", h.action),
                })
            })
            .collect()
    }

    fn render_deal_to_png(
        out_dir: &std::path::Path,
        filename: &str,
        deal: &TradeDeal,
        reply: &str,
        reply_focused: bool,
        scroll_y: f64,
        dark: bool,
    ) -> serde_json::Value {
        let (w, h) = measure_trade_window_size(deal);
        let surf = ImageSurface::create(Format::ARgb32, w, h).unwrap();
        let mut hits = Vec::new();
        let mut max_scroll = 0.0;
        render_trade_surface(
            &surf,
            deal,
            reply,
            reply_focused,
            false,
            true,
            scroll_y,
            w,
            h,
            0.96,
            dark,
            (-1.0, -1.0),
            &mut hits,
            &mut max_scroll,
        )
        .unwrap();
        let mut f = std::fs::File::create(out_dir.join(filename)).unwrap();
        surf.write_to_png(&mut f).unwrap();
        serde_json::json!({
            "src": filename,
            "width": w,
            "height": h,
            "hitboxes": hits_to_json(&hits),
        })
    }

    let make_stacked_book = || {
        let mut stacked = TradeDealBook::new();
        stacked.load_demo_deals();
        stacked.open_direct_deal(DirectTradeDeal {
            direction: TradeDirection::Buying,
            player: "OnlineVendor".to_string(),
            item_name: "Astramentis".to_string(),
            price: Some("25 div".to_string()),
            stash_tab: None,
            stash_pos: None,
            raw_whisper: Some("@OnlineVendor Hi".to_string()),
            presence: PlayerPresence::Online,
        });
        stacked.open_direct_deal(DirectTradeDeal {
            direction: TradeDirection::Buying,
            player: "PartyHost".to_string(),
            item_name: "Cloak of Flame".to_string(),
            price: Some("10 ex".to_string()),
            stash_tab: None,
            stash_pos: None,
            raw_whisper: Some("@PartyHost Hi".to_string()),
            presence: PlayerPresence::Online,
        });
        stacked.deals[4].status = DealStatus::PartyInvite;
        stacked.deals[4].unread_count = 1;
        stacked.open_direct_deal(DirectTradeDeal {
            direction: TradeDirection::Buying,
            player: "FriendCrafter".to_string(),
            item_name: "Ingenuity".to_string(),
            price: Some("12 div".to_string()),
            stash_tab: None,
            stash_pos: None,
            raw_whisper: Some("@FriendCrafter Hi".to_string()),
            presence: PlayerPresence::Online,
        });
        stacked.deals[5].status = DealStatus::FriendRequest;
        stacked.deals[5].unread_count = 1;
        for d in &mut stacked.deals {
            d.minimized = true;
        }
        stacked
    };

    let render_showcase_variant = |dark: bool, tag: &str| -> serde_json::Value {
        let mut book = TradeDealBook::new();
        book.load_demo_deals();
        book.deals[0].minimized = false;
        let (w1, h1) = measure_trade_window_size(&book.deals[0]);
        let s1 = ImageSurface::create(Format::ARgb32, w1, h1).unwrap();
        let mut h1_hits = Vec::new();
        let mut ms1 = 0.0;
        render_trade_surface(
            &s1,
            &book.deals[0],
            "",
            false,
            false,
            true,
            0.0,
            w1,
            h1,
            0.96,
            dark,
            (-1.0, -1.0),
            &mut h1_hits,
            &mut ms1,
        )
        .unwrap();

        let stacked = make_stacked_book();
        let sc_w = 760;
        let sc_h = 420;
        let sc_surf = ImageSurface::create(Format::ARgb32, sc_w, sc_h).unwrap();
        let sc_cr = CairoCtx::new(&sc_surf).unwrap();
        let pal = ThemePalette::for_dark(dark);
        let bg = if dark {
            (0.06, 0.065, 0.075)
        } else {
            (0.94, 0.95, 0.97)
        };
        sc_cr.set_source_rgba(bg.0, bg.1, bg.2, 1.0);
        sc_cr.paint().unwrap();

        let lx = 26.0;
        let ly = ((sc_h - h1) as f64 / 2.0).max(28.0);
        sc_cr.set_source_surface(&s1, lx, ly).unwrap();
        sc_cr.paint().unwrap();

        let right_edge = sc_w as f64 - 28.0;
        let stack_bottom = sc_h as f64 - 36.0;
        let lbl_x = lx + w1 as f64 + 34.0;
        draw_text_ellipsized(
            &sc_cr,
            lbl_x,
            ly + 8.0,
            right_edge - lbl_x,
            "STACKED MINIMIZED PILLS (UP TO 24)",
            "Cantarell Bold 8.0",
            pal.ink_3,
        );
        draw_text_ellipsized(
            &sc_cr,
            lbl_x,
            ly + 24.0,
            right_edge - lbl_x,
            "Starts open · Orange trade theme · Multi-column wrap",
            "Cantarell 7.8",
            pal.ink_2,
        );
        draw_text_ellipsized(
            &sc_cr,
            lbl_x,
            ly + 39.0,
            right_edge - lbl_x,
            "Cyan = Friend · Purple = Party · Orange = Unread · Gray = Off",
            "Cantarell 7.8",
            pal.ink_2,
        );

        let mut all_hits: Vec<HitRect> = h1_hits
            .into_iter()
            .map(|mut h| {
                h.x += lx;
                h.y += ly;
                h
            })
            .collect();

        for (idx, deal) in stacked.deals.iter().enumerate() {
            let (pw, ph) = measure_trade_window_size(deal);
            let ps = ImageSurface::create(Format::ARgb32, pw, ph).unwrap();
            let mut phits = Vec::new();
            let mut pmax = 0.0;
            render_trade_surface(
                &ps,
                deal,
                "",
                false,
                false,
                true,
                0.0,
                pw,
                ph,
                0.97,
                dark,
                (-1.0, -1.0),
                &mut phits,
                &mut pmax,
            )
            .unwrap();
            let px = right_edge - pw as f64;
            let py = stack_bottom - ph as f64 - (idx as f64) * ((MINI_PILL_H + MINI_STACK_GAP) as f64);
            sc_cr.set_source_surface(&ps, px, py).unwrap();
            sc_cr.paint().unwrap();
            for mut h in phits {
                h.x += px;
                h.y += py;
                all_hits.push(h);
            }
        }

        let filename = format!("trade_showcase_{tag}.png");
        let mut f = std::fs::File::create(out_dir.join(&filename)).unwrap();
        sc_surf.write_to_png(&mut f).unwrap();
        serde_json::json!({
            "src": filename,
            "width": sc_w,
            "height": sc_h,
            "hitboxes": hits_to_json(&all_hits),
        })
    };

    let render_pills_variant = |dark: bool, tag: &str| -> serde_json::Value {
        let stacked = make_stacked_book();
        let canvas_w = MINI_PILL_MAX_W + 24;
        let canvas_h = (stacked.deals.len() as i32) * (MINI_PILL_H + MINI_STACK_GAP) + 24;
        let stack_surf = ImageSurface::create(Format::ARgb32, canvas_w, canvas_h).unwrap();
        let stack_cr = CairoCtx::new(&stack_surf).unwrap();
        if dark {
            stack_cr.set_source_rgba(0.06, 0.06, 0.07, 1.0);
        } else {
            stack_cr.set_source_rgba(0.92, 0.93, 0.95, 1.0);
        }
        stack_cr.paint().unwrap();

        let mut all_hits = Vec::new();
        for (idx, deal) in stacked.deals.iter().enumerate() {
            let (pw, ph) = measure_trade_window_size(deal);
            let ps = ImageSurface::create(Format::ARgb32, pw, ph).unwrap();
            let mut phits = Vec::new();
            let mut pmax = 0.0;
            render_trade_surface(
                &ps,
                deal,
                "",
                false,
                false,
                true,
                0.0,
                pw,
                ph,
                0.96,
                dark,
                (-1.0, -1.0),
                &mut phits,
                &mut pmax,
            )
            .unwrap();
            let px = (canvas_w - pw - 12) as f64;
            let py = (canvas_h - ph - 12 - (idx as i32) * (MINI_PILL_H + MINI_STACK_GAP)) as f64;
            stack_cr.set_source_surface(&ps, px, py).unwrap();
            stack_cr.paint().unwrap();
            for mut h in phits {
                h.x += px;
                h.y += py;
                all_hits.push(h);
            }
        }
        let filename = format!("trade_pills_6state_{tag}.png");
        let mut f = std::fs::File::create(out_dir.join(&filename)).unwrap();
        stack_surf.write_to_png(&mut f).unwrap();
        serde_json::json!({
            "src": filename,
            "width": canvas_w,
            "height": canvas_h,
            "hitboxes": hits_to_json(&all_hits),
        })
    };

    let mut book = TradeDealBook::new();
    book.load_demo_deals();
    let mut selling_deal = book.deals[0].clone();
    selling_deal.minimized = false;

    let now = Instant::now();
    let mut alerts_deal = book.deals[1].clone();
    alerts_deal.minimized = false;
    alerts_deal.status = DealStatus::PartyInvite;
    alerts_deal.unread_count = 2;
    alerts_deal.messages.push(DealMessage {
        kind: MessageKind::PartyEvent,
        text: "SovereignTrade invited you to a party.".to_string(),
        timestamp: "16:12".to_string(),
        at: now,
    });
    alerts_deal.messages.push(DealMessage {
        kind: MessageKind::FriendEvent,
        text: "SovereignTrade sent you a friend request.".to_string(),
        timestamp: "16:13".to_string(),
        at: now,
    });

    let mut scrolled_deal = book.deals[1].clone();
    scrolled_deal.minimized = false;
    scrolled_deal.messages.push(DealMessage {
        kind: MessageKind::Incoming,
        text: "invited you to party! my hideout is open whenever you are ready".to_string(),
        timestamp: "16:13".to_string(),
        at: now,
    });
    scrolled_deal.messages.push(DealMessage {
        kind: MessageKind::Outgoing,
        text: "omw loading in now".to_string(),
        timestamp: "16:13".to_string(),
        at: now,
    });
    scrolled_deal.messages.push(DealMessage {
        kind: MessageKind::System,
        text: "Trade accepted".to_string(),
        timestamp: "16:14".to_string(),
        at: now,
    });
    scrolled_deal.messages.push(DealMessage {
        kind: MessageKind::Outgoing,
        text: "Thanks, glhf!".to_string(),
        timestamp: "16:14".to_string(),
        at: now,
    });

    vec![
        serde_json::json!({
            "id": "trade_showcase",
            "column": "trade-chat",
            "name": "Trade Chat Composite (Window + 6-State Stack)",
            "filePath": "src/trade_alerts.rs · render_trade_surface",
            "description": "Independent Trade Orange window alongside the bottom-right stacked minimized pills supporting up to 24 active trades.",
            "tag": "Trade Orange",
            "tagTone": "orange",
            "scope": "overlays",
            "variants": {
                "dark": { "std": render_showcase_variant(true, "dark") },
                "light": { "std": render_showcase_variant(false, "light") },
            }
        }),
        serde_json::json!({
            "id": "trade_selling",
            "column": "trade-chat",
            "name": "Selling Deal Window (Incoming Buyer)",
            "filePath": "src/trade_alerts.rs · render_trade_surface",
            "description": "Per-player selling window with Stash highlight, Invite, Wait, Trade, Thanks, Kick, and inline reply input.",
            "tag": "Selling",
            "tagTone": "orange",
            "scope": "overlays",
            "variants": {
                "dark": { "std": render_deal_to_png(out_dir, "trade_selling_dark.png", &selling_deal, "One sec, finishing boss", false, 0.0, true) },
                "light": { "std": render_deal_to_png(out_dir, "trade_selling_light.png", &selling_deal, "One sec, finishing boss", false, 0.0, false) },
            }
        }),
        serde_json::json!({
            "id": "trade_buying_alerts",
            "column": "trade-chat",
            "name": "Buying Window with Party & Friend Banners",
            "filePath": "src/trade_alerts.rs · render_trade_surface",
            "description": "Highlighted Purple Party Invite and Cyan Friend Request banner cards inside an active trade contact window.",
            "tag": "Party & Friend",
            "tagTone": "info",
            "scope": "overlays",
            "variants": {
                "dark": { "std": render_deal_to_png(out_dir, "trade_buying_alerts_dark.png", &alerts_deal, "", true, 0.0, true) },
                "light": { "std": render_deal_to_png(out_dir, "trade_buying_alerts_light.png", &alerts_deal, "", true, 0.0, false) },
            }
        }),
        serde_json::json!({
            "id": "trade_scrolled",
            "column": "trade-chat",
            "name": "Scrolled Trade History + Latest Jump Pill",
            "filePath": "src/trade_alerts.rs · render_trade_surface",
            "description": "Long trade conversation showing thin scrollbar thumb and floating ↓ Latest jump control.",
            "tag": "Scrollable",
            "tagTone": "neutral",
            "scope": "overlays",
            "variants": {
                "dark": { "std": render_deal_to_png(out_dir, "trade_scrolled_dark.png", &scrolled_deal, "", false, 40.0, true) },
                "light": { "std": render_deal_to_png(out_dir, "trade_scrolled_light.png", &scrolled_deal, "", false, 40.0, false) },
            }
        }),
        serde_json::json!({
            "id": "trade_pills_6state",
            "column": "trade-chat",
            "name": "6-State Minimized Pill Stack",
            "filePath": "src/trade_alerts.rs · measure_trade_window_size",
            "description": "All 6 distinct pill states: Emerald HO, Purple PARTY, Cyan FRIEND, Bright Orange Unread, Warm Orange Online, and Grayish Offline with direct × close.",
            "tag": "Up to 24 pills",
            "tagTone": "good",
            "scope": "overlays",
            "variants": {
                "dark": { "std": render_pills_variant(true, "dark") },
                "light": { "std": render_pills_variant(false, "light") },
            }
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_english_international_and_thai_trade_whispers() {
        let incoming = r#"2026/05/10 14:22:18 123456 1a2b [INFO Client 99] @From <APEX> IronVanguard: Hi, I would like to buy your Grim Edge Expert Greatsword listed for 70 exalted in Standard (stash tab "Sell 1"; position: left 4, top 2) offer 65 ex"#;
        let ev = parse_trade_log_line(incoming).expect("should parse incoming trade whisper");
        assert_eq!(
            ev,
            TradeLogEvent::TradeWhisper {
                direction: TradeDirection::Selling,
                player: "IronVanguard".to_string(),
                item_name: "Grim Edge Expert Greatsword".to_string(),
                price: Some("70 ex".to_string()),
                stash_tab: Some("Sell 1".to_string()),
                stash_pos: Some((4, 2)),
                extra_note: Some("offer 65 ex".to_string()),
                raw_message: r#"Hi, I would like to buy your Grim Edge Expert Greatsword listed for 70 exalted in Standard (stash tab "Sell 1"; position: left 4, top 2) offer 65 ex"#.to_string(),
                timestamp: Some("14:22".to_string()),
            }
        );

        // Real-world Thai PoE2 whisper (seller uses Thai client!) + English reply
        let thai_out = r#"2026/12/21 13:10:51 342735725 3ef23181 [INFO Client 256] @To SellerThai: สวัสดี เราต้องการซื้อ The Biting Gale Full Plate ที่คุณตั้งขายไว้ในราคา 1 regal ในลีก Conquerors of Wraeclast (แท็บ "~price 1 regal" ตำแหน่ง: ซ้าย 9, บน 7)"#;
        let mut book = TradeDealBook::new();
        assert!(book.ingest_log_line(thai_out), "must parse Thai trade whisper!");
        assert_eq!(book.deals.len(), 1);
        assert_eq!(book.deals[0].direction, TradeDirection::Buying);
        assert_eq!(book.deals[0].player, "SellerThai");
        assert_eq!(book.deals[0].item_name, "The Biting Gale Full Plate");
        assert_eq!(book.deals[0].price.as_deref(), Some("1 regal"));
        assert_eq!(book.deals[0].stash_pos, Some((9, 7)));
        assert_eq!(book.deals[0].messages[0].timestamp, "13:10");
        assert!(book.deals[0].messages[0].text.contains("The Biting Gale Full Plate"));

        // Minimize THAT player's independent window -> player replies -> unread badge increments!
        let deal_id = book.deals[0].id;
        book.set_minimized(deal_id, true);
        assert!(book.ingest_log_line(
            "2026/12/21 13:11:37 342781134 3ef23181 [INFO Client 256] @From SellerThai: wrong league"
        ));
        assert_eq!(book.total_unread(), 1);
        assert_eq!(book.deals[0].unread_count, 1);
        assert_eq!(book.deals[0].messages.last().unwrap().text, "wrong league");
        assert_eq!(book.deals[0].messages.last().unwrap().timestamp, "13:11");
    }

    #[test]
    fn strictly_rejects_public_chat_and_unrelated_whispers() {
        let mut book = TradeDealBook::new();
        let noise_lines = [
            "2026/05/10 14:00:01 1 1 [INFO Client 1] #GlobalSpammer: WTS boss carry 20 ex",
            "2026/05/10 14:00:02 2 2 [INFO Client 1] $TradeBot: Buying all Divine Orbs 55 ex",
            "2026/05/10 14:00:03 3 3 [INFO Client 1] &GuildMate: gratz on level 90!",
            "2026/05/10 14:00:04 4 4 [INFO Client 1] %PartyFriend: tp up at boss",
            "2026/05/10 14:00:05 5 5 [INFO Client 1] LocalExile: nice hideout",
            "2026/05/10 14:00:06 6 6 [INFO Client 1] @From RandomFriend: hey wanna run trials?",
            "2026/05/10 14:00:07 7 7 [INFO Client 1] @To RandomFriend: sure in 5 mins",
            "2026/05/10 14:00:08 8 8 [INFO Client 1] : RandomPlayer has joined the area.",
        ];
        for l in noise_lines {
            assert!(!book.ingest_log_line(l), "noise line must be ignored: {l}");
        }
        assert!(book.deals.is_empty());
    }

    #[test]
    fn threads_followups_whisper_errors_dormant_history_and_deduplicates_direct_whisper() {
        let mut book = TradeDealBook::new();
        // 1) Direct whisper preserves exact real chat text & deduplicates Client.txt echo
        let raw_w = r#"@ShootTrue Hi, I would like to buy your Plague Edge Ironhead Spear listed for 1 aug in Conquerors of Wraeclast (stash tab "~price 1 aug"; position: left 1, top 4)"#;
        book.open_direct_deal(DirectTradeDeal {
            direction: TradeDirection::Buying,
            player: "ShootTrue".to_string(),
            item_name: "Plague Edge Ironhead Spear".to_string(),
            price: Some("1 aug".to_string()),
            stash_tab: None,
            stash_pos: None,
            raw_whisper: Some(raw_w.to_string()),
            presence: PlayerPresence::Online,
        });
        assert_eq!(book.deals[0].messages.len(), 1);
        assert_eq!(book.deals[0].presence, PlayerPresence::Online);
        assert!(
            !book.deals[0].minimized,
            "outgoing buy whisper must start open (not minimized)"
        );
        assert!(book.deals[0].messages[0]
            .text
            .starts_with("Hi, I would like to buy your Plague Edge"));
        assert_eq!(book.deals[0].stash_pos, Some((1, 4)));

        // Sending a local reply keeps the chat open (user minimizes manually whenever they want!)
        let deal0_id = book.deals[0].id;
        book.record_local_reply_for(deal0_id, "on my way!".to_string());
        assert!(
            !book.deals[0].minimized,
            "sending a reply must keep the trade chat open"
        );
        assert_eq!(book.deals[0].messages.len(), 2);
        book.deals[0].messages.pop(); // keep message index baseline clean for echo deduplication check below

        // Identical Client.txt echo arrives 1s later -> MUST deduplicate (still 1 message!)
        assert!(book.ingest_log_line(
            r#"2026/12/21 16:11:35 353578564 3ef23181 [INFO Client 256] @To ShootTrue: Hi, I would like to buy your Plague Edge Ironhead Spear listed for 1 aug in Conquerors of Wraeclast (stash tab "~price 1 aug"; position: left 1, top 4)"#
        ));
        assert_eq!(book.deals[0].messages.len(), 1);
        assert_eq!(book.deals[0].messages[0].timestamp, "16:11");

        // Whisper failure notice attaches cleanly as SystemError AND flips player presence to Offline!
        assert!(book.ingest_log_line(
            "2026/12/21 16:11:36 353578900 3ef23181 [INFO Client 256] : Failed to send whisper to ShootTrue because: The specified character does not exist."
        ));
        assert_eq!(book.deals[0].messages.len(), 2);
        assert_eq!(book.deals[0].messages[1].kind, MessageKind::SystemError);
        assert_eq!(book.deals[0].presence, PlayerPresence::Offline);

        // Dismiss -> moves silently to dormant history; if player replies later, wakes Online & open with full history!
        let shoot_id = book.deals[0].id;
        book.dismiss_by_id(shoot_id);
        assert!(book.deals.is_empty());
        assert!(book.ingest_log_line(
            "2026/12/21 16:12:05 353600000 3ef23181 [INFO Client 256] @From ShootTrue: back now, still need?"
        ));
        assert_eq!(book.deals[0].presence, PlayerPresence::Online);
        assert!(!book.deals[0].minimized);
        assert_eq!(book.deals[0].unread_count, 1, "unread must be visible when user replies");
        assert_eq!(book.deals.len(), 1);
        assert_eq!(book.deals[0].messages.len(), 3);
        assert_eq!(book.deals[0].messages[2].text, "back now, still need?");

        // Second incoming buyer also starts OPEN with unread = 1 so replies are immediately visible!
        assert!(book.ingest_log_line(
            r#"2026/05/10 14:22:18 1 1 [INFO Client 9] @From BuyerOne: Hi, I would like to buy your Headhunter Heavy Belt listed for 45 divine in Standard (stash tab "Sell"; position: left 1, top 1)"#
        ));
        assert_eq!(book.deals.len(), 2);
        assert!(!book.deals[1].minimized, "incoming trade chat must start open (not minimized)");
        assert_eq!(book.deals[1].unread_count, 1);
        assert!(!book.ingest_log_line(
            "2026/05/10 14:22:20 2 2 [INFO Client 9] @From UnrelatedFriend: yo!"
        ));
        assert!(book.ingest_log_line(
            "2026/05/10 14:22:25 3 3 [INFO Client 9] @From BuyerOne: 42 div ok?"
        ));
        assert_eq!(book.deals[1].unread_count, 2);
        assert!(book.ingest_log_line(
            "2026/05/10 14:22:29 4 4 [INFO Client 9] @To BuyerOne: sure come ho"
        ));
        assert_eq!(book.deals[1].unread_count, 0);
        assert!(book.ingest_log_line(
            "2026/05/10 14:22:40 5 5 [INFO Client 9] : BuyerOne has joined the area."
        ));
        assert_eq!(book.deals[1].status, DealStatus::Arrived);
        assert!(book.ingest_log_line(
            "2026/05/10 14:22:55 6 6 [INFO Client 9] : Trade accepted."
        ));
        assert_eq!(book.deals[1].status, DealStatus::Traded);
        assert_eq!(book.deals[1].messages.len(), 5);
        assert_eq!(book.deals[1].messages[3].kind, MessageKind::System);
        assert_eq!(book.deals[1].messages[4].kind, MessageKind::System);
    }

    #[test]
    fn supports_more_than_8_minimized_chats_real_poe2_offline_party_and_friend_alerts() {
        let mut book = TradeDealBook::new();
        for i in 1..=12 {
            book.open_direct_deal(DirectTradeDeal {
                direction: TradeDirection::Buying,
                player: format!("Seller{i}"),
                item_name: "Cloak of Flame".to_string(),
                price: Some("10 ex".to_string()),
                stash_tab: None,
                stash_pos: None,
                raw_whisper: Some(format!("@Seller{i} Hi, I would like to buy your Cloak of Flame")),
                presence: PlayerPresence::Online,
            });
        }
        assert_eq!(book.deals.len(), 12, "must not drop chats after 8!");
        assert!(
            book.deals.iter().all(|d| !d.minimized),
            "new trade chats must start open by default"
        );
        // Minimize all 12 manually to verify minimized stack handling
        let ids: Vec<u64> = book.deals.iter().map(|d| d.id).collect();
        for id in ids {
            book.set_minimized(id, true);
        }
        assert!(book.deals.iter().all(|d| d.minimized));

        // Real PoE2 offline line: `: Seller3 is not online.`
        assert!(book.ingest_log_line(
            "2026/12/22 09:33:49 123 1 [INFO Client 1] : Seller3 is not online."
        ));
        assert_eq!(book.deals[2].presence, PlayerPresence::Offline);

        // Real PoE2 generic offline line: `: That character is not online.` -> hits last whispered (`Seller12`)
        assert!(book.ingest_log_line(
            "2026/12/22 09:33:50 124 1 [INFO Client 1] : That character is not online."
        ));
        assert_eq!(book.deals[11].presence, PlayerPresence::Offline);

        // Party invite or party chat from an active trade contact triggers PartyInvite + PartyEvent in chat + unread!
        assert!(book.ingest_log_line(
            "2026/12/22 09:34:00 125 1 [INFO Client 1] : Seller5 has invited you to a party."
        ));
        assert_eq!(book.deals[4].status, DealStatus::PartyInvite);
        assert_eq!(book.deals[4].unread_count, 1);
        assert_eq!(book.deals[4].messages.last().unwrap().kind, MessageKind::PartyEvent);

        assert!(book.ingest_log_line(
            "2026/12/22 09:34:05 126 1 [INFO Client 1] %Seller6: come to my hideout!"
        ));
        assert_eq!(book.deals[5].status, DealStatus::PartyInvite);
        assert_eq!(book.deals[5].unread_count, 1);

        // Friend request from an active trade contact triggers FriendRequest + FriendEvent in chat + unread!
        assert!(book.ingest_log_line(
            "2026/12/22 09:34:07 126 1 [INFO Client 1] : Seller7#4812 has sent you a friend request."
        ));
        assert_eq!(book.deals[6].status, DealStatus::FriendRequest);
        assert_eq!(book.deals[6].unread_count, 1);
        assert_eq!(book.deals[6].messages.last().unwrap().kind, MessageKind::FriendEvent);
        assert!(book.deals[6].messages.last().unwrap().text.contains("friend request"));

        // Unrelated party chat & friend requests from non-trade players are STILL strictly rejected!
        assert!(!book.ingest_log_line(
            "2026/12/22 09:34:10 127 1 [INFO Client 1] %RandomBuddy: nice drop!"
        ));
        assert!(!book.ingest_log_line(
            "2026/12/22 09:34:12 128 1 [INFO Client 1] : RandomStranger has sent you a friend request."
        ));

        // Multi-column wrapping on a 1280x720 window puts later pills neatly into column 2 (never off-screen!)
        let anchor = GameWindowInfo {
            window: 1,
            x: 0,
            y: 0,
            width: 1280,
            height: 720,
            focused: true,
        };
        let (x0, y0) = compute_minimized_stack_pos(Some(anchor), 1280, 720, 180, MINI_PILL_H, 0);
        let (x_wrap, y_wrap) =
            compute_minimized_stack_pos(Some(anchor), 1280, 720, 180, MINI_PILL_H, 20);
        assert!(x_wrap < x0, "column 2 must wrap to the left of column 1: x0={x0}, x_wrap={x_wrap}");
        assert!(y_wrap >= 64 && y_wrap <= y0, "wrapped y must stay cleanly on screen: y_wrap={y_wrap}");
    }

    #[test]
    fn renders_independent_trade_windows_and_stacked_minimized_pills() {
        let preview_dir = std::env::var("EXALTED_UI_TRADE_PREVIEW_DIR").ok();
        if let Some(ref d) = preview_dir {
            let _ = std::fs::create_dir_all(d);
        }

        for &(dark, tag) in &[(true, "dark"), (false, "light")] {
            // 1) Independent Selling expanded Orange Trade Dialogue Box with Party/Friend events & visible unread!
            let mut book = TradeDealBook::new();
            book.load_demo_deals();
            book.deals[0].status = DealStatus::Pending;
            book.deals[0].unread_count = 1;
            book.deals[0].messages.push(DealMessage {
                kind: MessageKind::PartyEvent,
                text: "IronVanguard invited you to a party!".to_string(),
                timestamp: "16:12".to_string(),
                at: Instant::now(),
            });
            book.deals[0].messages.push(DealMessage {
                kind: MessageKind::FriendEvent,
                text: "IronVanguard sent you a friend request!".to_string(),
                timestamp: "16:12".to_string(),
                at: Instant::now(),
            });
            let (w1, h1) = measure_trade_window_size(&book.deals[0]);
            assert_eq!(w1, DIALOG_W);
            let s1 = ImageSurface::create(Format::ARgb32, w1, h1).unwrap();
            let mut hits1 = Vec::new();
            let mut max_scroll1 = 0.0;
            render_trade_surface(
                &s1,
                &book.deals[0],
                "",
                false,
                false,
                true,
                0.0,
                w1,
                h1,
                0.96,
                dark,
                (-1.0, -1.0),
                &mut hits1,
                &mut max_scroll1,
            )
            .unwrap();
            assert!(hits1.len() >= 9);
            if let Some(ref d) = preview_dir {
                let mut f = std::fs::File::create(format!("{d}/{tag}_trade_selling.png")).unwrap();
                s1.write_to_png(&mut f).unwrap();
            }

            // 2) Independent Buying expanded window — verify NO Leave button & NO tabs!
            book.deals[1].minimized = false;
            let (wb, hb) = measure_trade_window_size(&book.deals[1]);
            let sb = ImageSurface::create(Format::ARgb32, wb, hb).unwrap();
            let mut hits_b = Vec::new();
            let mut max_scroll_b = 0.0;
            render_trade_surface(
                &sb,
                &book.deals[1],
                "",
                true,
                false,
                true,
                0.0,
                wb,
                hb,
                0.96,
                dark,
                (-1.0, -1.0),
                &mut hits_b,
                &mut max_scroll_b,
            )
            .unwrap();
            assert!(
                hits_b.iter().any(|h| matches!(
                    &h.action,
                    TradeButtonAction::ChatAction { text, .. } if text == "/leave"
                )),
                "Buying trade card must expose 1-click Leave (/leave) macro button!"
            );
            if let Some(ref d) = preview_dir {
                let mut f = std::fs::File::create(format!("{d}/{tag}_trade_buying.png")).unwrap();
                sb.write_to_png(&mut f).unwrap();
            }

            // 3) Long scrolled conversation preview (showing scrollbar + `↓ Latest` pill)
            let now = Instant::now();
            book.deals[1].messages.push(DealMessage {
                kind: MessageKind::Incoming,
                text: "invited you to party! my hideout is open whenever you are ready".to_string(),
                timestamp: "16:13".to_string(),
                at: now,
            });
            book.deals[1].messages.push(DealMessage {
                kind: MessageKind::Outgoing,
                text: "omw loading in now".to_string(),
                timestamp: "16:13".to_string(),
                at: now,
            });
            book.deals[1].messages.push(DealMessage {
                kind: MessageKind::System,
                text: "Trade accepted".to_string(),
                timestamp: "16:14".to_string(),
                at: now,
            });
            book.deals[1].messages.push(DealMessage {
                kind: MessageKind::Outgoing,
                text: "Thanks, glhf!".to_string(),
                timestamp: "16:14".to_string(),
                at: now,
            });
            let (ws, hs) = measure_trade_window_size(&book.deals[1]);
            let ss = ImageSurface::create(Format::ARgb32, ws, hs).unwrap();
            let mut hits_s = Vec::new();
            let mut max_scroll_s = 0.0;
            render_trade_surface(
                &ss,
                &book.deals[1],
                "",
                false,
                false,
                true,
                40.0,
                ws,
                hs,
                0.96,
                dark,
                (-1.0, -1.0),
                &mut hits_s,
                &mut max_scroll_s,
            )
            .unwrap();
            assert!(max_scroll_s > 0.0, "long conversation must be scrollable");
            assert!(
                hits_s
                    .iter()
                    .any(|h| matches!(h.action, TradeButtonAction::ScrollToBottom)),
                "scrolled-up chat must show clickable Latest button"
            );
            if let Some(ref d) = preview_dir {
                let mut f =
                    std::fs::File::create(format!("{d}/{tag}_trade_scrolled.png")).unwrap();
                ss.write_to_png(&mut f).unwrap();
            }

            // 4) Stacked independent minimized pills (all 6 states: Arrived HO, Unread Orange, Offline+×, Online Orange, Party Purple, Friend Cyan!)
            let mut stacked = TradeDealBook::new();
            stacked.load_demo_deals();
            stacked.open_direct_deal(DirectTradeDeal {
                direction: TradeDirection::Buying,
                player: "OnlineVendor".to_string(),
                item_name: "Astramentis".to_string(),
                price: Some("25 div".to_string()),
                stash_tab: None,
                stash_pos: None,
                raw_whisper: Some("@OnlineVendor Hi".to_string()),
                presence: PlayerPresence::Online,
            });
            stacked.open_direct_deal(DirectTradeDeal {
                direction: TradeDirection::Buying,
                player: "PartyHost".to_string(),
                item_name: "Cloak of Flame".to_string(),
                price: Some("10 ex".to_string()),
                stash_tab: None,
                stash_pos: None,
                raw_whisper: Some("@PartyHost Hi".to_string()),
                presence: PlayerPresence::Online,
            });
            stacked.deals[4].status = DealStatus::PartyInvite;
            stacked.deals[4].unread_count = 1;
            stacked.open_direct_deal(DirectTradeDeal {
                direction: TradeDirection::Buying,
                player: "FriendCrafter".to_string(),
                item_name: "Ingenuity".to_string(),
                price: Some("12 div".to_string()),
                stash_tab: None,
                stash_pos: None,
                raw_whisper: Some("@FriendCrafter Hi".to_string()),
                presence: PlayerPresence::Online,
            });
            stacked.deals[5].status = DealStatus::FriendRequest;
            stacked.deals[5].unread_count = 1;
            for d in &mut stacked.deals {
                d.minimized = true;
            }
            let canvas_w = MINI_PILL_MAX_W + 24;
            let canvas_h =
                (stacked.deals.len() as i32) * (MINI_PILL_H + MINI_STACK_GAP) + 24;
            let stack_surf = ImageSurface::create(Format::ARgb32, canvas_w, canvas_h).unwrap();
            let stack_cr = CairoCtx::new(&stack_surf).unwrap();
            if dark {
                stack_cr.set_source_rgba(0.06, 0.06, 0.07, 1.0);
            } else {
                stack_cr.set_source_rgba(0.92, 0.93, 0.95, 1.0);
            }
            stack_cr.paint().unwrap();

            for (idx, deal) in stacked.deals.iter().enumerate() {
                let (pw, ph) = measure_trade_window_size(deal);
                assert!((MINI_PILL_MIN_W..=MINI_PILL_MAX_W).contains(&pw));
                assert_eq!(ph, MINI_PILL_H);
                let ps = ImageSurface::create(Format::ARgb32, pw, ph).unwrap();
                let mut phits = Vec::new();
                let mut pmax = 0.0;
                render_trade_surface(
                    &ps,
                    deal,
                    "",
                    false,
                    false,
                    true,
                    0.0,
                    pw,
                    ph,
                    0.96,
                    dark,
                    (-1.0, -1.0),
                    &mut phits,
                    &mut pmax,
                )
                .unwrap();
                if deal.presence == PlayerPresence::Offline
                    && deal.unread_count == 0
                    && deal.status != DealStatus::Arrived
                {
                    assert_eq!(phits.len(), 2);
                    assert!(phits
                        .iter()
                        .any(|h| matches!(h.action, TradeButtonAction::DismissDeal)));
                } else {
                    assert_eq!(phits.len(), 1);
                }
                let px = (canvas_w - pw - 12) as f64;
                let py = (canvas_h - ph - 12 - (idx as i32) * (MINI_PILL_H + MINI_STACK_GAP))
                    as f64;
                stack_cr.set_source_surface(&ps, px, py).unwrap();
                stack_cr.paint().unwrap();
            }
            if let Some(ref d) = preview_dir {
                let mut f = std::fs::File::create(format!(
                    "{d}/{tag}_trade_stacked_minimized.png"
                ))
                .unwrap();
                stack_surf.write_to_png(&mut f).unwrap();

                // 5) Full 760x420 showcase composite: Expanded Trade Chat (left) + 4-State Stacked Minimized Pills (right)!
                let sc_w = 760;
                let sc_h = 420;
                let sc_surf = ImageSurface::create(Format::ARgb32, sc_w, sc_h).unwrap();
                let sc_cr = CairoCtx::new(&sc_surf).unwrap();
                let pal = ThemePalette::for_dark(dark);
                let bg = if dark { (0.06, 0.065, 0.075) } else { (0.94, 0.95, 0.97) };
                sc_cr.set_source_rgba(bg.0, bg.1, bg.2, 1.0);
                sc_cr.paint().unwrap();

                // Subtle frame divider & labels
                let lx = 26.0;
                let ly = ((sc_h - h1) as f64 / 2.0).max(28.0);
                sc_cr.set_source_surface(&s1, lx, ly).unwrap();
                sc_cr.paint().unwrap();

                // Render the 4 stacked minimized pills right-aligned on the right half (matching in-game corner!)
                let right_edge = sc_w as f64 - 28.0;
                let stack_bottom = sc_h as f64 - 36.0;
                let lbl_x = lx + w1 as f64 + 34.0;
                draw_text_ellipsized(
                    &sc_cr,
                    lbl_x,
                    ly + 8.0,
                    right_edge - lbl_x,
                    "STACKED MINIMIZED PILLS (UP TO 24)",
                    "Cantarell Bold 8.0",
                    pal.ink_3,
                );
                draw_text_ellipsized(
                    &sc_cr,
                    lbl_x,
                    ly + 24.0,
                    right_edge - lbl_x,
                    "Starts open · Orange trade theme · Multi-column wrap",
                    "Cantarell 7.8",
                    pal.ink_2,
                );
                draw_text_ellipsized(
                    &sc_cr,
                    lbl_x,
                    ly + 39.0,
                    right_edge - lbl_x,
                    "Cyan = Friend · Purple = Party · Orange = Unread · Gray = Off",
                    "Cantarell 7.8",
                    pal.ink_2,
                );

                for (idx, deal) in stacked.deals.iter().enumerate() {
                    let (pw, ph) = measure_trade_window_size(deal);
                    let ps = ImageSurface::create(Format::ARgb32, pw, ph).unwrap();
                    let mut phits = Vec::new();
                    let mut pmax = 0.0;
                    render_trade_surface(
                        &ps,
                        deal,
                        "",
                        false,
                        false,
                        true,
                        0.0,
                        pw,
                        ph,
                        0.97,
                        dark,
                        (-1.0, -1.0),
                        &mut phits,
                        &mut pmax,
                    )
                    .unwrap();
                    let px = right_edge - pw as f64;
                    let py = stack_bottom - ph as f64 - (idx as f64) * ((MINI_PILL_H + MINI_STACK_GAP) as f64);
                    sc_cr.set_source_surface(&ps, px, py).unwrap();
                    sc_cr.paint().unwrap();
                }

                let mut f_sc = std::fs::File::create(format!("{d}/{tag}_trade_showcase.png")).unwrap();
                sc_surf.write_to_png(&mut f_sc).unwrap();
            }
        }
    }

    #[test]
    fn selling_stash_highlight_quad_toggle_and_arrived_auto_emit() {
        let mut book = TradeDealBook::new();
        let mut state = TradeOverlayState::default();

        // 1) Selling whisper with stash pos (4, 2) starts pending (no auto-highlight yet).
        assert!(book.ingest_log_line(
            r#"2026/05/10 14:22:18 1 1 [INFO Client 9] @From BuyerFast: Hi, I would like to buy your Grim Edge Greatsword listed for 70 exalted in Standard (stash tab "Sell 1"; position: left 4, top 2)"#
        ));
        assert!(book.drain_arrived_highlights(&state).is_empty());
        assert!(!state.is_quad_for(Some("Sell 1"), Some((4, 2))));

        // 2) Toggle `12x12` -> `24x24` Quad mode persists per tab in TradeOverlayState.
        assert!(state.toggle_quad_for(Some("Sell 1"), Some((4, 2))));
        assert!(state.is_quad_for(Some("Sell 1"), Some((4, 2))));
        assert!(state.is_quad_for(Some("sell 1"), Some((1, 1))));
        // Coordinates > 12 auto-detect Quad even before explicit toggle!
        assert!(state.is_quad_for(Some("Other Tab"), Some((18, 5))));

        // 3) Buyer joins area -> status transitions to Arrived -> auto-emits HighlightStashCell!
        assert!(book.ingest_log_line(
            "2026/05/10 14:22:30 2 2 [INFO Client 9] : BuyerFast has joined the area."
        ));
        assert_eq!(book.deals[0].status, DealStatus::Arrived);
        let emitted = book.drain_arrived_highlights(&state);
        assert_eq!(
            emitted,
            vec![TradeOverlayExtraEffect::HighlightStashCell {
                tab_name: "Sell 1".to_string(),
                col: 4,
                row: 2,
                is_quad: true,
            }]
        );

        // Duplicate area join while already Arrived MUST NOT spam duplicate highlights!
        assert!(book.ingest_log_line(
            "2026/05/10 14:22:35 3 3 [INFO Client 9] : BuyerFast has joined the area."
        ));
        assert!(book.drain_arrived_highlights(&state).is_empty());

        // 4) Rendered Selling deal card exposes BOTH clickable Stash Cell Highlight badge AND Quad toggle pill!
        let deal = &book.deals[0];
        let (w, h) = measure_trade_window_size(deal);
        let surf = ImageSurface::create(Format::ARgb32, w, h).unwrap();
        let mut hits = Vec::new();
        let mut max_scroll = 0.0;
        render_trade_surface_themed(
            &surf,
            deal,
            "",
            false,
            false,
            true,
            0.0,
            w,
            h,
            0.96,
            true,
            crate::theme::ThemeAccent::Blue,
            true,
            (-1.0, -1.0),
            &mut hits,
            &mut max_scroll,
        )
        .unwrap();
        assert!(
            hits.iter().any(|h| matches!(
                &h.action,
                TradeButtonAction::HighlightStashCell { tab_name, col: 4, row: 2 } if tab_name == "Sell 1"
            )),
            "Selling deal with stash_pos must have clickable HighlightStashCell badge"
        );
        assert!(
            hits.iter().any(|h| matches!(
                &h.action,
                TradeButtonAction::ToggleQuadStash { tab_name: Some(t), col: 4, row: 2 } if t == "Sell 1"
            )),
            "Selling deal with stash_pos must have clickable 12x12/24x24 Quad toggle pill"
        );
    }

    #[test]
    fn renders_live_watch_hit_card_actions_and_stacks_cleanly_without_overlap() {
        let mut book = TradeDealBook::new();
        book.load_demo_deals();
        let pill_id = book.deals[1].id;
        book.set_minimized(pill_id, true);

        let watch_id = book.push_live_watch_hit(LiveWatchHit {
            watch_label: "Headhunter < 40 div".to_string(),
            item_name: "Headhunter Heavy Belt".to_string(),
            price: "38 div".to_string(),
            seller: "FastFlipper".to_string(),
            whisper: Some("@FastFlipper Hi, I would like to buy your Headhunter".to_string()),
            hideout_token: Some("tok_abc123".to_string()),
        });

        // Deduplicates identical sniper hit without creating duplicate cards.
        let watch_id_dup = book.push_live_watch_hit(LiveWatchHit {
            watch_label: "Headhunter < 40 div".to_string(),
            item_name: "Headhunter Heavy Belt".to_string(),
            price: "38 div".to_string(),
            seller: "FastFlipper".to_string(),
            whisper: Some("@FastFlipper Hi, I would like to buy your Headhunter".to_string()),
            hideout_token: Some("tok_abc123".to_string()),
        });
        assert_eq!(watch_id, watch_id_dup);

        // Render watch hit card in both Dark and Light themes & verify Hideout + Whisper + Dismiss hitboxes.
        let watch_deal = book.deal_by_id(watch_id).unwrap().clone();
        let (ww, wh) = measure_trade_window_size(&watch_deal);
        assert_eq!((ww, wh), (WATCH_CARD_W, WATCH_CARD_H));
        for &dark in &[true, false] {
            let mut surf = ImageSurface::create(Format::ARgb32, ww, wh).unwrap();
            let mut hits = Vec::new();
            let mut max_scroll = 0.0;
            render_trade_surface_themed(
                &surf,
                &watch_deal,
                "",
                false,
                false,
                true,
                0.0,
                ww,
                wh,
                0.97,
                dark,
                crate::theme::ThemeAccent::Blue,
                false,
                (-1.0, -1.0),
                &mut hits,
                &mut max_scroll,
            )
            .unwrap();
            assert!(
                hits.iter().any(|h| matches!(
                    &h.action,
                    TradeButtonAction::TeleportWatchHideout { hideout_token, item_name, seller }
                        if hideout_token == "tok_abc123"
                            && item_name == "Headhunter Heavy Belt"
                            && seller == "FastFlipper"
                )),
                "Watch hit with hideout_token must expose 1-click Hideout action"
            );
            assert!(
                hits.iter().any(|h| matches!(
                    &h.action,
                    TradeButtonAction::ChatAction { text, send: true, .. }
                        if text.starts_with("@FastFlipper")
                )),
                "Watch hit with whisper must expose 1-click Whisper action"
            );
            assert!(
                hits.iter()
                    .any(|h| matches!(h.action, TradeButtonAction::DismissDeal)),
                "Watch hit must expose dismiss X button"
            );
            surf.flush();
            assert!(surf.data().unwrap().iter().any(|&b| b != 0));
            if let Ok(dir) = std::env::var("EXALTED_UI_TRADE_PREVIEW_DIR") {
                let _ = std::fs::create_dir_all(&dir);
                let tag = if dark { "dark" } else { "light" };
                let mut f =
                    std::fs::File::create(format!("{dir}/{tag}_live_watch_hit.png")).unwrap();
                surf.write_to_png(&mut f).unwrap();
            }
        }

        // Mixed-height bottom-right stack places watch card & minimized pill with zero vertical overlap!
        let (pw, ph) = measure_trade_window_size(book.deal_by_id(pill_id).unwrap());
        let anchor = GameWindowInfo {
            window: 1,
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            focused: true,
        };
        let pos = plan_bottom_right_stack(Some(anchor), 1920, 1080, &[(pill_id, pw, ph), (watch_id, ww, wh)]);
        let (_, py) = pos[&pill_id];
        let (_, wy) = pos[&watch_id];
        assert!(
            wy + wh + MINI_STACK_GAP <= py,
            "watch card ({wy}..{}) must sit cleanly above minimized pill ({py}..{}) with gap",
            wy + wh,
            py + ph
        );

        // Dismissing a watch hit drops it cleanly without polluting dormant whisper history!
        let dormant_before = book.dormant_deals.len();
        book.dismiss_by_id(watch_id);
        assert!(book.deal_by_id(watch_id).is_none());
        assert_eq!(book.dormant_deals.len(), dormant_before);
    }

    #[test]
    fn custom_quick_macros_progressive_tos_morph_currency_split_and_tamper_ledger() {
        // 1) Fractional currency & 20-stack breakdown (`<2 µs` target)
        let t_split = Instant::now();
        assert_eq!(
            compute_currency_split("1.5 div", 288.0).as_deref(),
            Some("1.5 div → 1 div + 144 ex (7×20 + 4)")
        );
        assert_eq!(
            compute_currency_split("0.5 divine", 288.0).as_deref(),
            Some("0.5 div → 144 ex (7×20 + 4)")
        );
        assert_eq!(
            compute_currency_split("2.75 div", 288.0).as_deref(),
            Some("2.75 div → 2 div + 216 ex (10×20 + 16)")
        );
        assert_eq!(
            compute_currency_split("340 ex", 288.0).as_deref(),
            Some("340 ex → 17×20 ex")
        );
        assert_eq!(compute_currency_split("12 ex", 288.0), None);
        assert_eq!(compute_currency_split("3 div", 288.0), None);
        assert!(
            t_split.elapsed() < Duration::from_millis(1),
            "compute_currency_split latency={:?}",
            t_split.elapsed()
        );

        // 2) Default Selling & Buying quick macros + ToS single-action newline stripping
        let sell_defaults = default_selling_quick_macros();
        assert_eq!(sell_defaults.len(), 4);
        assert_eq!(sell_defaults[0].label, "Wait");
        assert_eq!(sell_defaults[1].label, "Sold");
        assert!(sell_defaults[1].auto_dismiss);
        assert_eq!(sell_defaults[2].label, "Still?");
        assert_eq!(sell_defaults[3].label, "Thanks");

        let buy_defaults = default_buying_quick_macros();
        assert_eq!(buy_defaults.len(), 4);
        assert_eq!(buy_defaults[3].label, "Leave");
        assert_eq!(buy_defaults[3].template, "/leave");
        assert!(buy_defaults[3].is_command);

        let mut book = TradeDealBook::new();
        book.set_divine_to_exalted(288.0);

        // 3) Whisper Price-Tamper Scam Guard (`recent_cell_prices` + `~price` tab header!)
        assert!(book.ingest_log_line(
            r#"2027/01/02 08:10:00 1 1 [INFO Client 1] @From HonestBuyer: Hi, I would like to buy your Grim Wand listed for 1.5 divine in Standard (stash tab "Sell 1"; position: left 3, top 4)"#
        ));
        let honest_id = book.deals[0].id;
        assert_eq!(book.deals[0].price_tamper_listed, None);
        assert_eq!(
            book.deals[0].currency_split_hint.as_deref(),
            Some("1.5 div → 1 div + 144 ex (7×20 + 4)")
        );

        // Scammer alters whisper for the exact same cell `("Sell 1", 3, 4)` from `1.5 div` -> `15 ex`!
        assert!(book.ingest_log_line(
            r#"2027/01/02 08:10:05 2 2 [INFO Client 1] @From SneakyScammer: Hi, I would like to buy your Grim Wand listed for 15 exalted in Standard (stash tab "Sell 1"; position: left 3, top 4)"#
        ));
        assert_eq!(
            book.deals[1].price_tamper_listed.as_deref(),
            Some("1.5 div")
        );

        // Public buyout tab header `"~price 5 div"` catches tamper even on the very FIRST whisper!
        assert!(book.ingest_log_line(
            r#"2027/01/02 08:10:09 3 3 [INFO Client 1] @From TabEditScam: Hi, I would like to buy your Stellar Amulet listed for 5 exalted in Standard (stash tab "~price 5 divine"; position: left 1, top 1)"#
        ));
        assert_eq!(
            book.deals[2].price_tamper_listed.as_deref(),
            Some("5 div")
        );

        // Multi-line injection attempt in custom macro template is strictly stripped to 1 server action
        let safe_macro = TradeQuickMacro {
            label: "Custom".into(),
            template: "Still want {item} ({price})?\n/kick {player}".into(),
            auto_dismiss: false,
            is_command: false,
        };
        let expanded = safe_macro.expand_for_deal(&book.deals[0]);
        assert!(!expanded.contains('\n'));
        assert!(!expanded.contains("/kick"));
        assert!(expanded.contains("Grim Wand (1.5 div)"));

        // 4) Progressive 1-click=1-action ToS Button Morph (`Traded` highlights `Thanks`, click morphs `Thanks -> Kick` / `Leave`)
        book.last_active_id = Some(honest_id);
        assert!(book.ingest_log_line(
            "2027/01/02 08:10:20 4 4 [INFO Client 1] : HonestBuyer has joined the area."
        ));
        assert!(book.ingest_log_line(
            "2027/01/02 08:10:35 5 5 [INFO Client 1] : Trade accepted."
        ));
        let sell_deal = book.deal_by_id(honest_id).unwrap();
        assert_eq!(sell_deal.status, DealStatus::Traded);
        // Cell ("sell 1", 3, 4) was vacated on TradeAccepted so a new item placed there later won't false-flag!
        assert!(!book
            .recent_cell_prices
            .contains_key(&("sell 1".to_string(), 3, 4)));

        let pre_thank_btns = resolve_deal_action_buttons(sell_deal);
        let thanks_btn = pre_thank_btns
            .iter()
            .find(|b| b.label == "Thanks")
            .expect("Thanks button before morph");
        assert_eq!(thanks_btn.tone, ButtonTone::GoodSolid);
        assert!(thanks_btn.mark_thanked);

        // Click 1: user clicks `Thanks` -> `thanked` becomes true -> slot morphs in-place into `Kick`!
        book.mark_thanked_for(honest_id);
        let post_thank_btns = resolve_deal_action_buttons(book.deal_by_id(honest_id).unwrap());
        assert!(!post_thank_btns.iter().any(|b| b.label == "Thanks"));
        let kick_btn = post_thank_btns
            .iter()
            .find(|b| b.label == "Kick")
            .expect("Thanks must morph into Kick on Selling card");
        assert_eq!(kick_btn.chat_text.as_deref(), Some("/kick HonestBuyer"));
        assert!(kick_btn.auto_dismiss);

        // Buying card progressive morph: `Thanks` -> `Leave` (`/leave`) + Cairo surface render check
        book.open_direct_deal(DirectTradeDeal {
            direction: TradeDirection::Buying,
            player: "SellerPro".into(),
            item_name: "Ingenuity".into(),
            price: Some("1.5 div".into()),
            stash_tab: None,
            stash_pos: None,
            raw_whisper: Some("@SellerPro Hi, WTB Ingenuity".into()),
            presence: PlayerPresence::Online,
        });
        let buy_id = book.last_active_id.unwrap();
        book.deal_by_id_mut(buy_id).unwrap().status = DealStatus::Traded;
        let buy_pre = resolve_deal_action_buttons(book.deal_by_id(buy_id).unwrap());
        assert_eq!(buy_pre[2].label, "Thanks");
        assert_eq!(buy_pre[2].tone, ButtonTone::GoodSolid);
        assert_eq!(buy_pre[3].label, "Leave");

        book.mark_thanked_for(buy_id);
        let buy_post = resolve_deal_action_buttons(book.deal_by_id(buy_id).unwrap());
        assert_eq!(buy_post[2].label, "Leave");
        assert_eq!(buy_post[2].chat_text.as_deref(), Some("/leave"));
        assert_eq!(buy_post[3].label, "Close");

        // Render tampered Selling card with currency split to verify Cairo drawing & hitboxes
        let tampered_deal = &book.deals[1];
        let (tw, th) = measure_trade_window_size(tampered_deal);
        let surf = ImageSurface::create(Format::ARgb32, tw, th).unwrap();
        let mut hits = Vec::new();
        let mut max_sc = 0.0;
        render_trade_surface_themed(
            &surf,
            tampered_deal,
            "",
            false,
            false,
            true,
            0.0,
            tw,
            th,
            0.96,
            true,
            crate::theme::ThemeAccent::Blue,
            false,
            (-1.0, -1.0),
            &mut hits,
            &mut max_sc,
        )
        .unwrap();
        assert!(hits.iter().any(|h| matches!(
            &h.action,
            TradeButtonAction::ChatAction { auto_dismiss: true, .. }
        )));

        // 5) Persistent `TradeHistoryLedger`: Perth AWST (`UTC+8`) formatting & 100-entry ring cap
        // 2027-01-02 00:00:00 UTC == 2027-01-02 08:00:00 AWST
        assert_eq!(
            format_epoch_awst(1_798_848_000),
            "2027-01-02 08:00:00 AWST"
        );
        assert_eq!(book.history_ledger.entries.len(), 1);
        assert!(book.history_ledger.entries[0]
            .timestamp_awst
            .ends_with(" AWST"));
        assert_eq!(book.history_ledger.entries[0].player, "HonestBuyer");

        let mut capped_ledger = TradeHistoryLedger::default();
        for i in 0..115u64 {
            capped_ledger.record_completed_deal(book.deal_by_id(honest_id).unwrap(), 1_798_848_000 + i);
        }
        assert_eq!(capped_ledger.entries.len(), MAX_TRADE_HISTORY_ENTRIES);
        assert_eq!(capped_ledger.entries[0].epoch_s, 1_798_848_000 + 15);
        assert_eq!(capped_ledger.newest_first()[0].epoch_s, 1_798_848_000 + 114);

        let tmp_path = std::env::temp_dir().join(format!(
            "exalted_ui_trade_history_test_{}.json",
            std::process::id()
        ));
        capped_ledger.save_to_path(&tmp_path).expect("save ledger");
        let reloaded = TradeHistoryLedger::load_from_path(&tmp_path);
        let _ = std::fs::remove_file(&tmp_path);
        assert_eq!(reloaded.entries.len(), MAX_TRADE_HISTORY_ENTRIES);
        assert_eq!(reloaded, capped_ledger);
    }
}
