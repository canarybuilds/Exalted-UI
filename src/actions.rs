use anyhow::{anyhow, Result};
use std::fs;
use std::io::Read;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::parser::{ItemCategory, ParsedPoe2Item};

/// Current application semantic version from Cargo.toml.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// CanaryBuilds website & Exalted-UI public GitHub URLs.
pub const CANARYBUILDS_ORG_URL: &str = "https://canarybuilds.com";
pub const EXALTED_UI_WEBSITE_URL: &str = "https://canarybuilds.github.io/Exalted-UI/";
pub const GITHUB_REPO_URL: &str = "https://github.com/canarybuilds/Exalted-UI";
pub const GITHUB_RELEASES_URL: &str = "https://github.com/canarybuilds/Exalted-UI/releases";
pub const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/canarybuilds/Exalted-UI/releases/latest";

#[derive(Debug, Clone)]
pub struct UpdateReleaseInfo {
    pub version: String,
    pub tag_name: String,
    pub release_name: String,
    pub html_url: String,
    pub notes_summary: String,
    pub asset_url: Option<String>,
    pub asset_name: Option<String>,
    pub asset_sha256_url: Option<String>,
    pub is_newer: bool,
}

/// Verified update downloaded and staged silently in the background, ready to apply on restart.
#[derive(Debug, Clone)]
pub struct StagedUpdate {
    pub version: String,
    pub tag_name: String,
    pub installer_path: Option<PathBuf>,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub is_setup_installer: bool,
}

impl UpdateReleaseInfo {
    /// True when the release includes a direct binary or silent installer that can be applied
    /// automatically without unexpectedly opening an external web browser.
    pub fn can_auto_install(&self) -> bool {
        let Some(ref url) = self.asset_url else {
            return false;
        };
        if !is_trusted_update_url(url) {
            return false;
        }
        let name = self
            .asset_name
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase();
        #[cfg(target_os = "windows")]
        {
            name.ends_with(".exe")
        }
        #[cfg(not(target_os = "windows"))]
        {
            !name.ends_with(".zip")
        }
    }
}

/// Compare two semantic version strings (ignoring leading `v`/`V` and pre-release suffixes).
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let parse = |s: &str| -> (u64, u64, u64) {
        let clean = s
            .trim()
            .trim_start_matches(['v', 'V'])
            .split(['-', '+'])
            .next()
            .unwrap_or("");
        let mut parts = clean.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
        (
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        )
    };
    parse(latest) > parse(current)
}

/// Pick the best direct Linux x86_64 binary or `.tar.gz` asset from a GitHub Release asset list.
#[cfg_attr(target_os = "windows", allow(dead_code))]
pub fn pick_linux_release_asset(assets: &[(String, String)]) -> Option<(String, String)> {
    let is_skip = |low: &str| {
        low.ends_with(".sha256")
            || low.ends_with(".sha512")
            || low.ends_with(".sig")
            || low.ends_with(".asc")
            || low.ends_with(".exe")
            || low.ends_with(".msi")
            || low.ends_with(".dmg")
            || low.ends_with(".apk")
            || low.ends_with(".deb")
            || low.contains("windows")
            || low.contains("macos")
            || low.contains("darwin")
            || low.contains("arm64")
            || low.contains("aarch64")
    };
    // Pass 1: Prefer raw Linux binary or tar.gz explicitly mentioning linux/x86_64/amd64
    for (name, url) in assets {
        let low = name.to_ascii_lowercase();
        if is_skip(&low) {
            continue;
        }
        if (low.contains("linux") || low.contains("x86_64") || low.contains("amd64"))
            && (low.ends_with(".tar.gz") || low.ends_with(".tgz") || !low.contains('.'))
        {
            return Some((name.clone(), url.clone()));
        }
    }
    // Pass 2: Any plain `exalted-ui` executable or `.tar.gz` archive
    for (name, url) in assets {
        let low = name.to_ascii_lowercase();
        if is_skip(&low) {
            continue;
        }
        if low == "exalted-ui"
            || (low.contains("exalted-ui") && (low.ends_with(".tar.gz") || low.ends_with(".tgz")))
        {
            return Some((name.clone(), url.clone()));
        }
    }
    None
}

/// Pick the best Windows x86_64 release asset, strictly preferring the `.exe` installer over `.zip`.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn pick_windows_release_asset(assets: &[(String, String)]) -> Option<(String, String)> {
    let is_skip = |low: &str| {
        low.ends_with(".sha256")
            || low.ends_with(".sha512")
            || low.ends_with(".sig")
            || low.ends_with(".asc")
            || low.contains("linux")
            || low.contains("macos")
            || low.contains("darwin")
            || low.contains("arm64")
            || low.contains("aarch64")
    };
    // Pass 1: Prefer the dedicated Windows `.exe` installer (supports silent in-place auto-updates).
    for (name, url) in assets {
        let low = name.to_ascii_lowercase();
        if is_skip(&low) {
            continue;
        }
        if low.ends_with(".exe") && (low.contains("setup") || low.contains("installer")) {
            return Some((name.clone(), url.clone()));
        }
    }
    // Pass 2: Any other Windows `.exe` binary.
    for (name, url) in assets {
        let low = name.to_ascii_lowercase();
        if is_skip(&low) {
            continue;
        }
        if low.ends_with(".exe") {
            return Some((name.clone(), url.clone()));
        }
    }
    // Pass 3: Portable Windows `.zip` fallback.
    for (name, url) in assets {
        let low = name.to_ascii_lowercase();
        if is_skip(&low) {
            continue;
        }
        if (low.contains("windows") || low.contains("win64") || low.contains("win32"))
            && low.ends_with(".zip")
        {
            return Some((name.clone(), url.clone()));
        }
    }
    None
}

/// Build a `ureq::AgentBuilder` pre-configured with a working TLS backend on every platform.
///
/// `ureq 2.x` activates `rustls` automatically via the `tls` feature on Linux, whereas its
/// `native-tls` feature on Windows is never wired as a default backend unless `.tls_connector(...)`
/// is explicitly attached to the `AgentBuilder`.
pub fn http_agent_builder() -> ureq::AgentBuilder {
    // Tight connect/read timeouts prevent Windows Winsock (os error 10060) or stale keep-alive
    // sockets from stalling background requests for minutes.
    let builder = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(10))
        .timeout_write(Duration::from_secs(6));
    #[cfg(target_os = "windows")]
    {
        static WIN_TLS: std::sync::OnceLock<
            Option<std::sync::Arc<ureq::native_tls::TlsConnector>>,
        > = std::sync::OnceLock::new();
        if let Some(tls) = WIN_TLS.get_or_init(|| match ureq::native_tls::TlsConnector::new() {
            Ok(c) => Some(std::sync::Arc::new(c)),
            Err(e) => {
                eprintln!("[http] failed initializing Windows native-tls connector: {e}");
                None
            }
        }) {
            return builder.tls_connector(tls.clone());
        }
        builder
    }
    #[cfg(not(target_os = "windows"))]
    {
        builder
    }
}

/// Query CanaryBuilds GitHub Releases API for the latest published version of Exalted-UI.
/// Returns `Ok(None)` cleanly if no public release is published yet (HTTP 404).
pub fn check_for_github_update() -> std::result::Result<Option<UpdateReleaseInfo>, String> {
    let agent = http_agent_builder()
        .timeout(Duration::from_secs(8))
        .build();
    let resp = match agent
        .get(GITHUB_LATEST_RELEASE_API)
        .set("User-Agent", &format!("Exalted-UI/{APP_VERSION}"))
        .set("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(r) => r,
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        Err(ureq::Error::Status(code, _)) => {
            return Err(format!("GitHub Releases returned HTTP {code}"));
        }
        Err(e) => return Err(format!("Could not reach GitHub Releases: {e}")),
    };

    let json: serde_json::Value = resp
        .into_json()
        .map_err(|e| format!("Invalid GitHub release JSON: {e}"))?;
    let tag_name = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if tag_name.is_empty() {
        return Ok(None);
    }
    let version = tag_name
        .trim_start_matches(['v', 'V'])
        .to_string();
    let release_name = json
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&tag_name)
        .to_string();
    let html_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or(GITHUB_RELEASES_URL)
        .to_string();
    let notes_summary = json
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .unwrap_or("Release available on CanaryBuilds GitHub.")
        .chars()
        .take(120)
        .collect::<String>();

    let assets: Vec<(String, String)> = json
        .get("assets")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let n = a.get("name")?.as_str()?.to_string();
                    let u = a.get("browser_download_url")?.as_str()?.to_string();
                    Some((n, u))
                })
                .collect()
        })
        .unwrap_or_default();
    #[cfg(target_os = "windows")]
    let picked = pick_windows_release_asset(&assets);
    #[cfg(not(target_os = "windows"))]
    let picked = pick_linux_release_asset(&assets);
    let asset_sha256_url = picked.as_ref().and_then(|(aname, _)| {
        let wanted = format!("{}.sha256", aname.to_ascii_lowercase());
        assets
            .iter()
            .find(|(n, _)| n.to_ascii_lowercase() == wanted)
            .map(|(_, u)| u.clone())
    });
    let is_newer = is_newer_version(APP_VERSION, &version);

    Ok(Some(UpdateReleaseInfo {
        version,
        tag_name,
        release_name,
        html_url,
        notes_summary,
        asset_name: picked.as_ref().map(|p| p.0.clone()),
        asset_url: picked.map(|p| p.1),
        asset_sha256_url,
        is_newer,
    }))
}

/// Extract the lowercase host portion from an `https://` URL, rejecting credentials (`@`) or control chars.
fn parse_https_host(url: &str) -> Option<(&str, &str)> {
    if url.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return None;
    }
    let rest = url.strip_prefix("https://")?;
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') || authority.contains('?') || authority.contains('#') {
        return None;
    }
    Some((authority, path))
}

fn is_trusted_update_url(url: &str) -> bool {
    let Some((host, path)) = parse_https_host(url) else {
        return false;
    };
    (host.eq_ignore_ascii_case("github.com") && path.starts_with("/canarybuilds/Exalted-UI/"))
        || host.eq_ignore_ascii_case("objects.githubusercontent.com")
        || host.eq_ignore_ascii_case("release-assets.githubusercontent.com")
}

fn is_trusted_release_page(url: &str) -> bool {
    let Some((host, path)) = parse_https_host(url) else {
        return false;
    };
    host.eq_ignore_ascii_case("github.com") && path.starts_with("/canarybuilds/Exalted-UI/")
}

/// Sanitize a single filename component from remote metadata so path traversal (`..`, `/`, `\`) is impossible.
fn sanitize_filename_component(raw: &str, fallback: &str) -> String {
    if raw.contains("..") || raw.contains('/') || raw.contains('\\') {
        return fallback.to_string();
    }
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '.' || c == '_');
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

/// Pure-Rust FIPS 180-4 SHA-256 (zero external crate dependencies) for update integrity checks.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        let next = [a, b, c, d, e, f, g, hh];
        for (dst, add) in h.iter_mut().zip(next) {
            *dst = dst.wrapping_add(add);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

fn parse_sha256_file(text: &str) -> Option<String> {
    let tok = text.split_whitespace().next()?.trim().to_ascii_lowercase();
    if tok.len() == 64 && tok.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(tok)
    } else {
        None
    }
}

fn verify_asset_sha256(
    bytes: &[u8],
    sha_url: &str,
    agent: &ureq::Agent,
) -> std::result::Result<(), String> {
    if !is_trusted_update_url(sha_url) {
        return Err("Refused checksum download from untrusted host".to_string());
    }
    let resp = agent
        .get(sha_url)
        .set("User-Agent", &format!("Exalted-UI/{APP_VERSION}"))
        .call()
        .map_err(|e| format!("Failed downloading release SHA-256 checksum: {e}"))?;
    let mut raw = Vec::new();
    resp.into_reader()
        .take(4096)
        .read_to_end(&mut raw)
        .map_err(|e| format!("Failed reading release SHA-256 checksum: {e}"))?;
    let text = String::from_utf8_lossy(&raw);
    let expected = parse_sha256_file(&text)
        .ok_or_else(|| "Release SHA-256 checksum file had an invalid format".to_string())?;
    let actual = sha256_hex(bytes);
    if actual != expected {
        return Err("Update checksum mismatch — download rejected for safety".to_string());
    }
    Ok(())
}

/// Download & SHA-256 verify a newer Windows release silently in the background without
/// interrupting gameplay or closing the running app yet.
#[cfg(target_os = "windows")]
pub fn stage_github_update_in_background(
    info: &UpdateReleaseInfo,
) -> std::result::Result<StagedUpdate, String> {
    let Some(ref url) = info.asset_url else {
        return Err("No direct Windows update asset attached to this release".to_string());
    };
    if !is_trusted_update_url(url) {
        return Err("Refused update download from untrusted host".to_string());
    }
    let safe_ver = sanitize_filename_component(&info.version, "latest");
    let safe_asset = sanitize_filename_component(
        info.asset_name.as_deref().unwrap_or("exalted-ui.exe"),
        "exalted-ui.exe",
    );
    let low_asset = safe_asset.to_ascii_lowercase();
    if low_asset.ends_with(".zip") {
        return Err("Windows ZIP releases require manual extraction".to_string());
    }
    let cache_dir = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("exalted-ui")
        .join("updates");
    fs::create_dir_all(&cache_dir).map_err(|e| format!("Failed creating update cache dir: {e}"))?;
    cleanup_update_cache_dir(&cache_dir, None);
    let download_path = cache_dir.join(format!("staged-{safe_ver}-{safe_asset}"));

    let agent = http_agent_builder()
        .timeout(Duration::from_secs(45))
        .build();
    let resp = agent
        .get(url)
        .set("User-Agent", &format!("Exalted-UI/{APP_VERSION}"))
        .call()
        .map_err(|e| format!("Failed downloading update: {e}"))?;
    let mut bytes = Vec::new();
    resp.into_reader()
        .take(50 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed reading update payload: {e}"))?;
    if let Some(ref sha_url) = info.asset_sha256_url {
        verify_asset_sha256(&bytes, sha_url, &agent)?;
    }
    if bytes.len() < 2 || &bytes[..2] != b"MZ" {
        return Err("Downloaded asset is not a valid Windows executable".to_string());
    }
    fs::write(&download_path, &bytes).map_err(|e| format!("Failed saving update file: {e}"))?;

    Ok(StagedUpdate {
        version: info.version.clone(),
        tag_name: info.tag_name.clone(),
        installer_path: Some(download_path),
        is_setup_installer: low_asset.contains("setup") || low_asset.contains("installer"),
    })
}

/// Apply a previously downloaded & SHA-256 verified Windows update and relaunch cleanly.
#[cfg(target_os = "windows")]
pub fn apply_staged_update_and_restart(
    staged: &StagedUpdate,
) -> std::result::Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

    let Some(ref download_path) = staged.installer_path else {
        return Err("Staged update file is missing".to_string());
    };
    if !download_path.exists() {
        return Err("Staged update file was removed — check for updates again".to_string());
    }
    let current_exe =
        std::env::current_exe().map_err(|e| format!("Cannot locate current executable: {e}"))?;

    if staged.is_setup_installer {
        let mut args: Vec<String> = vec![
            "/SILENT".to_string(),
            "/SUPPRESSMSGBOXES".to_string(),
            "/NORESTART".to_string(),
            "/CLOSEAPPLICATIONS".to_string(),
            "/SP-".to_string(),
        ];
        if let Some(parent) = current_exe.parent() {
            if !parent.join("unins000.exe").exists() {
                let probe = parent.join(".exalted-update-write-test");
                if fs::write(&probe, b"ok").is_ok() {
                    let _ = fs::remove_file(&probe);
                    args.push(format!("/DIR={}", parent.display()));
                }
            }
        }
        let mut cmd = Command::new(download_path);
        cmd.env("EXALTED_UI_RESTARTING", "1");
        cmd.env("EXALTED_UI_JUST_UPDATED", "1");
        cmd.args(&args);
        if let Err(spawn_err) = cmd
            .creation_flags(CREATE_NEW_PROCESS_GROUP)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            // Fall back to ShellExecuteW if CreateProcess fails (for example, Windows Installer
            // Detection or a protected install folder requiring elevation, OS error 740).
            std::env::set_var("EXALTED_UI_RESTARTING", "1");
            std::env::set_var("EXALTED_UI_JUST_UPDATED", "1");
            win32_shell_execute(download_path, &args).map_err(|shell_err| {
                format!("Failed launching update installer: {spawn_err} ({shell_err})")
            })?;
        }
        // Exit immediately once the installer has launched so Windows releases our executable,
        // DLL handles, and single-instance mutex before the installer begins replacing files.
        std::process::exit(0);
    }

    let old_exe = current_exe.with_extension("old.exe");
    let _ = fs::remove_file(&old_exe);
    fs::rename(&current_exe, &old_exe)
        .map_err(|e| format!("Failed rotating running Windows executable: {e}"))?;
    if let Err(e) = fs::copy(download_path, &current_exe) {
        let _ = fs::rename(&old_exe, &current_exe);
        return Err(format!("Failed installing updated executable: {e}"));
    }
    let _ = fs::remove_file(download_path);
    Command::new(&current_exe)
        .env("EXALTED_UI_RESTARTING", "1")
        .env("EXALTED_UI_JUST_UPDATED", "1")
        .creation_flags(CREATE_NEW_PROCESS_GROUP)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed relaunching updated Exalted-UI: {e}"))?;
    std::process::exit(0)
}

/// Download, verify, and immediately install a newer Exalted-UI release for Windows.
#[cfg(target_os = "windows")]
pub fn install_github_update(info: &UpdateReleaseInfo) -> std::result::Result<String, String> {
    let safe_release_url = if is_trusted_release_page(&info.html_url) {
        info.html_url.as_str()
    } else {
        GITHUB_RELEASES_URL
    };
    let Some(ref _url) = info.asset_url else {
        let _ = open_url(safe_release_url);
        return Ok(format!(
            "Opened {} release page in browser (no direct Windows asset attached)",
            info.tag_name
        ));
    };
    if info
        .asset_name
        .as_deref()
        .is_some_and(|n| n.to_ascii_lowercase().ends_with(".zip"))
    {
        let _ = open_url(safe_release_url);
        return Ok(format!(
            "Opened {} Windows ZIP release in browser — extract over your Exalted-UI folder to update!",
            info.tag_name
        ));
    }
    let staged = stage_github_update_in_background(info)?;
    apply_staged_update_and_restart(&staged)
}

/// Download, SHA-256 + ELF verify, and atomically stage a newer Linux Exalted-UI release binary
/// silently in the background without restarting the active overlay yet.
#[cfg(not(target_os = "windows"))]
pub fn stage_github_update_in_background(
    info: &UpdateReleaseInfo,
) -> std::result::Result<StagedUpdate, String> {
    let Some(ref url) = info.asset_url else {
        return Err("No direct Linux update asset attached to this release".to_string());
    };
    if !is_trusted_update_url(url) {
        return Err("Refused update download from untrusted host".to_string());
    }

    let cache_dir = dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("exalted-ui")
        .join("updates");
    fs::create_dir_all(&cache_dir).map_err(|e| format!("Failed creating update cache dir: {e}"))?;
    cleanup_update_cache_dir(&cache_dir, None);

    let safe_ver = sanitize_filename_component(&info.version, "latest");
    let safe_asset = sanitize_filename_component(
        info.asset_name.as_deref().unwrap_or("exalted-ui"),
        "exalted-ui",
    );
    let download_path = cache_dir.join(format!("download-{safe_ver}-{safe_asset}"));

    let agent = http_agent_builder()
        .timeout(Duration::from_secs(45))
        .build();
    let resp = agent
        .get(url)
        .set("User-Agent", &format!("Exalted-UI/{APP_VERSION}"))
        .call()
        .map_err(|e| format!("Failed downloading update: {e}"))?;

    let mut bytes = Vec::new();
    resp.into_reader()
        .take(50 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed reading update payload: {e}"))?;
    if let Some(ref sha_url) = info.asset_sha256_url {
        verify_asset_sha256(&bytes, sha_url, &agent)?;
    }
    fs::write(&download_path, &bytes).map_err(|e| format!("Failed saving update file: {e}"))?;

    let extract_dir = cache_dir.join(format!("extract-{safe_ver}"));
    let candidate_bin = if safe_asset.to_ascii_lowercase().ends_with(".tar.gz")
        || safe_asset.to_ascii_lowercase().ends_with(".tgz")
    {
        // Pre-validate archive member paths to prevent Zip-Slip / path traversal before extracting.
        let list_out = Command::new("tar")
            .arg("-tzf")
            .arg(&download_path)
            .output()
            .map_err(|e| format!("Failed inspecting release archive: {e}"))?;
        if !list_out.status.success() {
            let _ = fs::remove_file(&download_path);
            return Err("Downloaded release archive is corrupt".to_string());
        }
        let listing = String::from_utf8_lossy(&list_out.stdout);
        for member in listing.lines() {
            let m = member.trim();
            if m.starts_with('/')
                || m.starts_with('\\')
                || m.split(['/', '\\']).any(|seg| seg == "..")
            {
                let _ = fs::remove_file(&download_path);
                return Err("Refused release archive containing unsafe path traversal".to_string());
            }
        }
        let _ = fs::remove_dir_all(&extract_dir);
        fs::create_dir_all(&extract_dir).map_err(|e| format!("Failed creating extract dir: {e}"))?;
        let status = Command::new("tar")
            .args(["-xzf"])
            .arg(&download_path)
            .args(["--no-same-owner", "--no-same-permissions", "-C"])
            .arg(&extract_dir)
            .status()
            .map_err(|e| format!("Failed running tar: {e}"))?;
        if !status.success() {
            let _ = fs::remove_file(&download_path);
            let _ = fs::remove_dir_all(&extract_dir);
            return Err("Failed extracting release archive".to_string());
        }
        find_extracted_binary(&extract_dir).ok_or_else(|| {
            let _ = fs::remove_file(&download_path);
            let _ = fs::remove_dir_all(&extract_dir);
            "Release archive did not contain an exalted-ui binary".to_string()
        })?
    } else {
        download_path.clone()
    };

    // Strict ELF magic check so a bad download can NEVER overwrite the running executable.
    let mut magic = [0u8; 4];
    {
        let mut f = fs::File::open(&candidate_bin)
            .map_err(|e| format!("Cannot read downloaded binary: {e}"))?;
        f.read_exact(&mut magic)
            .map_err(|_| "Downloaded file is too small to be a Linux binary".to_string())?;
    }
    if &magic != b"\x7fELF" {
        let _ = fs::remove_file(&download_path);
        let _ = fs::remove_dir_all(&extract_dir);
        return Err("Downloaded asset is not a valid Linux ELF executable".to_string());
    }

    let current_exe = clean_live_exe_path(
        std::env::current_exe().map_err(|e| format!("Cannot locate current executable: {e}"))?,
    );
    let staged = current_exe.with_extension("new");
    fs::copy(&candidate_bin, &staged)
        .map_err(|e| format!("Failed staging update binary: {e}"))?;
    fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("Failed marking update executable: {e}"))?;
    fs::rename(&staged, &current_exe)
        .map_err(|e| format!("Failed replacing installed binary: {e}"))?;
    let _ = fs::remove_file(&download_path);
    let _ = fs::remove_dir_all(&extract_dir);

    Ok(StagedUpdate {
        version: info.version.clone(),
        tag_name: info.tag_name.clone(),
        installer_path: Some(current_exe),
        is_setup_installer: false,
    })
}

/// On Linux, `/proc/self/exe` appends `" (deleted)"` after an atomic `fs::rename` replaces the
/// running binary on disk. Strip that kernel suffix so relaunch always targets the live binary.
#[cfg_attr(target_os = "windows", allow(dead_code))]
fn clean_live_exe_path(path: PathBuf) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(stripped) = raw.strip_suffix(" (deleted)") {
        PathBuf::from(stripped)
    } else {
        path
    }
}

/// Restart Linux Exalted-UI to launch the already-swapped updated binary.
#[cfg(not(target_os = "windows"))]
pub fn apply_staged_update_and_restart(
    staged: &StagedUpdate,
) -> std::result::Result<String, String> {
    let target_exe = staged
        .installer_path
        .clone()
        .map(clean_live_exe_path)
        .filter(|p| p.exists())
        .or_else(|| std::env::current_exe().ok().map(clean_live_exe_path))
        .ok_or_else(|| "Cannot locate updated Exalted-UI executable".to_string())?;
    if !target_exe.exists() {
        return Err(format!(
            "Updated executable was not found at {}",
            target_exe.display()
        ));
    }

    let is_systemd = Command::new("systemctl")
        .args(["--user", "is-active", "--quiet", "exalted-ui.service"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if is_systemd {
        Command::new("sh")
            .args([
                "-c",
                "sleep 0.25 && systemctl --user restart exalted-ui.service",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Failed restarting systemd service: {e}"))?;
    } else {
        let relaunch_args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        // Spawn the replacement binary synchronously BEFORE exiting so any launch error is
        // surfaced cleanly instead of stopping the app without starting the new process.
        // The child retries single-instance lock acquisition while this process exits ~120ms later.
        Command::new(&target_exe)
            .env("EXALTED_UI_RESTARTING", "1")
            .env("EXALTED_UI_JUST_UPDATED", "1")
            .args(&relaunch_args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Failed restarting Exalted-UI: {e}"))?;
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(120));
            std::process::exit(0);
        });
    }
    Ok(format!(
        "Restarting to apply Exalted-UI v{}...",
        staged.version
    ))
}

/// Download, ELF-verify, and immediately install & restart a newer Linux Exalted-UI release binary.
#[cfg(not(target_os = "windows"))]
pub fn install_github_update(info: &UpdateReleaseInfo) -> std::result::Result<String, String> {
    let safe_release_url = if is_trusted_release_page(&info.html_url) {
        info.html_url.as_str()
    } else {
        GITHUB_RELEASES_URL
    };
    if info.asset_url.is_none() {
        let _ = open_url(safe_release_url);
        return Ok(format!(
            "Opened {} release page in browser (no direct Linux binary asset attached)",
            info.tag_name
        ));
    }
    let staged = stage_github_update_in_background(info)?;
    apply_staged_update_and_restart(&staged)
}

#[cfg(not(target_os = "windows"))]
fn find_extracted_binary(dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                if name == "exalted-ui" {
                    return Some(p);
                }
            }
        } else if p.is_dir() {
            if let Some(found) = find_extracted_binary(&p) {
                return Some(found);
            }
        }
    }
    None
}

/// Best-effort startup cleanup of leftover `.old`/`.new` update files and old cached installers.
pub fn cleanup_stale_update_artifacts() {
    if let Ok(cur) = std::env::current_exe() {
        let _ = fs::remove_file(cur.with_extension("old.exe"));
        let _ = fs::remove_file(cur.with_extension("old"));
        let _ = fs::remove_file(cur.with_extension("new"));
    }
    let cache_dir = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("exalted-ui")
        .join("updates");
    cleanup_update_cache_dir(&cache_dir, None);
}

fn cleanup_update_cache_dir(cache_dir: &Path, keep_path: Option<&Path>) {
    let Ok(entries) = fs::read_dir(cache_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if keep_path.is_some_and(|k| k == p) {
            continue;
        }
        if p.is_dir() {
            let _ = fs::remove_dir_all(&p);
        } else {
            let _ = fs::remove_file(&p);
        }
    }
}

/// RFC-3986 percent-encoding (zero external crate dependencies).
pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

/// Open an HTTP(S) URL in the user's default browser without invoking a shell interpreter.
pub fn open_url(url: &str) -> Result<()> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://"))
        || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f)
    {
        return Err(anyhow!("refused to open non-HTTP(S) or malformed URL"));
    }
    #[cfg(target_os = "windows")]
    {
        win32_shell_open(trimmed)?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        Command::new("xdg-open")
            .arg(trimmed)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
    }
    Ok(())
}

/// Open a local file or directory in the OS default handler without invoking a shell interpreter.
pub fn open_path_in_system(path: &Path) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        let path_str = path.to_string_lossy();
        win32_shell_open(&path_str)?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        Command::new("xdg-open")
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
    }
    Ok(())
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn quote_win32_shell_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.bytes().any(|b| matches!(b, b' ' | b'\t' | b'"')) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            for _ in 0..(backslashes * 2 + 1) {
                out.push('\\');
            }
            out.push('"');
            backslashes = 0;
        } else {
            for _ in 0..backslashes {
                out.push('\\');
            }
            out.push(ch);
            backslashes = 0;
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

#[cfg(target_os = "windows")]
fn win32_shell_execute(exe_path: &Path, args: &[String]) -> Result<()> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let op: Vec<u16> = "open\0".encode_utf16().collect();
    let file: Vec<u16> = exe_path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let joined_args = args
        .iter()
        .map(String::as_str)
        .map(quote_win32_shell_arg)
        .collect::<Vec<_>>()
        .join(" ");
    let params: Vec<u16> = joined_args
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let params_ptr = if joined_args.is_empty() {
        std::ptr::null()
    } else {
        params.as_ptr()
    };
    let ret = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            params_ptr,
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (ret as isize) <= 32 {
        return Err(anyhow!("ShellExecuteW failed (code {})", ret as isize));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn win32_shell_open(target: &str) -> Result<()> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let op: Vec<u16> = "open\0".encode_utf16().collect();
    let wide: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let ret = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (ret as isize) <= 32 {
        return Err(anyhow!("ShellExecuteW failed (code {})", ret as isize));
    }
    Ok(())
}

/// Direct GitHub Bug Report URL pre-filled with a clean template (zero private host/user info).
pub fn github_bug_report_url() -> String {
    let title = "[Bug] ";
    let platform = if cfg!(target_os = "windows") {
        "Windows (Win32)"
    } else {
        "Linux (X11)"
    };
    let body = format!(
        "\
## Bug Description
Describe what happened and what you expected to happen.

## Steps to Reproduce
1. 
2. 
3. 

## Environment
- App: Exalted-UI ({platform} native Rust overlay)
- Version: {APP_VERSION}
- Path of Exile 2 Mode: Windowed Fullscreen / Windowed
"
    );
    format!(
        "{GITHUB_REPO_URL}/issues/new?labels=bug&title={}&body={}",
        url_encode(title),
        url_encode(&body)
    )
}

/// Direct GitHub Feature Request URL pre-filled with a clean template.
pub fn github_feature_request_url() -> String {
    let title = "[Feature] ";
    let body = "\
## Feature Request
Describe the feature or improvement you would like to see in Exalted-UI.

## Why It Helps in Path of Exile 2
How would this improve your gameplay or trading workflow?

## Suggested UI / Hotkey (Optional)
";
    format!(
        "{GITHUB_REPO_URL}/issues/new?labels=enhancement&title={}&body={}",
        url_encode(title),
        url_encode(body)
    )
}

/// Official PoE2 Wiki URL (exact Exiled Exchange 2 `openWiki` pattern).
pub fn poe2_wiki_url(item_name: &str) -> String {
    let clean = item_name
        .split(" — ")
        .last()
        .unwrap_or(item_name)
        .trim()
        .replace(' ', "_");
    format!("https://www.poe2wiki.net/wiki/{}", url_encode(&clean))
}

/// PoE2DB URL matching Exiled Exchange 2's `POE2DB_CONVERSIONS` table.
pub fn poe2db_url(item: &ParsedPoe2Item) -> String {
    let slug = if item.rarity.eq_ignore_ascii_case("unique")
        || matches!(
            item.category,
            ItemCategory::Currency | ItemCategory::SkillGem | ItemCategory::QuestItem
        ) {
        let primary = item
            .name
            .split(" — ")
            .next()
            .unwrap_or(&item.name)
            .trim()
            .replace(' ', "_");
        url_encode(&primary)
    } else if let Some(ref wc) = item.weapon_class {
        let cat = match wc.as_str() {
            "Two Hand Sword" => "Two_Hand_Swords",
            "One Hand Sword" => "One_Hand_Swords",
            "Two Hand Mace" => "Two_Hand_Maces",
            "One Hand Mace" => "One_Hand_Maces",
            "Two Hand Axe" => "Two_Hand_Axes",
            "One Hand Axe" => "One_Hand_Axes",
            "Bow" => "Bows",
            "Crossbow" => "Crossbows",
            "Quarterstaff" => "Quarterstaves",
            "Staff" => "Staves",
            "Wand" => "Wands",
            "Sceptre" => "Sceptres",
            "Dagger" => "Daggers",
            "Claw" => "Claws",
            "Spear" => "Spears",
            "Flail" => "Flails",
            "Talisman" => "Talismans",
            _ => "Items",
        };
        cat.to_string()
    } else {
        match item.slot.as_str() {
            "Body Armour" => "Body_Armours".to_string(),
            "Helm" => "Helmets".to_string(),
            "Gloves" => "Gloves".to_string(),
            "Boots" => "Boots".to_string(),
            "Belt" => "Belts".to_string(),
            "Amulet" => "Amulets".to_string(),
            "Ring" => "Rings".to_string(),
            "Shield / Offhand" => "Shields".to_string(),
            "Flask" => "Life_Flasks".to_string(),
            "Charm" => "Charms".to_string(),
            "Waystone" => "Waystones_low_tier".to_string(),
            _ => url_encode(
                &item
                    .base_type
                    .as_deref()
                    .unwrap_or(&item.name)
                    .replace(' ', "_"),
            ),
        }
    };
    format!("https://poe2db.tw/us/{slug}")
}

pub fn poe2db_item_url(name: &str) -> String {
    let slug = name.trim().replace(' ', "_");
    format!("https://poe2db.tw/us/{}", url_encode(&slug))
}

/// Craft of Exile PoE2 direct item import URL (exact EE2 `openCoE`).
pub fn craft_of_exile_url(raw_clipboard_text: &str) -> String {
    format!(
        "https://craftofexile.com/?game=poe2&eimport={}",
        url_encode(raw_clipboard_text)
    )
}

/// FilterBlade PoE2 direct item import URL (exact EE2 `openFilterBlade`).
pub fn filterblade_url(raw_clipboard_text: &str) -> String {
    format!(
        "https://filterblade.xyz/?game=Poe2&importItem={}",
        url_encode(raw_clipboard_text)
    )
}

/// Official PoE2 Trade2 search page URL.
pub fn trade_site_url(league: &str, query_id: Option<&str>) -> String {
    let enc_league = url_encode(league);
    match query_id {
        Some(qid) if !qid.is_empty() => {
            format!("https://www.pathofexile.com/trade2/search/poe2/{enc_league}/{qid}")
        }
        _ => format!("https://www.pathofexile.com/trade2/search/poe2/{enc_league}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_poe2_item;

    #[test]
    fn builds_exact_ee2_external_urls() {
        let clip = "\
Item Class: Two Hand Swords
Rarity: Rare
Doom Edge
Broad Greatsword
--------
Physical Damage: 30-50
--------
Note: ~price 5 exalted";
        let item = parse_poe2_item(clip, None);
        assert_eq!(
            poe2_wiki_url(&item.name),
            "https://www.poe2wiki.net/wiki/Broad_Greatsword"
        );
        assert_eq!(poe2db_url(&item), "https://poe2db.tw/us/Two_Hand_Swords");
        assert!(craft_of_exile_url(clip).starts_with("https://craftofexile.com/?game=poe2&eimport="));
        assert!(filterblade_url(clip).starts_with("https://filterblade.xyz/?game=Poe2&importItem="));
        assert!(github_bug_report_url()
            .starts_with("https://github.com/canarybuilds/Exalted-UI/issues/new?labels=bug&"));
        assert!(github_feature_request_url().starts_with(
            "https://github.com/canarybuilds/Exalted-UI/issues/new?labels=enhancement&"
        ));
        assert_eq!(
            trade_site_url("Conquerors of Wraeclast", Some("abc123")),
            "https://www.pathofexile.com/trade2/search/poe2/Conquerors%20of%20Wraeclast/abc123"
        );
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(is_newer_version("0.1.0", "0.1.1"));
        assert!(!is_newer_version("0.2.0", "v0.2.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
        let picked = pick_linux_release_asset(&[
            ("exalted-ui-windows.exe".into(), "https://example.com/w".into()),
            ("exalted-ui-linux-x86_64.tar.gz.sha256".into(), "https://example.com/s".into()),
            ("exalted-ui-linux-x86_64.tar.gz".into(), "https://example.com/l".into()),
        ]);
        assert_eq!(
            picked.map(|p| p.0).as_deref(),
            Some("exalted-ui-linux-x86_64.tar.gz")
        );

        let picked_win = pick_windows_release_asset(&[
            ("Exalted-UI-windows-x86_64.zip".into(), "https://example.com/z".into()),
            ("Exalted-UI-Setup-x86_64.exe.sha256".into(), "https://example.com/s".into()),
            ("Exalted-UI-Setup-x86_64.exe".into(), "https://example.com/e".into()),
        ]);
        assert_eq!(
            picked_win.map(|p| p.0).as_deref(),
            Some("Exalted-UI-Setup-x86_64.exe")
        );
        let picked_win_zip = pick_windows_release_asset(&[
            ("Exalted-UI-windows-x86_64.zip".into(), "https://example.com/z".into()),
            ("exalted-ui-linux-x86_64.tar.gz".into(), "https://example.com/l".into()),
        ]);
        assert_eq!(
            picked_win_zip.map(|p| p.0).as_deref(),
            Some("Exalted-UI-windows-x86_64.zip")
        );

        // Security checks: untrusted URLs, userinfo spoofing, scheme validation, filename traversal
        assert!(is_trusted_update_url(
            "https://github.com/canarybuilds/Exalted-UI/releases/download/v0.2.0/exalted-ui"
        ));
        assert!(is_trusted_update_url(
            "https://objects.githubusercontent.com/github-production-release-asset/foo"
        ));
        assert!(!is_trusted_update_url(
            "https://github.com@evil.com/canarybuilds/Exalted-UI/x"
        ));
        assert!(!is_trusted_update_url("http://github.com/canarybuilds/Exalted-UI/x"));
        assert_eq!(sanitize_filename_component("../../etc/passwd", "safe"), "safe");
        assert_eq!(sanitize_filename_component("0.2.0-rc1", "safe"), "0.2.0-rc1");
        assert!(open_url("file:///etc/passwd").is_err());
        assert!(open_url("https://example.com\ncalc.exe").is_err());
        assert_eq!(CANARYBUILDS_ORG_URL, "https://canarybuilds.com");

        // NIST FIPS 180-4 SHA-256 test vectors
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            parse_sha256_file("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  exalted-ui.tar.gz\n").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert!(parse_sha256_file("not-a-hash").is_none());
        assert_eq!(
            clean_live_exe_path(PathBuf::from("/usr/local/bin/exalted-ui (deleted)")),
            PathBuf::from("/usr/local/bin/exalted-ui")
        );
        assert_eq!(
            clean_live_exe_path(PathBuf::from("/usr/local/bin/exalted-ui")),
            PathBuf::from("/usr/local/bin/exalted-ui")
        );
        assert_eq!(quote_win32_shell_arg("/SILENT"), "/SILENT");
        assert_eq!(
            quote_win32_shell_arg(r"/DIR=C:\Program Files\Exalted-UI"),
            r#""/DIR=C:\Program Files\Exalted-UI""#
        );
        assert_eq!(
            quote_win32_shell_arg(r"/DIR=C:\My Apps\Exalted-UI\"),
            r#""/DIR=C:\My Apps\Exalted-UI\\""#
        );
    }

    #[test]
    fn windows_installer_never_uses_tree_kill_during_self_update() {
        let iss_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("packaging")
            .join("windows")
            .join("exalted-ui.iss");
        let iss = fs::read_to_string(&iss_path).expect("read Windows Inno Setup script");
        assert!(
            iss.contains("'/F /IM exalted-ui.exe'"),
            "Windows installer must terminate only exalted-ui.exe without /T"
        );
        assert!(
            !iss.contains("/F /T /IM exalted-ui.exe") && !iss.contains("/T /F /IM exalted-ui.exe"),
            "Windows installer must NEVER use taskkill /T or silent self-updates kill themselves"
        );
        assert!(
            iss.contains("WaitForExaltedMutexClear"),
            "Windows installer must wait for self-updating app to release its mutex before cleanup"
        );
    }

    #[test]
    fn https_agent_has_real_tls_backend_configured() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let srv = std::thread::spawn(move || {
            let _ = listener.accept();
        });
        let agent = http_agent_builder()
            .timeout(Duration::from_secs(2))
            .build();
        let err = agent
            .get(&format!("https://{addr}/"))
            .call()
            .expect_err("dummy loopback close should fail TLS handshake");
        let msg = err.to_string();
        assert!(
            !msg.contains("no TLS backend is configured") && !msg.contains("Unknown Scheme"),
            "HTTPS agent lacked TLS backend: {msg}"
        );
        let _ = srv.join();
    }
}
