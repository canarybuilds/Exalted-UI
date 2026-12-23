//! Isolated, auditable Path of Exile 2 account session manager for optional one-click
//! Travel to Hideout on Instant Buyout (Merchant Tab) listings.
//!
//! Security guarantees:
//! - 100% opt-in and off by default; Exalted-UI works anonymously without signing in.
//! - Routine Price Checks and Market Searches stay anonymous; session cookies are ONLY sent
//!   when verifying sign-in against `https://www.pathofexile.com/my-account` (with redirects
//!   disabled) or when the player explicitly clicks `Hideout` on an Instant Buyout listing.
//! - Passwords never touch Exalted-UI (login runs on official `https://www.pathofexile.com/login`
//!   inside a temporary isolated window that exits immediately after server-verified sign-in,
//!   with an optional masked manual paste fallback for minimal setups).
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
    connected_at_epoch_s: u64,
}

impl fmt::Debug for PoeSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PoeSession")
            .field("connected", &true)
            .field("account_name", &self.account_name)
            .field("poesessid", &"[REDACTED]")
            .field("has_cf_clearance", &self.cf_clearance.is_some())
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
            connected_at_epoch_s: now_epoch_s(),
        })
    }

    pub fn with_account_name(mut self, account_name: Option<String>) -> Self {
        self.account_name = account_name
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s.chars().count() <= 64);
        self
    }

    pub fn account_name(&self) -> Option<&str> {
        self.account_name.as_deref()
    }

    /// Construct a `PoeSession` from a manual user paste (accepts raw value or `POESESSID=...`
    /// or a full `Cookie:` string containing `POESESSID=...` and optional `cf_clearance=...`).
    pub fn from_manual_input(raw: &str) -> std::result::Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("Paste your POESESSID value first.".to_string());
        }
        let body = trimmed
            .strip_prefix("Cookie:")
            .or_else(|| trimmed.strip_prefix("cookie:"))
            .unwrap_or(trimmed)
            .trim();

        let mut found_sess: Option<String> = None;
        let mut found_cf: Option<String> = None;
        if body.contains('=') || body.contains(';') {
            for part in body.split(';') {
                let p = part.trim();
                if let Some((k, v)) = p.split_once('=') {
                    let key = k.trim();
                    let val = v.trim().trim_matches('"');
                    if key.eq_ignore_ascii_case("POESESSID") {
                        found_sess = Some(val.to_string());
                    } else if key.eq_ignore_ascii_case("cf_clearance") {
                        found_cf = Some(val.to_string());
                    }
                }
            }
        }
        let candidate = found_sess.unwrap_or_else(|| body.trim_matches('"').to_string());
        Self::new(candidate, found_cf, None)
    }

    /// Build the `Cookie` header ONLY if `url` passes the strict `pathofexile.com/api/trade2/`
    /// domain lock. Returns `None` for every other host or scheme.
    pub fn cookie_header_for_url(&self, url: &str) -> Option<String> {
        if !is_poe_session_allowed_url(url) {
            return None;
        }
        self.build_cookie_value()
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
    match agent
        .get(ACCOUNT_VERIFY_URL)
        .set("Cookie", cookie_header)
        .set("Accept", "text/html,application/xhtml+xml")
        .call()
    {
        Ok(resp) => {
            let status = resp.status();
            let location = resp.header("location").map(|s| s.to_string());
            let body = if status == 200 {
                resp.into_string().unwrap_or_default()
            } else {
                String::new()
            };
            parse_my_account_response(status, location.as_deref(), &body)
        }
        Err(ureq::Error::Status(code, resp)) => {
            let location = resp.header("location").map(|s| s.to_string());
            let body = resp.into_string().unwrap_or_default();
            parse_my_account_response(code, location.as_deref(), &body)
        }
        Err(ureq::Error::Transport(t)) => Err(format!(
            "Could not reach pathofexile.com to verify sign-in ({t})"
        )),
    }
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

/// Verify a manually pasted session string live against `pathofexile.com/my-account`.
pub fn verify_manual_poe_session(raw: &str) -> std::result::Result<PoeSession, String> {
    let parsed = PoeSession::from_manual_input(raw)?;
    match verify_poe_session_live(&parsed)? {
        AccountVerifyResult::SignedIn { account_name } => {
            Ok(parsed.with_account_name(account_name))
        }
        AccountVerifyResult::SignedOut => Err(
            "That POESESSID is not signed in or has expired — sign in on pathofexile.com and copy a fresh POESESSID."
                .to_string(),
        ),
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
            if location.is_some_and(|loc| {
                let l = loc.to_ascii_lowercase();
                l.contains("/login") || l.contains("/oauth")
            }) {
                Ok(AccountVerifyResult::SignedOut)
            } else {
                Err(format!(
                    "Unexpected redirect while verifying Path of Exile account (HTTP {status})."
                ))
            }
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

fn extract_poe_account_name(html: &str) -> Option<String> {
    const MARKER: &str = "/account/view-profile/";
    let start = html.find(MARKER)? + MARKER.len();
    let rest = &html[start..];
    let path_end = rest
        .find(['"', '\'', '/', '?', '#', '>', ' '])
        .unwrap_or(rest.len());
    let from_path = percent_decode_simple(&rest[..path_end]);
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
        .or((!from_path.is_empty()).then_some(from_path))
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

state = {'last_key': None, 'ua': None, 'closing': False, 'polling': False}

def emit_cookies(cookies, force=False):
    cf = None
    sess_vals = []
    for c in cookies:
        dom = (c.get_domain() or '').lower().lstrip('.')
        if dom and not (dom == 'pathofexile.com' or dom.endswith('.pathofexile.com')):
            continue
        name = c.get_name()
        val = c.get_value()
        if name == 'cf_clearance' and val:
            cf = val
        elif name == 'POESESSID' and val and len(val) >= 16:
            if val not in sess_vals:
                sess_vals.append(val)
    for sv in sess_vals:
        key = (sv, cf)
        changed = key != state['last_key']
        if changed:
            state['last_key'] = key
        # Always stream on cookie change, page navigation/close (`force`), or periodic tick so
        # Rust detects both rotated POESESSIDs AND in-place guest->authenticated session promotion!
        sys.stdout.write(json.dumps({
            'poesessid': sv,
            'cf_clearance': cf,
            'user_agent': state['ua'],
            'force': bool(force or changed),
        }) + '\n')
        sys.stdout.flush()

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
            zeroize_string(&mut cand.poesessid);
            match res {
                Ok(Some(sess)) => {
                    kill_child(&mut child);
                    return Ok(sess);
                }
                Ok(None) => {
                    // Guest (not yet signed in) POESESSID — will re-check on navigation or next tick.
                }
                Err(e) => {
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
}

impl Drop for EphemeralBrowserGuard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        // Best-effort cleanup of the isolated temporary profile directory.
        for _ in 0..5 {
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
        "No local browser found for temporary sign-in — open Connect PoE2 Account and use Manual Session Paste."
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
    cmd.args([
        "--app=https://www.pathofexile.com/login",
        "--no-first-run",
        "--no-default-browser-check",
        "--no-service-autorun",
        "--disable-background-mode",
        "--disable-extensions",
        "--remote-allow-origins=http://127.0.0.1",
        "--window-size=900,720",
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
    let mut guard = EphemeralBrowserGuard { child, profile_dir };

    let started_at = Instant::now();
    let deadline = started_at + Duration::from_secs(240);
    let startup_grace = Duration::from_secs(12);
    let mut saw_page_target = false;
    let mut last_checked: HashMap<String, Instant> = HashMap::new();
    let mut last_seen_url = String::new();
    let mut last_verify_err: Option<String> = None;
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(2))
        .build();
    let list_url = format!("http://127.0.0.1:{port}/json/list");

    while Instant::now() < deadline {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err("Sign-in cancelled".to_string());
        }
        if let Ok(Some(_)) = guard.child.try_wait() {
            if let Some(err) = last_verify_err {
                return Err(err);
            }
            return Err("Sign-in window closed before Path of Exile login completed.".to_string());
        }
        std::thread::sleep(Duration::from_millis(550));
        if cancel_flag.load(Ordering::Relaxed) {
            return Err("Sign-in cancelled".to_string());
        }
        let Ok(resp) = agent.get(&list_url).call() else {
            continue;
        };
        let Ok(targets) = resp.into_json::<serde_json::Value>() else {
            continue;
        };
        let Some(arr) = targets.as_array() else {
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
        } else if saw_page_target || started_at.elapsed() > startup_grace {
            if let Some(err) = last_verify_err {
                return Err(err);
            }
            return Err("Sign-in window closed before Path of Exile login completed.".to_string());
        } else {
            continue;
        }

        // Read POESESSID cookies from any active page target (regardless of whether PoE redirected
        // to pathofexile2.com, /, /my-account, or /trade2) and verify live via /my-account.
        // Re-checks whenever cookies change, URL changes, or every ~2.2s so both rotated and
        // in-place promoted guest->authenticated POESESSIDs are caught immediately.
        for t in page_targets {
            let ws_url = t
                .get("webSocketDebuggerUrl")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if ws_url.is_empty() {
                continue;
            }
            let cur_url = t.get("url").and_then(|v| v.as_str()).unwrap_or("");
            let url_changed = !cur_url.is_empty() && cur_url != last_seen_url;
            if url_changed {
                last_seen_url = cur_url.to_string();
            }
            let Ok(snap) = query_cdp_poe_cookies(ws_url) else {
                continue;
            };
            let (candidates, cf, ua) = (snap.poesessids, snap.cf_clearance, snap.user_agent);
            let now = Instant::now();
            let min_gap = if url_changed {
                Duration::from_millis(650)
            } else {
                Duration::from_millis(2200)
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
                zeroize_string(&mut sess_id);
                match res {
                    Ok(Some(sess)) => return Ok(sess),
                    Ok(None) => {}
                    Err(e) => last_verify_err = Some(e),
                }
            }
        }
    }
    Err("Sign-in timed out — please try again.".to_string())
}

struct CdpCookieSnapshot {
    poesessids: Vec<String>,
    cf_clearance: Option<String>,
    user_agent: Option<String>,
}

/// Minimal loopback-only RFC 6455 client used strictly for `127.0.0.1` CDP calls during login.
/// Reads `POESESSID` (and optional `cf_clearance` + `User-Agent`) strictly for `pathofexile.com`.
fn query_cdp_poe_cookies(ws_url: &str) -> std::result::Result<CdpCookieSnapshot, String> {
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
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let handshake = format!(
        "GET /{path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream
        .write_all(handshake.as_bytes())
        .map_err(|e| format!("Handshake write failed: {e}"))?;

    // Read HTTP 101 response header up to `\r\n\r\n`.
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

    // Read cookies strictly for `https://www.pathofexile.com` (works regardless of active page URL).
    let cookie_req = serde_json::json!({
        "id": 1,
        "method": "Network.getCookies",
        "params": { "urls": ["https://www.pathofexile.com"] }
    })
    .to_string();
    ws_send_masked_text(&mut stream, &cookie_req)?;
    let cookie_resp = ws_read_cdp_response(&mut stream, 1)?;
    let mut poesessids: Vec<String> = Vec::new();
    let mut cf_clearance: Option<String> = None;
    if let Some(cookies) = cookie_resp
        .pointer("/result/cookies")
        .and_then(|c| c.as_array())
    {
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
            {
                continue;
            }
            let name = c.get("name").and_then(|s| s.as_str()).unwrap_or("");
            let val = c.get("value").and_then(|s| s.as_str()).unwrap_or("");
            if name == "POESESSID" && val.len() >= 16 && !poesessids.iter().any(|x| x == val) {
                poesessids.push(val.to_string());
            } else if name == "cf_clearance" && !val.is_empty() {
                cf_clearance = Some(val.to_string());
            }
        }
    }

    let mut ua: Option<String> = None;
    if !poesessids.is_empty() {
        let eval_req = serde_json::json!({
            "id": 2,
            "method": "Runtime.evaluate",
            "params": {
                "expression": "navigator.userAgent",
                "returnByValue": true
            }
        })
        .to_string();
        if ws_send_masked_text(&mut stream, &eval_req).is_ok() {
            if let Ok(eval_resp) = ws_read_cdp_response(&mut stream, 2) {
                ua = eval_resp
                    .pointer("/result/result/value")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
            }
        }
    }
    Ok(CdpCookieSnapshot {
        poesessids,
        cf_clearance,
        user_agent: ua,
    })
}

fn ws_send_masked_text(stream: &mut TcpStream, text: &str) -> std::result::Result<(), String> {
    let payload = text.as_bytes();
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x81); // FIN + text frame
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
    for _ in 0..16 {
        let mut hdr = [0u8; 2];
        stream
            .read_exact(&mut hdr)
            .map_err(|e| format!("WebSocket header read failed: {e}"))?;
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
        if payload_len > 2 * 1024 * 1024 {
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
        if opcode == 0x8 {
            return Err("WebSocket closed".to_string());
        }
        if opcode != 0x1 {
            continue;
        }
        if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&data) {
            if val.get("id").and_then(|v| v.as_u64()) == Some(expected_id) {
                return Ok(val);
            }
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
    fn redacts_debug_preserves_long_cloudflare_tokens_and_parses_manual_paste() {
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

        // Manual input supports raw token, `POESESSID=...`, and full `Cookie:` strings
        let manual_1 = PoeSession::from_manual_input(secret).expect("raw manual token");
        assert!(manual_1
            .cookie_header_for_url("https://www.pathofexile.com/api/trade2/whisper")
            .unwrap()
            .contains(secret));
        let manual_2 = PoeSession::from_manual_input(&format!(
            "Cookie: cf_clearance={real_cf}; POESESSID={secret}"
        ))
        .expect("cookie header manual paste");
        let hdr_2 = manual_2
            .cookie_header_for_url("https://www.pathofexile.com/api/trade2/whisper")
            .unwrap();
        assert!(hdr_2.contains(secret) && hdr_2.contains(&real_cf));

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
        assert!(parse_my_account_response(403, None, "<!DOCTYPE html><title>Just a moment...</title>").is_err());
        assert!(parse_my_account_response(200, None, "<title>Just a moment...</title>").is_err());
    }

    #[test]
    fn respects_immediate_login_cancellation_flag() {
        let cancel = Arc::new(AtomicBool::new(true));
        let err = launch_ephemeral_poe_login(cancel).expect_err("must cancel immediately");
        assert!(err.contains("cancelled"));
    }
}
