//! Isolated, auditable Path of Exile 2 account session manager for optional one-click
//! Travel to Hideout on Instant Buyout (Merchant Tab) listings.
//!
//! Security guarantees:
//! - 100% opt-in and off by default; Exalted-UI works anonymously without signing in.
//! - Routine Price Checks and Market Searches stay anonymous; session cookies are ONLY sent
//!   when verifying sign-in against `https://www.pathofexile.com/my-account` (with redirects
//!   disabled) or when the player explicitly clicks `Hideout` on an Instant Buyout listing.
//! - Passwords never touch Exalted-UI (login runs on official `https://www.pathofexile.com/login`
//!   inside a temporary isolated window that exits immediately after server-verified sign-in).
//! - Stored locally only: Windows DPAPI (`CryptProtectData`, tied to the current Windows user)
//!   or Linux Secret Service keyring / owner-only `0600` local file.
//! - Hard domain lock: cookies are ONLY attached to `https://www.pathofexile.com/api/trade2/...`
//!   (and `https://www.pathofexile.com/my-account` with redirects disabled during verification),
//!   and never sent to economy, wiki, CDN, GitHub, logs, error messages, or bug reports.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::fs;
#[cfg(not(target_os = "windows"))]
use std::io::{BufRead, BufReader};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(not(target_os = "windows"))]
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::config::config_dir;

#[cfg(target_os = "windows")]
const DPAPI_ENTROPY: &[u8] = b"Exalted-UI-PoE2-Session-v1";

const ACCOUNT_VERIFY_URL: &str = "https://www.pathofexile.com/my-account";
const VERIFY_USER_AGENT: &str = "exalted-ui/0.1 (native-rust-poe2)";

/// Authoritative server-side verification result from `GET https://www.pathofexile.com/my-account`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountVerifyResult {
    /// Confirmed signed in (`HTTP 200`), with optional account display name (e.g. `Exile#1234`).
    SignedIn { account_name: Option<String> },
    /// Confirmed signed out / guest / expired cookie (`HTTP 401` or redirect to `/login`).
    SignedOut,
}

/// Authenticated Path of Exile 2 website session kept strictly local and redacted in all logs.
#[derive(Clone, Serialize, Deserialize)]
pub struct PoeSession {
    poesessid: String,
    #[serde(default)]
    cf_clearance: Option<String>,
    #[serde(default)]
    user_agent: Option<String>,
    #[serde(default)]
    account_name: Option<String>,
    #[serde(default)]
    oauth_access_token: Option<String>,
    #[serde(default)]
    connected_at_epoch_s: u64,
}

impl fmt::Debug for PoeSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PoeSession")
            .field("connected", &true)
            .field("account_name", &self.account_name)
            .field("poesessid", &"[REDACTED]")
            .field("has_cf_clearance", &self.cf_clearance.is_some())
            .field("has_oauth_token", &self.oauth_access_token.is_some())
            .field("connected_at_epoch_s", &self.connected_at_epoch_s)
            .finish()
    }
}

impl Drop for PoeSession {
    fn drop(&mut self) {
        zeroize_string(&mut self.poesessid);
        if let Some(ref mut cf) = self.cf_clearance {
            zeroize_string(cf);
        }
        if let Some(ref mut tok) = self.oauth_access_token {
            zeroize_string(tok);
        }
    }
}

pub fn zeroize_string(s: &mut String) {
    // SAFETY: Writing ASCII zero bytes (`0u8`) over a String's backing buffer keeps valid UTF-8.
    unsafe {
        for b in s.as_bytes_mut() {
            std::ptr::write_volatile(b, 0);
        }
    }
    s.clear();
}

impl PoeSession {
    pub fn new(
        poesessid: String,
        cf_clearance: Option<String>,
        user_agent: Option<String>,
    ) -> std::result::Result<Self, String> {
        let clean_sess = sanitize_poesessid_token(&poesessid).ok_or_else(|| {
            "Invalid Path of Exile session ID (expected 16–128 characters without spaces or quotes)"
                .to_string()
        })?;
        let clean_cf = cf_clearance.and_then(|c| sanitize_cf_clearance_token(&c));
        let clean_ua = user_agent
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty() && u.len() <= 240 && !u.bytes().any(|b| b < 0x20 || b == 0x7f));
        Ok(Self {
            poesessid: clean_sess,
            cf_clearance: clean_cf,
            user_agent: clean_ua,
            account_name: None,
            oauth_access_token: None,
            connected_at_epoch_s: now_epoch_s(),
        })
    }

    pub fn with_account_name(mut self, account_name: Option<String>) -> Self {
        self.account_name = account_name
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s.chars().count() <= 64);
        self
    }

    #[allow(dead_code)]
    pub fn with_oauth_access_token(mut self, token: Option<String>) -> Self {
        self.oauth_access_token = token.and_then(|t| sanitize_oauth_bearer_token(&t));
        self
    }

    pub fn account_name(&self) -> Option<&str> {
        self.account_name.as_deref()
    }

    /// Build the `Cookie` header ONLY if `url` passes the strict `pathofexile.com/api/trade2/`
    /// domain lock. Returns `None` for every other host or scheme.
    pub fn cookie_header_for_url(&self, url: &str) -> Option<String> {
        if !is_poe_session_allowed_url(url) {
            return None;
        }
        self.build_cookie_value()
    }

    /// Build the `Cookie` header ONLY if `url` passes the strict official PoE2 Item Filter
    /// cloud API allowlist (`https://api.pathofexile.com/item-filter[/<id>][?validate=true]`).
    /// Returns `None` for every other host, scheme, or path.
    #[allow(dead_code)]
    pub fn cookie_header_for_item_filter_api(&self, url: &str) -> Option<String> {
        if !is_poe_item_filter_api_url(url) {
            return None;
        }
        self.build_cookie_value()
    }

    /// Build the `Authorization: Bearer ...` header ONLY when an OAuth access token is present
    /// and `url` passes the strict official PoE2 Item Filter cloud API allowlist.
    #[allow(dead_code)]
    pub fn bearer_header_for_item_filter_api(&self, url: &str) -> Option<String> {
        if !is_poe_item_filter_api_url(url) {
            return None;
        }
        self.oauth_access_token
            .as_deref()
            .map(|tok| format!("Bearer {tok}"))
    }

    fn build_cookie_value(&self) -> Option<String> {
        if let Some(ref cf) = self.cf_clearance {
            Some(format!("POESESSID={}; cf_clearance={}", self.poesessid, cf))
        } else {
            Some(format!("POESESSID={}", self.poesessid))
        }
    }

    /// Only return a custom `User-Agent` when paired with an explicit `cf_clearance` token.
    /// Sending a browser User-Agent without a matching clearance cookie causes Cloudflare mismatches.
    pub fn user_agent(&self) -> Option<&str> {
        if self.cf_clearance.is_some() {
            self.user_agent.as_deref()
        } else {
            None
        }
    }
}

/// Strict domain & path allowlist for attaching a Path of Exile session cookie.
/// Only encrypted HTTPS requests to official `www.pathofexile.com/api/trade2/...` are permitted.
pub fn is_poe_session_allowed_url(url: &str) -> bool {
    const PREFIX: &str = "https://www.pathofexile.com/api/trade2/";
    let trimmed = url.trim();
    let Some(rest) = trimmed.strip_prefix(PREFIX) else {
        return false;
    };
    if rest.is_empty() {
        return false;
    }
    if trimmed.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return false;
    }
    if rest.contains('@') || rest.contains('\\') || rest.contains("..") {
        return false;
    }
    true
}

/// Strict domain & path allowlist for the official Path of Exile 2 Item Filter cloud API.
/// Permits ONLY encrypted HTTPS calls to `https://api.pathofexile.com/item-filter` or
/// `https://api.pathofexile.com/item-filter/<safe_id>` (each with optional `?validate=true`).
#[allow(dead_code)]
pub fn is_poe_item_filter_api_url(url: &str) -> bool {
    const BASE: &str = "https://api.pathofexile.com/item-filter";
    let trimmed = url.trim();
    if trimmed.bytes().any(|b| b <= 0x20 || b == 0x7f)
        || trimmed.contains('@')
        || trimmed.contains('\\')
        || trimmed.contains("..")
    {
        return false;
    }
    let Some(rest) = trimmed.strip_prefix(BASE) else {
        return false;
    };
    let (path_part, query_part) = match rest.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (rest, None),
    };
    if let Some(q) = query_part {
        if q != "validate=true" {
            return false;
        }
    }
    if path_part.is_empty() {
        return true;
    }
    let Some(id) = path_part.strip_prefix('/') else {
        return false;
    };
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

#[allow(dead_code)]
fn sanitize_oauth_bearer_token(raw: &str) -> Option<String> {
    let t = raw
        .trim()
        .strip_prefix("Bearer ")
        .or_else(|| raw.trim().strip_prefix("bearer "))
        .unwrap_or(raw.trim())
        .trim();
    if t.len() < 16 || t.len() > 4096 {
        return None;
    }
    if !t
        .bytes()
        .all(|b| (0x21..=0x7e).contains(&b) && !matches!(b, b'"' | b'\\' | b';'))
    {
        return None;
    }
    Some(t.to_string())
}

/// Validate a `POESESSID` token (strict URL-safe token chars; blocks whitespace, control chars,
/// quotes, semicolons, and header-injection separators).
pub fn sanitize_poesessid_token(raw: &str) -> Option<String> {
    let t = raw.trim().trim_matches('"');
    let t = t
        .strip_prefix("POESESSID=")
        .or_else(|| t.strip_prefix("poesessid="))
        .unwrap_or(t)
        .trim();
    if t.len() < 16 || t.len() > 128 {
        return None;
    }
    if !t.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~')
    }) {
        return None;
    }
    Some(t.to_string())
}

/// Validate an optional Cloudflare `cf_clearance` cookie using RFC 6265 safe cookie-octets
/// (`0x21..=0x7E` excluding whitespace, DQUOTE, comma, semicolon, and backslash).
/// Real Cloudflare `cf_clearance` tokens on `pathofexile.com` routinely exceed 1,000 bytes,
/// so we allow up to 4,096 bytes while remaining 100% immune to HTTP header/cookie injection.
pub fn sanitize_cf_clearance_token(raw: &str) -> Option<String> {
    let t = raw.trim().trim_matches('"');
    if t.len() < 8 || t.len() > 4096 {
        return None;
    }
    if !t.bytes().all(|b| {
        (0x21..=0x7e).contains(&b) && !matches!(b, b'"' | b',' | b';' | b'\\')
    }) {
        return None;
    }
    Some(t.to_string())
}

/// Verify a `PoeSession` directly against official `https://www.pathofexile.com/my-account`
/// with redirects disabled (`redirects(0)`) so cookies can never follow redirects anywhere.
///
/// Always proves whether Rust's HTTP stack can actually use this session:
/// - `200 OK` -> `SignedIn { account_name }` (returns the player's account name when present)
/// - `401` or `3xx` to `/login` -> `SignedOut` (guest or expired cookie)
pub fn verify_poe_session_live(
    session: &PoeSession,
) -> std::result::Result<AccountVerifyResult, String> {
    let cookie = session
        .build_cookie_value()
        .ok_or_else(|| "Invalid Path of Exile session token".to_string())?;
    let ua = session.user_agent().unwrap_or(VERIFY_USER_AGENT);
    verify_raw_cookie_live(&cookie, ua)
}

fn verify_raw_cookie_live(
    cookie_header: &str,
    user_agent: &str,
) -> std::result::Result<AccountVerifyResult, String> {
    let agent = crate::actions::http_agent_builder()
        .redirects(0)
        .timeout(Duration::from_secs(10))
        .user_agent(user_agent)
        .build();
    let (status, location, body) = fetch_poe_verify_url(&agent, ACCOUNT_VERIFY_URL, cookie_header)?;
    let parsed = parse_my_account_response(status, location.as_deref(), &body);
    match parsed {
        Ok(AccountVerifyResult::SignedIn { account_name }) => {
            // If /my-account redirected straight to /account/view-profile/<slug>, try 1 strictly
            // same-origin GET to read the canonical display name (e.g. `Exile#1234`), falling back
            // gracefully to the slug-derived name if that optional follow-up fails.
            if (300..=399).contains(&status) {
                if let Some(next_url) = location.as_deref().and_then(resolve_same_origin_poe_url) {
                    if let Ok((200, _, next_body)) =
                        fetch_poe_verify_url(&agent, &next_url, cookie_header)
                    {
                        if let Some(exact) = extract_poe_account_name(&next_body) {
                            return Ok(AccountVerifyResult::SignedIn {
                                account_name: Some(exact),
                            });
                        }
                    }
                }
            }
            Ok(AccountVerifyResult::SignedIn { account_name })
        }
        Err(_) if (300..=399).contains(&status) => {
            // Follow at most 1 strictly same-origin redirect on www.pathofexile.com (never sending
            // session cookies to any external host) in case GGG routes /my-account through another
            // authenticated account endpoint.
            if let Some(next_url) = location.as_deref().and_then(resolve_same_origin_poe_url) {
                let low = next_url.to_ascii_lowercase();
                if !is_signed_out_redirect_location(&low) {
                    let (st2, loc2, body2) =
                        fetch_poe_verify_url(&agent, &next_url, cookie_header)?;
                    return parse_my_account_response(st2, loc2.as_deref(), &body2);
                }
            }
            parsed
        }
        other => other,
    }
}

fn fetch_poe_verify_url(
    agent: &ureq::Agent,
    url: &str,
    cookie_header: &str,
) -> std::result::Result<(u16, Option<String>, String), String> {
    if !url.starts_with("https://www.pathofexile.com/")
        || url.bytes().any(|b| b <= 0x20 || b == 0x7f)
        || url.contains('@')
        || url.contains('\\')
        || url.contains("..")
    {
        return Err("Blocked account verification request to untrusted URL.".to_string());
    }
    const MAX_VERIFY_BODY_BYTES: usize = 2 * 1024 * 1024;
    let read_capped = |resp: ureq::Response| -> std::result::Result<String, String> {
        let mut buf = Vec::with_capacity(16_384);
        resp.into_reader()
            .take((MAX_VERIFY_BODY_BYTES + 1) as u64)
            .read_to_end(&mut buf)
            .map_err(|_| "Interrupted while reading account verification response.".to_string())?;
        if buf.len() > MAX_VERIFY_BODY_BYTES {
            return Err("Account verification response exceeded safety size limit.".to_string());
        }
        Ok(String::from_utf8_lossy(&buf).into_owned())
    };
    match agent
        .get(url)
        .set("Cookie", cookie_header)
        .set("Accept", "text/html,application/xhtml+xml")
        .call()
    {
        Ok(resp) => {
            let status = resp.status();
            let location = resp.header("location").map(|s| s.to_string());
            let body = if status == 200 {
                read_capped(resp)?
            } else {
                String::new()
            };
            Ok((status, location, body))
        }
        Err(ureq::Error::Status(code, resp)) => {
            let location = resp.header("location").map(|s| s.to_string());
            let body = read_capped(resp).unwrap_or_default();
            Ok((code, location, body))
        }
        Err(ureq::Error::Transport(t)) => {
            let scrubbed = crate::trade::sanitize_trade_error_text(&t.to_string());
            Err(format!(
                "Could not reach pathofexile.com to verify sign-in ({scrubbed})"
            ))
        }
    }
}

fn resolve_same_origin_poe_url(location: &str) -> Option<String> {
    let trimmed = location.trim();
    if trimmed.is_empty() || trimmed.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("https://www.pathofexile.com/") {
        if rest.contains('@') || rest.contains('\\') || rest.contains("..") {
            return None;
        }
        return Some(trimmed.to_string());
    }
    if trimmed.starts_with('/') && !trimmed.starts_with("//") {
        if trimmed.contains('@') || trimmed.contains('\\') || trimmed.contains("..") {
            return None;
        }
        return Some(format!("https://www.pathofexile.com{trimmed}"));
    }
    None
}

fn is_signed_out_redirect_location(lower_loc: &str) -> bool {
    lower_loc.contains("/login")
        || lower_loc.contains("/oauth")
        || lower_loc.contains("/openid")
        || lower_loc.contains("/two-factor")
        || lower_loc.contains("steamcommunity.com")
        || lower_loc.contains("epicgames.com")
        || lower_loc.contains("login.live.com")
        || lower_loc.contains("sony.com")
}

/// Verify a freshly captured `(poesessid, cf_clearance, user_agent)` tuple directly from Rust.
/// Prefers clean `POESESSID`-only auth with Exalted-UI's own `User-Agent` (avoiding Cloudflare
/// browser-TLS mismatch); only falls back to pairing `(cf_clearance, user_agent)` if clean auth
/// receives HTTP 403.
fn verify_and_build_session(
    poesessid: &str,
    cf_clearance: Option<&str>,
    user_agent: Option<&str>,
) -> std::result::Result<Option<PoeSession>, String> {
    let base = PoeSession::new(poesessid.to_string(), None, None)?;
    match verify_poe_session_live(&base) {
        Ok(AccountVerifyResult::SignedIn { account_name }) => {
            Ok(Some(base.with_account_name(account_name)))
        }
        Ok(AccountVerifyResult::SignedOut) => Ok(None),
        Err(err) => {
            // If Cloudflare challenged clean UA (HTTP 403) and the browser provided cf_clearance + UA,
            // try pairing them and verify live before accepting.
            if err.contains("403") && cf_clearance.is_some() {
                let paired = PoeSession::new(
                    poesessid.to_string(),
                    cf_clearance.map(|s| s.to_string()),
                    user_agent.map(|s| s.to_string()),
                )?;
                return match verify_poe_session_live(&paired) {
                    Ok(AccountVerifyResult::SignedIn { account_name }) => {
                        Ok(Some(paired.with_account_name(account_name)))
                    }
                    Ok(AccountVerifyResult::SignedOut) => Ok(None),
                    Err(e2) => Err(e2),
                };
            }
            Err(err)
        }
    }
}

fn parse_my_account_response(
    status: u16,
    location: Option<&str>,
    body: &str,
) -> std::result::Result<AccountVerifyResult, String> {
    match status {
        200 => {
            // Guard against Cloudflare challenge HTML returning 200 on weird proxies.
            if body.contains("<title>Just a moment...</title>")
                || body.contains("cf-browser-verification")
            {
                return Err(
                    "Cloudflare temporarily challenged verification — please retry in a moment."
                        .to_string(),
                );
            }
            // Confirm it's genuinely an authenticated page rather than a login form.
            let lower = body.to_ascii_lowercase();
            let account_name = extract_poe_account_name(body);
            if account_name.is_some()
                || lower.contains("/logout")
                || lower.contains("my-account")
                || lower.contains("loggedinstatus")
            {
                Ok(AccountVerifyResult::SignedIn { account_name })
            } else {
                Ok(AccountVerifyResult::SignedOut)
            }
        }
        401 => Ok(AccountVerifyResult::SignedOut),
        300..=399 => {
            if let Some(loc) = location {
                let l = loc.to_ascii_lowercase();
                if is_signed_out_redirect_location(&l) {
                    return Ok(AccountVerifyResult::SignedOut);
                }
                // On pathofexile.com, GET /my-account commonly returns HTTP 302 straight to
                // `/account/view-profile/<AccountSlug>` for authenticated players (including Steam,
                // Epic, PlayStation, Xbox, and GGG email accounts).
                if let Some(name) = extract_poe_account_name_from_profile_url(loc) {
                    return Ok(AccountVerifyResult::SignedIn {
                        account_name: Some(name),
                    });
                }
            }
            Err(format!(
                "Unexpected redirect while verifying Path of Exile account (HTTP {status})."
            ))
        }
        403 => Err(
            "Cloudflare temporarily challenged account verification (HTTP 403) — wait a moment and try again."
                .to_string(),
        ),
        other => Err(format!(
            "pathofexile.com returned HTTP {other} while verifying your sign-in."
        )),
    }
}

fn extract_poe_account_name_from_profile_url(url_or_path: &str) -> Option<String> {
    const MARKER: &str = "/account/view-profile/";
    let start = url_or_path.find(MARKER)? + MARKER.len();
    let rest = &url_or_path[start..];
    let path_end = rest
        .find(['"', '\'', '/', '?', '#', '>', ' '])
        .unwrap_or(rest.len());
    let decoded = percent_decode_simple(&rest[..path_end]);
    let trimmed = decoded.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 64 {
        return None;
    }
    // PoE2 profile URLs encode `AccountName#1234` as `AccountName-1234`.
    if let Some((base, disc)) = trimmed.rsplit_once('-') {
        if !base.is_empty() && disc.len() == 4 && disc.bytes().all(|b| b.is_ascii_digit()) {
            return Some(format!("{base}#{disc}"));
        }
    }
    Some(trimmed.to_string())
}

fn extract_poe_account_name(html: &str) -> Option<String> {
    const MARKER: &str = "/account/view-profile/";
    let start = html.find(MARKER)? + MARKER.len();
    let rest = &html[start..];
    let path_end = rest
        .find(['"', '\'', '/', '?', '#', '>', ' '])
        .unwrap_or(rest.len());
    let from_path = extract_poe_account_name_from_profile_url(&format!("{MARKER}{}", &rest[..path_end]));
    let from_text = rest
        .find('>')
        .map(|open| &rest[open + 1..])
        .and_then(|text| text.find("</a>").map(|close| &text[..close]))
        .map(|text| {
            text.trim()
                .replace("&amp;", "&")
                .replace("&#039;", "'")
                .replace("&#39;", "'")
                .replace("&quot;", "\"")
        })
        .filter(|text| !text.is_empty() && !text.contains('<'));
    from_text
        .or(from_path)
        .filter(|name| name.chars().count() <= 64)
}

fn percent_decode_simple(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn now_epoch_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(target_os = "windows")]
fn session_file_path() -> PathBuf {
    config_dir().join("poe_session.dpapi")
}

#[cfg(not(target_os = "windows"))]
fn session_file_path() -> PathBuf {
    config_dir().join("poe_session.dat")
}

/// Quick check whether a connected Path of Exile 2 session is currently saved locally.
pub fn has_saved_poe_session() -> bool {
    load_poe_session().is_some()
}

/// Return the saved Path of Exile 2 account name if a session is stored locally.
pub fn saved_poe_account_name() -> Option<String> {
    load_poe_session().and_then(|s| s.account_name().map(|n| n.to_string()))
}

/// Save a validated Path of Exile 2 session locally using OS-level protection.
pub fn save_poe_session(session: &PoeSession) -> std::result::Result<(), String> {
    let mut json = serde_json::to_string(session)
        .map_err(|e| format!("Failed serializing session: {e}"))?;
    let res = save_protected_bytes(json.as_bytes());
    zeroize_string(&mut json);
    res
}

/// Load the locally saved Path of Exile 2 session if present and valid.
pub fn load_poe_session() -> Option<PoeSession> {
    let mut raw_bytes = load_protected_bytes()?;
    let parsed = serde_json::from_slice::<PoeSession>(&raw_bytes).ok();
    for b in &mut raw_bytes {
        unsafe {
            std::ptr::write_volatile(b, 0);
        }
    }
    let mut sess = parsed?;
    // Re-validate token hygiene on load
    sess.poesessid = sanitize_poesessid_token(&sess.poesessid)?;
    sess.cf_clearance = sess
        .cf_clearance
        .take()
        .and_then(|c| sanitize_cf_clearance_token(&c));
    Some(sess)
}

/// Immediately wipe any locally stored Path of Exile 2 session from disk and system keyring.
pub fn clear_poe_session() {
    #[cfg(not(target_os = "windows"))]
    {
        let _ = Command::new("secret-tool")
            .args(["clear", "service", "exalted-ui", "account", "poe2-session"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let path = session_file_path();
    if path.exists() {
        if let Ok(meta) = fs::metadata(&path) {
            let zeros = vec![0u8; (meta.len() as usize).clamp(32, 8192)];
            let _ = fs::write(&path, zeros);
        }
        let _ = fs::remove_file(&path);
    }
}

#[cfg(target_os = "windows")]
fn dpapi_protect(plaintext: &[u8]) -> std::result::Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::{GetLastError, LocalFree, HLOCAL};
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CRYPT_INTEGER_BLOB};

    let data_in = CRYPT_INTEGER_BLOB {
        cbData: plaintext.len() as u32,
        pbData: plaintext.as_ptr() as *mut u8,
    };
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: DPAPI_ENTROPY.len() as u32,
        pbData: DPAPI_ENTROPY.as_ptr() as *mut u8,
    };
    let mut data_out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptProtectData(
            &data_in,
            std::ptr::null(),
            &entropy,
            std::ptr::null(),
            std::ptr::null(),
            0, // Current Windows user account only
            &mut data_out,
        )
    };
    if ok == 0 || data_out.pbData.is_null() {
        let code = unsafe { GetLastError() };
        return Err(format!("Windows DPAPI encryption failed (code {code})"));
    }
    let encrypted = unsafe {
        let slice = std::slice::from_raw_parts(data_out.pbData, data_out.cbData as usize);
        let vec = slice.to_vec();
        LocalFree(data_out.pbData as HLOCAL);
        vec
    };
    Ok(encrypted)
}

#[cfg(target_os = "windows")]
fn dpapi_unprotect(ciphertext: &[u8]) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::{LocalFree, HLOCAL};
    use windows_sys::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};

    if ciphertext.is_empty() {
        return None;
    }
    let data_in = CRYPT_INTEGER_BLOB {
        cbData: ciphertext.len() as u32,
        pbData: ciphertext.as_ptr() as *mut u8,
    };
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: DPAPI_ENTROPY.len() as u32,
        pbData: DPAPI_ENTROPY.as_ptr() as *mut u8,
    };
    let mut data_out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptUnprotectData(
            &data_in,
            std::ptr::null_mut(),
            &entropy,
            std::ptr::null(),
            std::ptr::null(),
            0,
            &mut data_out,
        )
    };
    if ok == 0 || data_out.pbData.is_null() {
        return None;
    }
    let plain = unsafe {
        let slice = std::slice::from_raw_parts(data_out.pbData, data_out.cbData as usize);
        let vec = slice.to_vec();
        std::ptr::write_bytes(data_out.pbData, 0, data_out.cbData as usize);
        LocalFree(data_out.pbData as HLOCAL);
        vec
    };
    Some(plain)
}

#[cfg(target_os = "windows")]
fn save_protected_bytes(plaintext: &[u8]) -> std::result::Result<(), String> {
    let encrypted = dpapi_protect(plaintext)?;
    let path = session_file_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating config dir: {e}"))?;
    }
    fs::write(&path, encrypted).map_err(|e| format!("Failed writing encrypted session: {e}"))
}

#[cfg(target_os = "windows")]
fn load_protected_bytes() -> Option<Vec<u8>> {
    let raw = fs::read(session_file_path()).ok()?;
    dpapi_unprotect(&raw)
}

#[cfg(not(target_os = "windows"))]
fn save_protected_bytes(plaintext: &[u8]) -> std::result::Result<(), String> {
    // 1) Prefer desktop Secret Service keyring (`secret-tool`) when available and unlocked.
    if let Ok(mut child) = Command::new("secret-tool")
        .args([
            "store",
            "--label=Exalted-UI Path of Exile 2 Session",
            "service",
            "exalted-ui",
            "account",
            "poe2-session",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(plaintext);
        }
        if child.wait().is_ok_and(|s| s.success()) {
            let _ = fs::remove_file(session_file_path());
            return Ok(());
        }
    }

    // 2) Fallback: strict owner-only 0600 file inside `~/.config/exalted-ui/`.
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let path = session_file_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating config dir: {e}"))?;
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
    let mut f = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| format!("Failed opening session file: {e}"))?;
    f.write_all(plaintext)
        .map_err(|e| format!("Failed saving session file: {e}"))?;
    let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn load_protected_bytes() -> Option<Vec<u8>> {
    if let Ok(out) = Command::new("secret-tool")
        .args(["lookup", "service", "exalted-ui", "account", "poe2-session"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    {
        if out.status.success() && !out.stdout.is_empty() {
            return Some(out.stdout);
        }
    }
    fs::read(session_file_path()).ok()
}

#[cfg(not(target_os = "windows"))]
#[derive(Deserialize)]
struct StreamedCookieCandidate {
    poesessid: String,
    #[serde(default)]
    cf_clearance: Option<String>,
    #[serde(default)]
    user_agent: Option<String>,
    #[serde(default)]
    browser_verified: bool,
    #[serde(default)]
    account_name: Option<String>,
    #[serde(default)]
    force: bool,
}

/// Launch a temporary, isolated official `https://www.pathofexile.com/login` window.
/// Verifies every `POESESSID` cookie directly against `https://www.pathofexile.com/my-account`
/// from Rust (zero brittle DOM selector guessing!) and closes the login window immediately once
/// a real signed-in session is confirmed.
pub fn launch_ephemeral_poe_login(
    cancel_flag: Arc<AtomicBool>,
) -> std::result::Result<PoeSession, String> {
    if cancel_flag.load(Ordering::Relaxed) {
        return Err("Sign-in cancelled".to_string());
    }
    #[cfg(not(target_os = "windows"))]
    {
        match try_linux_webkit_login(&cancel_flag) {
            Ok(sess) => return Ok(sess),
            Err(e) if e.starts_with("USER_CLOSED:") => {
                return Err(e.trim_start_matches("USER_CLOSED:").to_string());
            }
            Err(e) if e == "CANCELLED" => return Err("Sign-in cancelled".to_string()),
            Err(_) => {
                if cancel_flag.load(Ordering::Relaxed) {
                    return Err("Sign-in cancelled".to_string());
                }
                // Fall back to an isolated temporary Chromium/Edge/Chrome window if WebKit2 is absent.
            }
        }
    }
    try_ephemeral_browser_cdp_login(&cancel_flag)
}

#[cfg(not(target_os = "windows"))]
fn try_linux_webkit_login(
    cancel_flag: &Arc<AtomicBool>,
) -> std::result::Result<PoeSession, String> {
    // Ephemeral GTK3 + WebKit2 sign-in helper.
    // Never guesses login state from fragile CSS selectors — simply streams every newly observed
    // `POESESSID` cookie for `pathofexile.com` to stdout so Rust verifies it live against
    // `https://www.pathofexile.com/my-account` and closes this helper the instant login succeeds.
    const SCRIPT: &str = r#"
import json, sys, urllib.parse
import gi
gi.require_version('Gtk', '3.0')
try:
    gi.require_version('WebKit2', '4.1')
except ValueError:
    gi.require_version('WebKit2', '4.0')
from gi.repository import Gtk, GLib, WebKit2

def scheme_allowed(url):
    try:
        p = urllib.parse.urlparse(url)
    except Exception:
        return False
    if p.scheme in ('about', 'data', 'blob'):
        return True
    return p.scheme == 'https' and bool(p.hostname)

ctx = WebKit2.WebContext.new_ephemeral()
cm = ctx.get_cookie_manager()
win = Gtk.Window(title='Sign in to Path of Exile — pathofexile.com')
win.set_default_size(900, 720)
win.set_position(Gtk.WindowPosition.CENTER)

wv = WebKit2.WebView.new_with_context(ctx)
win.add(wv)

state = {'last_key': None, 'ua': None, 'closing': False, 'polling': False, 'verified': False, 'account_name': None}

def emit_cookies(cookies, force=False):
    cf = None
    sess_vals = []
    for c in cookies:
        dom = (c.get_domain() or '').lower().lstrip('.')
        if dom and not (
            dom == 'pathofexile.com'
            or dom.endswith('.pathofexile.com')
            or dom == 'pathofexile2.com'
            or dom.endswith('.pathofexile2.com')
        ):
            continue
        name = c.get_name()
        val = c.get_value()
        if name == 'cf_clearance' and val:
            cf = val
        elif name == 'POESESSID' and val and len(val) >= 16:
            if val not in sess_vals:
                sess_vals.append(val)
    for sv in sess_vals:
        key = (sv, cf, state['verified'], state['account_name'])
        changed = key != state['last_key']
        if changed:
            state['last_key'] = key
        # Always stream on cookie change, page navigation/close (`force`), or periodic tick so
        # Rust detects both rotated POESESSIDs AND in-place guest->authenticated session promotion!
        sys.stdout.write(json.dumps({
            'poesessid': sv,
            'cf_clearance': cf,
            'user_agent': state['ua'],
            'browser_verified': bool(state['verified']),
            'account_name': state['account_name'],
            'force': bool(force or changed),
        }) + '\n')
        sys.stdout.flush()

def probe_logged_in_dom():
    uri = (wv.get_uri() or '').lower()
    if 'pathofexile.com' not in uri and 'pathofexile2.com' not in uri:
        return
    if any(p in uri for p in ('/login', '/oauth', '/openid', '/two-factor')):
        return
    if hasattr(wv, 'evaluate_javascript'):
        js = r"""(function(){
          var a = document.querySelector('a[href*="/account/view-profile/"]');
          var out = document.querySelector('a[href*="/logout"]');
          var logged = !!(a || out || document.querySelector('.loggedInStatus'));
          var name = a ? (a.textContent || '').trim() : null;
          if (!name && a && a.getAttribute('href')) name = a.getAttribute('href');
          return JSON.stringify({ok: logged, name: name});
        })()"""
        def on_eval(view, res):
            try:
                val = view.evaluate_javascript_finish(res)
                raw = val.to_string()
                if raw and raw.startswith('{'):
                    obj = json.loads(raw)
                    if obj.get('ok'):
                        state['verified'] = True
                        if obj.get('name'):
                            state['account_name'] = obj.get('name')
            except Exception:
                pass
        try:
            wv.evaluate_javascript(js, -1, None, None, None, on_eval)
        except Exception:
            pass

def poll_cookies(quit_after=False, force=False):
    if state['polling'] and not quit_after:
        return True
    state['polling'] = True
    def on_done(mgr, res):
        try:
            cookies = mgr.get_cookies_finish(res)
            emit_cookies(cookies, force=(force or quit_after))
        except Exception:
            pass
        state['polling'] = False
        if quit_after:
            Gtk.main_quit()
    try:
        cm.get_cookies('https://www.pathofexile.com/', None, on_done)
    except Exception:
        state['polling'] = False
        if quit_after:
            Gtk.main_quit()
    return not state['closing']

def capture_ua():
    if state['ua']:
        return
    if hasattr(wv, 'evaluate_javascript'):
        def on_eval(view, res):
            try:
                val = view.evaluate_javascript_finish(res)
                s = val.to_string()
                if s and s != 'undefined':
                    state['ua'] = s
            except Exception:
                pass
        try:
            wv.evaluate_javascript('navigator.userAgent', -1, None, None, None, on_eval)
        except Exception:
            pass

def on_load(_v, ev):
    uri = wv.get_uri() or ''
    try:
        host = urllib.parse.urlparse(uri).hostname or 'pathofexile.com'
        win.set_title(f'Sign in to Path of Exile — {host}')
    except Exception:
        pass
    if ev in (WebKit2.LoadEvent.COMMITTED, WebKit2.LoadEvent.FINISHED):
        capture_ua()
        probe_logged_in_dom()
        poll_cookies(False, force=True)

def on_policy(view, decision, d_type):
    if d_type == WebKit2.PolicyDecisionType.NEW_WINDOW_ACTION:
        req = decision.get_navigation_action().get_request()
        target_uri = (req.get_uri() or '') if req else ''
        decision.ignore()
        if scheme_allowed(target_uri):
            view.load_uri(target_uri)
        return True
    if d_type == WebKit2.PolicyDecisionType.NAVIGATION_ACTION:
        req = decision.get_navigation_action().get_request()
        if req and not scheme_allowed(req.get_uri() or ''):
            decision.ignore()
            return True
    return False

def on_delete(_w, _ev):
    state['closing'] = True
    win.hide()
    poll_cookies(quit_after=True, force=True)
    GLib.timeout_add(600, Gtk.main_quit)
    return True

wv.connect('decide-policy', on_policy)
wv.connect('load-changed', on_load)
win.connect('delete-event', on_delete)
GLib.timeout_add(1100, lambda: poll_cookies(False, force=False))

wv.load_uri('https://www.pathofexile.com/login')
win.show_all()
Gtk.main()
sys.exit(2)
"#;

    let mut child = Command::new("python3")
        .arg("-c")
        .arg(SCRIPT)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("WebKit sign-in helper unavailable: {e}"))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Failed attaching to WebKit sign-in helper".to_string())?;
    let (cand_tx, cand_rx) = mpsc::channel::<StreamedCookieCandidate>();
    std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if trimmed.starts_with('{') {
                if let Ok(c) = serde_json::from_str::<StreamedCookieCandidate>(trimmed) {
                    if cand_tx.send(c).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(240);
    let mut last_checked: HashMap<String, Instant> = HashMap::new();
    let mut last_verify_err: Option<String> = None;

    let kill_child = |c: &mut std::process::Child| {
        let _ = c.kill();
        let _ = c.wait();
    };

    loop {
        if cancel_flag.load(Ordering::Relaxed) {
            kill_child(&mut child);
            return Err("CANCELLED".to_string());
        }

        while let Ok(mut cand) = cand_rx.try_recv() {
            let key = format!(
                "{}::{}",
                cand.poesessid,
                cand.cf_clearance.as_deref().unwrap_or("")
            );
            let now = Instant::now();
            let min_gap = if cand.force {
                Duration::from_millis(650)
            } else {
                Duration::from_millis(2200)
            };
            if last_checked
                .get(&key)
                .is_some_and(|prev| now.duration_since(*prev) < min_gap)
            {
                zeroize_string(&mut cand.poesessid);
                continue;
            }
            last_checked.insert(key, now);
            let res = verify_and_build_session(
                &cand.poesessid,
                cand.cf_clearance.as_deref(),
                cand.user_agent.as_deref(),
            );
            match res {
                Ok(Some(sess)) => {
                    zeroize_string(&mut cand.poesessid);
                    kill_child(&mut child);
                    return Ok(sess);
                }
                Ok(None) => {
                    zeroize_string(&mut cand.poesessid);
                    // Guest (not yet signed in) POESESSID — will re-check on navigation or next tick.
                }
                Err(e) => {
                    // If Cloudflare challenged Rust's HTTP client (HTTP 403) while the WebView
                    // itself proved the user is signed in on pathofexile.com, accept the session
                    // paired with cf_clearance + User-Agent!
                    if cand.browser_verified {
                        let acct = cand
                            .account_name
                            .as_deref()
                            .and_then(|s| extract_poe_account_name_from_profile_url(s).or_else(|| Some(s.to_string())));
                        if let Ok(sess) = PoeSession::new(
                            cand.poesessid.clone(),
                            cand.cf_clearance.clone(),
                            cand.user_agent.clone(),
                        ) {
                            zeroize_string(&mut cand.poesessid);
                            kill_child(&mut child);
                            return Ok(sess.with_account_name(acct));
                        }
                    }
                    zeroize_string(&mut cand.poesessid);
                    last_verify_err = Some(e);
                }
            }
        }

        match child.try_wait() {
            Ok(Some(st)) => {
                // Drain final candidate(s) emitted right as the user closed the window, always
                // performing one authoritative final check in case POESESSID promoted in place.
                let mut final_cand: Option<StreamedCookieCandidate> = None;
                let drain_until = Instant::now() + Duration::from_millis(260);
                while Instant::now() < drain_until {
                    match cand_rx.recv_timeout(Duration::from_millis(60)) {
                        Ok(cand) => {
                            if let Some(mut old) = final_cand.replace(cand) {
                                zeroize_string(&mut old.poesessid);
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => break,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
                if let Some(mut cand) = final_cand {
                    let res = verify_and_build_session(
                        &cand.poesessid,
                        cand.cf_clearance.as_deref(),
                        cand.user_agent.as_deref(),
                    );
                    zeroize_string(&mut cand.poesessid);
                    match res {
                        Ok(Some(sess)) => return Ok(sess),
                        Ok(None) => {}
                        Err(e) => last_verify_err = Some(e),
                    }
                }
                if st.code() == Some(2) {
                    if let Some(err) = last_verify_err {
                        return Err(format!("USER_CLOSED:{err}"));
                    }
                    return Err(
                        "USER_CLOSED:Sign-in window closed before Path of Exile login completed."
                            .to_string(),
                    );
                }
                return Err("WebKit sign-in helper exited unexpectedly".to_string());
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    kill_child(&mut child);
                    return Err(
                        "USER_CLOSED:Sign-in timed out — please try again.".to_string(),
                    );
                }
                std::thread::sleep(Duration::from_millis(160));
            }
            Err(e) => {
                kill_child(&mut child);
                return Err(format!("WebKit sign-in helper error: {e}"));
            }
        }
    }
}

struct EphemeralBrowserGuard {
    child: std::process::Child,
    profile_dir: PathBuf,
    cdp_port: u16,
}

impl Drop for EphemeralBrowserGuard {
    fn drop(&mut self) {
        // 1) Ask the temporary browser to exit cleanly over loopback CDP (`Browser.close`).
        // This closes every window and child process even on Windows when msedge.exe/chrome.exe
        // hands off from a launcher stub to a child browser process!
        cdp_close_browser(self.cdp_port);
        let wait_until = Instant::now() + Duration::from_millis(900);
        while Instant::now() < wait_until {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        // 2) Force-kill fallback if the spawned process is still alive.
        let _ = self.child.kill();
        let _ = self.child.wait();
        // 3) Best-effort cleanup of the isolated temporary profile directory.
        for _ in 0..8 {
            if !self.profile_dir.exists() || fs::remove_dir_all(&self.profile_dir).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(120));
        }
    }
}

fn find_ephemeral_login_browser() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let mut candidates: Vec<PathBuf> = Vec::new();
        for env_key in ["PROGRAMFILES(X86)", "PROGRAMFILES", "LOCALAPPDATA"] {
            if let Ok(root) = std::env::var(env_key) {
                let r = PathBuf::from(root);
                candidates.push(r.join("Microsoft\\Edge\\Application\\msedge.exe"));
                candidates.push(r.join("Google\\Chrome\\Application\\chrome.exe"));
                candidates.push(r.join("BraveSoftware\\Brave-Browser\\Application\\brave.exe"));
            }
        }
        for c in candidates {
            if c.is_file() {
                return Some(c);
            }
        }
        None
    }
    #[cfg(not(target_os = "windows"))]
    {
        for bin in [
            "microsoft-edge",
            "google-chrome",
            "chromium",
            "chromium-browser",
            "brave-browser",
        ] {
            if let Ok(out) = Command::new("which").arg(bin).output() {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !s.is_empty() {
                        return Some(PathBuf::from(s));
                    }
                }
            }
        }
        None
    }
}

fn try_ephemeral_browser_cdp_login(
    cancel_flag: &Arc<AtomicBool>,
) -> std::result::Result<PoeSession, String> {
    let browser = find_ephemeral_login_browser().ok_or_else(|| {
        "No supported local browser found for temporary sign-in — install Chrome, Edge, Brave, Chromium, or Firefox to connect your PoE2 account."
            .to_string()
    })?;

    let port = {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("Could not reserve local sign-in port: {e}"))?;
        listener
            .local_addr()
            .map_err(|e| format!("Could not read local sign-in port: {e}"))?
            .port()
    };

    let profile_dir = std::env::temp_dir().join(format!(
        "exalted-ui-poe-login-{}-{}",
        std::process::id(),
        now_epoch_s()
    ));
    let _ = fs::create_dir_all(&profile_dir);

    let mut cmd = Command::new(&browser);
    // Use `--new-window` (NOT `--app=`) + `--disable-popup-blocking` so external OAuth providers
    // (Steam, Epic Games, PlayStation, Xbox, and GGG email/2FA) stay cleanly inside this isolated
    // temporary browser profile instead of being hijacked into the user's regular browser profile.
    cmd.args([
        "--new-window",
        "https://www.pathofexile.com/login",
        "--no-first-run",
        "--no-default-browser-check",
        "--no-service-autorun",
        "--disable-background-mode",
        "--disable-extensions",
        "--disable-sync",
        "--disable-popup-blocking",
        "--disable-features=msEdgeSidebarV2,EdgeWorkspaces",
        "--remote-allow-origins=*",
        "--window-size=960,760",
    ])
    .arg(format!("--user-data-dir={}", profile_dir.display()))
    .arg(format!("--remote-debugging-port={port}"))
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed opening temporary sign-in window: {e}"))?;
    let mut guard = EphemeralBrowserGuard {
        child,
        profile_dir,
        cdp_port: port,
    };

    let started_at = Instant::now();
    let deadline = started_at + Duration::from_secs(300);
    let startup_grace = Duration::from_secs(15);
    let mut saw_cdp = false;
    let mut saw_page_target = false;
    let mut cdp_lost_since: Option<Instant> = None;
    let mut empty_targets_since: Option<Instant> = None;
    let mut child_exited = false;
    let mut last_checked: HashMap<String, Instant> = HashMap::new();
    let mut last_seen_urls = String::new();
    let mut last_verify_err: Option<String> = None;
    let mut last_snapshot: Option<CdpCookieSnapshot> = None;

    while Instant::now() < deadline {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err("Sign-in cancelled".to_string());
        }
        if !child_exited && matches!(guard.child.try_wait(), Ok(Some(_))) {
            child_exited = true;
        }

        std::thread::sleep(Duration::from_millis(500));
        if cancel_flag.load(Ordering::Relaxed) {
            return Err("Sign-in cancelled".to_string());
        }

        let Ok(targets_val) = cdp_http_get_json(port, "/json/list") else {
            // Do NOT abort immediately on Windows if the initial launcher stub exited while the
            // browser is still starting up or handing off — wait for CDP loss after `saw_cdp` or
            // after `startup_grace`.
            if saw_cdp {
                let lost_at = *cdp_lost_since.get_or_insert_with(Instant::now);
                if child_exited || lost_at.elapsed() >= Duration::from_secs(2) {
                    if let Some(sess) = final_verify_last_snapshot(&mut last_snapshot, &mut last_verify_err) {
                        return Ok(sess);
                    }
                    if let Some(err) = last_verify_err {
                        return Err(err);
                    }
                    return Err("Sign-in window closed before Path of Exile login completed.".to_string());
                }
            } else if started_at.elapsed() > startup_grace {
                return Err(
                    "Temporary sign-in browser did not expose a local login session — please close any hung browser popup and try again."
                        .to_string(),
                );
            }
            continue;
        };
        saw_cdp = true;
        cdp_lost_since = None;

        let Some(arr) = targets_val.as_array() else {
            continue;
        };
        let page_targets: Vec<&serde_json::Value> = arr
            .iter()
            .filter(|t| {
                t.get("type")
                    .and_then(|v| v.as_str())
                    .map(|ty| ty == "page")
                    .unwrap_or(true)
            })
            .collect();
        if !page_targets.is_empty() {
            saw_page_target = true;
            empty_targets_since = None;
        } else if saw_page_target {
            // Give OAuth popup/tab replacements (Steam, Epic, Sony, Xbox) a clean 2s grace window
            // before treating zero tabs as user-closed!
            let empty_at = *empty_targets_since.get_or_insert_with(Instant::now);
            if empty_at.elapsed() >= Duration::from_secs(2) {
                if let Some(sess) = final_verify_last_snapshot(&mut last_snapshot, &mut last_verify_err) {
                    return Ok(sess);
                }
                if let Some(err) = last_verify_err {
                    return Err(err);
                }
                return Err("Sign-in window closed before Path of Exile login completed.".to_string());
            }
            continue;
        } else if started_at.elapsed() > startup_grace {
            return Err("Sign-in window closed before Path of Exile login completed.".to_string());
        } else {
            continue;
        }

        // Track combined active page URLs so any OAuth redirect back onto pathofexile.com or
        // pathofexile2.com immediately triggers an accelerated verification pass.
        let mut cur_urls = String::new();
        for t in &page_targets {
            if let Some(u) = t.get("url").and_then(|v| v.as_str()) {
                cur_urls.push_str(u);
                cur_urls.push('|');
            }
        }
        let url_changed = !cur_urls.is_empty() && cur_urls != last_seen_urls;
        if url_changed {
            last_seen_urls = cur_urls;
        }

        // Query the entire temporary browser cookie jar (browser-level Storage.getCookies first,
        // with page-target Storage/Network fallbacks) so cookies set across Steam, Epic, Sony,
        // Xbox, or GGG email redirects are ALWAYS visible regardless of which tab is focused.
        let snap = query_cdp_browser_snapshot(port, &page_targets);
        if snap.poesessids.is_empty() {
            continue;
        }
        let (candidates, cf, ua) = (
            snap.poesessids.clone(),
            snap.cf_clearance.clone(),
            snap.user_agent.clone(),
        );
        last_snapshot = Some(snap);

        let now = Instant::now();
        let min_gap = if url_changed {
            Duration::from_millis(550)
        } else {
            Duration::from_millis(1600)
        };
        for mut sess_id in candidates {
            let key = format!("{}::{}", sess_id, cf.as_deref().unwrap_or(""));
            if last_checked
                .get(&key)
                .is_some_and(|prev| now.duration_since(*prev) < min_gap)
            {
                zeroize_string(&mut sess_id);
                continue;
            }
            last_checked.insert(key, now);
            let res = verify_and_build_session(&sess_id, cf.as_deref(), ua.as_deref());
            match res {
                Ok(Some(sess)) => {
                    zeroize_string(&mut sess_id);
                    return Ok(sess);
                }
                Ok(None) => {
                    // Guest POESESSID — wait for user to finish OAuth / Steam / email sign-in.
                    zeroize_string(&mut sess_id);
                }
                Err(e) => {
                    last_verify_err = Some(e);
                    // Fallback: if Cloudflare challenged Rust's TLS client (HTTP 403) while the
                    // temporary browser itself has already signed into pathofexile.com, verify
                    // directly inside the browser via same-origin `/my-account` fetch over CDP!
                    if let Some(acct_opt) = verify_poe_login_in_browser_cdp(&page_targets) {
                        if let Ok(sess) = PoeSession::new(
                            sess_id.clone(),
                            cf.clone(),
                            ua.clone(),
                        ) {
                            zeroize_string(&mut sess_id);
                            return Ok(sess.with_account_name(acct_opt));
                        }
                    }
                    zeroize_string(&mut sess_id);
                }
            }
        }
    }
    Err("Sign-in timed out — please try again.".to_string())
}

fn final_verify_last_snapshot(
    last_snapshot: &mut Option<CdpCookieSnapshot>,
    last_verify_err: &mut Option<String>,
) -> Option<PoeSession> {
    let mut snap = last_snapshot.take()?;
    let cf = snap.cf_clearance.as_deref();
    let ua = snap.user_agent.as_deref();
    for sess_id in &mut snap.poesessids {
        let res = verify_and_build_session(sess_id, cf, ua);
        zeroize_string(sess_id);
        match res {
            Ok(Some(sess)) => return Some(sess),
            Ok(None) => {}
            Err(e) => *last_verify_err = Some(e),
        }
    }
    None
}

#[derive(Clone)]
struct CdpCookieSnapshot {
    poesessids: Vec<String>,
    cf_clearance: Option<String>,
    user_agent: Option<String>,
}

/// Direct loopback HTTP/1.1 GET returning JSON from `127.0.0.1:{port}{path}` with zero proxy
/// interference (critical on Windows systems with VPN/proxy settings) and exact `Content-Length`
/// framing so Chrome/Edge's HTTP/1.1 keep-alive debug server returns in <1ms without waiting for EOF.
fn cdp_http_get_json(port: u16, path: &str) -> std::result::Result<serde_json::Value, String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|e| format!("Loopback HTTP connect failed: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("Loopback HTTP write failed: {e}"))?;

    // Read headers strictly up to `\r\n\r\n`.
    let mut hdr = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    while hdr.len() < 8192 {
        stream
            .read_exact(&mut byte)
            .map_err(|e| format!("Loopback HTTP header read failed: {e}"))?;
        hdr.push(byte[0]);
        if hdr.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let hdr_text = String::from_utf8_lossy(&hdr);
    let mut content_len: Option<usize> = None;
    let mut is_chunked = false;
    for line in hdr_text.split("\r\n") {
        let lower = line.to_ascii_lowercase();
        if let Some(val) = lower.strip_prefix("content-length:") {
            if let Ok(n) = val.trim().parse::<usize>() {
                content_len = Some(n);
            }
        } else if lower.starts_with("transfer-encoding:") && lower.contains("chunked") {
            is_chunked = true;
        }
    }

    let body_bytes = if let Some(len) = content_len {
        if len > 4 * 1024 * 1024 {
            return Err("Loopback HTTP response too large".to_string());
        }
        let mut buf = vec![0u8; len];
        stream
            .read_exact(&mut buf)
            .map_err(|e| format!("Loopback HTTP body read failed: {e}"))?;
        buf
    } else if is_chunked {
        let mut raw = Vec::with_capacity(4096);
        let mut tmp = [0u8; 1024];
        loop {
            match stream.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => {
                    raw.extend_from_slice(&tmp[..n]);
                    if raw.ends_with(b"0\r\n\r\n") || raw.len() > 4 * 1024 * 1024 {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        decode_http_chunked(&raw)
    } else {
        let mut raw = Vec::with_capacity(4096);
        let _ = stream.read_to_end(&mut raw);
        raw
    };
    serde_json::from_slice(&body_bytes)
        .map_err(|e| format!("Malformed loopback JSON response: {e}"))
}

fn decode_http_chunked(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    while let Some(pos) = data.windows(2).position(|w| w == b"\r\n") {
        let size_str = String::from_utf8_lossy(&data[..pos]);
        let hex = size_str.split(';').next().unwrap_or("").trim();
        let Ok(chunk_len) = usize::from_str_radix(hex, 16) else {
            break;
        };
        data = &data[pos + 2..];
        if chunk_len == 0 || data.len() < chunk_len {
            break;
        }
        out.extend_from_slice(&data[..chunk_len]);
        data = &data[chunk_len..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    out
}

struct CdpConn {
    stream: TcpStream,
    next_id: u64,
}

impl CdpConn {
    fn connect(ws_url: &str) -> std::result::Result<Self, String> {
        let rest = ws_url
            .strip_prefix("ws://127.0.0.1:")
            .or_else(|| ws_url.strip_prefix("ws://localhost:"))
            .ok_or_else(|| "Refused non-loopback debug socket".to_string())?;
        let (port_str, path) = rest
            .split_once('/')
            .ok_or_else(|| "Malformed debug socket URL".to_string())?;
        let port: u16 = port_str
            .parse()
            .map_err(|_| "Invalid debug socket port".to_string())?;
        let mut stream = TcpStream::connect(("127.0.0.1", port))
            .map_err(|e| format!("Loopback connect failed: {e}"))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

        let handshake = format!(
            "GET /{path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        stream
            .write_all(handshake.as_bytes())
            .map_err(|e| format!("Handshake write failed: {e}"))?;

        let mut hdr = Vec::with_capacity(512);
        let mut byte = [0u8; 1];
        while hdr.len() < 4096 {
            stream
                .read_exact(&mut byte)
                .map_err(|e| format!("Handshake read failed: {e}"))?;
            hdr.push(byte[0]);
            if hdr.ends_with(b"\r\n\r\n") {
                break;
            }
        }
        if !String::from_utf8_lossy(&hdr).starts_with("HTTP/1.1 101") {
            return Err("WebSocket upgrade rejected".to_string());
        }
        Ok(Self { stream, next_id: 1 })
    }

    fn call(
        &mut self,
        method: &str,
        params: serde_json::Value,
    ) -> std::result::Result<serde_json::Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let req = serde_json::json!({
            "id": id,
            "method": method,
            "params": params
        })
        .to_string();
        ws_send_masked_frame(&mut self.stream, 0x1, req.as_bytes())?;
        ws_read_cdp_response(&mut self.stream, id)
    }
}

/// Gracefully shut down every window and subprocess of the temporary sign-in browser over CDP.
fn cdp_close_browser(port: u16) {
    if let Ok(ver) = cdp_http_get_json(port, "/json/version") {
        if let Some(ws) = ver.get("webSocketDebuggerUrl").and_then(|v| v.as_str()) {
            if let Ok(mut conn) = CdpConn::connect(ws) {
                let _ = conn.call("Browser.close", serde_json::json!({}));
                return;
            }
        }
    }
    // Fallback: close all open page targets if browser-level endpoint was unavailable.
    if let Ok(list) = cdp_http_get_json(port, "/json/list") {
        if let Some(arr) = list.as_array() {
            for t in arr {
                if let Some(id) = t.get("id").and_then(|v| v.as_str()) {
                    let _ = cdp_http_get_json(port, &format!("/json/close/{id}"));
                }
            }
        }
    }
}

fn collect_poe_cookies_from_cdp_value(
    resp: &serde_json::Value,
    poesessids: &mut Vec<String>,
    cf_clearance: &mut Option<String>,
) {
    let Some(cookies) = resp.pointer("/result/cookies").and_then(|c| c.as_array()) else {
        return;
    };
    for c in cookies {
        let domain = c
            .get("domain")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .trim_start_matches('.')
            .to_ascii_lowercase();
        if !domain.is_empty()
            && domain != "pathofexile.com"
            && !domain.ends_with(".pathofexile.com")
            && domain != "pathofexile2.com"
            && !domain.ends_with(".pathofexile2.com")
        {
            continue;
        }
        let name = c.get("name").and_then(|s| s.as_str()).unwrap_or("");
        let val = c.get("value").and_then(|s| s.as_str()).unwrap_or("");
        if name == "POESESSID" && val.len() >= 16 && !poesessids.iter().any(|x| x == val) {
            poesessids.push(val.to_string());
        } else if name == "cf_clearance" && !val.is_empty() {
            *cf_clearance = Some(val.to_string());
        }
    }
}

/// Read `POESESSID` (and optional `cf_clearance` + `User-Agent`) across the entire isolated
/// browser profile using browser-level `Storage.getCookies` first, falling back to page-level
/// `Storage.getCookies`, `Network.getCookies`, and `Network.getAllCookies`.
fn query_cdp_browser_snapshot(
    port: u16,
    page_targets: &[&serde_json::Value],
) -> CdpCookieSnapshot {
    let mut poesessids: Vec<String> = Vec::new();
    let mut cf_clearance: Option<String> = None;
    let mut user_agent: Option<String> = None;

    // 1) Browser-level WebSocket (`/json/version`) sees ALL cookies across ALL tabs & OAuth popups!
    if let Ok(ver) = cdp_http_get_json(port, "/json/version") {
        if let Some(ua) = ver.get("User-Agent").and_then(|v| v.as_str()) {
            if !ua.trim().is_empty() {
                user_agent = Some(ua.trim().to_string());
            }
        }
        if let Some(ws) = ver.get("webSocketDebuggerUrl").and_then(|v| v.as_str()) {
            if let Ok(mut conn) = CdpConn::connect(ws) {
                if let Ok(resp) = conn.call("Storage.getCookies", serde_json::json!({})) {
                    collect_poe_cookies_from_cdp_value(&resp, &mut poesessids, &mut cf_clearance);
                }
                if user_agent.is_none() {
                    if let Ok(vresp) = conn.call("Browser.getVersion", serde_json::json!({})) {
                        user_agent = vresp
                            .pointer("/result/userAgent")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string());
                    }
                }
            }
        }
    }

    // 2) Page-target fallback (covers older Chromium/Edge builds or partitioned page contexts).
    if poesessids.is_empty() || user_agent.is_none() {
        for t in page_targets {
            let ws_url = t
                .get("webSocketDebuggerUrl")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if ws_url.is_empty() {
                continue;
            }
            let Ok(mut conn) = CdpConn::connect(ws_url) else {
                continue;
            };
            if poesessids.is_empty() {
                if let Ok(r) = conn.call("Storage.getCookies", serde_json::json!({})) {
                    collect_poe_cookies_from_cdp_value(&r, &mut poesessids, &mut cf_clearance);
                }
            }
            if poesessids.is_empty() {
                if let Ok(r) = conn.call(
                    "Network.getCookies",
                    serde_json::json!({
                        "urls": [
                            "https://www.pathofexile.com",
                            "https://pathofexile.com",
                            "https://www.pathofexile2.com",
                            "https://pathofexile2.com"
                        ]
                    }),
                ) {
                    collect_poe_cookies_from_cdp_value(&r, &mut poesessids, &mut cf_clearance);
                }
            }
            if poesessids.is_empty() {
                if let Ok(r) = conn.call("Network.getAllCookies", serde_json::json!({})) {
                    collect_poe_cookies_from_cdp_value(&r, &mut poesessids, &mut cf_clearance);
                }
            }
            if user_agent.is_none() {
                if let Ok(r) = conn.call(
                    "Runtime.evaluate",
                    serde_json::json!({
                        "expression": "navigator.userAgent",
                        "returnByValue": true
                    }),
                ) {
                    user_agent = r
                        .pointer("/result/result/value")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                }
            }
            if !poesessids.is_empty() && user_agent.is_some() {
                break;
            }
        }
    }

    CdpCookieSnapshot {
        poesessids,
        cf_clearance,
        user_agent,
    }
}

/// Fallback browser-side sign-in check used ONLY when Rust's HTTP stack receives a Cloudflare
/// challenge (HTTP 403) during verification. Runs a same-origin `fetch('/my-account')` inside
/// an authenticated `pathofexile.com` page target (which already holds real browser TLS clearance).
fn verify_poe_login_in_browser_cdp(
    page_targets: &[&serde_json::Value],
) -> Option<Option<String>> {
    const JS: &str = r#"(async () => {
      try {
        const cur = (window.location.href || '').toLowerCase();
        if (!cur.includes('pathofexile.com')) return JSON.stringify({ok:false});
        if (cur.includes('/login') || cur.includes('/oauth') || cur.includes('/openid') || cur.includes('/two-factor')) {
          return JSON.stringify({ok:false});
        }
        const domLink = document.querySelector('a[href*="/account/view-profile/"]');
        const domLogout = document.querySelector('a[href*="/logout"], .loggedInStatus');
        if (domLink || domLogout) {
          const name = domLink ? ((domLink.textContent || '').trim() || domLink.getAttribute('href')) : null;
          return JSON.stringify({ok:true, name});
        }
        const resp = await fetch('/my-account', { credentials: 'include' });
        const finalUrl = (resp.url || '').toLowerCase();
        if (finalUrl.includes('/login') || finalUrl.includes('/oauth') || resp.status !== 200) {
          return JSON.stringify({ok:false});
        }
        const html = await resp.text();
        const m = html.match(/\/account\/view-profile\/([^"'\/?#>\s]+)/);
        const low = html.toLowerCase();
        const logged = Boolean(m) || low.includes('/logout') || low.includes('loggedinstatus');
        return JSON.stringify({ok: logged, name: m ? ('/account/view-profile/' + m[1]) : null});
      } catch (_e) {
        return JSON.stringify({ok:false});
      }
    })()"#;

    for t in page_targets {
        let cur_url = t.get("url").and_then(|v| v.as_str()).unwrap_or("");
        let low = cur_url.to_ascii_lowercase();
        if !low.contains("pathofexile.com") || is_signed_out_redirect_location(&low) {
            continue;
        }
        // Fast path: if the browser itself already landed on `/account/view-profile/<Name>`,
        // still confirm via DOM/fetch below so we never trust a guest profile page!
        let ws_url = t
            .get("webSocketDebuggerUrl")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if ws_url.is_empty() {
            continue;
        }
        let Ok(mut conn) = CdpConn::connect(ws_url) else {
            continue;
        };
        let Ok(resp) = conn.call(
            "Runtime.evaluate",
            serde_json::json!({
                "expression": JS,
                "awaitPromise": true,
                "returnByValue": true
            }),
        ) else {
            continue;
        };
        let Some(raw) = resp.pointer("/result/result/value").and_then(|v| v.as_str()) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
            continue;
        };
        if val.get("ok").and_then(|v| v.as_bool()) == Some(true) {
            let acct = val.get("name").and_then(|v| v.as_str()).and_then(|s| {
                extract_poe_account_name_from_profile_url(s).or_else(|| {
                    let t = s.trim();
                    (!t.is_empty() && t.chars().count() <= 64).then(|| t.to_string())
                })
            });
            return Some(acct);
        }
    }
    None
}

fn ws_send_masked_frame(
    stream: &mut TcpStream,
    opcode: u8,
    payload: &[u8],
) -> std::result::Result<(), String> {
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x80 | (opcode & 0x0f)); // FIN + opcode
    let mask_bit = 0x80u8;
    if payload.len() < 126 {
        frame.push(mask_bit | payload.len() as u8);
    } else if payload.len() <= u16::MAX as usize {
        frame.push(mask_bit | 126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        frame.push(mask_bit | 127);
        frame.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    let mask = [0x37u8, 0xfa, 0x21, 0x3d];
    frame.extend_from_slice(&mask);
    for (i, &b) in payload.iter().enumerate() {
        frame.push(b ^ mask[i & 3]);
    }
    stream
        .write_all(&frame)
        .map_err(|e| format!("WebSocket write failed: {e}"))
}

fn ws_read_cdp_response(
    stream: &mut TcpStream,
    expected_id: u64,
) -> std::result::Result<serde_json::Value, String> {
    let mut frag_buf: Vec<u8> = Vec::new();
    let mut in_frag = false;

    for _ in 0..64 {
        let mut hdr = [0u8; 2];
        stream
            .read_exact(&mut hdr)
            .map_err(|e| format!("WebSocket header read failed: {e}"))?;
        let fin = (hdr[0] & 0x80) != 0;
        let opcode = hdr[0] & 0x0f;
        let masked = (hdr[1] & 0x80) != 0;
        let len_code = hdr[1] & 0x7f;
        let payload_len: usize = match len_code {
            0..=125 => len_code as usize,
            126 => {
                let mut ext = [0u8; 2];
                stream
                    .read_exact(&mut ext)
                    .map_err(|e| format!("WebSocket len16 read failed: {e}"))?;
                u16::from_be_bytes(ext) as usize
            }
            127 => {
                let mut ext = [0u8; 8];
                stream
                    .read_exact(&mut ext)
                    .map_err(|e| format!("WebSocket len64 read failed: {e}"))?;
                u64::from_be_bytes(ext) as usize
            }
            _ => unreachable!(),
        };
        if payload_len > 4 * 1024 * 1024 {
            return Err("WebSocket frame too large".to_string());
        }
        let mut mask = [0u8; 4];
        if masked {
            stream
                .read_exact(&mut mask)
                .map_err(|e| format!("WebSocket mask read failed: {e}"))?;
        }
        let mut data = vec![0u8; payload_len];
        stream
            .read_exact(&mut data)
            .map_err(|e| format!("WebSocket payload read failed: {e}"))?;
        if masked {
            for (i, b) in data.iter_mut().enumerate() {
                *b ^= mask[i & 3];
            }
        }
        match opcode {
            0x8 => return Err("WebSocket closed".to_string()),
            0x9 => {
                // Reply to Ping with Pong per RFC 6455 so Chrome/Edge never drops the debug socket.
                let _ = ws_send_masked_frame(stream, 0xA, &data);
                continue;
            }
            0xA => continue, // Pong
            0x1 => {
                if fin {
                    in_frag = false;
                    frag_buf.clear();
                    if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&data) {
                        if val.get("id").and_then(|v| v.as_u64()) == Some(expected_id) {
                            return Ok(val);
                        }
                    }
                } else {
                    frag_buf.clear();
                    frag_buf.extend_from_slice(&data);
                    in_frag = true;
                }
            }
            0x0 if in_frag => {
                if frag_buf.len() + data.len() > 4 * 1024 * 1024 {
                    return Err("Fragmented WebSocket message too large".to_string());
                }
                frag_buf.extend_from_slice(&data);
                if fin {
                    in_frag = false;
                    let completed = std::mem::take(&mut frag_buf);
                    if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&completed) {
                        if val.get("id").and_then(|v| v.as_u64()) == Some(expected_id) {
                            return Ok(val);
                        }
                    }
                }
            }
            _ => continue,
        }
    }
    Err("Timed out waiting for browser login response".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_strict_pathofexile_trade2_domain_lock() {
        assert!(is_poe_session_allowed_url(
            "https://www.pathofexile.com/api/trade2/search/poe2/Conquerors%20of%20Wraeclast"
        ));
        assert!(is_poe_session_allowed_url(
            "https://www.pathofexile.com/api/trade2/fetch/abc123?query=xyz&realm=poe2"
        ));
        assert!(is_poe_session_allowed_url(
            "https://www.pathofexile.com/api/trade2/whisper"
        ));

        // Must strictly reject every non-trade2, HTTP, spoofed, or external URL!
        assert!(!is_poe_session_allowed_url(
            "http://www.pathofexile.com/api/trade2/whisper"
        ));
        assert!(!is_poe_session_allowed_url(
            "https://www.pathofexile.com/api/trade2/"
        ));
        assert!(!is_poe_session_allowed_url(
            "https://www.pathofexile.com/api/trade2/../../my-account"
        ));
        assert!(!is_poe_session_allowed_url(
            "https://www.pathofexile.com/api/trade2/whisper@evil.com"
        ));
        assert!(!is_poe_session_allowed_url(
            "https://api.exiledexchange2.dev/proxy/Standard/overviewData.json"
        ));
        assert!(!is_poe_session_allowed_url(
            "https://www.poe2wiki.net/api.php"
        ));
        assert!(!is_poe_session_allowed_url(
            "https://api.github.com/repos/canarybuilds/Exalted-UI/releases/latest"
        ));
    }

    #[test]
    fn redacts_debug_and_preserves_long_cloudflare_tokens() {
        let secret = "0123456789abcdef0123456789abcdef";
        // Real Cloudflare cf_clearance tokens on pathofexile.com routinely exceed 1,000 bytes!
        let real_cf = format!(
            "AbCdEf123456.1735000000-1.2.1.1-xyZ+12/34=56:78%90-{}",
            "x".repeat(1100)
        );
        let sess = PoeSession::new(
            secret.to_string(),
            Some(real_cf.clone()),
            Some("Mozilla/5.0".to_string()),
        )
        .expect("valid session")
        .with_account_name(Some("ExileOne#1234".to_string()));

        // Debug representation must NEVER contain the raw token or clearance cookie!
        let dbg = format!("{sess:?}");
        assert!(!dbg.contains(secret), "secret leaked into Debug: {dbg}");
        assert!(!dbg.contains("AbCdEf123456"));
        assert!(dbg.contains("[REDACTED]"));
        assert_eq!(sess.account_name(), Some("ExileOne#1234"));

        // Domain lock gates cookie attachment & preserves long cf_clearance + paired UA
        let ok_hdr = sess
            .cookie_header_for_url("https://www.pathofexile.com/api/trade2/whisper")
            .expect("allowed trade2 URL");
        assert!(ok_hdr.contains("POESESSID=0123456789abcdef0123456789abcdef"));
        assert!(ok_hdr.contains(&format!("cf_clearance={real_cf}")));
        assert_eq!(sess.user_agent(), Some("Mozilla/5.0"));
        assert!(sess
            .cookie_header_for_url("https://api.github.com/repos/canarybuilds/Exalted-UI")
            .is_none());

        // Without cf_clearance, user_agent() returns None so Rust never spoofs browser UA alone
        let clean = PoeSession::new(secret.to_string(), None, Some("Mozilla/5.0".to_string()))
            .expect("clean session");
        assert_eq!(clean.user_agent(), None);

        // Header-injection, semicolons, & short tokens must be rejected
        assert!(PoeSession::new("short".into(), None, None).is_err());
        assert!(PoeSession::new("0123456789abcdef\r\nX-Inject: 1".into(), None, None).is_err());
        assert!(PoeSession::new("0123456789abcdef; evil=1".into(), None, None).is_err());
        assert!(sanitize_cf_clearance_token("valid_len_123;evil=1").is_none());
        assert!(sanitize_cf_clearance_token("valid_len_123\r\nX:1").is_none());
    }

    #[test]
    fn parses_my_account_verification_responses_authoritatively() {
        let html = r#"<div class="loggedInStatus"><a href="/account/view-profile/ForgeLord-4210">ForgeLord#4210</a> <a href="/logout">Log Out</a></div>"#;
        assert_eq!(
            parse_my_account_response(200, None, html),
            Ok(AccountVerifyResult::SignedIn {
                account_name: Some("ForgeLord#4210".to_string())
            })
        );
        assert_eq!(
            parse_my_account_response(401, None, ""),
            Ok(AccountVerifyResult::SignedOut)
        );
        assert_eq!(
            parse_my_account_response(302, Some("https://www.pathofexile.com/login"), ""),
            Ok(AccountVerifyResult::SignedOut)
        );
        assert_eq!(
            parse_my_account_response(302, Some("https://steamcommunity.com/openid/login?x=1"), ""),
            Ok(AccountVerifyResult::SignedOut)
        );
        // Authenticated Steam/Epic/Sony/Xbox/Email sessions commonly 302 from /my-account straight
        // to /account/view-profile/<Account-1234> — must be recognized immediately as SignedIn!
        assert_eq!(
            parse_my_account_response(302, Some("/account/view-profile/ForgeLord-4210"), ""),
            Ok(AccountVerifyResult::SignedIn {
                account_name: Some("ForgeLord#4210".to_string())
            })
        );
        assert_eq!(
            parse_my_account_response(
                302,
                Some("https://www.pathofexile.com/account/view-profile/SteamExile-7788"),
                ""
            ),
            Ok(AccountVerifyResult::SignedIn {
                account_name: Some("SteamExile#7788".to_string())
            })
        );
        assert!(parse_my_account_response(403, None, "<!DOCTYPE html><title>Just a moment...</title>").is_err());
        assert!(parse_my_account_response(200, None, "<title>Just a moment...</title>").is_err());
    }

    #[test]
    fn cdp_websocket_reassembles_fragmented_frames_and_extracts_cookies() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut buf = [0u8; 2048];
            let _ = sock.read(&mut buf);
            let _ = sock.write_all(
                b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n",
            );
            // Read client masked request
            let mut hdr = [0u8; 2];
            sock.read_exact(&mut hdr).unwrap();
            let mut plen = (hdr[1] & 0x7f) as usize;
            if plen == 126 {
                let mut ext = [0u8; 2];
                sock.read_exact(&mut ext).unwrap();
                plen = u16::from_be_bytes(ext) as usize;
            }
            let mut m = [0u8; 4];
            sock.read_exact(&mut m).unwrap();
            let mut body = vec![0u8; plen];
            sock.read_exact(&mut body).unwrap();

            // Send unsolicited Ping frame first (0x89), then split response across 2 fragmented frames!
            let _ = sock.write_all(&[0x89, 0x02, b'h', b'i']);
            let full = serde_json::json!({
                "id": 1,
                "result": {
                    "cookies": [
                        {"domain": ".pathofexile.com", "name": "POESESSID", "value": "abcdef0123456789abcdef0123456789"},
                        {"domain": ".pathofexile.com", "name": "cf_clearance", "value": "cf_tok_12345678"}
                    ]
                }
            })
            .to_string();
            let bytes = full.as_bytes();
            let mid = bytes.len() / 2;
            let write_srv_frame = |s: &mut TcpStream, fin: bool, op: u8, data: &[u8]| {
                let mut f = vec![(if fin { 0x80 } else { 0x00 }) | op];
                if data.len() < 126 {
                    f.push(data.len() as u8);
                } else {
                    f.push(126);
                    f.extend_from_slice(&(data.len() as u16).to_be_bytes());
                }
                f.extend_from_slice(data);
                s.write_all(&f).unwrap();
            };
            write_srv_frame(&mut sock, false, 0x1, &bytes[..mid]);
            write_srv_frame(&mut sock, true, 0x0, &bytes[mid..]);
            // Read the client's Pong reply so the test server doesn't RST the socket prematurely!
            let mut pong_hdr = [0u8; 8];
            let _ = sock.read_exact(&mut pong_hdr);
            assert_eq!(pong_hdr[0] & 0x0f, 0xA, "client must reply to Ping with Pong");
        });

        let ws = format!("ws://127.0.0.1:{port}/devtools/browser/test");
        let mut conn = CdpConn::connect(&ws).expect("connect mock CDP");
        let resp = conn
            .call("Storage.getCookies", serde_json::json!({}))
            .expect("reassemble fragmented CDP response");
        let mut sess = Vec::new();
        let mut cf = None;
        collect_poe_cookies_from_cdp_value(&resp, &mut sess, &mut cf);
        assert_eq!(sess, vec!["abcdef0123456789abcdef0123456789".to_string()]);
        assert_eq!(cf.as_deref(), Some("cf_tok_12345678"));
        let _ = srv.join();
    }

    #[test]
    fn cdp_http_get_json_handles_chrome_keepalive_content_length_without_blocking() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut req = [0u8; 512];
            let _ = sock.read(&mut req);
            let body = r#"{"Browser":"Chrome/155.0","webSocketDebuggerUrl":"ws://127.0.0.1:1234/devtools/browser/abc"}"#;
            // Exact Chrome DevTools format: no space after colon in Content-Length, socket kept open!
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length:{}\r\nContent-Type:application/json; charset=UTF-8\r\n\r\n{}",
                body.len(),
                body
            );
            sock.write_all(resp.as_bytes()).unwrap();
            // Intentionally keep socket open to prove client does NOT block waiting for EOF!
            std::thread::sleep(Duration::from_millis(500));
        });
        let t0 = Instant::now();
        let val = cdp_http_get_json(port, "/json/version").expect("must parse Chrome keep-alive JSON");
        assert!(t0.elapsed() < Duration::from_millis(300), "must not wait for keep-alive timeout");
        assert_eq!(
            val.get("Browser").and_then(|v| v.as_str()),
            Some("Chrome/155.0")
        );
        let _ = srv.join();
    }

    #[test]
    fn enforces_strict_item_filter_cloud_api_domain_lock() {
        assert!(is_poe_item_filter_api_url(
            "https://api.pathofexile.com/item-filter"
        ));
        assert!(is_poe_item_filter_api_url(
            "https://api.pathofexile.com/item-filter?validate=true"
        ));
        assert!(is_poe_item_filter_api_url(
            "https://api.pathofexile.com/item-filter/784DB0cP"
        ));
        assert!(is_poe_item_filter_api_url(
            "https://api.pathofexile.com/item-filter/784DB0cP?validate=true"
        ));
        assert!(!is_poe_item_filter_api_url(
            "https://api.pathofexile.com/item-filter/784DB0cP/extra"
        ));
        assert!(!is_poe_item_filter_api_url(
            "https://api.pathofexile.com/item-filter/../profile"
        ));
        assert!(!is_poe_item_filter_api_url(
            "http://api.pathofexile.com/item-filter?validate=true"
        ));
        assert!(!is_poe_item_filter_api_url(
            "https://api.pathofexile.com/item-filter?validate=true&evil=1"
        ));
        assert!(!is_poe_item_filter_api_url(
            "https://www.pathofexile.com/api/trade2/whisper"
        ));
        assert!(!is_poe_item_filter_api_url(
            "https://api.pathofexile.com/item-filter@evil.com"
        ));
        assert!(!is_poe_item_filter_api_url(
            "https://api.github.com/repos/canarybuilds/Exalted-UI"
        ));

        let sess = PoeSession::new(
            "0123456789abcdef0123456789abcdef".to_string(),
            None,
            None,
        )
        .expect("valid session")
        .with_oauth_access_token(Some("oauth_test_token_1234567890abcdef".to_string()));
        assert!(sess
            .cookie_header_for_item_filter_api(
                "https://api.pathofexile.com/item-filter/784DB0cP?validate=true"
            )
            .is_some());
        assert_eq!(
            sess.bearer_header_for_item_filter_api(
                "https://api.pathofexile.com/item-filter/784DB0cP?validate=true"
            )
            .as_deref(),
            Some("Bearer oauth_test_token_1234567890abcdef")
        );
        assert!(sess
            .bearer_header_for_item_filter_api("https://evil.example.com/item-filter")
            .is_none());
        assert!(sess
            .cookie_header_for_item_filter_api("https://evil.example.com/item-filter")
            .is_none());
        assert!(!format!("{sess:?}").contains("oauth_test_token_1234567890abcdef"));
    }

    #[test]
    fn respects_immediate_login_cancellation_flag() {
        let cancel = Arc::new(AtomicBool::new(true));
        let err = launch_ephemeral_poe_login(cancel).expect_err("must cancel immediately");
        assert!(err.contains("cancelled"));
    }
}
