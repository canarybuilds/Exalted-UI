#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

mod actions;
mod build_profile;
pub mod campaign;
mod capture;
mod client_log;
mod clipboard;
mod config;
pub mod craft_advisor;
mod dashboard;
mod input;
mod item_editor;
mod llm;
mod loot_filter;
mod map_check;
mod ocr;
mod overlay;
mod parser;
mod poe2_filter_basetypes;
mod poe_auth;
mod runs;
mod theme;
mod trade;
mod trade_alerts;
pub mod wealth;
mod widgets;
mod wiki_data;
mod wiki_db;
mod wiki_links;
#[cfg(target_os = "windows")]
mod win32_overlay;

use anyhow::{anyhow, Result};
use clap::{Parser, Subcommand};
use std::io::{self, BufRead};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use crate::build_profile::{load_build_profile, load_equipped_store, save_equipped_item};
use crate::capture::{
    capture_subrect_text_mask, capture_window_rgb, detect_tooltips, extract_text_mask_from_frame,
    find_game_window, query_pointer_in_window, text_mask_diff_ratio, DisplayConn, GameWindowInfo,
    Rect, TooltipTextMask,
};
use crate::client_log::{normalize_slot_name, ClientLogTracker};
use crate::clipboard::{is_poe_clipboard_item, ClipboardHandle};
use crate::config::{
    api_key_path, config_path, load_api_key, load_or_create_config, resolve_client_log_path,
    save_api_key, AppConfig,
};
use crate::dashboard::{DashboardCommand, DashboardEffect, DashboardHandle, DashboardTab};
use crate::input::{
    discover_gamepads, discover_keyboards, discover_mice, spawn_input_listeners,
    spawn_input_listeners_ext, PopupGamepadEvent, TriggerEvent,
};
use crate::llm::{ItemComparison, ItemVerdict, MercuryClient};
use crate::map_check::analyze_waystone;
use crate::ocr::{
    detect_unidentified, extract_item_from_frame, find_equipped_tooltip_in_frame,
    infer_slot_from_text, ocr_detected_crops, union_tooltip_rect, CapturedItemText,
};
use crate::overlay::{OverlayCommand, OverlayHandle};
use crate::parser::{
    build_deterministic_comparison, parse_poe2_item, ItemCategory, ParsedPoe2Item,
};
use crate::trade::{PriceCheckState, TradeClient};
use crate::trade_alerts::{
    DirectTradeDeal, PlayerPresence, TradeDirection, TradeOverlayCommand, TradeOverlayEffect,
    TradeOverlayExtraEffect, TradeOverlayHandle,
};
use crate::widgets::{calc_xp_penalty, load_widgets_config};

#[derive(Parser, Debug)]
#[command(
    name = "exalted-ui",
    about = "Lightweight native Rust overlay for Path of Exile 2 on Linux (X11) and Windows (Win32) — zero memory reading"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Run the background overlay daemon (default)
    Run,
    /// Securely save an optional OpenAI-compatible AI advisor API key (mode 0600, never echoes)
    SetKey {
        /// Read API key from stdin (for scripts/piping)
        #[arg(long)]
        stdin: bool,
    },
    /// Show live status: PoE2 window, controller, Client.txt log, character level, build
    Status,
    /// Show a sample Fire Cyclone verdict card over the PoE2 window for visual verification
    TestOverlay {
        #[arg(long, default_value_t = 6)]
        seconds: u64,
    },
    /// Show the trade-only floating deal window with sample deals for visual verification
    TestTradeAlert {
        #[arg(long, default_value_t = 10)]
        seconds: u64,
    },
    /// Capture the live PoE2 window right now and run tooltip detection + OCR
    TestCapture {
        #[arg(long)]
        save_debug: bool,
    },
    /// Test native X11 clipboard (and optional live Exiled Exchange 2 Ctrl+C copy from PoE2)
    TestClipboard {
        /// Also trigger Ctrl+C via XTEST right now (hover an item in PoE2 first)
        #[arg(long)]
        live_copy: bool,
    },
    /// Listen to Xbox controller events for N seconds to test Left Stick long-press
    TestController {
        #[arg(long, default_value_t = 10)]
        seconds: u64,
    },
    /// Evaluate an item text against your live character + active build profile
    CheckItem {
        /// Item text to check (or reads stdin if omitted)
        #[arg(long)]
        text: Option<String>,
        /// Print the generated prompt without calling Mercury 2
        #[arg(long)]
        dry_run: bool,
        /// Also pop up the result on the X11 overlay over PoE2
        #[arg(long)]
        overlay: bool,
    },
    /// Run Exiled Exchange 2 live PoE2 Trade2 + Economy price check on item text
    PriceCheck {
        /// Item text (or reads stdin if omitted)
        #[arg(long)]
        text: Option<String>,
    },
    /// Check a PoE2 Waystone / Map for dangerous Hardcore modifiers
    MapCheck {
        /// Waystone clipboard text (or reads stdin if omitted)
        #[arg(long)]
        text: Option<String>,
    },
    /// Fuzzy-search PoE2 currencies, uniques, runes, gems, and live market prices
    ItemSearch {
        /// Search query (e.g. "divine", "headhunter", "iron rune")
        query: String,
    },
    /// Show live XP penalty & ideal zone level from PoE2 Client.txt
    Xp,
}

fn main() -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        // Pin Pango to Windows' native GDI/DirectWrite font backend before any thread or
        // Cairo/Pango call runs so it never triggers a slow Fontconfig disk scan after
        // installing or updating.
        std::env::set_var("PANGOCAIRO_BACKEND", "win32");
        // Immediately satisfy Windows GUI startup feedback so the round loading cursor
        // clears right away when launched from the installer, updater, or desktop.
        win32_overlay::dismiss_startup_cursor();
    }
    actions::cleanup_stale_update_artifacts();
    let cli = Cli::parse();
    let cfg = load_or_create_config()?;
    let profile = load_build_profile(&cfg.active_build)?;

    match cli.command.unwrap_or(Commands::Run) {
        Commands::Run => run_daemon(cfg, profile),
        Commands::SetKey { stdin } => cmd_set_key(stdin),
        Commands::Status => cmd_status(&cfg, &profile),
        Commands::TestOverlay { seconds } => cmd_test_overlay(cfg, &profile, seconds),
        Commands::TestTradeAlert { seconds } => cmd_test_trade_alert(cfg, seconds),
        Commands::TestCapture { save_debug } => cmd_test_capture(&cfg, save_debug),
        Commands::TestClipboard { live_copy } => cmd_test_clipboard(&cfg, live_copy),
        Commands::TestController { seconds } => cmd_test_controller(&cfg, seconds),
        Commands::CheckItem {
            text,
            dry_run,
            overlay,
        } => cmd_check_item(cfg, profile, text, dry_run, overlay),
        Commands::PriceCheck { text } => cmd_price_check(text),
        Commands::MapCheck { text } => cmd_map_check(text),
        Commands::ItemSearch { query } => cmd_item_search(&query),
        Commands::Xp => cmd_xp(&cfg),
    }
}

fn cmd_set_key(from_stdin: bool) -> Result<()> {
    let key = if from_stdin {
        let mut line = String::new();
        io::stdin().lock().read_line(&mut line)?;
        line
    } else {
        eprint!("Paste AI advisor API key (stored mode 0600 locally): ");
        let mut line = String::new();
        io::stdin().lock().read_line(&mut line)?;
        line
    };
    let saved_path = save_api_key(&key)?;
    println!("API key saved securely (mode 0600) to {}", saved_path.display());
    Ok(())
}

fn cmd_status(cfg: &AppConfig, profile: &build_profile::BuildProfile) -> Result<()> {
    println!("Config:          {}", config_path().display());
    println!("Active build:    {} ({})", profile.name, profile.id);
    println!(
        "AI advisor key:  {}",
        if load_api_key().is_some() {
            format!("configured ({})", api_key_path().display())
        } else {
            "not set (optional — deterministic comparison & all overlay widgets work offline; run `exalted-ui set-key` to enable AI advice)".to_string()
        }
    );
    println!(
        "AI model:        {} (reasoning_effort={})",
        cfg.mercury_model, cfg.mercury_reasoning_effort
    );
    println!(
        "Trigger:         Hold Left Joystick {}ms (LB + Hold = save equipped, B/Esc = dismiss)",
        cfg.hold_ms
    );
    println!(
        "Capture mode:    {} (EE2 Ctrl+C clipboard timeout {}ms, restore={})",
        cfg.capture_mode, cfg.clipboard_timeout_ms, cfg.restore_clipboard
    );

    let pads = discover_gamepads();
    if pads.is_empty() {
        println!("Gamepads:        none detected");
    } else {
        for p in &pads {
            println!("Gamepad:         {} ({})", p.name, p.path.display());
        }
    }

    let kbds = discover_keyboards();
    let mice = discover_mice();
    println!(
        "Keyboards/Mice:  {} keyboard(s), {} mouse device(s) (hotkeys={}, Ctrl+Wheel stash scroll)",
        kbds.len(),
        mice.len(),
        cfg.enable_keyboard_hotkeys
    );
    let wcfg = load_widgets_config();
    println!(
        "Overlay Suite:   league='{}' core={} trade_deals={} stash_scroll={} xp_hud={} stopwatch_hud={} notepad_hud={}",
        wcfg.trade_league,
        wcfg.core_currency,
        wcfg.trade_whisper_enabled,
        wcfg.stash_scroll_enabled,
        wcfg.xp_pinned,
        wcfg.stopwatch_pinned,
        wcfg.notepad_pinned
    );

    match DisplayConn::connect() {
        Ok(conn) => match find_game_window(&conn, &cfg.game_window_title)? {
            Some(g) => println!(
                "PoE2 window:     FOUND {}x{} at ({},{}) focused={}",
                g.width, g.height, g.x, g.y, g.focused
            ),
            None => println!("PoE2 window:     not found right now"),
        },
        Err(e) => println!("Display:         unavailable ({e})"),
    }

    println!(
        "Client.txt:      {}",
        resolve_client_log_path(cfg)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "not found".to_string())
    );

    let mut tracker = ClientLogTracker::new(cfg);
    let snap = tracker.fetch_snapshot(true);
    println!(
        "Live character:  name={} class={} level={} zone={}",
        snap.name.as_deref().unwrap_or("?"),
        snap.class_name.as_deref().unwrap_or("?"),
        snap.level.map(|l| l.to_string()).unwrap_or_else(|| "?".to_string()),
        snap.zone.as_deref().unwrap_or("?"),
    );
    if !snap.sources.is_empty() {
        println!("Data sources:    {}", snap.sources.join(", "));
    }
    Ok(())
}

fn cmd_test_overlay(
    cfg: AppConfig,
    profile: &build_profile::BuildProfile,
    seconds: u64,
) -> Result<()> {
    let mut tracker = ClientLogTracker::new(&cfg);
    let snap = tracker.fetch_snapshot(true);
    let conn = DisplayConn::connect()?;
    let anchor = find_game_window(&conn, &cfg.game_window_title)?;

    let wcfg = load_widgets_config();
    let overlay = OverlayHandle::spawn(cfg.clone(), wcfg.dark_mode, wcfg.accent)?;
    let sample = ItemVerdict {
        item_category: "EQUIPMENT".to_string(),
        verdict: "UPGRADE".to_string(),
        score: 9,
        slot: "Boots".to_string(),
        headline: "Strong Act 1 Upgrade — Move Speed + 44 eff. Life".to_string(),
        reasons: vec![
            "+12 STR (= +24 Max Life) + +20 flat Life = +44 effective Life".to_string(),
            "+18% Fire Res (= +36% total ele res once Coal Stoker online)".to_string(),
            "+10% Movement Speed — mandatory for Warrior HC leveling".to_string(),
        ],
        tip: "Equip immediately; socket a Desert Rune if it has an open socket.".to_string(),
        comparison: None,
        inline_price: None,
        latency_ms: 390,
    };

    let footer = format_footer(&snap, profile, 390, "demo");
    println!("Displaying click-through X11 test overlay for {seconds}s...");
    overlay.send(OverlayCommand::ShowVerdict {
        verdict: Box::new(sample),
        footer,
        anchor,
        tooltip_rect: None,
        ttl: Some(Duration::from_secs(seconds)),
    });
    thread::sleep(Duration::from_secs(seconds) + Duration::from_millis(300));
    overlay.shutdown();
    println!("Overlay closed cleanly.");
    Ok(())
}

fn cmd_test_trade_alert(cfg: AppConfig, seconds: u64) -> Result<()> {
    let conn = DisplayConn::connect()?;
    let anchor = find_game_window(&conn, &cfg.game_window_title)?;
    let wcfg = load_widgets_config();
    let (eff_tx, _eff_rx) = mpsc::channel();
    let trade_overlay = TradeOverlayHandle::spawn(
        cfg.game_window_title,
        cfg.overlay_opacity,
        true,
        wcfg.dark_mode,
        wcfg.accent,
        eff_tx,
    )?;
    println!("Displaying floating trade-only deal tracker preview for {seconds}s...");
    trade_overlay.send(TradeOverlayCommand::ShowDemo { anchor });
    thread::sleep(Duration::from_secs(seconds));
    trade_overlay.shutdown();
    println!("Trade deal tracker closed cleanly.");
    Ok(())
}

fn cmd_test_capture(cfg: &AppConfig, save_debug: bool) -> Result<()> {
    let conn = DisplayConn::connect()?;
    let Some(win) = find_game_window(&conn, &cfg.game_window_title)? else {
        return Err(anyhow!("Path of Exile 2 window not found"));
    };
    let t0 = Instant::now();
    let frame = capture_window_rgb(&conn, &win)?;
    let cap_ms = t0.elapsed().as_millis();
    println!(
        "Captured PoE2 window ({}x{}) in {}ms",
        frame.width, frame.height, cap_ms
    );

    match extract_item_from_frame(&frame, save_debug)? {
        Some(item) => {
            println!(
                "Detected {} tooltip box(es) via {} in {}ms (inferred slot: {}):",
                item.tooltip_boxes,
                item.source,
                item.ocr_ms,
                infer_slot_from_text(&item.primary_text)
            );
            println!("--- PRIMARY ---\n{}", item.primary_text);
            if let Some(cmp) = item.comparison_text {
                println!("--- COMPARISON ---\n{}", cmp);
            }
        }
        None => {
            println!("No PoE2 item tooltip was visible on screen during capture.");
        }
    }
    Ok(())
}

fn cmd_test_clipboard(cfg: &AppConfig, live_copy: bool) -> Result<()> {
    let clip = ClipboardHandle::spawn()?;
    let existing = clip.read_text();
    println!(
        "Native X11 clipboard connected! Current clipboard length: {} bytes",
        existing.as_ref().map(|s| s.len()).unwrap_or(0)
    );

    if !live_copy {
        // Real cross-client X11 ICCCM self-test: spawn a SECOND independent X11 clipboard client
        // so we prove TARGETS / UTF8_STRING / SelectionRequest / SelectionClear work across
        // separate X11 connections (exactly like Exalted-UI <-> Proton/PoE2!).
        let peer = ClipboardHandle::spawn()?;
        let probe = "__EXALTED_UI_CROSS_CLIENT_X11_OK__";
        clip.write_text(probe)?;
        let peer_read = peer.read_text();
        let handoff_1 = peer_read.as_deref() == Some(probe);

        let fake_poe = "Item Class: Belts\nRarity: Magic\nHale Linen Belt\n--------\nCharm Slots: 1";
        peer.write_text(fake_poe)?;
        let clip_read = clip.read_text();
        let handoff_2 = clip_read.as_deref() == Some(fake_poe);

        // Restore user's prior clipboard cleanly (never leave test data behind).
        if let Some(prev) = existing {
            let _ = clip.write_text(&prev);
        }
        peer.shutdown();
        clip.shutdown();

        println!(
            "Cross-client X11 CLIPBOARD handoff (A->B: {}, B->A: {}): {}",
            if handoff_1 { "PASS" } else { "FAIL" },
            if handoff_2 { "PASS" } else { "FAIL" },
            if handoff_1 && handoff_2 { "PASS" } else { "FAIL" }
        );
        if !(handoff_1 && handoff_2) {
            return Err(anyhow!("cross-client X11 clipboard handoff check failed"));
        }
        return Ok(());
    }

    println!(
        "Running Exiled Exchange 2 Ctrl+C + Proton sentinel copy (timeout {}ms)...",
        cfg.clipboard_timeout_ms
    );
    match clip.copy_poe2_item(cfg.clipboard_timeout_ms, cfg.restore_clipboard)? {
        Some(res) => {
            println!("SUCCESS in {}ms! Raw clipboard text:\n{}", res.elapsed_ms, res.text);
            let parsed = parse_poe2_item(&res.text, None);
            println!(
                "\nParsed: name='{}' slot='{}' rarity='{}' cat={:?} weapon={:?} identified={} stats={:?}",
                parsed.name,
                parsed.slot,
                parsed.rarity,
                parsed.category,
                parsed.weapon_class,
                parsed.identified,
                parsed.stats
            );
        }
        None => {
            println!("No PoE2 item text received from Ctrl+C within {}ms (hover an item in PoE2).", cfg.clipboard_timeout_ms);
        }
    }
    clip.shutdown();
    Ok(())
}

fn cmd_test_controller(cfg: &AppConfig, seconds: u64) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    spawn_input_listeners(
        tx,
        cfg.hold_ms,
        false,
        Arc::new(RwLock::new(crate::widgets::CustomHotkeys::default())),
        Arc::new(AtomicBool::new(false)),
        stop.clone(),
    )?;
    println!(
        "Listening for Xbox controller Left Stick long-press ({}ms) for {}s...",
        cfg.hold_ms, seconds
    );
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < deadline {
        let rem = deadline.saturating_duration_since(Instant::now());
        if let Ok(ev) = rx.recv_timeout(rem) {
            println!("  -> Triggered: {:?}", ev);
        }
    }
    stop.store(true, Ordering::Relaxed);
    Ok(())
}

fn cmd_check_item(
    cfg: AppConfig,
    profile: build_profile::BuildProfile,
    text: Option<String>,
    dry_run: bool,
    show_overlay: bool,
) -> Result<()> {
    let raw = match text {
        Some(t) => t,
        None => {
            let mut buf = String::new();
            io::Read::read_to_string(&mut io::stdin(), &mut buf)?;
            buf
        }
    };
    let cleaned = raw.trim().to_string();
    let item = CapturedItemText {
        is_unidentified: detect_unidentified(&cleaned),
        primary_text: cleaned,
        comparison_text: None,
        rarity_hint: None,
        comparison_rarity_hint: None,
        comparison_is_equipped: false,
        source: "manual",
        tooltip_boxes: 1,
        tooltip_rect: None,
        ocr_ms: 0,
    };

    let mut tracker = ClientLogTracker::new(&cfg);
    let snap = tracker.fetch_snapshot(true);
    let equipped = load_equipped_store();
    let llm = MercuryClient::new(&cfg, &profile);
    let (parsed_eq, parsed_cand, rust_cmp) =
        parse_and_compare_deterministically(&item, &snap, &equipped, &profile);

    if dry_run {
        println!(
            "{}",
            llm.build_user_prompt(
                &item,
                &snap,
                &equipped,
                parsed_eq.as_ref(),
                &parsed_cand,
                rust_cmp.as_ref()
            )
        );
        return Ok(());
    }

    let mut verdict = if let Some(api_key) = load_api_key() {
        llm.evaluate_item(
            &api_key,
            &item,
            &snap,
            &equipped,
            parsed_eq.as_ref(),
            &parsed_cand,
            rust_cmp,
        )?
    } else {
        build_offline_verdict(&parsed_cand, rust_cmp, &profile)
    };
    attach_smart_inline_price_to_verdict(&mut verdict, &parsed_cand);
    println!("{}", serde_json::to_string_pretty(&verdict)?);

    if show_overlay {
        let conn = DisplayConn::connect()?;
        let anchor = find_game_window(&conn, &cfg.game_window_title)?;
        let wcfg = load_widgets_config();
        let overlay = OverlayHandle::spawn(cfg.clone(), wcfg.dark_mode, wcfg.accent)?;
        let footer = format_footer(&snap, &profile, verdict.latency_ms, "manual");
        overlay.send(OverlayCommand::ShowVerdict {
            verdict: Box::new(verdict),
            footer,
            anchor,
            tooltip_rect: None,
            ttl: Some(Duration::from_secs(cfg.overlay_auto_hide_s)),
        });
        thread::sleep(Duration::from_secs(cfg.overlay_auto_hide_s.min(10)));
        overlay.shutdown();
    }
    Ok(())
}

fn cmd_price_check(text: Option<String>) -> Result<()> {
    let raw = match text {
        Some(t) => t,
        None => {
            let mut buf = String::new();
            io::Read::read_to_string(&mut io::stdin(), &mut buf)?;
            buf
        }
    };
    let wcfg = load_widgets_config();
    let item = parse_poe2_item(&raw, None);
    let mut trade = TradeClient::new();
    let _ = trade.ensure_economy(&wcfg.trade_league, false);
    trade.ensure_stat_index();
    let pc = PriceCheckState::build(
        raw,
        item,
        wcfg.trade_league.clone(),
        wcfg.core_currency.clone(),
        trade.economy.as_ref(),
        &trade.stat_index,
    );
    println!("Item:   {} ({})", pc.item.display_title(), pc.item.slot);
    if let Some(ref eco) = pc.economy_match {
        let p = trade
            .economy
            .as_ref()
            .map(|db| db.format_price(eco.primary_value_div, &wcfg.core_currency))
            .unwrap_or_else(|| format!("{:.2} div", eco.primary_value_div));
        println!(
            "Market: {} (7d trend {:+.1}%, vol {:.0} div)",
            p, eco.sparkline_change, eco.volume_div
        );
    }
    match trade.search_trade(&pc) {
        Ok(res) => {
            println!("Trade2: {} matches ({})", res.total_matches, res.trade_url);
            for l in res.listings.iter().take(5) {
                println!(
                    "  {:.0} {}  |  {}  |  iLvl {}  |  {}",
                    l.price_amount, l.price_currency, l.seller_ign, l.item_level, l.indexed_ago
                );
            }
        }
        Err(e) => println!("Trade2 query note: {e}"),
    }
    Ok(())
}

fn cmd_map_check(text: Option<String>) -> Result<()> {
    let raw = match text {
        Some(t) => t,
        None => {
            let mut buf = String::new();
            io::Read::read_to_string(&mut io::stdin(), &mut buf)?;
            buf
        }
    };
    let wcfg = load_widgets_config();
    let rep = analyze_waystone(&raw, &wcfg.waystone_rules);
    println!(
        "{} | Tier: {:?} | Monster Lv: {:?} | Overall: {} (deadly={}, caution={})",
        rep.title,
        rep.tier,
        rep.monster_level,
        rep.overall.tag(),
        rep.deadly_count,
        rep.caution_count
    );
    for m in &rep.mods {
        println!("  [{}] {}", m.severity.tag(), m.line);
    }
    Ok(())
}

fn cmd_item_search(query: &str) -> Result<()> {
    let wcfg = load_widgets_config();
    let mut trade = TradeClient::new();
    let db = trade.ensure_economy(&wcfg.trade_league, false)?;
    println!(
        "League: {} (1 Div = {:.0} ex / {:.0} c) — {} items indexed",
        db.league,
        db.divine_to_exalted,
        db.divine_to_chaos,
        db.items.len()
    );
    for it in db.fuzzy_search(query, 10) {
        println!(
            "  {:32} {:16} {:>10}  ({:+.1}%)",
            it.name,
            it.category,
            db.format_price(it.primary_value_div, &wcfg.core_currency),
            it.sparkline_change
        );
    }
    Ok(())
}

fn cmd_xp(cfg: &AppConfig) -> Result<()> {
    let mut tracker = ClientLogTracker::new(cfg);
    let snap = tracker.fetch_snapshot(true);
    let lvl = snap.level.unwrap_or(1);
    let alvl = snap.area_level.unwrap_or(lvl);
    let xp = calc_xp_penalty(lvl, alvl);
    println!(
        "Character Lv {} in {} (Monster Lv {}) -> Safe Zone: ±{} | Over Ideal: {:+} | XP Gain: {:.1}%",
        xp.player_level,
        snap.zone.as_deref().unwrap_or("?"),
        xp.area_level,
        xp.safe_zone,
        xp.over_ideal,
        xp.exp_multiplier_pct
    );
    Ok(())
}

struct ActiveTooltipWatch {
    win: GameWindowInfo,
    baseline: Option<TooltipTextMask>,
    cursor_origin: Option<(i32, i32)>,
    consecutive_diff: u8,
}

enum DaemonEvent {
    Input(TriggerEvent),
    Effect(DashboardEffect),
    TradeEffect(TradeOverlayEffect),
    TradeExtra(TradeOverlayExtraEffect),
    PopupGamepad(PopupGamepadEvent),
}

fn run_daemon(cfg: AppConfig, profile: build_profile::BuildProfile) -> Result<()> {
    let Some(_instance_guard) = acquire_single_instance() else {
        println!("Exalted-UI is already running — focusing existing window.");
        return Ok(());
    };

    #[cfg(target_os = "windows")]
    let backend = "Win32";
    #[cfg(not(target_os = "windows"))]
    let backend = "X11";
    println!("Exalted-UI starting (native Rust {backend} Path of Exile 2 Overlay — zero memory reading)");
    println!("  Build:      {}", profile.name);
    println!(
        "  Capture:    {} (Ctrl+C clipboard-first, automatic tooltip OCR fallback)",
        cfg.capture_mode
    );
    println!(
        "  Controller: Hold L3 {}ms Compare | LB+D-Pad Price/Info/Market/Run | LB+Menu Dashboard | LB+Back End Run | B hide",
        cfg.hold_ms
    );
    let wcfg_init = load_widgets_config();
    if cfg.enable_keyboard_hotkeys {
        let hk = &wcfg_init.hotkeys;
        println!(
            "  Keyboard:   {} Compare | {} Save | {} Price | {} Info | {} Menu | {} Market | {}/{} Run | Ctrl+Wheel Stash | Esc hide",
            hk.gear_compare.display_label(),
            hk.save_equipped.display_label(),
            hk.price_check.display_label(),
            hk.item_info.display_label(),
            hk.toggle_menu.display_label(),
            hk.market_search.display_label(),
            hk.run_toggle.display_label(),
            hk.run_end.display_label(),
        );
    }
    if load_api_key().is_none() {
        println!("  AI advisor: offline mode (deterministic gear comparison active; run `exalted-ui set-key` to enable optional AI advice)");
    }

    let overlay = OverlayHandle::spawn(cfg.clone(), wcfg_init.dark_mode, wcfg_init.accent)?;
    let clipboard = ClipboardHandle::spawn()?;
    let mut stash_scroll_enabled = wcfg_init.stash_scroll_enabled;
    let mut trade_whisper_enabled = wcfg_init.trade_whisper_enabled;
    let mut wealth_stack_scan_enabled = wcfg_init.wealth_stack_scan_enabled;
    let mut last_scanned_clip = String::new();
    let mut last_stack_scan_poll = Instant::now();
    let live_hotkeys = Arc::new(RwLock::new(wcfg_init.hotkeys.clone()));
    let cycle_filter_hotkey = Arc::new(RwLock::new(
        wcfg_init.hotkeys.cycle_filter_strictness.clone(),
    ));
    let hotkey_recording = Arc::new(AtomicBool::new(false));
    let popup_active = Arc::new(AtomicBool::new(false));

    let (ev_tx, ev_rx) = mpsc::channel::<DaemonEvent>();
    let (inp_tx, inp_rx) = mpsc::channel::<TriggerEvent>();
    let (popup_ev_tx, popup_ev_rx) = mpsc::channel::<PopupGamepadEvent>();
    let (eff_tx, eff_rx) = mpsc::channel::<DashboardEffect>();
    let (trade_eff_tx, trade_eff_rx) = mpsc::channel::<TradeOverlayEffect>();
    let (trade_extra_tx, trade_extra_rx) = mpsc::channel::<TradeOverlayExtraEffect>();

    let dashboard = DashboardHandle::spawn_with_popup_flag(
        cfg.game_window_title.clone(),
        cfg.overlay_opacity,
        eff_tx,
        popup_active.clone(),
    )?;
    let trade_overlay = TradeOverlayHandle::spawn_with_extras(
        cfg.game_window_title.clone(),
        cfg.overlay_opacity,
        trade_whisper_enabled,
        wcfg_init.dark_mode,
        wcfg_init.accent,
        trade_eff_tx,
        Some(trade_extra_tx),
    )?;
    trade_overlay.send(TradeOverlayCommand::SetQuickMacros {
        selling: wcfg_init.selling_quick_macros.iter().map(Into::into).collect(),
        buying: wcfg_init.buying_quick_macros.iter().map(Into::into).collect(),
    });
    if let Some(eco) = crate::trade::load_cached_economy_snapshot() {
        if eco.divine_to_exalted > 1.0 {
            trade_overlay.send(TradeOverlayCommand::SetDivineToExalted(
                eco.divine_to_exalted,
            ));
        }
    }

    let ev_tx_in = ev_tx.clone();
    thread::Builder::new()
        .name("poe2-in-mux".to_string())
        .spawn(move || {
            while let Ok(ev) = inp_rx.recv() {
                if ev_tx_in.send(DaemonEvent::Input(ev)).is_err() {
                    break;
                }
            }
        })?;
    let ev_tx_eff = ev_tx.clone();
    thread::Builder::new()
        .name("poe2-eff-mux".to_string())
        .spawn(move || {
            while let Ok(eff) = eff_rx.recv() {
                if ev_tx_eff.send(DaemonEvent::Effect(eff)).is_err() {
                    break;
                }
            }
        })?;
    let ev_tx_trade = ev_tx.clone();
    thread::Builder::new()
        .name("poe2-trade-eff-mux".to_string())
        .spawn(move || {
            while let Ok(eff) = trade_eff_rx.recv() {
                if ev_tx_trade.send(DaemonEvent::TradeEffect(eff)).is_err() {
                    break;
                }
            }
        })?;
    let ev_tx_extra = ev_tx.clone();
    thread::Builder::new()
        .name("poe2-trade-extra-mux".to_string())
        .spawn(move || {
            while let Ok(extra) = trade_extra_rx.recv() {
                if ev_tx_extra.send(DaemonEvent::TradeExtra(extra)).is_err() {
                    break;
                }
            }
        })?;
    let ev_tx_popup = ev_tx;
    thread::Builder::new()
        .name("poe2-popup-ev-mux".to_string())
        .spawn(move || {
            while let Ok(pev) = popup_ev_rx.recv() {
                if ev_tx_popup.send(DaemonEvent::PopupGamepad(pev)).is_err() {
                    break;
                }
            }
        })?;

    let stop = Arc::new(AtomicBool::new(false));
    spawn_input_listeners_ext(
        inp_tx,
        cfg.hold_ms,
        cfg.enable_keyboard_hotkeys,
        live_hotkeys.clone(),
        hotkey_recording.clone(),
        stop.clone(),
        popup_active,
        cycle_filter_hotkey.clone(),
        popup_ev_tx,
    )?;

    let mut tracker = ClientLogTracker::new(&cfg);
    let _initial_llm = MercuryClient::new(&cfg, &profile);
    let xconn = DisplayConn::connect()?;
    let mut last_trigger = Instant::now() - Duration::from_secs(5);
    let mut last_ui_toggle = Instant::now() - Duration::from_secs(5);
    let mut active_watch: Option<ActiveTooltipWatch> = None;
    let mut last_log_sync = Instant::now() - Duration::from_secs(10);
    let mut last_hud_sync = Instant::now() - Duration::from_secs(10);

    // Seed live character level/zone into XP Tracker HUD once on startup (<0.1ms incremental read).
    // Startup read silently warms up recent trade chat history in dormant memory without popping up!
    {
        let (lvl, alvl, zone, _) = tracker.refresh_log_with_lines();
        let history_lines = tracker.take_recent_history_lines();
        if !history_lines.is_empty() {
            trade_overlay.send(TradeOverlayCommand::SeedHistory {
                lines: history_lines,
            });
        }
        let gw = find_game_window(&xconn, &cfg.game_window_title)
            .ok()
            .flatten();
        dashboard.send(DashboardCommand::UpdateLiveCharacter {
            char_name: tracker.last_character_name(),
            level: lvl,
            area_level: alvl,
            zone,
            league: None,
            anchor: gw,
        });
        dashboard.send(DashboardCommand::SyncClientLogTelemetry {
            is_afk: tracker.is_afk(),
            boss_arena: tracker.last_boss_arena().map(str::to_string),
            log_oversize_hint: tracker.client_log_oversize_hint(),
        });
    }

    loop {
        // When an overlay tooltip card is open: 220ms poll for instant item-change auto-hide.
        // When trade deal alerts are enabled: 500ms stat()-only check (~3us, ~0.0006% CPU!)
        // so incoming trade whispers appear nearly instantly while keeping idle CPU near zero.
        let wait_dur = if active_watch.is_some() {
            Duration::from_millis(220)
        } else if trade_whisper_enabled {
            Duration::from_millis(500)
        } else {
            Duration::from_millis(2500)
        };

        let maybe_msg = match ev_rx.recv_timeout(wait_dur) {
            Ok(ev) => Some(ev),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };

        if let Some(msg) = maybe_msg {
            match msg {
                DaemonEvent::TradeExtra(extra) => {
                    match extra {
                        TradeOverlayExtraEffect::HighlightStashCell {
                            tab_name,
                            col,
                            row,
                            is_quad,
                        } => {
                            let gw = find_game_window(&xconn, &cfg.game_window_title)
                                .ok()
                                .flatten();
                            overlay.send(OverlayCommand::ShowStashCellHighlight {
                                tab_name,
                                col,
                                row,
                                is_quad,
                                anchor: gw,
                                ttl: Duration::from_secs(8),
                            });
                        }
                        TradeOverlayExtraEffect::TeleportWatchHideout {
                            hideout_token,
                            item_name,
                            seller,
                        } => {
                            dashboard.send(DashboardCommand::TeleportHideoutToken {
                                hideout_token,
                                item_name,
                                seller,
                            });
                        }
                    }
                    continue;
                }
                DaemonEvent::PopupGamepad(pev) => {
                    dashboard.send(DashboardCommand::PopupGamepad(pev));
                    continue;
                }
                DaemonEvent::TradeEffect(teff) => {
                    match teff {
                        TradeOverlayEffect::RunChatCommand { text, send } => {
                            capture::focus_game_window(&xconn, &cfg.game_window_title);
                            thread::sleep(Duration::from_millis(55));
                            let _ = clipboard.type_in_chat(&text, send, cfg.restore_clipboard);
                        }
                        TradeOverlayEffect::RunStashSearch(query) => {
                            capture::focus_game_window(&xconn, &cfg.game_window_title);
                            thread::sleep(Duration::from_millis(45));
                            let _ = clipboard.stash_search(&query, cfg.restore_clipboard);
                        }
                    }
                    continue;
                }
                DaemonEvent::Effect(eff) => {
                    match eff {
                        DashboardEffect::RunStashSearch(query) => {
                            capture::focus_game_window(&xconn, &cfg.game_window_title);
                            thread::sleep(Duration::from_millis(45));
                            let _ = clipboard.stash_search(&query, cfg.restore_clipboard);
                        }
                        DashboardEffect::WhisperTradeSeller {
                            whisper,
                            seller,
                            item_name,
                            price,
                            online,
                            afk,
                        } => {
                            capture::focus_game_window(&xconn, &cfg.game_window_title);
                            thread::sleep(Duration::from_millis(55));
                            let _ = clipboard.type_in_chat(&whisper, true, cfg.restore_clipboard);
                            if trade_whisper_enabled {
                                let gw = find_game_window(&xconn, &cfg.game_window_title)
                                    .ok()
                                    .flatten();
                                let presence = if !online {
                                    PlayerPresence::Offline
                                } else if afk {
                                    PlayerPresence::Afk
                                } else {
                                    PlayerPresence::Online
                                };
                                trade_overlay.send(TradeOverlayCommand::OpenDeal {
                                    deal: DirectTradeDeal {
                                        direction: TradeDirection::Buying,
                                        player: seller,
                                        item_name,
                                        price: Some(price),
                                        stash_tab: None,
                                        stash_pos: None,
                                        raw_whisper: Some(whisper),
                                        presence,
                                    },
                                    anchor: gw,
                                });
                            }
                        }
                        DashboardEffect::CopyText(text) => {
                            let _ = clipboard.write_text(&text);
                        }
                        DashboardEffect::RequestClipboardPaste => {
                            if let Some(txt) = clipboard.read_text() {
                                dashboard.send(DashboardCommand::PasteText(txt));
                            }
                        }
                        DashboardEffect::StashScrollToggle(enabled) => {
                            stash_scroll_enabled = enabled;
                        }
                        DashboardEffect::TradeWhisperToggle(enabled) => {
                            trade_whisper_enabled = enabled;
                            trade_overlay.send(TradeOverlayCommand::SetEnabled(enabled));
                        }
                        DashboardEffect::ThemeChanged { dark, accent } => {
                            overlay.send(OverlayCommand::SetTheme { dark, accent });
                            trade_overlay.send(TradeOverlayCommand::SetTheme { dark, accent });
                        }
                        DashboardEffect::HotkeysChanged(hk) => {
                            if let Ok(mut guard) = cycle_filter_hotkey.write() {
                                *guard = hk.cycle_filter_strictness.clone();
                            }
                            if let Ok(mut guard) = live_hotkeys.write() {
                                *guard = *hk;
                            }
                        }
                        DashboardEffect::HotkeyRecording(active) => {
                            hotkey_recording.store(active, Ordering::Relaxed);
                        }
                        DashboardEffect::ShowLiveWatchHit {
                            watch_label,
                            item_name,
                            price,
                            seller,
                            whisper,
                            hideout_token,
                        } => {
                            let gw = find_game_window(&xconn, &cfg.game_window_title)
                                .ok()
                                .flatten();
                            trade_overlay.send(TradeOverlayCommand::ShowLiveWatchHit {
                                watch_label,
                                item_name,
                                price,
                                seller,
                                whisper,
                                hideout_token,
                                anchor: gw,
                            });
                        }
                        DashboardEffect::FilterStrictnessCycled { message } => {
                            let gw = find_game_window(&xconn, &cfg.game_window_title)
                                .ok()
                                .flatten();
                            overlay.send(OverlayCommand::ShowStatus {
                                title: "Loot Filter Switched".to_string(),
                                subtitle: message,
                                anchor: gw,
                                tooltip_rect: None,
                                ttl: Some(Duration::from_millis(2500)),
                            });
                        }
                        DashboardEffect::QuickMacrosChanged { selling, buying } => {
                            trade_overlay.send(TradeOverlayCommand::SetQuickMacros {
                                selling: selling.iter().map(Into::into).collect(),
                                buying: buying.iter().map(Into::into).collect(),
                            });
                        }
                        DashboardEffect::DivineRateSynced(div_to_ex) => {
                            if div_to_ex.is_finite() && div_to_ex > 1.0 {
                                trade_overlay
                                    .send(TradeOverlayCommand::SetDivineToExalted(div_to_ex));
                            }
                        }
                        DashboardEffect::SeedListedStashPrices { entries } => {
                            trade_overlay
                                .send(TradeOverlayCommand::SeedListedStashPrices { entries });
                        }
                        DashboardEffect::WealthStackScanToggle(enabled) => {
                            wealth_stack_scan_enabled = enabled;
                            if enabled {
                                last_scanned_clip = clipboard.read_text().unwrap_or_default();
                            }
                        }
                        DashboardEffect::ExitApp => {
                            break;
                        }
                        DashboardEffect::FocusGameWindow => {
                            capture::focus_game_window(&xconn, &cfg.game_window_title);
                        }
                    }
                    continue;
                }
                DaemonEvent::Input(event) => match event {
                    TriggerEvent::Dismiss => {
                        // Dismiss hover-item Gear Comparison card only — never auto-hide the main Dashboard window!
                        overlay.send(OverlayCommand::Hide);
                        active_watch = None;
                    }
                    TriggerEvent::ToggleDashboard => {
                        if last_ui_toggle.elapsed() < Duration::from_millis(180) {
                            continue;
                        }
                        last_ui_toggle = Instant::now();
                        let game_win = find_game_window(&xconn, &cfg.game_window_title)
                            .ok()
                            .flatten();
                        let (lvl, alvl, zone) = tracker.refresh_log_only();
                        dashboard.send(DashboardCommand::UpdateLiveCharacter {
                            char_name: tracker.last_character_name(),
                            level: lvl,
                            area_level: alvl,
                            zone,
                            league: None,
                            anchor: game_win,
                        });
                        dashboard.send(DashboardCommand::ToggleInteractive { anchor: game_win });
                    }
                    TriggerEvent::OpenItemSearch => {
                        if last_ui_toggle.elapsed() < Duration::from_millis(180) {
                            continue;
                        }
                        last_ui_toggle = Instant::now();
                        let game_win = find_game_window(&xconn, &cfg.game_window_title)
                            .ok()
                            .flatten();
                        let our_app_focused = capture::is_our_dashboard_focused(&xconn);
                        if !cfg.only_when_game_focused
                            || our_app_focused
                            || game_win.map(|w| w.focused).unwrap_or(false)
                        {
                            dashboard.send(DashboardCommand::OpenTab {
                                tab: DashboardTab::ItemSearch,
                                anchor: game_win,
                            });
                        }
                    }
                    TriggerEvent::StopwatchToggle => {
                        dashboard.send(DashboardCommand::ToggleStopwatch);
                    }
                    TriggerEvent::StopwatchReset => {
                        dashboard.send(DashboardCommand::ResetStopwatch);
                    }
                    TriggerEvent::StashScroll { right } => {
                        if stash_scroll_enabled {
                            let game_win = find_game_window(&xconn, &cfg.game_window_title)
                                .ok()
                                .flatten();
                            if game_win.map(|w| w.focused).unwrap_or(false) {
                                clipboard.send_stash_arrow(right);
                            }
                        }
                    }
                    TriggerEvent::PriceCheck { .. } | TriggerEvent::ItemInfoCheck => {
                        if last_trigger.elapsed() < Duration::from_millis(500) {
                            continue;
                        }
                        last_trigger = Instant::now();
                        let game_win = find_game_window(&xconn, &cfg.game_window_title)
                            .ok()
                            .flatten();
                        let game_win = if cfg.only_when_game_focused {
                            match game_win {
                                Some(w) if w.focused => Some(w),
                                Some(mut w) if capture::is_our_dashboard_focused(&xconn) => {
                                    // User hovered an item in PoE2 right after interacting with Exalted-UI:
                                    // return focus briefly to PoE2 so Ctrl+C / tooltip capture reaches the game cleanly.
                                    capture::focus_game_window(&xconn, &cfg.game_window_title);
                                    #[cfg(target_os = "windows")]
                                    thread::sleep(Duration::from_millis(28));
                                    #[cfg(target_os = "linux")]
                                    thread::sleep(Duration::from_millis(45));
                                    w.focused = true;
                                    Some(w)
                                }
                                _ => continue,
                            }
                        } else {
                            game_win
                        };
                        if active_watch.take().is_some() {
                            overlay.send(OverlayCommand::Hide);
                            thread::sleep(Duration::from_millis(18));
                        }
                        let is_price_hotkey = matches!(event, TriggerEvent::PriceCheck { .. });
                        // Fast-detect hovered item's screen anchor BEFORE/DURING capture so the minimal
                        // beside-item Price Check popup sits neatly beside the PoE2 item tooltip without covering it!
                        let mut detected_tip_rect: Option<Rect> = None;
                        if is_price_hotkey {
                            if let Some(ref win) = game_win {
                                let cursor_pos = query_pointer_in_window(&xconn, win);
                                let box_rect = capture_window_rgb(&xconn, win)
                                    .ok()
                                    .and_then(|frame| {
                                        let crops = detect_tooltips(&frame);
                                        union_tooltip_rect(&crops)
                                    });
                                detected_tip_rect = box_rect.or_else(|| {
                                    cursor_pos.map(|(cx, cy)| Rect {
                                        x: (cx.max(0) as u32).saturating_sub(12),
                                        y: (cy.max(0) as u32).saturating_sub(12),
                                        w: 24,
                                        h: 24,
                                    })
                                });
                            }
                        }
                        // Fast clipboard-first path for Ctrl+D / Ctrl+W (~25-50ms).
                        let fast_pair: Option<(String, Option<String>)> =
                            if cfg.capture_mode != "ocr" {
                                clipboard
                                    .copy_poe2_item(
                                        cfg.clipboard_timeout_ms.max(450),
                                        cfg.restore_clipboard,
                                    )
                                    .ok()
                                    .flatten()
                                    .map(|r| (r.text, None))
                            } else {
                                None
                            };
                        let item_pair = if let Some(pair) = fast_pair {
                            Some(pair)
                        } else {
                            let (ocr_rect, _, _, captured_res) = capture_and_ocr_with_early_status(
                                &xconn,
                                &cfg,
                                game_win,
                                &overlay,
                                &clipboard,
                                false,
                            );
                            if detected_tip_rect.is_none() {
                                detected_tip_rect = ocr_rect;
                            }
                            overlay.send(OverlayCommand::Hide);
                            captured_res
                                .ok()
                                .flatten()
                                .map(|c| {
                                    if detected_tip_rect.is_none() {
                                        detected_tip_rect = c.tooltip_rect;
                                    }
                                    (c.primary_text, c.rarity_hint)
                                })
                        };
                        if let Some((raw_text, rarity_hint)) = item_pair {
                            if wealth_stack_scan_enabled {
                                last_scanned_clip = raw_text.clone();
                                dashboard
                                    .send(DashboardCommand::ScanCopiedStack(raw_text.clone()));
                            }
                            let parsed = parse_poe2_item(&raw_text, rarity_hint.as_deref());
                            if is_price_hotkey {
                                dashboard.send(DashboardCommand::ShowPriceCheck {
                                    raw_text,
                                    item: parsed,
                                    anchor: game_win,
                                    tooltip_rect: detected_tip_rect,
                                    minimal_popup: true,
                                });
                            } else {
                                dashboard.send(DashboardCommand::ShowItemOrWaystone {
                                    raw_text,
                                    item: parsed,
                                    anchor: game_win,
                                });
                            }
                        } else {
                            #[cfg(target_os = "windows")]
                            let elevated_block = game_win
                                .map(|w| crate::win32_overlay::is_window_elevated_mismatch(w.window))
                                .unwrap_or(false);
                            #[cfg(not(target_os = "windows"))]
                            let elevated_block = false;
                            let (title, message) = if elevated_block {
                                (
                                    "PoE2 is running as Administrator".to_string(),
                                    "Right-click Exalted-UI and choose Run as administrator so Ctrl+D can read hovered items.".to_string(),
                                )
                            } else {
                                (
                                    "No item detected".to_string(),
                                    "Hover an item in Path of Exile 2 (Windowed Fullscreen) and try again.".to_string(),
                                )
                            };
                            overlay.send(OverlayCommand::ShowError {
                                title,
                                message,
                                anchor: game_win,
                                tooltip_rect: None,
                                ttl: Some(Duration::from_secs(4)),
                            });
                        }
                    }
                    TriggerEvent::InspectItem | TriggerEvent::SaveEquipped => {
                    if last_trigger.elapsed() < Duration::from_millis(600) {
                        continue;
                    }
                    last_trigger = Instant::now();

                    let game_win = find_game_window(&xconn, &cfg.game_window_title)
                        .ok()
                        .flatten();
                    let game_win = if cfg.only_when_game_focused {
                        match game_win {
                            Some(w) if w.focused => Some(w),
                            Some(mut w) if capture::is_our_dashboard_focused(&xconn) => {
                                capture::focus_game_window(&xconn, &cfg.game_window_title);
                                #[cfg(target_os = "windows")]
                                thread::sleep(Duration::from_millis(28));
                                #[cfg(target_os = "linux")]
                                thread::sleep(Duration::from_millis(45));
                                w.focused = true;
                                Some(w)
                            }
                            _ => continue,
                        }
                    } else {
                        game_win
                    };

                    let t_total = Instant::now();
                    let is_save = event == TriggerEvent::SaveEquipped;

                    // Temporarily hide any existing card before capturing so our own
                    // overlay window can never interfere with tooltip box detection!
                    if active_watch.take().is_some() {
                        overlay.send(OverlayCommand::Hide);
                        thread::sleep(Duration::from_millis(18));
                    }

                    let (initial_rect, captured_frame_mask, captured_cursor, captured_res) =
                        capture_and_ocr_with_early_status(
                            &xconn,
                            &cfg,
                            game_win,
                            &overlay,
                            &clipboard,
                            is_save,
                        );

                    let captured = match captured_res {
                        Ok(Some(c)) => c,
                        Ok(None) => {
                            active_watch = None;
                            overlay.send(OverlayCommand::ShowError {
                                title: "No item tooltip detected".to_string(),
                                message: "Highlight an item so its popup is visible on screen, then hold Left Stick again.".to_string(),
                                anchor: game_win,
                                tooltip_rect: initial_rect,
                                ttl: Some(Duration::from_secs(4)),
                            });
                            continue;
                        }
                        Err(err) => {
                            active_watch = None;
                            overlay.send(OverlayCommand::ShowError {
                                title: "Capture failed".to_string(),
                                message: format!("{err}"),
                                anchor: game_win,
                                tooltip_rect: initial_rect,
                                ttl: Some(Duration::from_secs(5)),
                            });
                            continue;
                        }
                    };
                    let tip_rect = captured.tooltip_rect.or(initial_rect);

                    // Pull fresh character context incrementally from Client.txt.
                    let snap = tracker.fetch_snapshot(false);

                    // Auto-learn equipped gear (never overwrites an exact clipboard-saved equipped piece with OCR!).
                    auto_learn_equipped_from_capture(&snap, &captured);

                    if is_save {
                        active_watch = None;
                        let parsed_for_save =
                            parse_poe2_item(&captured.primary_text, captured.rarity_hint.as_deref());
                        let slot = if parsed_for_save.slot != "Equipment" && parsed_for_save.slot != "Unknown" {
                            parsed_for_save.slot.clone()
                        } else {
                            infer_slot_from_text(&captured.primary_text)
                        };
                        let char_name = snap.name.as_deref().unwrap_or("default");
                        match save_equipped_item(char_name, &slot, &captured.primary_text) {
                            Ok(()) => {
                                let mode_note = if captured.source == "ee2-clipboard" {
                                    "Saved with 100% exact game item data."
                                } else {
                                    "Saved from tooltip scan."
                                };
                                overlay.send(OverlayCommand::ShowStatus {
                                    title: format!("Saved equipped {slot}"),
                                    subtitle: format!(
                                        "{mode_note} Future {slot} drops will compare directly against this piece."
                                    ),
                                    anchor: game_win,
                                    tooltip_rect: tip_rect,
                                    ttl: Some(Duration::from_secs(4)),
                                });
                            }
                            Err(err) => {
                                overlay.send(OverlayCommand::ShowError {
                                    title: "Could not save equipped item".to_string(),
                                    message: format!("{err}"),
                                    anchor: game_win,
                                    tooltip_rect: tip_rect,
                                    ttl: Some(Duration::from_secs(5)),
                                });
                            }
                        }
                        continue;
                    }

                    let equipped_store = load_equipped_store();
                    let active_lib = crate::build_profile::load_build_library();
                    let live_profile = active_lib
                        .active_build_profile()
                        .unwrap_or_else(|| profile.clone());
                    let live_llm = MercuryClient::new(&cfg, &live_profile);
                    let (mut parsed_eq, parsed_cand, mut rust_cmp) = parse_and_compare_deterministically(
                        &captured,
                        &snap,
                        &equipped_store,
                        &live_profile,
                    );
                    if parsed_eq.is_none()
                        && parsed_cand.category == ItemCategory::Equipment
                        && parsed_cand.identified
                    {
                        if let Some((_, lib_eq)) = active_lib
                            .resolve_equipped_for_slot(
                                &parsed_cand.slot,
                                snap.name.as_deref(),
                                &equipped_store,
                            )
                            .into_iter()
                            .next()
                        {
                            if parsed_cand
                                .build_incompatibility_reason_for(&live_profile)
                                .is_none()
                                && !parsed_cand.is_equipped
                            {
                                rust_cmp = Some(build_deterministic_comparison(
                                    Some(&lib_eq),
                                    None,
                                    &parsed_cand,
                                ));
                            }
                            parsed_eq = Some(lib_eq);
                        }
                    }

                    let verdict_res = if let Some(api_key) = load_api_key() {
                        live_llm.evaluate_item(
                            &api_key,
                            &captured,
                            &snap,
                            &equipped_store,
                            parsed_eq.as_ref(),
                            &parsed_cand,
                            rust_cmp,
                        )
                    } else {
                        Ok(build_offline_verdict(&parsed_cand, rust_cmp, &live_profile))
                    };

                    match verdict_res {
                        Ok(mut verdict) => {
                            attach_smart_inline_price_to_verdict(&mut verdict, &parsed_cand);
                            let total_ms = t_total.elapsed().as_millis() as u64;
                            let footer =
                                format_footer(&snap, &live_profile, total_ms, captured.source);
                            eprintln!(
                                "[check] {} [{}] ({}/10) [{}] cmp={} — {} (cap={}ms, llm={}ms, total={}ms, src={}, tip={:?})",
                                verdict.verdict,
                                verdict.item_category,
                                verdict.score,
                                verdict.slot,
                                if verdict.comparison.is_some() { "yes" } else { "no" },
                                verdict.headline,
                                captured.ocr_ms,
                                verdict.latency_ms,
                                total_ms,
                                captured.source,
                                tip_rect
                            );
                            let valid_mask = match (game_win, captured_frame_mask) {
                                (Some(w), Some(mask)) => {
                                    match capture_subrect_text_mask(&xconn, &w, &mask) {
                                        Ok(cur) if text_mask_diff_ratio(&mask, &cur) < 0.38 => {
                                            Some(mask)
                                        }
                                        _ => None,
                                    }
                                }
                                _ => None,
                            };
                            let has_watch = game_win.is_some()
                                && (valid_mask.is_some()
                                    || (captured.source == "ee2-clipboard"
                                        && captured_cursor.is_some()));
                            overlay.send(OverlayCommand::ShowVerdict {
                                verdict: Box::new(verdict),
                                footer,
                                anchor: game_win,
                                tooltip_rect: tip_rect,
                                ttl: None,
                            });
                            active_watch = if has_watch {
                                game_win.map(|w| ActiveTooltipWatch {
                                    win: w,
                                    baseline: valid_mask,
                                    cursor_origin: if captured.source == "ee2-clipboard" {
                                        captured_cursor
                                    } else {
                                        None
                                    },
                                    consecutive_diff: 0,
                                })
                            } else {
                                None
                            };
                        }
                        Err(err) => {
                            active_watch = None;
                            eprintln!("[error] AI advisor request failed: {err:#}");
                            overlay.send(OverlayCommand::ShowError {
                                title: "Advisor request failed".to_string(),
                                message: format!("{err}"),
                                anchor: game_win,
                                tooltip_rect: tip_rect,
                                ttl: Some(Duration::from_secs(6)),
                            });
                        }
                    }
                    }
                },
            }
            continue;
        }

        // Incremental Client.txt sync (single stat() syscall when idle: <3us, ~0.0006% CPU):
        // - Feeds live dungeon/map transitions & level-ups/deaths straight into the Runs tracker
        // - Feeds live trade whispers immediately into the trade-only floating deal tracker
        // - Syncs pinned XP & Zone Level HUD every ~2.4s
        if last_log_sync.elapsed() >= Duration::from_millis(480) {
            last_log_sync = Instant::now();
            let (lvl, alvl, zone, new_lines) = tracker.refresh_log_with_lines();
            let need_hud = last_hud_sync.elapsed() >= Duration::from_millis(2400);
            let has_lines = !new_lines.is_empty();
            let need_trade = trade_whisper_enabled && has_lines;
            if need_hud || has_lines {
                let gw = find_game_window(&xconn, &cfg.game_window_title)
                    .ok()
                    .flatten();
                if has_lines {
                    dashboard.send(DashboardCommand::ClientLogLines {
                        lines: new_lines.clone(),
                        anchor: gw,
                    });
                }
                if need_trade {
                    trade_overlay.send(TradeOverlayCommand::LogLines {
                        lines: new_lines,
                        anchor: gw,
                    });
                }
                if need_hud {
                    last_hud_sync = Instant::now();
                    dashboard.send(DashboardCommand::UpdateLiveCharacter {
                        char_name: tracker.last_character_name(),
                        level: lvl,
                        area_level: alvl,
                        zone,
                        league: None,
                        anchor: gw,
                    });
                }
                dashboard.send(DashboardCommand::SyncClientLogTelemetry {
                    is_afk: tracker.is_afk(),
                    boss_arena: tracker.last_boss_arena().map(str::to_string),
                    log_oversize_hint: tracker.client_log_oversize_hint(),
                });
            }
        }

        // Optional Wealth Stack Scanner (`Ctrl+C` over stash stacks while enabled):
        if wealth_stack_scan_enabled
            && last_stack_scan_poll.elapsed() >= Duration::from_millis(680)
        {
            last_stack_scan_poll = Instant::now();
            if let Some(clip_txt) = clipboard.read_text() {
                if clip_txt != last_scanned_clip {
                    last_scanned_clip = clip_txt.clone();
                    if is_poe_clipboard_item(&clip_txt) {
                        dashboard.send(DashboardCommand::ScanCopiedStack(clip_txt));
                    }
                }
            }
        }

        // Periodic 220ms check ONLY while a hover-item overlay card is visible:
        // Hide only when the user actually moves off / changes the highlighted item in PoE2 (never on unfocus!).
        if let Some(ref mut watch) = active_watch {
            let mut should_hide = false;
            let game_is_focused = match find_game_window(&xconn, &cfg.game_window_title)
            {
                Ok(Some(gw)) => {
                    watch.win = gw;
                    gw.focused
                }
                _ => false,
            };
            if game_is_focused {
                if let Some(ref baseline) = watch.baseline {
                    match capture_subrect_text_mask(&xconn, &watch.win, baseline) {
                        Ok(cur) => {
                            let diff = text_mask_diff_ratio(baseline, &cur);
                            if diff >= 0.48 {
                                should_hide = true;
                            } else if diff >= 0.24 {
                                watch.consecutive_diff += 1;
                                if watch.consecutive_diff >= 2 {
                                    should_hide = true;
                                }
                            } else {
                                watch.consecutive_diff = 0;
                            }
                        }
                        Err(_) => {
                            should_hide = true;
                        }
                    }
                } else if let Some((ox, oy)) = watch.cursor_origin {
                    // Cursor-based dismiss when tooltip was hovered without a detected dark box.
                    match query_pointer_in_window(&xconn, &watch.win) {
                        Some((cx, cy)) => {
                            let dx = cx - ox;
                            let dy = cy - oy;
                            if dx * dx + dy * dy > 110 * 110 {
                                should_hide = true;
                            }
                        }
                        None => {
                            should_hide = true;
                        }
                    }
                }
            }
            if should_hide {
                overlay.send(OverlayCommand::Hide);
                active_watch = None;
            }
        }
    }

    stop.store(true, Ordering::Relaxed);
    trade_overlay.shutdown();
    dashboard.shutdown();
    clipboard.shutdown();
    overlay.shutdown();
    Ok(())
}

type CaptureOcrOutcome = (
    Option<Rect>,
    Option<TooltipTextMask>,
    Option<(i32, i32)>,
    Result<Option<CapturedItemText>>,
);

fn capture_and_ocr_with_early_status(
    conn: &DisplayConn,
    cfg: &AppConfig,
    game_win: Option<GameWindowInfo>,
    overlay: &OverlayHandle,
    clipboard: &ClipboardHandle,
    is_save: bool,
) -> CaptureOcrOutcome {
    let mode = cfg.capture_mode.as_str();
    let send_analyzing = |rect: Option<Rect>| {
        overlay.send(OverlayCommand::ShowStatus {
            title: if is_save {
                "Saving equipped item...".to_string()
            } else {
                "Analyzing item...".to_string()
            },
            subtitle: "Reading exact item data & character build state".to_string(),
            anchor: game_win,
            tooltip_rect: rect,
            ttl: Some(Duration::from_secs(12)),
        });
    };

    // Grab the PoE2 window frame + tooltip bounding boxes first (~18ms) so we know EXACTLY where
    // the item tooltip sits (for beside-item anchoring + item-change watching + zero-cost OCR
    // fallback if needed!) BEFORE showing our own overlay window.
    let mut frame_and_crops: Option<(capture::RgbFrame, Vec<capture::TooltipCrop>)> = None;
    let mut initial_rect: Option<Rect> = None;
    let mut cursor_pos: Option<(i32, i32)> = None;

    if let Some(win) = game_win {
        cursor_pos = query_pointer_in_window(conn, &win);
        if let Ok(frame) = capture_window_rgb(conn, &win) {
            let crops = detect_tooltips(&frame);
            initial_rect = union_tooltip_rect(&crops);
            frame_and_crops = Some((frame, crops));
        }
    }

    let anchor_rect = initial_rect.or_else(|| {
        cursor_pos.map(|(cx, cy)| Rect {
            x: (cx.max(0) as u32).saturating_sub(10),
            y: (cy.max(0) as u32).saturating_sub(10),
            w: 20,
            h: 20,
        })
    });

    // Pop up "Analyzing item..." immediately right beside the item!
    send_analyzing(anchor_rect);

    // 1) EXILED EXCHANGE 2 EXACT ZERO-MEMORY CLIPBOARD PATH (default in "ee2-clipboard" / "auto" / "clipboard")
    if mode != "ocr" {
        match clipboard.copy_poe2_item(cfg.clipboard_timeout_ms, cfg.restore_clipboard) {
            Ok(Some(copy_res)) => {
                // 100.0% EXACT item text straight from PoE2's game engine!
                let parsed_cand = parse_poe2_item(&copy_res.text, None);
                let is_unidentified = !parsed_cand.identified;

                // If PoE2 ALSO shows an on-screen `EQUIPPED` comparison tooltip (e.g. Vendor or R3 Compare),
                // capture it from the frame we ALREADY took so side-by-side comparison works immediately
                // even before the user manually saves that worn slot!
                let mut comparison_text: Option<String> = None;
                let mut comparison_rarity_hint: Option<String> = None;
                let mut comparison_is_equipped = false;
                if !is_save
                    && parsed_cand.category == ItemCategory::Equipment
                    && parsed_cand.identified
                    && !parsed_cand.is_equipped
                {
                    if let Some((ref frame, ref crops)) = frame_and_crops {
                        if let Some((eq_rar, eq_txt)) = find_equipped_tooltip_in_frame(frame, crops) {
                            comparison_rarity_hint = eq_rar.map(|s| s.to_string());
                            comparison_text = Some(eq_txt);
                            comparison_is_equipped = true;
                        }
                    }
                }

                let watch_mask = initial_rect.and_then(|r| {
                    frame_and_crops
                        .as_ref()
                        .map(|(frame, _)| extract_text_mask_from_frame(frame, r))
                });

                return (
                    anchor_rect,
                    watch_mask,
                    cursor_pos,
                    Ok(Some(CapturedItemText {
                        primary_text: copy_res.text,
                        comparison_text,
                        rarity_hint: None,
                        comparison_rarity_hint,
                        is_unidentified,
                        comparison_is_equipped,
                        source: "ee2-clipboard",
                        tooltip_boxes: frame_and_crops.as_ref().map(|(_, c)| c.len()).unwrap_or(1),
                        tooltip_rect: anchor_rect,
                        ocr_ms: copy_res.elapsed_ms,
                    })),
                );
            }
            Ok(None) => {
                if mode == "clipboard" {
                    return (anchor_rect, None, cursor_pos, Ok(None));
                }
                // Seamless fallback to tooltip OCR (e.g. pure controller screen where Ctrl+C didn't copy)!
            }
            Err(err) => {
                eprintln!("[clipboard] EE2 copy error (falling back to tooltip OCR): {err}");
                if mode == "clipboard" {
                    return (anchor_rect, None, cursor_pos, Err(err));
                }
            }
        }
    }

    // 2) AUTOMATIC TOOLTIP OCR FALLBACK (reuses the frame & crops already captured above!)
    let Some((frame, crops)) = frame_and_crops else {
        return (
            anchor_rect,
            None,
            cursor_pos,
            Err(anyhow!("Path of Exile 2 window is not visible")),
        );
    };

    match ocr_detected_crops(&frame, &crops, cfg.save_debug_captures) {
        Ok(Some(found)) => {
            let watch_rect = found.tooltip_rect.or(initial_rect);
            let mask = watch_rect.map(|r| extract_text_mask_from_frame(&frame, r));
            (anchor_rect, mask, cursor_pos, Ok(Some(found)))
        }
        Ok(None) => (anchor_rect, None, cursor_pos, Ok(None)),
        Err(e) => (anchor_rect, None, cursor_pos, Err(e)),
    }
}

/// Deterministic zero-memory parse + exact math comparison BEFORE optional AI evaluation.
fn parse_and_compare_deterministically(
    captured: &CapturedItemText,
    snap: &client_log::CharacterSnapshot,
    equipped_store: &build_profile::EquippedGearStore,
    profile: &build_profile::BuildProfile,
) -> (Option<ParsedPoe2Item>, ParsedPoe2Item, Option<ItemComparison>) {
    let candidate = parse_poe2_item(&captured.primary_text, captured.rarity_hint.as_deref());

    // Resolve the Equipped item in strict accuracy order (100% zero memory reading!):
    // 1) Saved exact-clipboard equipped item IF either no live on-screen EQUIPPED tooltip is open
    //    OR it represents the exact same item as the live on-screen EQUIPPED tooltip.
    // 2) Live on-screen EQUIPPED tooltip (e.g., Vendor + Character panel or R3 Compare).
    // 3) Saved equipped item in equipped_gear.json.
    // 4) None (shows item stats cleanly and invites user to press F10 or LB+Hold on worn gear).
    let live_eq_parsed: Option<ParsedPoe2Item> = if captured.comparison_is_equipped {
        captured
            .comparison_text
            .as_ref()
            .map(|eq_txt| parse_poe2_item(eq_txt, captured.comparison_rarity_hint.as_deref()))
    } else {
        None
    };

    let mut saved_eq_parsed: Option<ParsedPoe2Item> = None;
    if candidate.category == ItemCategory::Equipment {
        let char_key = snap.name.as_deref().unwrap_or("default");
        let norm_slot = normalize_slot_name(&candidate.slot);
        let saved = equipped_store
            .characters
            .get(char_key)
            .or_else(|| equipped_store.characters.get("default"))
            .and_then(|slots| slots.get(&norm_slot).or_else(|| slots.get(&candidate.slot)));
        if let Some(s) = saved {
            saved_eq_parsed = Some(parse_poe2_item(&s.raw_text, None));
        }
    }

    let parsed_equipped: Option<ParsedPoe2Item> = match (saved_eq_parsed, live_eq_parsed) {
        (Some(saved_p), Some(live_p)) => {
            let same_item = saved_p.from_clipboard
                && (saved_p
                    .base_type
                    .as_deref()
                    .map(|b| live_p.name.to_lowercase().contains(&b.to_lowercase()))
                    .unwrap_or(false)
                    || live_p
                        .name
                        .to_lowercase()
                        .contains(&saved_p.name.split(" — ").next().unwrap_or("").to_lowercase()));
            if same_item {
                Some(saved_p)
            } else {
                Some(live_p)
            }
        }
        (None, Some(live_p)) => Some(live_p),
        (Some(saved_p), None) => Some(saved_p),
        (None, None) => None,
    };

    let should_compare = candidate.category == ItemCategory::Equipment
        && candidate.identified
        && candidate.build_incompatibility_reason_for(profile).is_none()
        && !candidate.is_equipped;

    let rust_cmp = if should_compare {
        Some(build_deterministic_comparison(
            parsed_equipped.as_ref(),
            None,
            &candidate,
        ))
    } else {
        None
    };

    (parsed_equipped, candidate, rust_cmp)
}

/// Deterministic offline verdict when no optional AI API key is configured.
fn build_offline_verdict(
    cand: &ParsedPoe2Item,
    cmp: Option<ItemComparison>,
    profile: &build_profile::BuildProfile,
) -> ItemVerdict {
    if cand.category == ItemCategory::QuestItem {
        return ItemVerdict {
            item_category: "QUEST_ITEM".to_string(),
            verdict: "QUEST".to_string(),
            score: 0,
            slot: "Quest Item".to_string(),
            headline: cand.display_title(),
            reasons: vec![
                "Quest item detected — cannot be equipped or traded.".to_string(),
                "Check your campaign quest log or turn in at town.".to_string(),
            ],
            tip: "Press Ctrl+W for quick Wiki / PoE2DB links.".to_string(),
            comparison: None,
            inline_price: None,
            latency_ms: 0,
        };
    }

    if cand.category == ItemCategory::Equipment && !cand.identified {
        return ItemVerdict {
            item_category: "EQUIPMENT".to_string(),
            verdict: "IDENTIFY_FIRST".to_string(),
            score: 0,
            slot: cand.slot.clone(),
            headline: format!("Unidentified {} — identify first", cand.display_title()),
            reasons: vec![
                "Modifiers are hidden until identified.".to_string(),
                "Identify for free at The Hooded One in town or with a Scroll of Wisdom.".to_string(),
            ],
            tip: "Identify first, then press F9 / Hold Left Stick again to compare.".to_string(),
            comparison: None,
            inline_price: None,
            latency_ms: 0,
        };
    }

    if let Some(reason) = cand.build_incompatibility_reason_for(profile) {
        return ItemVerdict {
            item_category: "EQUIPMENT".to_string(),
            verdict: "NOT_FOR_BUILD".to_string(),
            score: 0,
            slot: cand.slot.clone(),
            headline: format!("Not for active build — {}", cand.display_title()),
            reasons: vec![reason],
            tip: "Salvage if socketed/quality, or disenchant Rare items for Regal Shards.".to_string(),
            comparison: None,
            inline_price: None,
            latency_ms: 0,
        };
    }

    if let Some(c) = cmp {
        let gains = c.diffs.iter().filter(|d| d.direction == "better").count();
        let losses = c.diffs.iter().filter(|d| d.direction == "worse").count();
        let (verdict, headline) = if gains > 0 && losses == 0 {
            ("UPGRADE", format!("{} — {} stat gain(s)", cand.display_title(), gains))
        } else if gains > 0 || losses > 0 {
            (
                "SIDEGRADE",
                format!("{} — {} gain(s), {} loss(es)", cand.display_title(), gains, losses),
            )
        } else {
            ("INFO", cand.display_title())
        };
        return ItemVerdict {
            item_category: "EQUIPMENT".to_string(),
            verdict: verdict.to_string(),
            score: 0,
            slot: cand.slot.clone(),
            headline,
            reasons: Vec::new(),
            tip: "Press F10 on worn gear to update baseline, or run `exalted-ui set-key` for optional AI build ratings.".to_string(),
            comparison: Some(c),
            inline_price: None,
            latency_ms: 0,
        };
    }

    let mut reasons = cand.display_lines.iter().take(4).cloned().collect::<Vec<_>>();
    if reasons.is_empty() {
        reasons.push("Parsed item successfully via zero-memory capture.".to_string());
    }
    ItemVerdict {
        item_category: cand.category.as_str().to_string(),
        verdict: "INFO".to_string(),
        score: 0,
        slot: cand.slot.clone(),
        headline: cand.display_title(),
        reasons,
        tip: "Press Ctrl+D for live PoE2 Trade2 price check or Ctrl+W for Info & Waystone danger check.".to_string(),
        comparison: None,
        inline_price: None,
        latency_ms: 0,
    }
}

fn attach_smart_inline_price_to_verdict(
    verdict: &mut ItemVerdict,
    parsed_cand: &ParsedPoe2Item,
) {
    let wcfg = load_widgets_config();
    if wcfg.show_inline_item_prices && parsed_cand.identified {
        let eco = crate::trade::load_cached_economy_snapshot();
        verdict.inline_price = crate::trade::smart_inline_price_for_parsed_item(
            parsed_cand,
            None,
            eco.as_ref(),
            &wcfg.core_currency,
        );
    } else {
        verdict.inline_price = None;
    }
}

fn auto_learn_equipped_from_capture(
    snap: &client_log::CharacterSnapshot,
    captured: &CapturedItemText,
) {
    // ONLY save clean, isolated captures (NEVER save noisy merged fallback text!).
    if captured.source != "tooltip-ocr" && captured.source != "ee2-clipboard" {
        return;
    }
    let char_name = snap.name.as_deref().unwrap_or("default");
    let existing_store = load_equipped_store();
    let should_skip_overwrite = |slot: &str, new_text: &str| -> bool {
        // NEVER overwrite a 100%-exact clipboard-saved equipped item with a lower-accuracy OCR capture!
        if is_poe_clipboard_item(new_text) {
            return false;
        }
        let norm_slot = normalize_slot_name(slot);
        existing_store
            .characters
            .get(char_name)
            .and_then(|slots| slots.get(&norm_slot).or_else(|| slots.get(slot)))
            .map(|existing| is_poe_clipboard_item(&existing.raw_text))
            .unwrap_or(false)
    };

    if captured.comparison_is_equipped {
        if let Some(ref eq_txt) = captured.comparison_text {
            let slot = infer_slot_from_text(eq_txt);
            if slot != "Unknown" && !should_skip_overwrite(&slot, eq_txt) {
                let _ = save_equipped_item(char_name, &slot, eq_txt);
            }
        }
    } else if captured.comparison_text.is_none()
        && crate::ocr::has_equipped_tag(&captured.primary_text)
    {
        let slot = infer_slot_from_text(&captured.primary_text);
        if slot != "Unknown" && !should_skip_overwrite(&slot, &captured.primary_text) {
            let _ = save_equipped_item(char_name, &slot, &captured.primary_text);
        }
    }
}

fn format_footer(
    snap: &client_log::CharacterSnapshot,
    profile: &build_profile::BuildProfile,
    total_ms: u64,
    source: &str,
) -> String {
    let lvl = snap
        .level
        .map(|l| format!("Lv {l}"))
        .unwrap_or_else(|| "Lv ?".to_string());
    let cls = snap
        .class_name
        .as_deref()
        .unwrap_or(profile.class.as_str());
    let zone = snap
        .zone
        .as_deref()
        .map(|z| format!(" · {z}"))
        .unwrap_or_default();
    format!(
        "{lvl} {cls}{zone} · {} · Client.txt/{source} · {total_ms}ms · [Change item / B hide]",
        profile.ascendancy
    )
}

#[cfg(target_os = "windows")]
type SingleInstanceGuard = crate::win32_overlay::Win32SingleInstance;

#[cfg(target_os = "windows")]
fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    crate::win32_overlay::Win32SingleInstance::acquire("Local\\Exalted-UI-SingleInstance-v1", true)
}

#[cfg(target_os = "linux")]
struct SingleInstanceGuard {
    _file: std::fs::File,
}

#[cfg(target_os = "linux")]
fn acquire_linux_lock_file(path: &std::path::Path, wake_existing: bool) -> Option<SingleInstanceGuard> {
    use std::io::Write;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;

    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let max_attempts = if std::env::var_os("EXALTED_UI_RESTARTING").is_some() {
        30
    } else {
        1
    };
    for attempt in 0..max_attempts {
        let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .mode(0o600)
            .open(path)
        else {
            return None;
        };
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc == 0 {
            let _ = file.set_len(0);
            let _ = writeln!(file, "{}", std::process::id());
            return Some(SingleInstanceGuard { _file: file });
        }
        if attempt + 1 < max_attempts {
            std::thread::sleep(Duration::from_millis(120));
            continue;
        }
        if wake_existing {
            wake_existing_linux_instance();
        }
        return None;
    }
    None
}

#[cfg(target_os = "linux")]
fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    let lock_path = dirs::runtime_dir()
        .or_else(dirs::cache_dir)
        .map(|d| d.join("exalted-ui.lock"))
        .unwrap_or_else(|| {
            let uid = unsafe { libc::geteuid() };
            std::path::PathBuf::from(format!("/tmp/exalted-ui-{uid}.lock"))
        });
    acquire_linux_lock_file(&lock_path, true)
}

#[cfg(target_os = "linux")]
fn wake_existing_linux_instance() {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{
        AtomEnum, ClientMessageData, ClientMessageEvent, ConnectionExt, EventMask,
        CLIENT_MESSAGE_EVENT,
    };
    use x11rb::rust_connection::RustConnection;

    let Ok((conn, screen_num)) = RustConnection::connect(None) else {
        return;
    };
    let root = conn.setup().roots[screen_num].root;
    let inst_atom = conn
        .intern_atom(false, b"_EXALTED_UI_INSTANCE")
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.atom)
        .unwrap_or(0);
    let wake_atom = conn
        .intern_atom(false, b"_EXALTED_UI_ACTIVATE")
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.atom)
        .unwrap_or(0);
    if inst_atom == 0 || wake_atom == 0 {
        return;
    }
    let existing_win = conn
        .get_property(false, root, inst_atom, AtomEnum::WINDOW, 0, 1)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().and_then(|mut it| it.next()))
        .unwrap_or(0);
    if existing_win != 0 {
        let ev = ClientMessageEvent {
            response_type: CLIENT_MESSAGE_EVENT,
            format: 32,
            sequence: 0,
            window: existing_win,
            type_: wake_atom,
            data: ClientMessageData::from([1u32, 0, 0, 0, 0]),
        };
        let _ = conn.send_event(false, existing_win, EventMask::NO_EVENT, ev);
        let _ = conn.flush();
    }
}

#[cfg(test)]
mod single_instance_tests {
    #[cfg(target_os = "linux")]
    use super::acquire_linux_lock_file;

    #[test]
    fn single_instance_lock_blocks_second_holder_and_releases_on_drop() {
        let nonce = std::process::id();
        #[cfg(target_os = "linux")]
        {
            let lock_path = std::env::temp_dir().join(format!("exalted-ui-test-{nonce}.lock"));
            let g1 = acquire_linux_lock_file(&lock_path, false);
            assert!(g1.is_some(), "first lock acquisition must succeed");
            let g2 = acquire_linux_lock_file(&lock_path, false);
            assert!(g2.is_none(), "second lock acquisition must be rejected while first is active");
            drop(g1);
            let g3 = acquire_linux_lock_file(&lock_path, false);
            assert!(g3.is_some(), "lock acquisition must succeed again after first guard drops");
            drop(g3);
            let _ = std::fs::remove_file(&lock_path);
        }
        #[cfg(target_os = "windows")]
        {
            let name = format!("Local\\Exalted-UI-TestLock-{nonce}");
            let g1 = crate::win32_overlay::Win32SingleInstance::acquire(&name, false);
            assert!(g1.is_some(), "first mutex acquisition must succeed");
            let g2 = crate::win32_overlay::Win32SingleInstance::acquire(&name, false);
            assert!(g2.is_none(), "second mutex acquisition must be rejected while first is active");
            drop(g1);
            let g3 = crate::win32_overlay::Win32SingleInstance::acquire(&name, false);
            assert!(g3.is_some(), "mutex acquisition must succeed again after first guard drops");
        }
    }
}
