use anyhow::{anyhow, Context, Result};
use cairo::{Context as CairoCtx, Format, ImageSurface};
use pango::WrapMode;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Cursor;
#[cfg(target_os = "linux")]
use std::os::fd::AsRawFd;
use std::sync::mpsc;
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
    AtomEnum, ClientMessageData, ClientMessageEvent, ColormapAlloc, ConfigureWindowAux,
    ConnectionExt, CreateGCAux, CreateWindowAux, EventMask, ImageFormat, InputFocus, PropMode,
    Rectangle, StackMode, UnmapNotifyEvent, VisualClass, Visualid, Window, WindowClass,
    CLIENT_MESSAGE_EVENT, UNMAP_NOTIFY_EVENT,
};
#[cfg(target_os = "linux")]
use x11rb::protocol::Event;
#[cfg(target_os = "linux")]
use x11rb::rust_connection::RustConnection;
#[cfg(target_os = "linux")]
use x11rb::wrapper::ConnectionExt as _;
#[cfg(target_os = "linux")]
use x11rb::CURRENT_TIME;

use crate::actions::{
    apply_staged_update_and_restart, check_for_github_update, craft_of_exile_url, filterblade_url,
    github_bug_report_url, github_feature_request_url, install_github_update, open_path_in_system,
    open_url, poe2_wiki_url, poe2db_item_url, poe2db_url, stage_github_update_in_background,
    StagedUpdate, UpdateReleaseInfo, APP_VERSION, CANARYBUILDS_ORG_URL, GITHUB_RELEASES_URL,
};
use crate::build_profile::{load_equipped_store, EquippedGearStore};
#[cfg(target_os = "linux")]
use crate::capture::find_game_window_x11;
#[cfg(target_os = "windows")]
use crate::capture::find_game_window_win32;
use crate::capture::GameWindowInfo;
use crate::client_log::normalize_slot_name;
use crate::item_editor::{search_augments, AugmentKind};
use crate::map_check::{analyze_waystone, build_safe_waystone_regex, WaystoneReport};
use crate::parser::{build_deterministic_comparison, ItemCategory, ParsedPoe2Item, StatId};
use crate::runs::{
    format_duration_live, format_duration_mmss, format_ex_value, load_run_store,
    lookup_preset_ex_value, parse_estimate_label_to_ex, ActiveDungeonRun, CompletedDungeonRun,
    DropKind, DungeonCategory, DungeonRunTracker, RankingSort, RunStatus, QUICK_DROP_PRESETS,
};
use crate::theme::{
    draw_brand_mark, draw_card_surface, draw_divider, draw_filter_label_cell, draw_header_band,
    draw_item_banner, draw_section_header, draw_segmented_active, draw_segmented_track,
    draw_status_dot, draw_window_frame, rounded_rect, ButtonTone, Rgb, ThemePalette,
};
use crate::trade::{
    base_icon_cache_key, cache_item_icon_alias, fetch_and_cache_item_icon, icon_cache_key,
    listing_icon_cache_key, load_cached_item_icon, pick_best_icon_url, search_stat_index,
    CorruptedFilter, EconomyDatabase, FilterPreset, MarketCategory, MarketRarityFilter,
    MarketSearchQuery, MarketSort, MarketStatEntry, MarketStatusFilter, PriceCheckState,
    PriceEstimate, TradeClient, TradeListing, TradeSearchResult,
};
use crate::widgets::{
    calc_xp_penalty, load_cheat_sheet_images, load_notes_from_drive, load_widgets_config,
    notes_display_path, save_notes_to_drive, save_widgets_config, CheatSheetImage, CustomHotkeys,
    HotkeyAction, HudBarButtonKind, HudBarButtons, HudBarPreset, HudOrientation,
    InfoDbHistoryEntry, ItemHistoryEntry, KeyBinding, SavedMarketSearch, WidgetsConfig,
    POE2_ACT_REWARDS,
};
use crate::wiki_db::{
    InfoDbFilter, SourceCategory, WikiDbClient, WikiDbEntry, WikiDbSearchResult,
};

thread_local! {
    static FONT_CACHE: RefCell<HashMap<String, pango::FontDescription>> = RefCell::new(HashMap::new());
    static ACTIVE_PALETTE: Cell<ThemePalette> = const { Cell::new(ThemePalette::dark()) };
    static ACTIVE_ANIM_TICK: Cell<u32> = const { Cell::new(0) };
}

fn active_palette() -> ThemePalette {
    ACTIVE_PALETTE.with(|p| p.get())
}

fn active_anim_tick() -> u32 {
    ACTIVE_ANIM_TICK.with(|t| t.get())
}

fn cached_font_desc(font: &str) -> pango::FontDescription {
    FONT_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if let Some(fd) = map.get(font) {
            return fd.clone();
        }
        // Clean modern sans-serif typography everywhere (never serif Georgia).
        let normalized = if font.contains("Georgia") {
            font.replace("Georgia", "Cantarell")
        } else {
            font.to_string()
        };
        #[cfg(target_os = "windows")]
        let normalized = normalized
            .replace("Cantarell", "Segoe UI")
            .replace("JetBrains Mono", "Consolas");
        let fd = pango::FontDescription::from_string(&normalized);
        map.insert(font.to_string(), fd.clone());
        fd
    })
}

#[cfg(target_os = "linux")]
type WakeTarget = i32;
#[cfg(target_os = "windows")]
type WakeTarget = u32;

fn notify_fd(target: WakeTarget) {
    #[cfg(target_os = "linux")]
    {
        let b: u8 = 1;
        unsafe {
            let _ = libc::write(target, &b as *const u8 as *const libc::c_void, 1);
        }
    }
    #[cfg(target_os = "windows")]
    {
        crate::win32_overlay::wake_thread(target);
    }
}

enum TradeWorkReq {
    Warmup {
        league: String,
        force: bool,
    },
    SearchTrade {
        request_id: u64,
        state: Box<PriceCheckState>,
    },
    LoadMorePrice {
        request_id: u64,
        prev: Box<TradeSearchResult>,
        core_currency: String,
        div_to_ex: f64,
        div_to_chaos: f64,
    },
    SearchMarket {
        request_id: u64,
        query: Box<MarketSearchQuery>,
    },
    LoadMoreMarket {
        request_id: u64,
        prev: Box<TradeSearchResult>,
        core_currency: String,
        div_to_ex: f64,
        div_to_chaos: f64,
    },
    FetchExactItemIcon {
        cache_key: String,
        league: String,
        item: Box<ParsedPoe2Item>,
    },
    SearchWikiDb {
        request_id: u64,
        query: String,
        filter: InfoDbFilter,
    },
    FetchWikiNotes {
        page_name: String,
        item_class: String,
        needs_granted_skills: bool,
        skill_name: Option<String>,
        skill_id: Option<String>,
    },
    CheckForUpdates,
    StageUpdateBg(Box<UpdateReleaseInfo>),
    ApplyStagedUpdate(Box<StagedUpdate>),
    InstallUpdate(Box<UpdateReleaseInfo>),
    Shutdown,
}

enum IconWorkReq {
    Fetch {
        cache_key: String,
        alias_key: Option<String>,
        url: String,
    },
    Shutdown,
}

enum TradeWorkResp {
    EconomySynced {
        leagues: Vec<String>,
        economy: Option<EconomyDatabase>,
        stat_index: HashMap<String, String>,
        static_icons: HashMap<String, String>,
        announce: bool,
    },
    TradeSearchDone {
        request_id: u64,
        result: Result<TradeSearchResult, String>,
    },
    MarketSearchDone {
        request_id: u64,
        result: Result<TradeSearchResult, String>,
    },
    WikiDbSearchDone {
        request_id: u64,
        result: Result<WikiDbSearchResult, String>,
    },
    WikiNotesReady {
        page_name: String,
        notes: Option<String>,
        granted_sources: Vec<String>,
        equipment_props: Vec<String>,
        granted_skills: Vec<crate::wiki_db::GrantedSkillInfo>,
    },
    ItemIconDone {
        cache_key: String,
        alias_key: Option<String>,
        png_bytes: Option<Vec<u8>>,
    },
    UpdateCheckDone(Result<Option<UpdateReleaseInfo>, String>),
    UpdateStagedDone(Result<StagedUpdate, String>),
    UpdateInstallDone(Result<String, String>),
}

const ICON_WORKER_THREADS: usize = 4;
const MAX_ICON_SURFACES: usize = 256;
const EMBEDDED_CHANGELOG: &str = include_str!("../assets/user-changelog.md");

/// Routes requests across dedicated worker threads so slow startup warmups, poe2wiki lookups,
/// or 9 MB background auto-update downloads NEVER block interactive Price Checks or Market searches!
struct TradeWorkRouter {
    trade_tx: mpsc::Sender<TradeWorkReq>,
    bg_tx: mpsc::Sender<TradeWorkReq>,
    updater_tx: mpsc::Sender<TradeWorkReq>,
}

impl TradeWorkRouter {
    fn send(&self, req: TradeWorkReq) -> std::result::Result<(), ()> {
        match req {
            TradeWorkReq::Shutdown => {
                let _ = self.trade_tx.send(TradeWorkReq::Shutdown);
                let _ = self.bg_tx.send(TradeWorkReq::Shutdown);
                let _ = self.updater_tx.send(TradeWorkReq::Shutdown);
                Ok(())
            }
            TradeWorkReq::SearchTrade { .. }
            | TradeWorkReq::LoadMorePrice { .. }
            | TradeWorkReq::SearchMarket { .. }
            | TradeWorkReq::LoadMoreMarket { .. } => self.trade_tx.send(req).map_err(|_| ()),
            TradeWorkReq::CheckForUpdates
            | TradeWorkReq::StageUpdateBg(_)
            | TradeWorkReq::ApplyStagedUpdate(_)
            | TradeWorkReq::InstallUpdate(_) => self.updater_tx.send(req).map_err(|_| ()),
            TradeWorkReq::Warmup { .. }
            | TradeWorkReq::FetchExactItemIcon { .. }
            | TradeWorkReq::SearchWikiDb { .. }
            | TradeWorkReq::FetchWikiNotes { .. } => self.bg_tx.send(req).map_err(|_| ()),
        }
    }
}

fn spawn_trade_worker(
    wake_write_fd: WakeTarget,
) -> (
    TradeWorkRouter,
    mpsc::Sender<IconWorkReq>,
    mpsc::Receiver<TradeWorkResp>,
    Vec<thread::JoinHandle<()>>,
) {
    let (trade_tx, trade_rx) = mpsc::channel::<TradeWorkReq>();
    let (bg_tx, bg_rx) = mpsc::channel::<TradeWorkReq>();
    let (updater_tx, updater_rx) = mpsc::channel::<TradeWorkReq>();
    let (icon_tx, icon_rx) = mpsc::channel::<IconWorkReq>();
    let (resp_tx, resp_rx) = mpsc::channel::<TradeWorkResp>();
    let mut joins = Vec::with_capacity(3 + ICON_WORKER_THREADS);

    // 1) Dedicated interactive Trade2 worker (Price Check + Live Market + Load More ONLY!)
    let trade_resp_tx = resp_tx.clone();
    let trade_join = thread::Builder::new()
        .name("exalted-ui-trade".to_string())
        .spawn(move || {
            let mut client = TradeClient::new();
            let mut pending: std::collections::VecDeque<TradeWorkReq> =
                std::collections::VecDeque::new();
            loop {
                let first = match pending.pop_front() {
                    Some(r) => r,
                    None => match trade_rx.recv() {
                        Ok(r) => r,
                        Err(_) => break,
                    },
                };
                // Coalesce queued rapid filter/search clicks so only the newest SearchTrade /
                // SearchMarket runs against PoE2 Trade2 (saves API quota & prevents 429 bans!).
                let mut req = first;
                if matches!(
                    req,
                    TradeWorkReq::SearchTrade { .. } | TradeWorkReq::SearchMarket { .. }
                ) {
                    while let Ok(next) = trade_rx.try_recv() {
                        match (&req, &next) {
                            (
                                TradeWorkReq::SearchTrade { .. },
                                TradeWorkReq::SearchTrade { .. },
                            )
                            | (
                                TradeWorkReq::SearchMarket { .. },
                                TradeWorkReq::SearchMarket { .. },
                            ) => {
                                req = next;
                            }
                            (_, TradeWorkReq::Shutdown) => {
                                req = next;
                                pending.clear();
                                break;
                            }
                            _ => {
                                pending.push_back(next);
                            }
                        }
                    }
                }
                match req {
                    TradeWorkReq::Shutdown => break,
                    TradeWorkReq::SearchTrade { request_id, state } => {
                        client.ensure_stat_index();
                        let mut query_state = *state;
                        query_state.hydrate_missing_stat_ids(&client.stat_index);
                        let res = client
                            .search_trade(&query_state)
                            .map_err(|e| format!("{e}"));
                        let _ = trade_resp_tx.send(TradeWorkResp::TradeSearchDone {
                            request_id,
                            result: res,
                        });
                        notify_fd(wake_write_fd);
                    }
                    TradeWorkReq::LoadMorePrice {
                        request_id,
                        prev,
                        core_currency,
                        div_to_ex,
                        div_to_chaos,
                    } => {
                        let res = client
                            .fetch_more_listings(&prev, &core_currency, div_to_ex, div_to_chaos)
                            .map_err(|e| format!("{e}"));
                        let _ = trade_resp_tx.send(TradeWorkResp::TradeSearchDone {
                            request_id,
                            result: res,
                        });
                        notify_fd(wake_write_fd);
                    }
                    TradeWorkReq::SearchMarket { request_id, query } => {
                        client.ensure_stat_index();
                        client.ensure_item_catalog();
                        let res = client
                            .search_market(&query)
                            .map_err(|e| format!("{e}"));
                        let _ = trade_resp_tx.send(TradeWorkResp::MarketSearchDone {
                            request_id,
                            result: res,
                        });
                        notify_fd(wake_write_fd);
                    }
                    TradeWorkReq::LoadMoreMarket {
                        request_id,
                        prev,
                        core_currency,
                        div_to_ex,
                        div_to_chaos,
                    } => {
                        let res = client
                            .fetch_more_listings(&prev, &core_currency, div_to_ex, div_to_chaos)
                            .map_err(|e| format!("{e}"));
                        let _ = trade_resp_tx.send(TradeWorkResp::MarketSearchDone {
                            request_id,
                            result: res,
                        });
                        notify_fd(wake_write_fd);
                    }
                    _ => {}
                }
            }
        })
        .expect("failed spawning exalted-ui trade worker");
    joins.push(trade_join);

    // 2) Dedicated background Warmup + Info DB + Exact Icon worker (never blocks Trade2 searches!)
    let bg_resp_tx = resp_tx.clone();
    let bg_join = thread::Builder::new()
        .name("exalted-ui-bg".to_string())
        .spawn(move || {
            let mut client = TradeClient::new();
            let mut wiki_db = WikiDbClient::new();
            while let Ok(req) = bg_rx.recv() {
                match req {
                    TradeWorkReq::Shutdown => break,
                    TradeWorkReq::Warmup { league, force } => {
                        // Fetch economy (separate host) in parallel with ONE polite sequential
                        // PoE2 Trade2 metadata pass so startup never fires a 4-way burst at GGG!
                        let need_leagues = force || client.economy.is_none();
                        let need_stats = client.stat_index.is_empty();
                        let need_static = client.static_icons.is_empty();
                        let need_cat = !client.item_catalog.is_fresh();
                        let league_clone = league.clone();

                        let (res_eco, (res_lg, res_st, res_ic, res_cat)) =
                            std::thread::scope(|s| {
                                let h_eco = s.spawn(|| {
                                    let mut c = TradeClient::new();
                                    let _ = c.ensure_economy(&league_clone, force);
                                    c.economy
                                });
                                let h_ggg = s.spawn(|| {
                                    let mut c = TradeClient::new();
                                    let lg = if need_leagues {
                                        let _ = c.refresh_leagues();
                                        Some(c.leagues.clone())
                                    } else {
                                        None
                                    };
                                    let st = if need_stats {
                                        c.ensure_stat_index();
                                        Some(c.stat_index.clone())
                                    } else {
                                        None
                                    };
                                    let ic = if need_static {
                                        c.ensure_static_icons();
                                        Some(c.static_icons.clone())
                                    } else {
                                        None
                                    };
                                    let cat = if need_cat {
                                        c.ensure_item_catalog();
                                        Some(c.item_catalog.clone())
                                    } else {
                                        None
                                    };
                                    (lg, st, ic, cat)
                                });
                                (
                                    h_eco.join().ok().flatten(),
                                    h_ggg.join().ok().unwrap_or((None, None, None, None)),
                                )
                            });

                        if let Some(lg) = res_lg {
                            if !lg.is_empty() {
                                client.leagues = lg;
                            }
                        }
                        if let Some(eco) = res_eco {
                            client.economy = Some(eco);
                        }
                        if let Some(st) = res_st {
                            if !st.is_empty() {
                                client.stat_index = st;
                            }
                        }
                        if let Some(ic) = res_ic {
                            if !ic.is_empty() {
                                client.static_icons = ic;
                            }
                        }
                        if let Some(cat) = res_cat {
                            if !cat.bases_lower.is_empty() {
                                client.item_catalog = cat;
                            }
                        }

                        let _ = bg_resp_tx.send(TradeWorkResp::EconomySynced {
                            leagues: client.leagues.clone(),
                            economy: client.economy.clone(),
                            stat_index: client.stat_index.clone(),
                            static_icons: client.static_icons.clone(),
                            announce: force,
                        });
                        notify_fd(wake_write_fd);
                    }
                    TradeWorkReq::FetchExactItemIcon {
                        cache_key,
                        league,
                        item,
                    } => {
                        let png_bytes =
                            client.fetch_exact_item_icon_bytes(&league, &cache_key, &item);
                        let _ = bg_resp_tx.send(TradeWorkResp::ItemIconDone {
                            cache_key,
                            alias_key: None,
                            png_bytes,
                        });
                        notify_fd(wake_write_fd);
                    }
                    TradeWorkReq::SearchWikiDb {
                        request_id,
                        query,
                        filter,
                    } => {
                        let res = wiki_db
                            .search(&query, filter)
                            .map_err(|e| format!("{e}"));
                        let _ = bg_resp_tx.send(TradeWorkResp::WikiDbSearchDone {
                            request_id,
                            result: res,
                        });
                        notify_fd(wake_write_fd);
                    }
                    TradeWorkReq::FetchWikiNotes {
                        page_name,
                        item_class,
                        needs_granted_skills,
                        skill_name,
                        skill_id,
                    } => {
                        let notes = wiki_db.fetch_page_notes(&page_name);
                        let granted_sources = if let Some(ref sname) = skill_name {
                            wiki_db.fetch_skill_sources(sname, skill_id.as_deref())
                        } else {
                            Vec::new()
                        };
                        let equip = if skill_name.is_none() {
                            wiki_db.fetch_equipment_detail_props(
                                &page_name,
                                &item_class,
                                needs_granted_skills,
                            )
                        } else {
                            crate::wiki_db::EquipmentDetailProps::default()
                        };
                        let _ = bg_resp_tx.send(TradeWorkResp::WikiNotesReady {
                            page_name,
                            notes,
                            granted_sources,
                            equipment_props: equip.equipment_props,
                            granted_skills: equip.granted_skills,
                        });
                        notify_fd(wake_write_fd);
                    }
                    _ => {}
                }
            }
        })
        .expect("failed spawning exalted-ui background worker");
    joins.push(bg_join);

    // 3) Dedicated GitHub Updater worker (downloading a 9 MB installer NEVER blocks searches or wiki!)
    let up_resp_tx = resp_tx.clone();
    let up_join = thread::Builder::new()
        .name("exalted-ui-updater".to_string())
        .spawn(move || {
            while let Ok(req) = updater_rx.recv() {
                match req {
                    TradeWorkReq::Shutdown => break,
                    TradeWorkReq::CheckForUpdates => {
                        let res = check_for_github_update();
                        let _ = up_resp_tx.send(TradeWorkResp::UpdateCheckDone(res));
                        notify_fd(wake_write_fd);
                    }
                    TradeWorkReq::StageUpdateBg(info) => {
                        let res = stage_github_update_in_background(&info);
                        let _ = up_resp_tx.send(TradeWorkResp::UpdateStagedDone(res));
                        notify_fd(wake_write_fd);
                    }
                    TradeWorkReq::ApplyStagedUpdate(staged) => {
                        let res = apply_staged_update_and_restart(&staged);
                        let _ = up_resp_tx.send(TradeWorkResp::UpdateInstallDone(res));
                        notify_fd(wake_write_fd);
                    }
                    TradeWorkReq::InstallUpdate(info) => {
                        let res = install_github_update(&info);
                        let _ = up_resp_tx.send(TradeWorkResp::UpdateInstallDone(res));
                        notify_fd(wake_write_fd);
                    }
                    _ => {}
                }
            }
        })
        .expect("failed spawning exalted-ui updater worker");
    joins.push(up_join);

    // 4) Parallel icon fetcher pool (separate from trade searches so CDN icons load fast & never stall queries).
    let shared_icon_rx = std::sync::Arc::new(std::sync::Mutex::new(icon_rx));
    for idx in 0..ICON_WORKER_THREADS {
        let rx_clone = std::sync::Arc::clone(&shared_icon_rx);
        let tx_clone = resp_tx.clone();
        let j = thread::Builder::new()
            .name(format!("exalted-ui-icon-{idx}"))
            .spawn(move || loop {
                let req = {
                    let Ok(guard) = rx_clone.lock() else {
                        break;
                    };
                    guard.recv().ok()
                };
                match req {
                    Some(IconWorkReq::Fetch {
                        cache_key,
                        alias_key,
                        url,
                    }) => {
                        let png_bytes = fetch_and_cache_item_icon(&cache_key, &url);
                        if let (Some(ref alias), Some(ref bytes)) = (&alias_key, &png_bytes) {
                            cache_item_icon_alias(alias, bytes);
                        }
                        let _ = tx_clone.send(TradeWorkResp::ItemIconDone {
                            cache_key,
                            alias_key,
                            png_bytes,
                        });
                        notify_fd(wake_write_fd);
                    }
                    Some(IconWorkReq::Shutdown) | None => break,
                }
            })
            .expect("failed spawning exalted-ui icon worker");
        joins.push(j);
    }

    (
        TradeWorkRouter {
            trade_tx,
            bg_tx,
            updater_tx,
        },
        icon_tx,
        resp_rx,
        joins,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DashboardTab {
    PriceCheck,
    ItemInfo,
    ItemSearch,
    #[allow(dead_code)]
    StashHelper,
    XpAndTimer,
    CampaignNotes,
    Settings,
}

impl DashboardTab {
    const ALL: &'static [(DashboardTab, &'static str)] = &[
        (DashboardTab::PriceCheck, "Price"),
        (DashboardTab::ItemInfo, "Info"),
        (DashboardTab::ItemSearch, "Market"),
        (DashboardTab::XpAndTimer, "Runs"),
        (DashboardTab::CampaignNotes, "Campaign & Notes"),
        (DashboardTab::Settings, "Settings"),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuideSubTab {
    CampaignRewards,
    MyNotes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSubTab {
    General,
    TopBar,
    About,
}

#[derive(Debug, Clone)]
pub enum UpdateCheckStatus {
    Idle,
    Checking,
    UpToDate(UpdateReleaseInfo),
    UpdateAvailable(UpdateReleaseInfo),
    NoPublishedRelease,
    DownloadingBg(String),
    ReadyToRestart(StagedUpdate),
    Installing(String),
    Installed(String),
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchSubTab {
    Filters,
    Results,
    History,
    Catalog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InfoSubTab {
    Search,
    Results,
    History,
    Inspect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunsSubTab {
    Live,
    Rankings,
    History,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarketNumericField {
    MaxPrice,
    MinDps,
    MinArmour,
    MinEvasion,
    MinEs,
    MinIlvl,
    MaxReqLevel,
}

#[derive(Debug, Clone)]
pub enum DashboardEffect {
    RunStashSearch(String),
    WhisperTradeSeller {
        whisper: String,
        seller: String,
        item_name: String,
        price: String,
        online: bool,
        afk: bool,
    },
    CopyText(String),
    RequestClipboardPaste,
    StashScrollToggle(bool),
    TradeWhisperToggle(bool),
    ThemeModeChanged(bool),
    HotkeysChanged(Box<CustomHotkeys>),
    HotkeyRecording(bool),
    ExitApp,
    FocusGameWindow,
}

pub enum DashboardCommand {
    ToggleInteractive {
        anchor: Option<GameWindowInfo>,
    },
    OpenTab {
        tab: DashboardTab,
        anchor: Option<GameWindowInfo>,
    },
    ShowPriceCheck {
        raw_text: String,
        item: ParsedPoe2Item,
        anchor: Option<GameWindowInfo>,
    },
    ShowItemOrWaystone {
        raw_text: String,
        item: ParsedPoe2Item,
        anchor: Option<GameWindowInfo>,
    },
    UpdateLiveCharacter {
        char_name: Option<String>,
        level: Option<u32>,
        area_level: Option<u32>,
        zone: Option<String>,
        league: Option<String>,
        anchor: Option<GameWindowInfo>,
    },
    ClientLogLines {
        lines: Vec<String>,
        anchor: Option<GameWindowInfo>,
    },
    ToggleStopwatch,
    ResetStopwatch,
    PasteText(String),
    Shutdown,
}

pub struct DashboardHandle {
    tx: mpsc::Sender<DashboardCommand>,
    wake_target: WakeTarget,
    join: Option<thread::JoinHandle<()>>,
}

impl DashboardHandle {
    pub fn spawn(
        game_window_title: String,
        opacity: f64,
        effect_tx: mpsc::Sender<DashboardEffect>,
    ) -> Result<Self> {
        #[cfg(target_os = "linux")]
        {
            let mut pipe_fds = [0i32; 2];
            if unsafe { libc::pipe(pipe_fds.as_mut_ptr()) } != 0 {
                return Err(anyhow!("failed creating dashboard wakeup pipe"));
            }
            let wake_read_fd = pipe_fds[0];
            let wake_write_fd = pipe_fds[1];
            unsafe {
                let rf = libc::fcntl(wake_read_fd, libc::F_GETFL);
                libc::fcntl(wake_read_fd, libc::F_SETFL, rf | libc::O_NONBLOCK);
                let wf = libc::fcntl(wake_write_fd, libc::F_GETFL);
                libc::fcntl(wake_write_fd, libc::F_SETFL, wf | libc::O_NONBLOCK);
            }

            let (tx, rx) = mpsc::channel::<DashboardCommand>();
            let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();

            let join = thread::Builder::new()
                .name("exalted-ui-dashboard".to_string())
                .spawn(move || {
                    match DashboardRuntime::connect(
                        game_window_title,
                        opacity,
                        effect_tx,
                        wake_write_fd,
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
                .context("failed spawning dashboard overlay thread")?;

            ready_rx
                .recv_timeout(Duration::from_secs(3))
                .map_err(|_| anyhow!("dashboard overlay init timed out"))??;

            Ok(Self {
                tx,
                wake_target: wake_write_fd,
                join: Some(join),
            })
        }
        #[cfg(target_os = "windows")]
        {
            let (tx, rx) = mpsc::channel::<DashboardCommand>();
            let (ready_tx, ready_rx) = mpsc::channel::<Result<u32>>();
            let join = thread::Builder::new()
                .name("exalted-ui-win-dashboard".to_string())
                .spawn(move || {
                    let tid = crate::win32_overlay::current_thread_id();
                    match DashboardRuntime::connect(game_window_title, opacity, effect_tx, tid) {
                        Ok(mut rt) => {
                            let _ = ready_tx.send(Ok(tid));
                            rt.run_loop(rx);
                        }
                        Err(e) => {
                            let _ = ready_tx.send(Err(e));
                        }
                    }
                })
                .context("failed spawning Windows dashboard overlay thread")?;
            let tid = ready_rx
                .recv_timeout(Duration::from_secs(3))
                .map_err(|_| anyhow!("Windows dashboard overlay init timed out"))??;
            Ok(Self {
                tx,
                wake_target: tid,
                join: Some(join),
            })
        }
    }

    fn wake(&self) {
        notify_fd(self.wake_target);
    }

    pub fn send(&self, cmd: DashboardCommand) {
        let _ = self.tx.send(cmd);
        self.wake();
    }

    pub fn shutdown(mut self) {
        let _ = self.tx.send(DashboardCommand::Shutdown);
        self.wake();
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
        #[cfg(target_os = "linux")]
        unsafe {
            libc::close(self.wake_target);
        }
    }
}

#[derive(Debug, Clone)]
enum UiAction {
    CloseInteractive,
    MinimizeToTray,
    SetMinimizeToTray(bool),
    ToggleShowInTaskbarAlways,
    ExitApp,
    RestartToApplyUpdate,
    OpenFromFloatingTab(Option<DashboardTab>),
    ToggleHideFloatingBar,
    ToggleCollapsePinnedHud,
    HudOpacitySlider {
        origin: f64,
        span: f64,
        vertical: bool,
    },
    ToggleHudPreview,
    SelectTab(DashboardTab),
    // Price Check & History actions
    OpenPriceHistoryItem(usize),
    DeletePriceHistoryItem(usize),
    ClearPriceHistory,
    ClearActivePriceCheck,
    // Info & PoE2 Item Database actions
    SetInfoSubTab(InfoSubTab),
    FocusInfoDbSearch,
    ClearInfoDbSearch,
    SetInfoDbFilter(InfoDbFilter),
    ExecuteInfoDbSearch,
    QuickInfoDbSearch {
        query: String,
        filter: InfoDbFilter,
    },
    SelectInfoDbEntry(usize),
    RunInfoDbHistoryItem(usize),
    DeleteInfoDbHistoryItem(usize),
    ClearInfoDbHistory,
    OpenInfoHistoryItem(usize),
    DeleteInfoHistoryItem(usize),
    ClearInfoHistory,
    ClearActiveItemInfo,
    // Market History actions
    RunMarketHistoryItem(usize),
    SaveMarketHistoryItem(usize),
    DeleteMarketHistoryItem(usize),
    ClearMarketHistory,
    // Price Check actions
    ToggleStatFilter(usize),
    AdjustStatMin(usize, f64),
    TogglePriceStatPicker,
    FocusPriceStatSearch,
    AddCustomPriceStat {
        id: String,
        group: String,
        label: String,
    },
    QuickAddPriceStat(&'static str),
    RemovePriceStatFilter(usize),
    ApplyFilterPreset(FilterPreset),
    ToggleFilterIlvl,
    ToggleFilterDps,
    ToggleFilterSockets,
    CycleCorruptedFilter,
    CyclePriceCurrency,
    ToggleInstantBuyout,
    TogglePriceOnlineOnly,
    ToggleQ20,
    OpenSlotPicker,
    CancelSlotPicker,
    SetSlotCount(usize),
    OpenSlotAugmentPicker(usize),
    FocusSlotAugmentSearch,
    SelectSlotAugment {
        slot_idx: usize,
        aug: AugmentKind,
    },
    CloseSlotAugmentPicker,
    ExecuteTradeSearch,
    LoadMorePrice,
    InspectPriceListing(Option<usize>),
    OpenTradeUrl(String),
    CopyListingWhisper(String),
    WhisperSeller {
        whisper: String,
        seller: String,
        item_name: String,
        price: String,
        online: bool,
        afk: bool,
    },
    // Browser-free PoE2 Market Search Tab actions
    SetSearchSubTab(SearchSubTab),
    ToggleMarketAdvanced,
    ToggleCategoryPicker,
    PickMarketCategory(MarketCategory),
    PickItemAutocomplete(String),
    ExecuteMarketSearch,
    ResetMarketFilters,
    LoadMoreMarket,
    SelectMarketListing(usize),
    SetMarketRarity(MarketRarityFilter),
    CycleMarketRarity,
    CycleMarketBudgetCurrency,
    CycleMarketSockets,
    ToggleMarketMyLevel,
    CycleMarketStatus,
    ToggleMarketOnlineOnly,
    CycleMarketCorrupted,
    CycleMarketSort,
    FocusMarketNumeric(MarketNumericField),
    FocusStatFilterSearch,
    AddCustomMarketStat {
        id: String,
        group: String,
        label: String,
    },
    QuickAddPopularStat(&'static str),
    ToggleCustomMarketStat(usize),
    RemoveCustomMarketStat(usize),
    ClearCustomMarketStats,
    FocusCustomStatMin(usize),
    FocusCustomStatMax(usize),
    SaveMarketSearch,
    RunSavedMarketSearch(usize),
    DeleteSavedMarketSearch(usize),
    ShopCatalogItemLive(String),
    ShopPriceCheckInMarket,
    // External links & stash search
    OpenUrl(String),
    StashSearch(String),
    SwitchToPriceCheckFromItem,
    // Merged Campaign & Notes sub-tab switcher
    SetGuideSubTab(GuideSubTab),
    // Waystone actions
    CycleWaystoneMod(String),
    ApplySafeWaystoneRegexStash,
    CopySafeWaystoneRegex,
    // Item Search actions
    FocusSearchInput,
    ClearSearchInput,
    // Dungeon Runs & XP actions
    XpLevelDelta(i32),
    XpLevelAuto,
    TogglePinXp,
    TogglePinStopwatch,
    SetRunsSubTab(RunsSubTab),
    ToggleRunsAutoDetect,
    ToggleRunsAutoLogDrops,
    RunStartOrPause,
    RunEndAndSave,
    RunDiscard,
    RunLogQuickDrop(usize),
    RunAdjustLootQty(usize, i32),
    RunRemoveLoot(usize),
    SetRankingSort(RankingSort),
    SelectCompletedRun(usize),
    DeleteCompletedRun(usize),
    ClearCompletedRuns,
    LogActivePriceCheckToRun,
    // Notepad actions (explicit Edit / Save & Done + Drive file actions!)
    ToggleEditNotepad,
    OpenNotesFile,
    ReloadNotesFromDrive,
    NotepadFontSize(u8),
    ClearNotepad,
    TogglePinNotepad,
    // Cheat Sheet actions
    SelectSheet(usize),
    SetSheetActFilter(u8),
    ReloadSheets,
    TogglePinSheets,
    // Settings & About / Updates actions
    SetSettingsSubTab(SettingsSubTab),
    CheckForUpdates,
    InstallUpdate,
    ToggleAutoUpdate,
    OpenChangelog,
    CloseChangelog,
    StartRecordHotkey(HotkeyAction),
    ResetHotkeys,
    CycleLeague,
    ToggleStashScroll,
    ToggleTradeWhispers,
    ToggleFloatingTab,
    SetFloatingTab(bool),
    SetHudOrientation(HudOrientation),
    SetHudScale(f64),
    NudgeHudScale(f64),
    ToggleHudButton(HudBarButtonKind),
    ApplyHudPreset(HudBarPreset),
    ResetHudLayout,
    SetDarkMode(bool),
    ToggleDarkMode,
}

#[derive(Debug, Clone)]
struct HitBox {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    action: UiAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFocus {
    None,
    PriceStatSearch,
    SlotAugmentSearch,
    InfoDbSearch,
    ItemSearch,
    StatFilterSearch,
    MarketNumeric(MarketNumericField),
    CustomStatMin(usize),
    CustomStatMax(usize),
    Notepad,
}

const NOTE_MAX_BYTES: usize = 16_000;
const NOTE_MAX_UNDO: usize = 80;

#[derive(Debug, Clone)]
struct NoteUndoSnapshot {
    text: String,
    cursor: usize,
    anchor: Option<usize>,
}

/// Full-featured native text-editor state for My Notes (caret, selection, word jumps,
/// Shift-selection, Undo/Redo, and mouse click/drag/double/triple-click).
#[derive(Debug, Clone)]
pub struct NoteEditorState {
    pub cursor: usize,
    pub anchor: Option<usize>,
    pub preferred_col: Option<usize>,
    pub mouse_selecting: bool,
    last_click_at: Option<Instant>,
    last_click_pos: usize,
    click_streak: u8,
    undo_stack: Vec<NoteUndoSnapshot>,
    redo_stack: Vec<NoteUndoSnapshot>,
}

impl NoteEditorState {
    pub fn new_at_end(text: &str) -> Self {
        Self {
            cursor: text.len(),
            anchor: None,
            preferred_col: None,
            mouse_selecting: false,
            last_click_at: None,
            last_click_pos: 0,
            click_streak: 0,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn snap_boundary(text: &str, pos: usize) -> usize {
        let mut p = pos.min(text.len());
        while p > 0 && !text.is_char_boundary(p) {
            p -= 1;
        }
        p
    }

    pub fn clamp(&mut self, text: &str) {
        self.cursor = Self::snap_boundary(text, self.cursor);
        if let Some(a) = self.anchor {
            let a = Self::snap_boundary(text, a);
            self.anchor = if a == self.cursor { None } else { Some(a) };
        }
    }

    pub fn sync_to_end(&mut self, text: &str) {
        self.cursor = text.len();
        self.anchor = None;
        self.preferred_col = None;
        self.mouse_selecting = false;
    }

    pub fn reset_for_external_load(&mut self, text: &str) {
        self.cursor = text.len();
        self.anchor = None;
        self.preferred_col = None;
        self.mouse_selecting = false;
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    pub fn clear_selection(&mut self) {
        self.anchor = None;
        self.mouse_selecting = false;
    }

    pub fn selection_range(&self, text: &str) -> Option<(usize, usize)> {
        let a = Self::snap_boundary(text, self.anchor?);
        let c = Self::snap_boundary(text, self.cursor);
        if a == c {
            None
        } else {
            Some((a.min(c), a.max(c)))
        }
    }

    fn char_class(ch: char) -> u8 {
        if ch.is_whitespace() {
            0
        } else if ch.is_alphanumeric() || ch == '_' {
            1
        } else {
            2
        }
    }

    pub fn prev_char(text: &str, pos: usize) -> usize {
        let p = Self::snap_boundary(text, pos);
        text[..p].char_indices().next_back().map(|(i, _)| i).unwrap_or(0)
    }

    pub fn next_char(text: &str, pos: usize) -> usize {
        let p = Self::snap_boundary(text, pos);
        text[p..]
            .chars()
            .next()
            .map(|ch| p + ch.len_utf8())
            .unwrap_or(text.len())
    }

    pub fn prev_word(text: &str, pos: usize) -> usize {
        let mut p = Self::snap_boundary(text, pos);
        if p == 0 {
            return 0;
        }
        // If directly after a newline, cross that single newline onto end of previous line.
        if let Some((i, '\n')) = text[..p].char_indices().next_back() {
            return i;
        }
        // Skip horizontal whitespace.
        while let Some((i, ch)) = text[..p].char_indices().next_back() {
            if ch == ' ' || ch == '\t' {
                p = i;
            } else {
                break;
            }
        }
        let Some((i, first_ch)) = text[..p].char_indices().next_back() else {
            return p;
        };
        if first_ch == '\n' {
            return p;
        }
        let cls = Self::char_class(first_ch);
        p = i;
        while let Some((prev_i, ch)) = text[..p].char_indices().next_back() {
            if ch != '\n' && Self::char_class(ch) == cls {
                p = prev_i;
            } else {
                break;
            }
        }
        p
    }

    pub fn next_word(text: &str, pos: usize) -> usize {
        let mut p = Self::snap_boundary(text, pos);
        if p >= text.len() {
            return text.len();
        }
        if let Some('\n') = text[p..].chars().next() {
            return p + 1;
        }
        // Skip leading horizontal whitespace.
        while let Some(ch) = text[p..].chars().next() {
            if ch == ' ' || ch == '\t' {
                p += ch.len_utf8();
            } else {
                break;
            }
        }
        let Some(first_ch) = text[p..].chars().next() else {
            return p;
        };
        if first_ch == '\n' {
            return p;
        }
        let cls = Self::char_class(first_ch);
        p += first_ch.len_utf8();
        while let Some(ch) = text[p..].chars().next() {
            if ch != '\n' && Self::char_class(ch) == cls {
                p += ch.len_utf8();
            } else {
                break;
            }
        }
        p
    }

    pub fn line_start(text: &str, pos: usize) -> usize {
        let p = Self::snap_boundary(text, pos);
        text[..p].rfind('\n').map(|i| i + 1).unwrap_or(0)
    }

    pub fn line_end(text: &str, pos: usize) -> usize {
        let p = Self::snap_boundary(text, pos);
        text[p..].find('\n').map(|i| p + i).unwrap_or(text.len())
    }

    pub fn line_and_col(text: &str, pos: usize) -> (usize, usize) {
        let p = Self::snap_boundary(text, pos);
        let line_idx = text[..p].bytes().filter(|&b| b == b'\n').count();
        let ls = Self::line_start(text, p);
        let col = text[ls..p].chars().count();
        (line_idx, col)
    }

    fn byte_pos_for_line_col(text: &str, target_line: usize, target_col: usize) -> usize {
        let mut line_start = 0usize;
        let mut cur_line = 0usize;
        for (i, b) in text.bytes().enumerate() {
            if cur_line == target_line {
                break;
            }
            if b == b'\n' {
                cur_line += 1;
                line_start = i + 1;
            }
        }
        let line_end = Self::line_end(text, line_start);
        let slice = &text[line_start..line_end];
        let mut offset = 0usize;
        for (idx, (_, ch)) in slice.char_indices().enumerate() {
            if idx == target_col {
                return line_start + offset;
            }
            offset += ch.len_utf8();
        }
        line_end
    }

    fn apply_move(
        &mut self,
        text: &str,
        new_pos: usize,
        extend: bool,
        clear_preferred_col: bool,
    ) {
        let target = Self::snap_boundary(text, new_pos);
        if extend {
            if self.anchor.is_none() {
                self.anchor = Some(self.cursor);
            }
            self.cursor = target;
            if self.anchor == Some(self.cursor) {
                self.anchor = None;
            }
        } else {
            self.cursor = target;
            self.anchor = None;
        }
        if clear_preferred_col {
            self.preferred_col = None;
        }
    }

    pub fn move_left(&mut self, text: &str, ctrl: bool, shift: bool) {
        self.clamp(text);
        if !shift && !ctrl {
            if let Some((s, _)) = self.selection_range(text) {
                self.apply_move(text, s, false, true);
                return;
            }
        }
        let next = if ctrl {
            Self::prev_word(text, self.cursor)
        } else {
            Self::prev_char(text, self.cursor)
        };
        self.apply_move(text, next, shift, true);
    }

    pub fn move_right(&mut self, text: &str, ctrl: bool, shift: bool) {
        self.clamp(text);
        if !shift && !ctrl {
            if let Some((_, e)) = self.selection_range(text) {
                self.apply_move(text, e, false, true);
                return;
            }
        }
        let next = if ctrl {
            Self::next_word(text, self.cursor)
        } else {
            Self::next_char(text, self.cursor)
        };
        self.apply_move(text, next, shift, true);
    }

    pub fn move_home(&mut self, text: &str, ctrl: bool, shift: bool) {
        self.clamp(text);
        let next = if ctrl {
            0
        } else {
            Self::line_start(text, self.cursor)
        };
        self.apply_move(text, next, shift, true);
    }

    pub fn move_end(&mut self, text: &str, ctrl: bool, shift: bool) {
        self.clamp(text);
        let next = if ctrl {
            text.len()
        } else {
            Self::line_end(text, self.cursor)
        };
        self.apply_move(text, next, shift, true);
    }

    pub fn move_vertical(&mut self, text: &str, delta_lines: isize, shift: bool) {
        self.clamp(text);
        let origin = if !shift {
            if let Some((s, e)) = self.selection_range(text) {
                if delta_lines < 0 { s } else { e }
            } else {
                self.cursor
            }
        } else {
            self.cursor
        };
        let (cur_line, cur_col) = Self::line_and_col(text, origin);
        let last_line = text.bytes().filter(|&b| b == b'\n').count();
        let pref = self.preferred_col.unwrap_or(cur_col);
        self.preferred_col = Some(pref);

        let next_pos = if delta_lines < 0 {
            let step = (-delta_lines) as usize;
            if cur_line == 0 {
                0
            } else {
                Self::byte_pos_for_line_col(text, cur_line.saturating_sub(step), pref)
            }
        } else {
            let step = delta_lines as usize;
            if cur_line >= last_line {
                text.len()
            } else {
                Self::byte_pos_for_line_col(text, (cur_line + step).min(last_line), pref)
            }
        };
        self.apply_move(text, next_pos, shift, false);
    }

    pub fn select_all(&mut self, text: &str) {
        self.preferred_col = None;
        if text.is_empty() {
            self.cursor = 0;
            self.anchor = None;
        } else {
            self.anchor = Some(0);
            self.cursor = text.len();
        }
    }

    pub fn select_word_at(&mut self, text: &str, pos: usize) {
        let p = Self::snap_boundary(text, pos);
        self.preferred_col = None;
        if text.is_empty() {
            self.cursor = 0;
            self.anchor = None;
            return;
        }
        // Pick char at `p`, or previous char if at line/doc end.
        let (seed_idx, seed_ch) = match text[p..].chars().next() {
            Some(ch) if ch != '\n' => (p, ch),
            _ => match text[..p].char_indices().next_back() {
                Some((i, ch)) if ch != '\n' => (i, ch),
                _ => {
                    self.cursor = p;
                    self.anchor = None;
                    return;
                }
            },
        };
        let cls = Self::char_class(seed_ch);
        let mut s = seed_idx;
        while let Some((i, ch)) = text[..s].char_indices().next_back() {
            if ch != '\n' && Self::char_class(ch) == cls {
                s = i;
            } else {
                break;
            }
        }
        let mut e = seed_idx + seed_ch.len_utf8();
        while let Some(ch) = text[e..].chars().next() {
            if ch != '\n' && Self::char_class(ch) == cls {
                e += ch.len_utf8();
            } else {
                break;
            }
        }
        self.anchor = Some(s);
        self.cursor = e;
        if self.anchor == Some(self.cursor) {
            self.anchor = None;
        }
    }

    pub fn select_line_at(&mut self, text: &str, pos: usize) {
        let p = Self::snap_boundary(text, pos);
        let ls = Self::line_start(text, p);
        let le = Self::line_end(text, p);
        let end = if text.as_bytes().get(le) == Some(&b'\n') {
            le + 1
        } else {
            le
        };
        self.preferred_col = None;
        self.anchor = if ls == end { None } else { Some(ls) };
        self.cursor = end;
    }

    pub fn on_mouse_down(&mut self, text: &str, byte_pos: usize, shift: bool) {
        self.clamp(text);
        let pos = Self::snap_boundary(text, byte_pos);
        let now = Instant::now();
        let is_repeat = !shift
            && self
                .last_click_at
                .is_some_and(|t| now.duration_since(t) < Duration::from_millis(380))
            && self.last_click_pos.abs_diff(pos) <= 2;
        self.click_streak = if is_repeat {
            (self.click_streak % 3) + 1
        } else {
            1
        };
        self.last_click_at = Some(now);
        self.last_click_pos = pos;

        match self.click_streak {
            2 => {
                self.select_word_at(text, pos);
                self.mouse_selecting = false;
            }
            3 => {
                self.select_line_at(text, pos);
                self.mouse_selecting = false;
            }
            _ => {
                self.apply_move(text, pos, shift, true);
                self.mouse_selecting = true;
            }
        }
    }

    pub fn on_mouse_drag(&mut self, text: &str, byte_pos: usize) -> bool {
        if !self.mouse_selecting {
            return false;
        }
        self.clamp(text);
        let pos = Self::snap_boundary(text, byte_pos);
        if pos == self.cursor {
            return false;
        }
        self.apply_move(text, pos, true, true);
        true
    }

    fn push_undo(&mut self, text: &str) {
        if self.undo_stack.len() >= NOTE_MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(NoteUndoSnapshot {
            text: text.to_string(),
            cursor: self.cursor,
            anchor: self.anchor,
        });
        self.redo_stack.clear();
    }

    pub fn undo(&mut self, text: &mut String) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.clamp(text);
        if self.redo_stack.len() >= NOTE_MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(NoteUndoSnapshot {
            text: text.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        });
        *text = prev.text;
        self.cursor = prev.cursor;
        self.anchor = prev.anchor;
        self.preferred_col = None;
        self.clamp(text);
        true
    }

    pub fn redo(&mut self, text: &mut String) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.clamp(text);
        if self.undo_stack.len() >= NOTE_MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(NoteUndoSnapshot {
            text: text.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        });
        *text = next.text;
        self.cursor = next.cursor;
        self.anchor = next.anchor;
        self.preferred_col = None;
        self.clamp(text);
        true
    }

    pub fn insert_str(&mut self, text: &mut String, s: &str, max_bytes: usize) -> bool {
        self.clamp(text);
        let (s_idx, e_idx) = self.selection_range(text).unwrap_or((self.cursor, self.cursor));
        let budget = max_bytes.saturating_sub(text.len() - (e_idx - s_idx));
        let insert_len = Self::snap_boundary(s, budget);
        let slice = &s[..insert_len];
        if s_idx == e_idx && slice.is_empty() {
            return false;
        }
        self.push_undo(text);
        text.replace_range(s_idx..e_idx, slice);
        self.cursor = s_idx + slice.len();
        self.anchor = None;
        self.preferred_col = None;
        true
    }

    pub fn backspace(&mut self, text: &mut String, ctrl: bool) -> bool {
        self.clamp(text);
        if let Some((s, e)) = self.selection_range(text) {
            self.push_undo(text);
            text.replace_range(s..e, "");
            self.cursor = s;
            self.anchor = None;
            self.preferred_col = None;
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        let target = if ctrl {
            Self::prev_word(text, self.cursor)
        } else {
            Self::prev_char(text, self.cursor)
        };
        if target >= self.cursor {
            return false;
        }
        self.push_undo(text);
        text.replace_range(target..self.cursor, "");
        self.cursor = target;
        self.anchor = None;
        self.preferred_col = None;
        true
    }

    pub fn delete_forward(&mut self, text: &mut String, ctrl: bool) -> bool {
        self.clamp(text);
        if let Some((s, e)) = self.selection_range(text) {
            self.push_undo(text);
            text.replace_range(s..e, "");
            self.cursor = s;
            self.anchor = None;
            self.preferred_col = None;
            return true;
        }
        if self.cursor >= text.len() {
            return false;
        }
        let target = if ctrl {
            Self::next_word(text, self.cursor)
        } else {
            Self::next_char(text, self.cursor)
        };
        if target <= self.cursor {
            return false;
        }
        self.push_undo(text);
        text.replace_range(self.cursor..target, "");
        self.anchor = None;
        self.preferred_col = None;
        true
    }

    pub fn copy_text(&mut self, text: &str) -> Option<String> {
        self.clamp(text);
        if let Some((s, e)) = self.selection_range(text) {
            return Some(text[s..e].to_string());
        }
        if text.is_empty() {
            return None;
        }
        let ls = Self::line_start(text, self.cursor);
        let le = Self::line_end(text, self.cursor);
        if ls == le {
            None
        } else {
            Some(text[ls..le].to_string())
        }
    }

    pub fn cut_text(&mut self, text: &mut String) -> Option<String> {
        self.clamp(text);
        if let Some((s, e)) = self.selection_range(text) {
            let cut = text[s..e].to_string();
            self.push_undo(text);
            text.replace_range(s..e, "");
            self.cursor = s;
            self.anchor = None;
            self.preferred_col = None;
            return Some(cut);
        }
        if text.is_empty() {
            return None;
        }
        let ls = Self::line_start(text, self.cursor);
        let le = Self::line_end(text, self.cursor);
        let cut = text[ls..le].to_string();
        let (del_s, del_e) = if text.as_bytes().get(le) == Some(&b'\n') {
            (ls, le + 1)
        } else if ls > 0 && text.as_bytes().get(ls - 1) == Some(&b'\n') {
            (ls - 1, le)
        } else {
            (ls, le)
        };
        if del_s == del_e {
            return None;
        }
        self.push_undo(text);
        text.replace_range(del_s..del_e, "");
        self.cursor = del_s.min(text.len());
        self.anchor = None;
        self.preferred_col = None;
        Some(cut)
    }

    pub fn indent_tab(&mut self, text: &mut String, unindent: bool, max_bytes: usize) -> bool {
        self.clamp(text);
        let sel = self.selection_range(text);
        let multiline = sel.is_some_and(|(s, e)| text[s..e].contains('\n'));
        if !unindent && !multiline {
            return self.insert_str(text, "  ", max_bytes);
        }
        let (raw_s, raw_e) = sel.unwrap_or((self.cursor, self.cursor));
        let block_start = Self::line_start(text, raw_s);
        let eff_e = if raw_e > raw_s && text.as_bytes().get(raw_e - 1) == Some(&b'\n') {
            raw_e - 1
        } else {
            raw_e
        };
        let block_end = Self::line_end(text, eff_e);
        let block = &text[block_start..block_end];

        let mut rebuilt = String::with_capacity(block.len() + 16);
        let mut first_delta: isize = 0;
        let mut total_delta: isize = 0;
        for (idx, line) in block.split('\n').enumerate() {
            if idx > 0 {
                rebuilt.push('\n');
            }
            if unindent {
                let drop = if line.starts_with("  ") {
                    2
                } else if line.starts_with(' ') || line.starts_with('\t') {
                    1
                } else {
                    0
                };
                rebuilt.push_str(&line[drop..]);
                let d = -(drop as isize);
                if idx == 0 {
                    first_delta = d;
                }
                total_delta += d;
            } else {
                rebuilt.push_str("  ");
                rebuilt.push_str(line);
                if idx == 0 {
                    first_delta = 2;
                }
                total_delta += 2;
            }
        }
        if rebuilt == block {
            return false;
        }
        let new_total_len = text.len() - block.len() + rebuilt.len();
        if new_total_len > max_bytes {
            return false;
        }
        self.push_undo(text);
        text.replace_range(block_start..block_end, &rebuilt);
        if sel.is_some() {
            let new_s = (raw_s as isize + first_delta).max(block_start as isize) as usize;
            let new_e = (raw_e as isize + total_delta).max(new_s as isize) as usize;
            if self.anchor.unwrap_or(raw_s) <= self.cursor {
                self.anchor = Some(Self::snap_boundary(text, new_s));
                self.cursor = Self::snap_boundary(text, new_e);
            } else {
                self.cursor = Self::snap_boundary(text, new_s);
                self.anchor = Some(Self::snap_boundary(text, new_e));
            }
        } else {
            let new_c = (self.cursor as isize + first_delta).max(block_start as isize) as usize;
            self.cursor = Self::snap_boundary(text, new_c);
            self.anchor = None;
        }
        self.preferred_col = None;
        self.clamp(text);
        true
    }

    pub fn clear_all(&mut self, text: &mut String) -> bool {
        if text.is_empty() {
            self.cursor = 0;
            self.anchor = None;
            return false;
        }
        self.clamp(text);
        self.push_undo(text);
        text.clear();
        self.cursor = 0;
        self.anchor = None;
        self.preferred_col = None;
        true
    }
}

fn keysym_to_char(keysym: u32) -> Option<char> {
    if (0x20..=0x7e).contains(&keysym) || (0xa0..=0xff).contains(&keysym) {
        char::from_u32(keysym)
    } else if (0x0100_0000..=0x0110_ffff).contains(&keysym) {
        char::from_u32(keysym & 0x00ff_ffff)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy)]
struct NotesLayoutRect {
    body_x: f64,
    body_y: f64,
    body_w: f64,
    body_h: f64,
    text_x: f64,
    text_y: f64,
    text_w: f64,
}

fn notes_layout_rect_from_card(x: f64, y: f64, w: f64, h: f64) -> NotesLayoutRect {
    let footer_bar_h = 30.0;
    let card_h = (h - footer_bar_h - 6.0).max(180.0);
    let body_y = y + 36.0;
    let body_h = (card_h - 44.0).max(80.0);
    NotesLayoutRect {
        body_x: x + 4.0,
        body_y,
        body_w: (w - 8.0).max(80.0),
        body_h,
        text_x: x + 14.0,
        text_y: body_y + 4.0,
        text_w: (w - 28.0).max(80.0),
    }
}

fn notes_layout_rect_for_window(win_w: f64, win_h: f64) -> NotesLayoutRect {
    let body_y = 90.0;
    let body_h = win_h - body_y - 30.0;
    let body_w = win_w - 28.0;
    notes_layout_rect_from_card(14.0, body_y + 32.0, body_w, (body_h - 32.0).max(160.0))
}

fn notes_font_desc_str(size: u8) -> &'static str {
    match size {
        0 => "Cantarell 9.5",
        2 => "Cantarell 12.5",
        _ => "Cantarell 10.8",
    }
}

fn notes_slice_start_byte(text: &str, scroll_lines: usize) -> usize {
    if scroll_lines == 0 {
        return 0;
    }
    let mut seen = 0usize;
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            seen += 1;
            if seen == scroll_lines {
                return i + 1;
            }
        }
    }
    text.rfind('\n').map(|i| i + 1).unwrap_or(0)
}

pub struct DashboardState {
    pub interactive: bool,
    pub tab: DashboardTab,
    pub widgets: WidgetsConfig,
    pub live_char_name: Option<String>,
    pub live_level: u32,
    pub live_area_level: u32,
    pub live_zone: String,
    pub equipped_store: EquippedGearStore,
    pub stat_index: HashMap<String, String>,
    pub runs: DungeonRunTracker,
    pub runs_subtab: RunsSubTab,
    pub runs_ranking_sort: RankingSort,
    pub runs_loot_scroll: usize,
    pub runs_rankings_scroll: usize,
    pub runs_history_scroll: usize,
    pub runs_selected_history: Option<usize>,
    pub price_check: Option<PriceCheckState>,
    pub price_selected_listing: Option<usize>,
    pub price_stat_picker_open: bool,
    pub price_stat_query: String,
    pub slot_picker_idx: Option<usize>,
    pub slot_picker_query: String,
    pub slot_picker_scroll: usize,
    pub item_info_raw: Option<String>,
    pub item_info_parsed: Option<ParsedPoe2Item>,
    pub waystone_report: Option<WaystoneReport>,
    pub info_subtab: InfoSubTab,
    pub info_db_query: String,
    pub info_db_filter: InfoDbFilter,
    pub info_db_result: Option<WikiDbSearchResult>,
    pub info_db_selected_idx: Option<usize>,
    pub info_db_is_searching: bool,
    pub info_db_request_id: u64,
    pub info_db_error: Option<String>,
    pub info_db_scroll: usize,
    pub info_db_notes_pending: HashSet<String>,
    pub search_query: String,
    pub search_subtab: SearchSubTab,
    pub market_advanced_open: bool,
    pub category_picker_open: bool,
    pub stat_search_query: String,
    pub num_edit_buf: String,
    pub market_query: MarketSearchQuery,
    pub market_result: Option<TradeSearchResult>,
    pub market_selected_idx: Option<usize>,
    pub market_is_searching: bool,
    pub market_request_id: u64,
    pub market_error: Option<String>,
    pub market_scroll: usize,
    pub market_online_only: bool,
    pub text_focus: TextFocus,
    pub text_selected_all: bool,
    pub note_editor: NoteEditorState,
    pub cursor_visible: bool,
    pub guide_subtab: GuideSubTab,
    pub settings_subtab: SettingsSubTab,
    pub hud_preview_enabled: bool,
    pub recording_hotkey: Option<HotkeyAction>,
    pub update_status: UpdateCheckStatus,
    pub sheets: Vec<CheatSheetImage>,
    pub active_sheet_idx: usize,
    pub status_banner: Option<String>,
    pub leagues: Vec<String>,
    pub economy: Option<EconomyDatabase>,
    pub hover_pos: Option<(f64, f64)>,
    pub search_scroll: usize,
    pub price_scroll: usize,
    pub price_listing_scroll: usize,
    pub price_history_scroll: usize,
    pub info_history_scroll: usize,
    pub market_history_scroll: usize,
    pub price_loading_more: bool,
    pub waystone_scroll: usize,
    pub notes_scroll: usize,
    pub sheet_scroll: usize,
    pub icon_surfaces: HashMap<String, ImageSurface>,
    pub icon_last_used: HashMap<String, u64>,
    pub icon_use_tick: u64,
    pub icon_pending: HashSet<String>,
    pub icon_retry_after: HashMap<String, Instant>,
    pub icon_fail_counts: HashMap<String, u8>,
    pub static_icons: HashMap<String, String>,
    pub price_search_started_at: Option<Instant>,
    pub market_search_started_at: Option<Instant>,
    pub info_db_search_started_at: Option<Instant>,
    pub icons_loading_started_at: Option<Instant>,
    pub loading_anim_tick: u32,
    pub changelog_open: bool,
    pub changelog_scroll: usize,
}

impl DashboardState {
    fn new(widgets: WidgetsConfig, leagues: Vec<String>, economy: Option<EconomyDatabase>) -> Self {
        let sheets = load_cheat_sheet_images();
        let equipped_store = load_equipped_store();
        let mut market_query = MarketSearchQuery::default_for(
            widgets.trade_league.clone(),
            widgets.core_currency.clone(),
            widgets.xp_manual_level,
        );
        if let Some(ref db) = economy {
            market_query.divine_to_exalted = db.divine_to_exalted;
            market_query.divine_to_chaos = db.divine_to_chaos;
        }
        let note_editor = NoteEditorState::new_at_end(&widgets.notepad_text);
        Self {
            interactive: false,
            tab: DashboardTab::PriceCheck,
            widgets,
            live_char_name: None,
            live_level: 1,
            live_area_level: 1,
            live_zone: "Unknown".to_string(),
            equipped_store,
            stat_index: HashMap::new(),
            runs: DungeonRunTracker::new(load_run_store()),
            runs_subtab: RunsSubTab::Live,
            runs_ranking_sort: RankingSort::ProfitPerHour,
            runs_loot_scroll: 0,
            runs_rankings_scroll: 0,
            runs_history_scroll: 0,
            runs_selected_history: None,
            price_check: None,
            price_selected_listing: None,
            price_stat_picker_open: false,
            price_stat_query: String::new(),
            slot_picker_idx: None,
            slot_picker_query: String::new(),
            slot_picker_scroll: 0,
            item_info_raw: None,
            item_info_parsed: None,
            waystone_report: None,
            info_subtab: InfoSubTab::Search,
            info_db_query: String::new(),
            info_db_filter: InfoDbFilter::All,
            info_db_result: None,
            info_db_selected_idx: None,
            info_db_is_searching: false,
            info_db_request_id: 0,
            info_db_error: None,
            info_db_scroll: 0,
            info_db_notes_pending: HashSet::new(),
            search_query: String::new(),
            search_subtab: SearchSubTab::Filters,
            market_advanced_open: false,
            category_picker_open: false,
            stat_search_query: String::new(),
            num_edit_buf: String::new(),
            market_query,
            market_result: None,
            market_selected_idx: None,
            market_is_searching: false,
            market_request_id: 0,
            market_error: None,
            market_scroll: 0,
            market_online_only: false,
            text_focus: TextFocus::None,
            text_selected_all: false,
            note_editor,
            cursor_visible: true,
            guide_subtab: GuideSubTab::CampaignRewards,
            settings_subtab: SettingsSubTab::General,
            hud_preview_enabled: false,
            recording_hotkey: None,
            update_status: UpdateCheckStatus::Idle,
            sheets,
            active_sheet_idx: 0,
            status_banner: None,
            leagues,
            economy,
            hover_pos: None,
            search_scroll: 0,
            price_scroll: 0,
            price_listing_scroll: 0,
            price_history_scroll: 0,
            info_history_scroll: 0,
            market_history_scroll: 0,
            price_loading_more: false,
            waystone_scroll: 0,
            notes_scroll: 0,
            sheet_scroll: 0,
            icon_surfaces: HashMap::new(),
            icon_last_used: HashMap::new(),
            icon_use_tick: 0,
            icon_pending: HashSet::new(),
            icon_retry_after: HashMap::new(),
            icon_fail_counts: HashMap::new(),
            static_icons: HashMap::new(),
            price_search_started_at: None,
            market_search_started_at: None,
            info_db_search_started_at: None,
            icons_loading_started_at: None,
            loading_anim_tick: 0,
            changelog_open: false,
            changelog_scroll: 0,
        }
    }

    fn touch_icon(&mut self, key: &str) {
        self.icon_use_tick = self.icon_use_tick.wrapping_add(1);
        self.icon_last_used.insert(key.to_string(), self.icon_use_tick);
    }

    fn insert_icon_surface(&mut self, key: String, surf: ImageSurface) {
        if self.icon_surfaces.len() >= MAX_ICON_SURFACES && !self.icon_surfaces.contains_key(&key) {
            let mut order: Vec<(u64, String)> = self
                .icon_surfaces
                .keys()
                .map(|k| (*self.icon_last_used.get(k).unwrap_or(&0), k.clone()))
                .collect();
            order.sort_by_key(|(tick, _)| *tick);
            for (_, old_k) in order.into_iter().take(64) {
                self.icon_surfaces.remove(&old_k);
                self.icon_last_used.remove(&old_k);
            }
        }
        self.icon_use_tick = self.icon_use_tick.wrapping_add(1);
        self.icon_last_used.insert(key.clone(), self.icon_use_tick);
        self.icon_surfaces.insert(key, surf);
    }

    fn can_queue_icon(&self, key: &str) -> bool {
        if self.icon_surfaces.contains_key(key) || self.icon_pending.contains(key) {
            return false;
        }
        if self.icon_fail_counts.get(key).copied().unwrap_or(0) >= 3 {
            return false;
        }
        if let Some(&until) = self.icon_retry_after.get(key) {
            if Instant::now() < until {
                return false;
            }
        }
        true
    }

    fn has_active_loading(&self) -> bool {
        self.price_check.as_ref().is_some_and(|pc| pc.is_searching)
            || self.price_loading_more
            || self.market_is_searching
            || self.info_db_is_searching
            || !self.icon_pending.is_empty()
            || self.has_due_icon_retries()
    }

    fn has_due_icon_retries(&self) -> bool {
        let now = Instant::now();
        self.icon_retry_after.iter().any(|(k, &until)| {
            now >= until
                && !self.icon_surfaces.contains_key(k)
                && !self.icon_pending.contains(k)
                && self.icon_fail_counts.get(k).copied().unwrap_or(0) < 3
        })
    }

    fn note_icon_queued(&mut self) {
        if self.icons_loading_started_at.is_none() {
            self.icons_loading_started_at = Some(Instant::now());
        }
    }

    fn has_any_pinned_hud(&self) -> bool {
        self.widgets.floating_tab_enabled
            || self.widgets.xp_pinned
            || self.widgets.stopwatch_pinned
            || self.widgets.notepad_pinned
            || self.widgets.image_strip_pinned
    }

    fn has_pinned_widgets(&self) -> bool {
        self.widgets.xp_pinned
            || self.widgets.stopwatch_pinned
            || self.widgets.notepad_pinned
            || self.widgets.image_strip_pinned
    }

    /// True ONLY when tall expandable panels (Notes or Campaign Rewards / Cheat Sheets) are pinned
    /// below the single-line HUD strip — single-line indicators (Area/XP/Runs) show no `HUD ▾` menu!
    fn has_expandable_pinned_panels(&self) -> bool {
        (self.widgets.notepad_pinned && !self.widgets.notepad_text.trim().is_empty())
            || self.widgets.image_strip_pinned
    }

    fn effective_level(&self) -> u32 {
        self.widgets.xp_manual_level.unwrap_or(self.live_level)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputShape {
    ClickThrough,
    FullWindow,
    TopBar(u16, u16),
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LinuxTaskbarEvent {
    None,
    RestoreDashboard,
    ToggleTopBar,
    OpenTab(DashboardTab),
    ToggleShowInTaskbarAlways,
    CheckForUpdates,
    ExitApp,
}

#[cfg(target_os = "linux")]
const TRAY_MENU_W: u16 = 186;
#[cfg(target_os = "linux")]
const TRAY_MENU_ROW_H: i32 = 24;

#[cfg(target_os = "linux")]
struct LinuxTrayMenuItem {
    label: &'static str,
    event: LinuxTaskbarEvent,
    is_check_taskbar: bool,
    sep_before: bool,
}

#[cfg(target_os = "linux")]
const LINUX_TRAY_MENU_ITEMS: &[LinuxTrayMenuItem] = &[
    LinuxTrayMenuItem { label: "Open Exalted-UI", event: LinuxTaskbarEvent::RestoreDashboard, is_check_taskbar: false, sep_before: false },
    LinuxTrayMenuItem { label: "Show / Hide Top Bar", event: LinuxTaskbarEvent::ToggleTopBar, is_check_taskbar: false, sep_before: false },
    LinuxTrayMenuItem { label: "Price Check", event: LinuxTaskbarEvent::OpenTab(DashboardTab::PriceCheck), is_check_taskbar: false, sep_before: true },
    LinuxTrayMenuItem { label: "Market Search", event: LinuxTaskbarEvent::OpenTab(DashboardTab::ItemSearch), is_check_taskbar: false, sep_before: false },
    LinuxTrayMenuItem { label: "Item Info DB", event: LinuxTaskbarEvent::OpenTab(DashboardTab::ItemInfo), is_check_taskbar: false, sep_before: false },
    LinuxTrayMenuItem { label: "Settings", event: LinuxTaskbarEvent::OpenTab(DashboardTab::Settings), is_check_taskbar: false, sep_before: false },
    LinuxTrayMenuItem { label: "Show in Taskbar Always", event: LinuxTaskbarEvent::ToggleShowInTaskbarAlways, is_check_taskbar: true, sep_before: true },
    LinuxTrayMenuItem { label: "Check for Updates", event: LinuxTaskbarEvent::CheckForUpdates, is_check_taskbar: false, sep_before: false },
    LinuxTrayMenuItem { label: "Exit Exalted-UI", event: LinuxTaskbarEvent::ExitApp, is_check_taskbar: false, sep_before: true },
];

/// Lightweight X11 System Tray notification icon + optional Taskbar host for Linux desktops.
/// Always docks an XEmbed notification icon with a themed right-click options menu when supported,
/// and shows/hides the taskbar entry dynamically (default: only while main window is open, or
/// always when `Show in taskbar always` is ticked).
#[cfg(target_os = "linux")]
struct LinuxTaskbarTrayHost {
    taskbar_win: Window,
    tray_win: Option<Window>,
    tray_gc: Option<u32>,
    menu_win: Option<Window>,
    menu_gc: Option<u32>,
    menu_hover_idx: Option<usize>,
    show_in_taskbar_always: bool,
    dark_mode: bool,
    wm_protocols: u32,
    wm_delete_window: u32,
    wm_change_state: u32,
    net_wm_state: u32,
    net_wm_state_hidden: u32,
    exalted_instance: u32,
    exalted_activate: u32,
    taskbar_visible: bool,
    ignore_until: Instant,
}

#[cfg(target_os = "linux")]
impl LinuxTaskbarTrayHost {
    fn intern(conn: &RustConnection, name: &[u8]) -> u32 {
        conn.intern_atom(false, name)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.atom)
            .unwrap_or(0)
    }

    fn create(
        conn: &RustConnection,
        screen_num: usize,
        show_taskbar: bool,
        show_in_taskbar_always: bool,
        dark_mode: bool,
    ) -> Result<Self> {
        let screen = &conn.setup().roots[screen_num];
        let root = screen.root;
        let taskbar_win = conn.generate_id()?;
        let aux = CreateWindowAux::new()
            .background_pixel(screen.black_pixel)
            .border_pixel(0)
            .event_mask(
                EventMask::STRUCTURE_NOTIFY
                    | EventMask::PROPERTY_CHANGE
                    | EventMask::FOCUS_CHANGE,
            );
        conn.create_window(
            screen.root_depth,
            taskbar_win,
            root,
            -32000,
            -32000,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            screen.root_visual,
            &aux,
        )?;

        let wm_protocols = Self::intern(conn, b"WM_PROTOCOLS");
        let wm_delete_window = Self::intern(conn, b"WM_DELETE_WINDOW");
        let wm_change_state = Self::intern(conn, b"WM_CHANGE_STATE");
        let net_wm_name = Self::intern(conn, b"_NET_WM_NAME");
        let utf8_string = Self::intern(conn, b"UTF8_STRING");
        let net_wm_icon = Self::intern(conn, b"_NET_WM_ICON");
        let net_wm_state = Self::intern(conn, b"_NET_WM_STATE");
        let net_wm_state_hidden = Self::intern(conn, b"_NET_WM_STATE_HIDDEN");
        let exalted_instance = Self::intern(conn, b"_EXALTED_UI_INSTANCE");
        let exalted_activate = Self::intern(conn, b"_EXALTED_UI_ACTIVATE");
        if exalted_instance != 0 {
            let _ = conn.change_property32(
                PropMode::REPLACE,
                root,
                exalted_instance,
                AtomEnum::WINDOW,
                &[taskbar_win],
            );
        }

        let _ = conn.change_property8(
            PropMode::REPLACE,
            taskbar_win,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            b"Exalted-UI",
        );
        if net_wm_name != 0 && utf8_string != 0 {
            let _ = conn.change_property8(
                PropMode::REPLACE,
                taskbar_win,
                net_wm_name,
                utf8_string,
                b"Exalted-UI",
            );
        }
        let _ = conn.change_property8(
            PropMode::REPLACE,
            taskbar_win,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            b"exalted-ui\0Exalted-UI\0",
        );
        if wm_protocols != 0 && wm_delete_window != 0 {
            let _ = conn.change_property32(
                PropMode::REPLACE,
                taskbar_win,
                wm_protocols,
                AtomEnum::ATOM,
                &[wm_delete_window],
            );
        }
        if net_wm_icon != 0 {
            if let Some(icon_argb) = crate::theme::app_icon_net_wm_icon_argb() {
                let _ = conn.change_property32(
                    PropMode::REPLACE,
                    taskbar_win,
                    net_wm_icon,
                    AtomEnum::CARDINAL,
                    &icon_argb,
                );
            }
        }
        Self::set_iconic_wm_hints(conn, taskbar_win);

        let mut host = Self {
            taskbar_win,
            tray_win: None,
            tray_gc: None,
            menu_win: None,
            menu_gc: None,
            menu_hover_idx: None,
            show_in_taskbar_always,
            dark_mode,
            wm_protocols,
            wm_delete_window,
            wm_change_state,
            net_wm_state,
            net_wm_state_hidden,
            exalted_instance,
            exalted_activate,
            taskbar_visible: false,
            ignore_until: Instant::now() + Duration::from_millis(900),
        };
        // Always dock the notification icon in the system tray while running!
        host.try_dock_xembed_tray(conn, screen_num);
        if show_taskbar {
            host.set_taskbar_visible(conn, screen_num, true, show_in_taskbar_always);
        }
        let _ = conn.flush();
        Ok(host)
    }

    fn set_iconic_wm_hints(conn: &RustConnection, win: Window) {
        // ICCCM WM_HINTS: flags = InputHint(1) | StateHint(2), input = 0, initial_state = IconicState(3)
        let hints: [u32; 9] = [1 | 2, 0, 3, 0, 0, 0, 0, 0, 0];
        let _ = conn.change_property32(
            PropMode::REPLACE,
            win,
            AtomEnum::WM_HINTS,
            AtomEnum::WM_HINTS,
            &hints,
        );
    }

    fn send_iconify(&self, conn: &RustConnection, screen_num: usize) {
        if self.wm_change_state == 0 {
            return;
        }
        let root = conn.setup().roots[screen_num].root;
        let ev = ClientMessageEvent {
            response_type: CLIENT_MESSAGE_EVENT,
            format: 32,
            sequence: 0,
            window: self.taskbar_win,
            type_: self.wm_change_state,
            data: ClientMessageData::from([3u32, 0, 0, 0, 0]),
        };
        let _ = conn.send_event(
            false,
            root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            ev,
        );
    }

    fn destroy_tray_icon(&mut self, conn: &RustConnection) {
        if let Some(gc) = self.tray_gc.take() {
            let _ = conn.free_gc(gc);
        }
        if let Some(tw) = self.tray_win.take() {
            let _ = conn.destroy_window(tw);
        }
    }

    fn try_dock_xembed_tray(&mut self, conn: &RustConnection, screen_num: usize) {
        self.destroy_tray_icon(conn);
        let sel_name = format!("_NET_SYSTEM_TRAY_S{screen_num}");
        let sel_atom = Self::intern(conn, sel_name.as_bytes());
        let opcode_atom = Self::intern(conn, b"_NET_SYSTEM_TRAY_OPCODE");
        let xembed_info = Self::intern(conn, b"_XEMBED_INFO");
        if sel_atom == 0 || opcode_atom == 0 {
            return;
        }
        let owner = conn
            .get_selection_owner(sel_atom)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.owner)
            .unwrap_or(0);
        if owner == 0 {
            return;
        }
        let screen = &conn.setup().roots[screen_num];
        let Ok(tw) = conn.generate_id() else {
            return;
        };
        let Ok(gc) = conn.generate_id() else {
            return;
        };
        let aux = CreateWindowAux::new()
            .background_pixel(screen.black_pixel)
            .border_pixel(0)
            .event_mask(EventMask::EXPOSURE | EventMask::BUTTON_PRESS);
        if conn
            .create_window(
                screen.root_depth,
                tw,
                screen.root,
                0,
                0,
                24,
                24,
                0,
                WindowClass::INPUT_OUTPUT,
                screen.root_visual,
                &aux,
            )
            .is_err()
        {
            return;
        }
        if conn.create_gc(gc, tw, &CreateGCAux::new()).is_err() {
            let _ = conn.destroy_window(tw);
            return;
        }
        if xembed_info != 0 {
            let _ = conn.change_property32(
                PropMode::REPLACE,
                tw,
                xembed_info,
                xembed_info,
                &[0u32, 1u32],
            );
        }
        let dock_msg = ClientMessageEvent {
            response_type: CLIENT_MESSAGE_EVENT,
            format: 32,
            sequence: 0,
            window: owner,
            type_: opcode_atom,
            data: ClientMessageData::from([CURRENT_TIME, 0u32, tw, 0, 0]),
        };
        let _ = conn.send_event(false, owner, EventMask::NO_EVENT, dock_msg);
        let _ = conn.flush();
        self.tray_win = Some(tw);
        self.tray_gc = Some(gc);
    }

    fn paint_tray_icon(&self, conn: &RustConnection, screen_num: usize) {
        let (Some(tw), Some(gc)) = (self.tray_win, self.tray_gc) else {
            return;
        };
        let depth = conn.setup().roots[screen_num].root_depth;
        let Ok(mut surf) = ImageSurface::create(Format::ARgb32, 24, 24) else {
            return;
        };
        if let Ok(cr) = CairoCtx::new(&surf) {
            let pal = active_palette();
            cr.set_source_rgba(pal.bg.0, pal.bg.1, pal.bg.2, 1.0);
            let _ = cr.paint();
            let _ = draw_brand_mark(&cr, 1.0, 1.0, 22.0, &pal);
        }
        surf.flush();
        if let Ok(data) = surf.data() {
            let _ = conn.put_image(ImageFormat::Z_PIXMAP, tw, gc, 24, 24, 0, 0, 0, depth, &data);
            let _ = conn.flush();
        };
    }

    fn close_tray_menu(&mut self, conn: &RustConnection) {
        self.menu_hover_idx = None;
        if let Some(gc) = self.menu_gc.take() {
            let _ = conn.free_gc(gc);
        }
        if let Some(mw) = self.menu_win.take() {
            let _ = conn.destroy_window(mw);
            let _ = conn.flush();
        }
    }

    fn tray_menu_height() -> u16 {
        let mut h = 8i32;
        for item in LINUX_TRAY_MENU_ITEMS {
            if item.sep_before {
                h += 7;
            }
            h += TRAY_MENU_ROW_H;
        }
        h as u16
    }

    fn tray_menu_index_at_y(py: i32) -> Option<usize> {
        let mut cy = 4i32;
        for (idx, item) in LINUX_TRAY_MENU_ITEMS.iter().enumerate() {
            if item.sep_before {
                cy += 7;
            }
            if py >= cy && py < cy + TRAY_MENU_ROW_H {
                return Some(idx);
            }
            cy += TRAY_MENU_ROW_H;
        }
        None
    }

    fn open_tray_menu(&mut self, conn: &RustConnection, screen_num: usize, root_x: i16, root_y: i16) {
        self.close_tray_menu(conn);
        let screen = &conn.setup().roots[screen_num];
        let sw = screen.width_in_pixels as i32;
        let sh = screen.height_in_pixels as i32;
        let mw_w = TRAY_MENU_W;
        let mw_h = Self::tray_menu_height();
        let x = (root_x as i32).min(sw - mw_w as i32 - 6).max(4) as i16;
        let y = if (root_y as i32) + mw_h as i32 + 8 > sh {
            ((root_y as i32) - mw_h as i32 - 4).max(4) as i16
        } else {
            (root_y as i32 + 4).min(sh - mw_h as i32 - 4).max(4) as i16
        };
        let Ok(mw) = conn.generate_id() else { return };
        let Ok(gc) = conn.generate_id() else { return };
        let aux = CreateWindowAux::new()
            .background_pixel(screen.black_pixel)
            .border_pixel(0)
            .override_redirect(1)
            .event_mask(
                EventMask::EXPOSURE
                    | EventMask::BUTTON_PRESS
                    | EventMask::POINTER_MOTION
                    | EventMask::LEAVE_WINDOW
                    | EventMask::FOCUS_CHANGE,
            );
        if conn
            .create_window(
                screen.root_depth,
                mw,
                screen.root,
                x,
                y,
                mw_w,
                mw_h,
                0,
                WindowClass::INPUT_OUTPUT,
                screen.root_visual,
                &aux,
            )
            .is_err()
        {
            return;
        }
        if conn.create_gc(gc, mw, &CreateGCAux::new()).is_err() {
            let _ = conn.destroy_window(mw);
            return;
        }
        let _ = conn.map_window(mw);
        let _ = conn.set_input_focus(InputFocus::POINTER_ROOT, mw, CURRENT_TIME);
        let _ = conn.flush();
        self.menu_win = Some(mw);
        self.menu_gc = Some(gc);
        self.menu_hover_idx = None;
        self.paint_tray_menu(conn, screen_num);
    }

    fn paint_tray_menu(&self, conn: &RustConnection, screen_num: usize) {
        let (Some(mw), Some(gc)) = (self.menu_win, self.menu_gc) else {
            return;
        };
        let depth = conn.setup().roots[screen_num].root_depth;
        let w = TRAY_MENU_W as i32;
        let h = Self::tray_menu_height() as i32;
        let Ok(mut surf) = ImageSurface::create(Format::ARgb32, w, h) else {
            return;
        };
        let pal = ThemePalette::for_dark(self.dark_mode);
        if let Ok(cr) = CairoCtx::new(&surf) {
            cr.set_source_rgba(pal.bg.0, pal.bg.1, pal.bg.2, 1.0);
            let _ = cr.paint();
            cr.rectangle(0.5, 0.5, w as f64 - 1.0, h as f64 - 1.0);
            cr.set_source_rgba(pal.line_2.0, pal.line_2.1, pal.line_2.2, 1.0);
            cr.set_line_width(1.0);
            let _ = cr.stroke();

            let mut cy = 4.0;
            for (idx, item) in LINUX_TRAY_MENU_ITEMS.iter().enumerate() {
                if item.sep_before {
                    let _ = draw_divider(&cr, 8.0, w as f64 - 8.0, cy + 3.0, &pal);
                    cy += 7.0;
                }
                let is_hov = self.menu_hover_idx == Some(idx);
                if is_hov {
                    rounded_rect(&cr, 4.0, cy + 1.0, w as f64 - 8.0, TRAY_MENU_ROW_H as f64 - 2.0, 2.5);
                    cr.set_source_rgba(pal.hover.0, pal.hover.1, pal.hover.2, 1.0);
                    let _ = cr.fill();
                }
                let txt_col = if item.event == LinuxTaskbarEvent::ExitApp {
                    pal.bad
                } else if is_hov {
                    pal.ink
                } else {
                    pal.ink_2
                };
                let display = if item.is_check_taskbar {
                    if self.show_in_taskbar_always {
                        "✓ Show in Taskbar Always"
                    } else {
                        "☐ Show in Taskbar Always"
                    }
                } else {
                    item.label
                };
                draw_text_single_line(
                    &cr,
                    10.0,
                    cy + 5.0,
                    w as f64 - 20.0,
                    display,
                    if idx == 0 { "Cantarell Bold 8.4" } else { "Cantarell 8.3" },
                    txt_col,
                );
                cy += TRAY_MENU_ROW_H as f64;
            }
        }
        surf.flush();
        if let Ok(data) = surf.data() {
            let _ = conn.put_image(ImageFormat::Z_PIXMAP, mw, gc, w as u16, h as u16, 0, 0, 0, depth, &data);
            let _ = conn.flush();
        };
    }

    fn set_dark_mode(&mut self, dark_mode: bool) {
        self.dark_mode = dark_mode;
    }

    fn set_taskbar_visible(
        &mut self,
        conn: &RustConnection,
        screen_num: usize,
        visible: bool,
        show_in_taskbar_always: bool,
    ) {
        self.show_in_taskbar_always = show_in_taskbar_always;
        if self.taskbar_visible == visible {
            return;
        }
        self.taskbar_visible = visible;
        let root = conn.setup().roots[screen_num].root;
        if !visible {
            let _ = conn.unmap_window(self.taskbar_win);
            let unmap = UnmapNotifyEvent {
                response_type: UNMAP_NOTIFY_EVENT,
                sequence: 0,
                event: root,
                window: self.taskbar_win,
                from_configure: false,
            };
            let _ = conn.send_event(
                false,
                root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                unmap,
            );
            let _ = conn.flush();
        } else {
            Self::set_iconic_wm_hints(conn, self.taskbar_win);
            self.ignore_until = Instant::now() + Duration::from_millis(900);
            let _ = conn.map_window(self.taskbar_win);
            self.send_iconify(conn, screen_num);
            let _ = conn.flush();
        }
    }

    fn is_taskbar_hidden(&self, conn: &RustConnection) -> bool {
        if self.net_wm_state == 0 || self.net_wm_state_hidden == 0 {
            return true;
        }
        conn.get_property(
            false,
            self.taskbar_win,
            self.net_wm_state,
            AtomEnum::ATOM,
            0,
            32,
        )
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| {
            r.value32()
                .map(|mut it| it.any(|a| a == self.net_wm_state_hidden))
        })
        .unwrap_or(true)
    }

    fn handle_event(
        &mut self,
        conn: &RustConnection,
        screen_num: usize,
        ev: &Event,
    ) -> LinuxTaskbarEvent {
        match ev {
            Event::ClientMessage(cm)
                if cm.window == self.taskbar_win
                    && cm.type_ == self.wm_protocols
                    && cm.data.as_data32()[0] == self.wm_delete_window =>
            {
                LinuxTaskbarEvent::ExitApp
            }
            Event::ClientMessage(cm)
                if self.exalted_activate != 0
                    && cm.window == self.taskbar_win
                    && cm.type_ == self.exalted_activate =>
            {
                LinuxTaskbarEvent::RestoreDashboard
            }
            Event::FocusIn(f) if f.event == self.taskbar_win => {
                if self.taskbar_visible && Instant::now() >= self.ignore_until {
                    self.ignore_until = Instant::now() + Duration::from_millis(500);
                    self.send_iconify(conn, screen_num);
                    let _ = conn.flush();
                    LinuxTaskbarEvent::RestoreDashboard
                } else {
                    LinuxTaskbarEvent::None
                }
            }
            Event::PropertyNotify(p)
                if p.window == self.taskbar_win && p.atom == self.net_wm_state =>
            {
                if self.taskbar_visible
                    && Instant::now() >= self.ignore_until
                    && !self.is_taskbar_hidden(conn)
                {
                    self.ignore_until = Instant::now() + Duration::from_millis(500);
                    self.send_iconify(conn, screen_num);
                    let _ = conn.flush();
                    LinuxTaskbarEvent::RestoreDashboard
                } else {
                    LinuxTaskbarEvent::None
                }
            }
            Event::Expose(e) if Some(e.window) == self.tray_win => {
                self.paint_tray_icon(conn, screen_num);
                LinuxTaskbarEvent::None
            }
            Event::ButtonPress(b) if Some(b.event) == self.tray_win => {
                if b.detail == 1 {
                    self.close_tray_menu(conn);
                    LinuxTaskbarEvent::RestoreDashboard
                } else if b.detail == 3 {
                    self.open_tray_menu(conn, screen_num, b.root_x, b.root_y);
                    LinuxTaskbarEvent::None
                } else {
                    LinuxTaskbarEvent::None
                }
            }
            Event::Expose(e) if Some(e.window) == self.menu_win => {
                self.paint_tray_menu(conn, screen_num);
                LinuxTaskbarEvent::None
            }
            Event::MotionNotify(m) if Some(m.event) == self.menu_win => {
                let next = Self::tray_menu_index_at_y(m.event_y as i32);
                if next != self.menu_hover_idx {
                    self.menu_hover_idx = next;
                    self.paint_tray_menu(conn, screen_num);
                }
                LinuxTaskbarEvent::None
            }
            Event::LeaveNotify(l) if Some(l.event) == self.menu_win => {
                if self.menu_hover_idx.is_some() {
                    self.menu_hover_idx = None;
                    self.paint_tray_menu(conn, screen_num);
                }
                LinuxTaskbarEvent::None
            }
            Event::FocusOut(f) if Some(f.event) == self.menu_win => {
                self.close_tray_menu(conn);
                LinuxTaskbarEvent::None
            }
            Event::ButtonPress(b) if Some(b.event) == self.menu_win => {
                let chosen = Self::tray_menu_index_at_y(b.event_y as i32)
                    .map(|idx| LINUX_TRAY_MENU_ITEMS[idx].event)
                    .unwrap_or(LinuxTaskbarEvent::None);
                self.close_tray_menu(conn);
                chosen
            }
            _ => LinuxTaskbarEvent::None,
        }
    }

    fn destroy(&mut self, conn: &RustConnection, screen_num: usize) {
        self.close_tray_menu(conn);
        self.destroy_tray_icon(conn);
        if self.exalted_instance != 0 {
            let root = conn.setup().roots[screen_num].root;
            let _ = conn.delete_property(root, self.exalted_instance);
        }
        let _ = conn.destroy_window(self.taskbar_win);
        let _ = conn.flush();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResizeEdge {
    Right,
    Bottom,
    BottomRight,
}

struct DashboardRuntime {
    #[cfg(target_os = "linux")]
    conn: RustConnection,
    #[cfg(target_os = "linux")]
    screen_num: usize,
    #[cfg(target_os = "linux")]
    win: Window,
    #[cfg(target_os = "linux")]
    gc: u32,
    #[cfg(target_os = "linux")]
    keymap: HashMap<u8, (u32, u32)>,
    #[cfg(target_os = "linux")]
    linux_taskbar: Option<LinuxTaskbarTrayHost>,
    #[cfg(target_os = "linux")]
    preview_win: Option<Window>,
    #[cfg(target_os = "linux")]
    preview_gc: Option<u32>,
    #[cfg(target_os = "linux")]
    preview_depth: u8,
    #[cfg(target_os = "linux")]
    preview_visual: Visualid,
    #[cfg(target_os = "linux")]
    preview_colormap: Option<u32>,
    #[cfg(target_os = "linux")]
    preview_w: u16,
    #[cfg(target_os = "linux")]
    preview_h: u16,
    #[cfg(target_os = "windows")]
    win: crate::win32_overlay::Win32LayeredWindow,
    #[cfg(target_os = "windows")]
    taskbar_host: Option<crate::win32_overlay::Win32TaskbarTrayHost>,
    #[cfg(target_os = "windows")]
    preview_win: Option<crate::win32_overlay::Win32LayeredWindow>,
    preview_mapped: bool,
    preview_surface: Option<ImageSurface>,
    in_tray: bool,
    mapped: bool,
    input_shape: InputShape,
    width: u16,
    height: u16,
    win_x: i32,
    win_y: i32,
    opacity: f64,
    game_window_title: String,
    last_anchor: Option<GameWindowInfo>,
    anchor_stale: bool,
    user_opened_once: bool,
    custom_pos: Option<(i32, i32)>,
    drag_offset: Option<(i32, i32)>,
    hud_drag: Option<(i32, i32, i32, i32, Option<UiAction>, bool)>, // (start_rx, start_ry, start_wx, start_wy, pending_action, moved)
    hud_opacity_drag: Option<(f64, f64, bool)>, // (origin, span, vertical)
    hud_resize_drag: Option<(ResizeEdge, i32, i32, i32, i32, f64)>, // (edge, start_rx, start_ry, start_bw, start_bh, start_scale)
    last_hud_grip_click: Option<Instant>,
    last_hud_resize_click: Option<Instant>,
    resize_drag: Option<(ResizeEdge, i32, i32, i32, i32)>,
    last_resize_paint: Instant,
    last_title_click: Option<Instant>,
    last_grip_click: Option<Instant>,
    just_closed_to_game: Option<Instant>,
    effect_tx: mpsc::Sender<DashboardEffect>,
    trade_tx: TradeWorkRouter,
    icon_tx: mpsc::Sender<IconWorkReq>,
    trade_rx: mpsc::Receiver<TradeWorkResp>,
    worker_joins: Vec<thread::JoinHandle<()>>,
    stat_index: HashMap<String, String>,
    next_request_id: u64,
    cached_surface: Option<ImageSurface>,
    state: DashboardState,
    hitboxes: Vec<HitBox>,
    dirty: bool,
    last_hud_tick: Instant,
    last_cursor_blink: Instant,
    last_loading_tick: Instant,
    last_auto_update_check: Instant,
    auto_update_attempted: bool,
    manual_update_check: bool,
}

impl DashboardRuntime {
    #[cfg(target_os = "windows")]
    fn connect(
        game_window_title: String,
        opacity: f64,
        effect_tx: mpsc::Sender<DashboardEffect>,
        wake_target: WakeTarget,
    ) -> Result<Self> {
        let widgets = load_widgets_config();
        let width = widgets.window_width.clamp(680, 1280) as u16;
        let height = widgets.window_height.clamp(480, 940) as u16;
        let win = crate::win32_overlay::Win32LayeredWindow::create(
            width as i32,
            height as i32,
            crate::win32_overlay::Win32InputMode::ClickThrough,
        )?;
        let taskbar_host = crate::win32_overlay::Win32TaskbarTrayHost::create(
            widgets.show_in_taskbar_always && !widgets.minimize_to_tray,
            widgets.show_in_taskbar_always,
        )
        .ok();
        let saved_pos = match (widgets.window_pos_x, widgets.window_pos_y) {
            (Some(px), Some(py)) => Some((px, py)),
            _ => None,
        };
        let initial_trade = TradeClient::new();
        let stat_index = initial_trade.stat_index.clone();
        let static_icons = initial_trade.static_icons.clone();
        let league_for_warmup = widgets.trade_league.clone();
        let mut state = DashboardState::new(widgets, initial_trade.leagues, initial_trade.economy);
        state.stat_index = stat_index.clone();
        state.static_icons = static_icons;
        let just_updated = std::env::var_os("EXALTED_UI_JUST_UPDATED").is_some();
        if just_updated {
            state.status_banner = Some(format!("Updated to Exalted-UI v{APP_VERSION}!"));
        }
        let (trade_tx, icon_tx, trade_rx, worker_joins) = spawn_trade_worker(wake_target);
        let _ = trade_tx.send(TradeWorkReq::Warmup {
            league: league_for_warmup,
            force: false,
        });
        let _ = trade_tx.send(TradeWorkReq::CheckForUpdates);
        Ok(Self {
            win,
            taskbar_host,
            preview_win: None,
            preview_mapped: false,
            preview_surface: None,
            in_tray: false,
            mapped: false,
            input_shape: InputShape::ClickThrough,
            width,
            height,
            win_x: 80,
            win_y: 50,
            opacity,
            game_window_title,
            last_anchor: None,
            anchor_stale: true,
            user_opened_once: just_updated,
            custom_pos: saved_pos,
            drag_offset: None,
            hud_drag: None,
            hud_opacity_drag: None,
            hud_resize_drag: None,
            last_hud_grip_click: None,
            last_hud_resize_click: None,
            resize_drag: None,
            last_resize_paint: Instant::now(),
            last_title_click: None,
            last_grip_click: None,
            just_closed_to_game: None,
            effect_tx,
            trade_tx,
            icon_tx,
            trade_rx,
            worker_joins,
            stat_index,
            next_request_id: 1,
            cached_surface: None,
            state,
            hitboxes: Vec::new(),
            dirty: just_updated,
            last_hud_tick: Instant::now(),
            last_cursor_blink: Instant::now(),
            last_loading_tick: Instant::now(),
            last_auto_update_check: Instant::now(),
            auto_update_attempted: false,
            manual_update_check: false,
        })
    }

    #[cfg(target_os = "linux")]
    fn connect(
        game_window_title: String,
        opacity: f64,
        effect_tx: mpsc::Sender<DashboardEffect>,
        wake_write_fd: WakeTarget,
    ) -> Result<Self> {
        let (conn, screen_num) =
            RustConnection::connect(None).context("failed connecting dashboard to X11")?;
        let screen = &conn.setup().roots[screen_num];
        let root = screen.root;

        let (depth, visual_id, colormap_opt) = match find_argb_visual(&conn, screen_num) {
            Some(vid) => {
                let cmap = conn.generate_id()?;
                conn.create_colormap(ColormapAlloc::NONE, cmap, root, vid)?;
                (32u8, vid, Some(cmap))
            }
            None => (screen.root_depth, screen.root_visual, None),
        };

        let widgets = load_widgets_config();
        let win = conn.generate_id()?;
        let width = widgets.window_width.clamp(680, 1280) as u16;
        let height = widgets.window_height.clamp(480, 940) as u16;
        let mut aux = CreateWindowAux::new()
            .background_pixel(0)
            .border_pixel(0)
            .override_redirect(1)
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
        if let Some(cmap) = colormap_opt {
            aux = aux.colormap(cmap);
        }

        conn.create_window(
            depth,
            win,
            root,
            0,
            0,
            width,
            height,
            0,
            WindowClass::INPUT_OUTPUT,
            visual_id,
            &aux,
        )?;
        let _ = conn.xfixes_query_version(5, 0).ok().and_then(|c| c.reply().ok());
        let gc = conn.generate_id()?;
        conn.create_gc(gc, win, &CreateGCAux::new())?;
        conn.flush()?;

        let linux_taskbar = LinuxTaskbarTrayHost::create(
            &conn,
            screen_num,
            widgets.show_in_taskbar_always && !widgets.minimize_to_tray,
            widgets.show_in_taskbar_always,
            widgets.dark_mode,
        )
        .ok();
        let keymap = build_x11_keymap(&conn);
        let initial_trade = TradeClient::new();
        let stat_index = initial_trade.stat_index.clone();
        let static_icons = initial_trade.static_icons.clone();
        let league_for_warmup = widgets.trade_league.clone();
        let saved_pos = match (widgets.window_pos_x, widgets.window_pos_y) {
            (Some(px), Some(py)) => Some((px, py)),
            _ => None,
        };
        let mut state = DashboardState::new(widgets, initial_trade.leagues, initial_trade.economy);
        state.stat_index = stat_index.clone();
        state.static_icons = static_icons;
        let just_updated = std::env::var_os("EXALTED_UI_JUST_UPDATED").is_some();
        if just_updated {
            state.status_banner = Some(format!("Updated to Exalted-UI v{APP_VERSION}!"));
        }

        // Spawn lightweight non-blocking background Trade2 / Economy / Icon workers & warm up caches silently!
        let (trade_tx, icon_tx, trade_rx, worker_joins) = spawn_trade_worker(wake_write_fd);
        let _ = trade_tx.send(TradeWorkReq::Warmup {
            league: league_for_warmup,
            force: false,
        });
        let _ = trade_tx.send(TradeWorkReq::CheckForUpdates);

        let mut rt = Self {
            conn,
            screen_num,
            win,
            gc,
            mapped: false,
            input_shape: InputShape::FullWindow,
            width,
            height,
            win_x: 80,
            win_y: 50,
            opacity,
            game_window_title,
            last_anchor: None,
            anchor_stale: true,
            user_opened_once: just_updated,
            custom_pos: saved_pos,
            drag_offset: None,
            hud_drag: None,
            hud_opacity_drag: None,
            hud_resize_drag: None,
            last_hud_grip_click: None,
            last_hud_resize_click: None,
            resize_drag: None,
            last_resize_paint: Instant::now(),
            last_title_click: None,
            last_grip_click: None,
            just_closed_to_game: None,
            effect_tx,
            trade_tx,
            icon_tx,
            trade_rx,
            worker_joins,
            stat_index,
            next_request_id: 1,
            cached_surface: None,
            state,
            hitboxes: Vec::new(),
            keymap,
            linux_taskbar,
            preview_win: None,
            preview_gc: None,
            preview_depth: depth,
            preview_visual: visual_id,
            preview_colormap: colormap_opt,
            preview_mapped: false,
            preview_w: 0,
            preview_h: 0,
            preview_surface: None,
            in_tray: false,
            dirty: just_updated,
            last_hud_tick: Instant::now(),
            last_cursor_blink: Instant::now(),
            last_loading_tick: Instant::now(),
            last_auto_update_check: Instant::now(),
            auto_update_attempted: false,
            manual_update_check: false,
        };
        rt.apply_input_shape(InputShape::ClickThrough);
        Ok(rt)
    }

    fn apply_input_shape(&mut self, shape: InputShape) {
        #[cfg(target_os = "linux")]
        {
            match shape {
                InputShape::ClickThrough => {
                    if let Ok(region) = self.conn.generate_id() {
                        let _ = self.conn.xfixes_create_region(region, &[]);
                        let _ = self.conn.xfixes_set_window_shape_region(
                            self.win,
                            ShapeKind::INPUT,
                            0,
                            0,
                            region,
                        );
                        let _ = self.conn.xfixes_destroy_region(region);
                    }
                }
                InputShape::TopBar(w, h) => {
                    if let Ok(region) = self.conn.generate_id() {
                        let rect = Rectangle {
                            x: 0,
                            y: 0,
                            width: w,
                            height: h,
                        };
                        let _ = self.conn.xfixes_create_region(region, &[rect]);
                        let _ = self.conn.xfixes_set_window_shape_region(
                            self.win,
                            ShapeKind::INPUT,
                            0,
                            0,
                            region,
                        );
                        let _ = self.conn.xfixes_destroy_region(region);
                    }
                }
                InputShape::FullWindow => {
                    let _ = self.conn.xfixes_set_window_shape_region(
                        self.win,
                        ShapeKind::INPUT,
                        0,
                        0,
                        x11rb::NONE,
                    );
                }
            }
            let _ = self.conn.sync();
        }
        #[cfg(target_os = "windows")]
        {
            use crate::win32_overlay::Win32InputMode;
            let mode = match shape {
                InputShape::ClickThrough => Win32InputMode::ClickThrough,
                InputShape::FullWindow => Win32InputMode::FullWindow,
                InputShape::TopBar(w, h) => Win32InputMode::TopBarRect(w as i32, h as i32),
            };
            self.win.set_input_mode(mode);
        }
        self.input_shape = shape;
    }

    fn screen_dims(&self) -> (i32, i32) {
        #[cfg(target_os = "linux")]
        {
            let screen = &self.conn.setup().roots[self.screen_num];
            (screen.width_in_pixels as i32, screen.height_in_pixels as i32)
        }
        #[cfg(target_os = "windows")]
        {
            crate::win32_overlay::screen_size()
        }
    }

    fn move_win_fast(&mut self, new_x: i32, new_y: i32) {
        self.win_x = new_x;
        self.win_y = new_y;
        #[cfg(target_os = "linux")]
        {
            let _ = self
                .conn
                .configure_window(self.win, &ConfigureWindowAux::new().x(new_x).y(new_y));
            let _ = self.conn.flush();
        }
        #[cfg(target_os = "windows")]
        {
            self.win.move_to(new_x, new_y);
        }
    }

    #[cfg(target_os = "windows")]
    fn run_loop(&mut self, rx: mpsc::Receiver<DashboardCommand>) {
        use crate::win32_overlay::{drain_win32_events, pump_messages, wait_for_messages};
        loop {
            let mut should_exit = false;
            while let Ok(cmd) = rx.try_recv() {
                if !self.handle_command(cmd) {
                    should_exit = true;
                    break;
                }
            }
            if should_exit {
                break;
            }
            while let Ok(resp) = self.trade_rx.try_recv() {
                self.handle_trade_response(resp);
            }
            pump_messages();
            for (_hwnd, ev) in drain_win32_events() {
                self.handle_win32_event(ev);
            }

            if self.state.runs.is_running()
                && (self.state.interactive && self.state.tab == DashboardTab::XpAndTimer
                    || self.state.widgets.stopwatch_pinned)
                && self.last_hud_tick.elapsed() >= Duration::from_millis(200)
            {
                self.dirty = true;
                self.last_hud_tick = Instant::now();
            }

            let blink_active = self.state.interactive && self.state.text_focus != TextFocus::None;
            if blink_active && self.last_cursor_blink.elapsed() >= Duration::from_millis(520) {
                self.state.cursor_visible = !self.state.cursor_visible;
                self.last_cursor_blink = Instant::now();
                self.dirty = true;
            }
            let loading_active = self.state.interactive && self.state.has_active_loading();
            if loading_active && self.last_loading_tick.elapsed() >= Duration::from_millis(280) {
                self.state.loading_anim_tick = self.state.loading_anim_tick.wrapping_add(1);
                if self.state.has_due_icon_retries() {
                    self.ensure_visible_icons_queued();
                }
                self.last_loading_tick = Instant::now();
                self.dirty = true;
            }
            if self.state.widgets.auto_update_enabled
                && !self.auto_update_attempted
                && self.last_auto_update_check.elapsed() >= Duration::from_secs(1800)
            {
                self.last_auto_update_check = Instant::now();
                let _ = self.trade_tx.send(TradeWorkReq::CheckForUpdates);
            }

            if self.dirty {
                self.dirty = false;
                let _ = self.render_and_present();
            }

            let timeout_ms = if self.state.runs.is_running()
                && (self.state.interactive || self.state.widgets.stopwatch_pinned)
            {
                200
            } else if loading_active {
                280
            } else if blink_active {
                520
            } else {
                u32::MAX
            };
            wait_for_messages(timeout_ms);
        }
        self.shutdown_workers();
        self.unmap();
    }

    #[cfg(target_os = "linux")]
    fn run_loop(&mut self, rx: mpsc::Receiver<DashboardCommand>, wake_read_fd: i32) {
        let x_fd = self.conn.stream().as_raw_fd();
        loop {
            let mut should_exit = false;
            while let Ok(cmd) = rx.try_recv() {
                if !self.handle_command(cmd) {
                    should_exit = true;
                    break;
                }
            }
            if should_exit {
                break;
            }

            // Drain completed non-blocking background Trade2 / Economy worker responses immediately!
            while let Ok(resp) = self.trade_rx.try_recv() {
                self.handle_trade_response(resp);
            }

            while let Ok(Some(ev)) = self.conn.poll_for_event() {
                self.handle_x11_event(ev);
            }

            // Refresh timer tick when an active dungeon run is running & visible.
            if self.state.runs.is_running()
                && (self.state.interactive && self.state.tab == DashboardTab::XpAndTimer
                    || self.state.widgets.stopwatch_pinned)
                && self.last_hud_tick.elapsed() >= Duration::from_millis(200)
            {
                self.dirty = true;
                self.last_hud_tick = Instant::now();
            }

            // Smooth 520ms blinking text cursor ONLY while a text/search input is actively focused!
            let blink_active = self.state.interactive && self.state.text_focus != TextFocus::None;
            if blink_active && self.last_cursor_blink.elapsed() >= Duration::from_millis(520) {
                self.state.cursor_visible = !self.state.cursor_visible;
                self.last_cursor_blink = Instant::now();
                self.dirty = true;
            }
            let loading_active = self.state.interactive && self.state.has_active_loading();
            if loading_active && self.last_loading_tick.elapsed() >= Duration::from_millis(280) {
                self.state.loading_anim_tick = self.state.loading_anim_tick.wrapping_add(1);
                if self.state.has_due_icon_retries() {
                    self.ensure_visible_icons_queued();
                }
                self.last_loading_tick = Instant::now();
                self.dirty = true;
            }
            if self.state.widgets.auto_update_enabled
                && !self.auto_update_attempted
                && self.last_auto_update_check.elapsed() >= Duration::from_secs(1800)
            {
                self.last_auto_update_check = Instant::now();
                let _ = self.trade_tx.send(TradeWorkReq::CheckForUpdates);
            }

            if self.dirty {
                self.dirty = false;
                let _ = self.render_and_present();
            }

            // True 0.0% idle CPU when no run timer, loading shimmer, or text focus is active!
            let timeout_ms = if self.state.runs.is_running()
                && (self.state.interactive || self.state.widgets.stopwatch_pinned)
            {
                200
            } else if loading_active {
                280
            } else if blink_active {
                520
            } else {
                -1
            };

            let mut pfds = [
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
            let rc = unsafe { libc::poll(pfds.as_mut_ptr(), 2, timeout_ms) };
            if rc < 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                break;
            }
            if (pfds[1].revents & libc::POLLIN) != 0 {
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
        self.shutdown_workers();
        self.unmap();
        if let Some(ref mut tb) = self.linux_taskbar {
            tb.destroy(&self.conn, self.screen_num);
        }
    }

    fn sync_taskbar_visibility(&mut self) {
        let show_taskbar = !self.in_tray
            && (self.state.widgets.show_in_taskbar_always || self.state.interactive);
        #[cfg(target_os = "windows")]
        if let Some(ref mut host) = self.taskbar_host {
            host.set_taskbar_visible(show_taskbar, self.state.widgets.show_in_taskbar_always);
        }
        #[cfg(target_os = "linux")]
        if let Some(ref mut tb) = self.linux_taskbar {
            tb.set_dark_mode(self.state.widgets.dark_mode);
            tb.set_taskbar_visible(
                &self.conn,
                self.screen_num,
                show_taskbar,
                self.state.widgets.show_in_taskbar_always,
            );
        }
    }

    fn set_tray_mode(&mut self, in_tray: bool) {
        self.in_tray = in_tray;
        self.sync_taskbar_visibility();
    }

    fn restore_from_taskbar_or_tray(&mut self, _force_taskbar: bool) {
        self.in_tray = false;
        self.user_opened_once = true;
        self.anchor_stale = true;
        self.state.interactive = true;
        self.state.hover_pos = None;
        self.state.text_focus = TextFocus::None;
        self.state.equipped_store = load_equipped_store();
        self.ensure_economy_loaded(false);
        self.sync_taskbar_visibility();
        self.dirty = true;
    }

    fn shutdown_workers(&mut self) {
        let _ = self.trade_tx.send(TradeWorkReq::Shutdown);
        for _ in 0..ICON_WORKER_THREADS {
            let _ = self.icon_tx.send(IconWorkReq::Shutdown);
        }
        for j in self.worker_joins.drain(..) {
            let _ = j.join();
        }
    }

    fn handle_trade_response(&mut self, resp: TradeWorkResp) {
        match resp {
            TradeWorkResp::EconomySynced {
                leagues,
                economy,
                stat_index,
                static_icons,
                announce,
            } => {
                if !leagues.is_empty() {
                    self.state.leagues = leagues;
                }
                if !stat_index.is_empty() {
                    self.state.stat_index = stat_index.clone();
                    self.stat_index = stat_index;
                    if let Some(ref mut pc) = self.state.price_check {
                        pc.hydrate_missing_stat_ids(&self.stat_index);
                    }
                }
                if !static_icons.is_empty() {
                    self.state.static_icons = static_icons;
                    // Immediately hydrate any visible currency/orb/rune icons (e.g. Divine Orb)!
                    self.ensure_visible_icons_queued();
                }
                if let Some(db) = economy {
                    let count = db.items.len();
                    if let Some(ref mut pc) = self.state.price_check {
                        if pc.economy_match.is_none() {
                            pc.economy_match = db
                                .find_exact(&pc.item.name, pc.item.base_type.as_deref())
                                .cloned();
                        }
                        pc.divine_to_exalted = db.divine_to_exalted;
                        pc.divine_to_chaos = db.divine_to_chaos;
                    }
                    self.state.market_query.divine_to_exalted = db.divine_to_exalted;
                    self.state.market_query.divine_to_chaos = db.divine_to_chaos;
                    self.state.economy = Some(db);
                    if announce {
                        self.state.status_banner =
                            Some(format!("Synced {count} live PoE2 market items"));
                    }
                }
                if self.state.interactive {
                    self.dirty = true;
                }
            }
            TradeWorkResp::TradeSearchDone { request_id, result } => {
                if let Some(ref mut pc) = self.state.price_check {
                    if pc.request_id == request_id {
                        let was_load_more = self.state.price_loading_more;
                        let prev_len = pc
                            .trade_result
                            .as_ref()
                            .map(|r| r.listings.len())
                            .unwrap_or(0);
                        pc.is_searching = false;
                        self.state.price_loading_more = false;
                        self.state.price_search_started_at = None;
                        if !was_load_more {
                            self.state.price_selected_listing = None;
                            self.state.price_listing_scroll = 0;
                        }
                        match result {
                            Ok(res) => {
                                if was_load_more && res.listings.len() > prev_len {
                                    // Gently advance scroll so newly loaded sellers appear in view
                                    self.state.price_listing_scroll =
                                        prev_len.saturating_sub(3);
                                }
                                let est_summary = res.estimate.as_ref().map(|e| {
                                    format!(
                                        "Est {} · {} hits",
                                        e.median_label, res.total_matches
                                    )
                                });
                                let est_ex = res.estimate.as_ref().map(|e| {
                                    parse_estimate_label_to_ex(
                                        &e.median_label,
                                        pc.divine_to_exalted,
                                        pc.divine_to_chaos,
                                    )
                                });
                                let item_raw_for_hist = pc.raw_text.clone();
                                let item_clone_for_run = pc.item.clone();
                                pc.trade_result = Some(res);
                                pc.error_message = None;
                                if let Some(val_ex) = est_ex.filter(|&v| v > 0.0) {
                                    self.state.runs.update_auto_logged_item_value(
                                        &item_raw_for_hist,
                                        val_ex,
                                    );
                                    let _ = self.state.runs.maybe_auto_log_price_checked_item(
                                        &item_raw_for_hist,
                                        &item_clone_for_run,
                                        val_ex,
                                    );
                                }
                                if let Some(summary) = est_summary {
                                    if let Some(h) = self
                                        .state
                                        .widgets
                                        .price_history
                                        .iter_mut()
                                        .find(|h| h.raw_text == item_raw_for_hist)
                                    {
                                        h.summary = summary;
                                        let _ = save_widgets_config(&self.state.widgets);
                                    }
                                }
                            }
                            Err(e) => {
                                pc.error_message = Some(e);
                            }
                        }
                        self.ensure_visible_icons_queued();
                        self.dirty = true;
                    }
                }
            }
            TradeWorkResp::ItemIconDone {
                cache_key,
                alias_key,
                png_bytes,
            } => {
                self.state.icon_pending.remove(&cache_key);
                if self.state.icon_pending.is_empty() {
                    self.state.icons_loading_started_at = None;
                }
                if let Some(bytes) = png_bytes {
                    self.state.icon_retry_after.remove(&cache_key);
                    self.state.icon_fail_counts.remove(&cache_key);
                    if let Ok(surf) = ImageSurface::create_from_png(&mut Cursor::new(&bytes)) {
                        self.state.insert_icon_surface(cache_key, surf);
                        if let Some(alias) = alias_key {
                            if !self.state.icon_surfaces.contains_key(&alias) {
                                if let Ok(s2) =
                                    ImageSurface::create_from_png(&mut Cursor::new(&bytes))
                                {
                                    self.state.insert_icon_surface(alias, s2);
                                }
                            }
                        }
                        if self.state.interactive {
                            self.dirty = true;
                        }
                    } else {
                        let fails = self.state.icon_fail_counts.entry(cache_key.clone()).or_insert(0);
                        *fails = fails.saturating_add(1);
                        self.state
                            .icon_retry_after
                            .insert(cache_key, Instant::now() + Duration::from_secs(6));
                    }
                } else {
                    let fails = self.state.icon_fail_counts.entry(cache_key.clone()).or_insert(0);
                    *fails = fails.saturating_add(1);
                    self.state
                        .icon_retry_after
                        .insert(cache_key, Instant::now() + Duration::from_secs(6));
                }
            }
            TradeWorkResp::MarketSearchDone { request_id, result } => {
                if self.state.market_request_id == request_id {
                    self.state.market_is_searching = false;
                    self.state.market_search_started_at = None;
                    match result {
                        Ok(res) => {
                            let prev_sel = self.state.market_selected_idx;
                            let next_sel = if res.listings.is_empty() {
                                None
                            } else {
                                Some(prev_sel.unwrap_or(0).min(res.listings.len() - 1))
                            };
                            self.state.market_result = Some(res);
                            self.state.market_selected_idx = next_sel;
                            self.state.market_error = None;
                            self.ensure_visible_icons_queued();
                        }
                        Err(e) => {
                            self.state.market_error = Some(e);
                        }
                    }
                    self.dirty = true;
                }
            }
            TradeWorkResp::WikiDbSearchDone { request_id, result } => {
                if self.state.info_db_request_id == request_id {
                    self.state.info_db_is_searching = false;
                    self.state.info_db_search_started_at = None;
                    match result {
                        Ok(res) => {
                            let next_sel = if res.entries.is_empty() { None } else { Some(0) };
                            let hit_count = res.entries.len();
                            let first_source = res
                                .entries
                                .first()
                                .map(|e| format!("{} · {}", e.source_category.badge(), e.source_short))
                                .unwrap_or_else(|| "No matches".to_string());
                            let first_page = res.entries.first().map(|e| e.page_name.clone());
                            let q_for_hist = res.query.clone();
                            let f_for_hist = res.filter;
                            self.state.info_db_result = Some(res);
                            self.state.info_db_selected_idx = next_sel;
                            self.state.info_db_error = None;
                            self.ensure_visible_icons_queued();
                            if let Some(pg) = first_page {
                                self.maybe_fetch_wiki_notes(&pg);
                            }
                            // Update summary on the top Info DB history entry with exact match count/source!
                            if let Some(top) = self.state.widgets.info_db_history.first_mut() {
                                if top.query.eq_ignore_ascii_case(&q_for_hist)
                                    && top.filter_id == f_for_hist.id()
                                {
                                    top.summary = if hit_count == 0 {
                                        "0 matches".to_string()
                                    } else if hit_count == 1 {
                                        first_source
                                    } else {
                                        format!("{hit_count} matches · {first_source}")
                                    };
                                    let _ = save_widgets_config(&self.state.widgets);
                                }
                            }
                        }
                        Err(e) => {
                            self.state.info_db_error = Some(e);
                        }
                    }
                    self.dirty = true;
                }
            }
            TradeWorkResp::WikiNotesReady {
                page_name,
                notes,
                granted_sources,
                equipment_props,
                granted_skills,
            } => {
                self.state.info_db_notes_pending.remove(&page_name);
                if let Some(ref mut res) = self.state.info_db_result {
                    for e in &mut res.entries {
                        if e.page_name == page_name {
                            e.extra_notes = notes.clone();
                            if !granted_sources.is_empty() {
                                e.apply_granted_sources(granted_sources.clone());
                            }
                            if !equipment_props.is_empty() {
                                let existing = std::mem::take(&mut e.equipment_props);
                                let mut merged = equipment_props.clone();
                                for p in existing {
                                    if !merged.iter().any(|x| x == &p) {
                                        merged.push(p);
                                    }
                                }
                                e.equipment_props = merged;
                            }
                            if !granted_skills.is_empty() {
                                for gs in &granted_skills {
                                    if !e
                                        .granted_skills
                                        .iter()
                                        .any(|x| x.header.eq_ignore_ascii_case(&gs.header))
                                    {
                                        e.granted_skills.push(gs.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                self.dirty = true;
            }
            TradeWorkResp::UpdateCheckDone(result) => {
                let was_manual = self.manual_update_check;
                self.manual_update_check = false;
                match result {
                    Ok(Some(info)) if info.is_newer => {
                        let ver = info.version.clone();
                        if self.state.widgets.auto_update_enabled
                            && !self.auto_update_attempted
                            && info.can_auto_install()
                        {
                            self.auto_update_attempted = true;
                            self.state.update_status = UpdateCheckStatus::DownloadingBg(ver.clone());
                            if was_manual {
                                self.state.status_banner = Some(format!(
                                    "Downloading Exalted-UI v{ver} in background..."
                                ));
                            }
                            let _ = self
                                .trade_tx
                                .send(TradeWorkReq::StageUpdateBg(Box::new(info)));
                        } else {
                            self.state.update_status = UpdateCheckStatus::UpdateAvailable(info);
                            self.state.status_banner = Some(format!(
                                "Update v{ver} is available from CanaryBuilds! Click Install Update."
                            ));
                        }
                    }
                    Ok(Some(info)) => {
                        self.state.update_status = UpdateCheckStatus::UpToDate(info);
                        if was_manual {
                            self.state.status_banner =
                                Some(format!("Exalted-UI is up to date (v{APP_VERSION})"));
                        }
                    }
                    Ok(None) => {
                        if was_manual {
                            self.state.update_status = UpdateCheckStatus::NoPublishedRelease;
                            self.state.status_banner = Some(format!(
                                "No public release published on CanaryBuilds yet (installed v{APP_VERSION})"
                            ));
                        }
                    }
                    Err(e) => {
                        if was_manual {
                            self.state.status_banner = Some(e.clone());
                            self.state.update_status = UpdateCheckStatus::Error(e);
                        }
                    }
                }
                self.dirty = true;
            }
            TradeWorkResp::UpdateStagedDone(result) => {
                match result {
                    Ok(staged) => {
                        self.state.update_status = UpdateCheckStatus::ReadyToRestart(staged);
                    }
                    Err(e) => {
                        // Allow a future retry if background download failed temporarily.
                        self.auto_update_attempted = false;
                        self.state.update_status = UpdateCheckStatus::Error(e);
                    }
                }
                self.dirty = true;
            }
            TradeWorkResp::UpdateInstallDone(result) => {
                match result {
                    Ok(msg) => {
                        self.state.status_banner = Some(msg.clone());
                        self.state.update_status = UpdateCheckStatus::Installed(msg);
                    }
                    Err(e) => {
                        self.state.status_banner = Some(e.clone());
                        self.state.update_status = UpdateCheckStatus::Error(e);
                    }
                }
                self.dirty = true;
            }
        }
    }

    fn load_or_queue_icon_url(
        &mut self,
        key: String,
        alias_key: Option<String>,
        url: Option<&str>,
    ) {
        if self.state.icon_surfaces.contains_key(&key) {
            self.state.touch_icon(&key);
            return;
        }
        if let Some(bytes) = load_cached_item_icon(&key) {
            if let Ok(surf) = ImageSurface::create_from_png(&mut Cursor::new(&bytes)) {
                self.state.insert_icon_surface(key.clone(), surf);
                if let Some(alias) = alias_key {
                    cache_item_icon_alias(&alias, &bytes);
                    if !self.state.icon_surfaces.contains_key(&alias) {
                        if let Ok(s2) = ImageSurface::create_from_png(&mut Cursor::new(&bytes)) {
                            self.state.insert_icon_surface(alias, s2);
                        }
                    }
                }
                return;
            }
        }
        if !self.state.can_queue_icon(&key) {
            return;
        }
        if let Some(u) = url.filter(|u| u.starts_with("https://")) {
            self.state.icon_pending.insert(key.clone());
            self.state.note_icon_queued();
            let _ = self.icon_tx.send(IconWorkReq::Fetch {
                cache_key: key,
                alias_key,
                url: u.to_string(),
            });
        }
    }

    fn resolve_listing_icon_url(&self, l: &TradeListing) -> Option<String> {
        let key = listing_icon_cache_key(l);
        let failed_once = self.state.icon_fail_counts.get(&key).copied().unwrap_or(0) > 0;
        if !failed_once {
            if let Some(ref u) = l.icon_url {
                return Some(u.clone());
            }
        }
        let nm_low = l.item_name.trim().to_ascii_lowercase();
        let bt_low = l.base_type.trim().to_ascii_lowercase();
        if let Some(u) = self.state.static_icons.get(&nm_low) {
            return Some(u.clone());
        }
        if let Some(u) = self.state.static_icons.get(&bt_low) {
            return Some(u.clone());
        }
        let p_opt = if l.item_name.trim().is_empty() {
            None
        } else {
            Some(l.item_name.as_str())
        };
        let b_opt = if l.base_type.trim().is_empty() {
            None
        } else {
            Some(l.base_type.as_str())
        };
        crate::wiki_db::poe2wiki_fallback_icon_urls(p_opt, b_opt)
            .into_iter()
            .next()
            .or_else(|| l.icon_url.clone())
    }

    fn listing_base_alias(listing: &TradeListing) -> Option<String> {
        if listing.rarity.eq_ignore_ascii_case("unique") || listing.base_type.trim().is_empty() {
            return None;
        }
        Some(base_icon_cache_key(&listing.base_type))
    }

    /// Ensure every item currently visible (or just scrolled into view / selected / loaded via Load More)
    /// has its real icon loaded from disk or queued on the parallel icon worker pool.
    fn ensure_visible_icons_queued(&mut self) {
        match self.state.tab {
            DashboardTab::PriceCheck => {
                // 1) Snapshot Price Check metadata first so borrows never conflict with LRU updates.
                let pc_meta = self.state.price_check.as_ref().map(|pc| {
                    let key = icon_cache_key(&pc.item);
                    let primary = pc
                        .item
                        .name
                        .split(" — ")
                        .next()
                        .unwrap_or(&pc.item.name)
                        .trim()
                        .to_ascii_lowercase();
                    let base_low = pc
                        .item
                        .base_type
                        .as_deref()
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase();
                    let best_listing_url = pc
                        .trade_result
                        .as_ref()
                        .and_then(|res| pick_best_icon_url(&pc.item, res));
                    let mut targets: Vec<(String, Option<String>, Option<String>)> = Vec::new();
                    if let Some(ref res) = pc.trade_result {
                        if let Some(sel) = self.state.price_selected_listing {
                            if let Some(l) = res.listings.get(sel) {
                                targets.push((
                                    listing_icon_cache_key(l),
                                    Self::listing_base_alias(l),
                                    self.resolve_listing_icon_url(l),
                                ));
                            }
                        }
                        let start = self.state.price_listing_scroll.saturating_sub(2);
                        let end = (self.state.price_listing_scroll + 20).min(res.listings.len());
                        for l in &res.listings[start.min(end)..end] {
                            targets.push((
                                listing_icon_cache_key(l),
                                Self::listing_base_alias(l),
                                self.resolve_listing_icon_url(l),
                            ));
                        }
                    }
                    (
                        key,
                        primary,
                        base_low,
                        best_listing_url,
                        pc.is_searching,
                        pc.league.clone(),
                        pc.item.clone(),
                        targets,
                    )
                });

                if let Some((
                    key,
                    primary,
                    base_low,
                    best_listing_url,
                    is_searching,
                    league,
                    item,
                    targets,
                )) = pc_meta
                {
                    if self.state.icon_surfaces.contains_key(&key) {
                        self.state.touch_icon(&key);
                    } else if let Some(bytes) = load_cached_item_icon(&key) {
                        if let Ok(surf) = ImageSurface::create_from_png(&mut Cursor::new(bytes)) {
                            self.state.insert_icon_surface(key, surf);
                        }
                    } else if self.state.can_queue_icon(&key) {
                        let static_url = self
                            .state
                            .static_icons
                            .get(&primary)
                            .or_else(|| self.state.static_icons.get(&base_low))
                            .cloned();
                        if let Some(url) = static_url {
                            self.state.icon_pending.insert(key.clone());
                            let _ = self.icon_tx.send(IconWorkReq::Fetch {
                                cache_key: key,
                                alias_key: None,
                                url,
                            });
                        } else if let Some(url) = best_listing_url {
                            self.state.icon_pending.insert(key.clone());
                            let _ = self.icon_tx.send(IconWorkReq::Fetch {
                                cache_key: key,
                                alias_key: None,
                                url,
                            });
                        } else if !is_searching {
                            self.state.icon_pending.insert(key.clone());
                            let _ = self.trade_tx.send(TradeWorkReq::FetchExactItemIcon {
                                cache_key: key,
                                league,
                                item: Box::new(item),
                            });
                        }
                    }

                    for (k, alias, url) in targets {
                        self.load_or_queue_icon_url(k, alias, url.as_deref());
                    }
                }
            }
            DashboardTab::ItemSearch => {
                let mut targets: Vec<(String, Option<String>, Option<String>)> = Vec::new();
                if let Some(ref res) = self.state.market_result {
                    if let Some(sel) = self.state.market_selected_idx {
                        if let Some(l) = res.listings.get(sel) {
                            targets.push((
                                listing_icon_cache_key(l),
                                Self::listing_base_alias(l),
                                self.resolve_listing_icon_url(l),
                            ));
                        }
                    }
                    let start = self.state.market_scroll.saturating_sub(2);
                    let end = (self.state.market_scroll + 22).min(res.listings.len());
                    for l in &res.listings[start.min(end)..end] {
                        targets.push((
                            listing_icon_cache_key(l),
                            Self::listing_base_alias(l),
                            self.resolve_listing_icon_url(l),
                        ));
                    }
                }
                for (k, alias, url) in targets {
                    self.load_or_queue_icon_url(k, alias, url.as_deref());
                }
            }
            DashboardTab::ItemInfo => {
                let mut targets: Vec<(String, Option<String>, Option<String>)> = Vec::new();
                if let Some(ref res) = self.state.info_db_result {
                    let pick_url = |e: &WikiDbEntry, static_icons: &HashMap<String, String>| {
                        static_icons
                            .get(&e.name.to_ascii_lowercase())
                            .cloned()
                            .or_else(|| e.icon_url.clone())
                            .or_else(|| {
                                e.base_item
                                    .as_deref()
                                    .and_then(|b| static_icons.get(&b.to_ascii_lowercase()).cloned())
                            })
                            .or_else(|| {
                                crate::wiki_db::poe2wiki_fallback_icon_urls(
                                    Some(&e.name),
                                    e.base_item.as_deref(),
                                )
                                .into_iter()
                                .next()
                            })
                    };
                    if let Some(sel) = self.state.info_db_selected_idx {
                        if let Some(e) = res.entries.get(sel) {
                            if let Some(ref key) = e.icon_cache_key {
                                let alias = if !e.rarity.eq_ignore_ascii_case("unique") {
                                    e.base_item.as_deref().map(base_icon_cache_key)
                                } else {
                                    None
                                };
                                targets.push((key.clone(), alias, pick_url(e, &self.state.static_icons)));
                            }
                        }
                    }
                    let start = self.state.info_db_scroll.saturating_sub(2);
                    let end = (self.state.info_db_scroll + 16).min(res.entries.len());
                    for e in &res.entries[start.min(end)..end] {
                        if let Some(ref key) = e.icon_cache_key {
                            let alias = if !e.rarity.eq_ignore_ascii_case("unique") {
                                e.base_item.as_deref().map(base_icon_cache_key)
                            } else {
                                None
                            };
                            targets.push((key.clone(), alias, pick_url(e, &self.state.static_icons)));
                        }
                    }
                }
                for (k, alias, url) in targets {
                    self.load_or_queue_icon_url(k, alias, url.as_deref());
                }
            }
            _ => {}
        }
    }

    fn dispatch_trade_search(&mut self) {
        if let Some(ref mut pc) = self.state.price_check {
            self.next_request_id = self.next_request_id.wrapping_add(1);
            let req_id = self.next_request_id;
            pc.request_id = req_id;
            pc.is_searching = true;
            pc.error_message = None;
            self.state.price_search_started_at = Some(Instant::now());
            self.state.price_loading_more = false;
            self.state.price_listing_scroll = 0;
            self.state.price_selected_listing = None;
            let _ = self.trade_tx.send(TradeWorkReq::SearchTrade {
                request_id: req_id,
                state: Box::new(pc.clone()),
            });
        }
    }

    fn dispatch_price_load_more(&mut self) {
        let Some(ref mut pc) = self.state.price_check else {
            return;
        };
        let Some(ref prev) = pc.trade_result else {
            return;
        };
        if !prev.has_more() || pc.is_searching || self.state.price_loading_more {
            return;
        }
        self.next_request_id = self.next_request_id.wrapping_add(1);
        let req_id = self.next_request_id;
        pc.request_id = req_id;
        pc.error_message = None;
        self.state.price_loading_more = true;
        self.state.price_search_started_at = Some(Instant::now());
        let _ = self.trade_tx.send(TradeWorkReq::LoadMorePrice {
            request_id: req_id,
            prev: Box::new(prev.clone()),
            core_currency: pc.core_currency.clone(),
            div_to_ex: pc.divine_to_exalted,
            div_to_chaos: pc.divine_to_chaos,
        });
    }

    fn dispatch_market_search(&mut self) {
        self.next_request_id = self.next_request_id.wrapping_add(1);
        let req_id = self.next_request_id;
        self.state.market_request_id = req_id;
        self.state.market_is_searching = true;
        self.state.market_search_started_at = Some(Instant::now());
        self.state.market_error = None;
        self.state.market_scroll = 0;
        self.state.search_subtab = SearchSubTab::Results;
        self.state.category_picker_open = false;
        self.state.market_query.league = self.state.widgets.trade_league.clone();
        self.state.market_query.core_currency = self.state.widgets.core_currency.clone();
        self.state.market_query.name_query = self.state.search_query.clone();
        self.state.market_query.player_level = Some(self.state.effective_level());
        self.state.market_query.instant_buyout_only =
            self.state.market_query.status == MarketStatusFilter::InstantBuyout;
        if let Some(ref db) = self.state.economy {
            self.state.market_query.divine_to_exalted = db.divine_to_exalted;
            self.state.market_query.divine_to_chaos = db.divine_to_chaos;
        }
        self.state.equipped_store = load_equipped_store();
        // Record in persistent Market Search History (most recent first, deduplicated!)
        let hist_entry = self.snapshot_current_market_search();
        self.state
            .widgets
            .market_history
            .retain(|h| !h.label.eq_ignore_ascii_case(&hist_entry.label));
        self.state.widgets.market_history.insert(0, hist_entry);
        self.state.widgets.market_history.truncate(15);
        let _ = save_widgets_config(&self.state.widgets);
        let _ = self.trade_tx.send(TradeWorkReq::SearchMarket {
            request_id: req_id,
            query: Box::new(self.state.market_query.clone()),
        });
    }

    fn maybe_fetch_wiki_notes(&mut self, page_name: &str) {
        let found = self
            .state
            .info_db_result
            .as_ref()
            .and_then(|r| r.entries.iter().find(|e| e.page_name == page_name));
        let already_loaded = found.is_some_and(|e| e.extra_notes.is_some());
        if already_loaded || page_name.trim().is_empty() {
            return;
        }
        let (skill_name, skill_id) = found
            .filter(|e| e.is_gem_or_skill())
            .map(|e| {
                let sid = e
                    .skill_details
                    .as_ref()
                    .and_then(|d| d.skill_id.clone());
                (Some(e.name.clone()), sid)
            })
            .unwrap_or((None, None));
        let item_class = found.map(|e| e.item_class.clone()).unwrap_or_default();
        let needs_granted_skills = found.is_some_and(|e| e.granted_skills.is_empty());
        if self.state.info_db_notes_pending.insert(page_name.to_string()) {
            let _ = self.trade_tx.send(TradeWorkReq::FetchWikiNotes {
                page_name: page_name.to_string(),
                item_class,
                needs_granted_skills,
                skill_name,
                skill_id,
            });
        }
    }

    fn dispatch_info_db_search(&mut self) {
        self.next_request_id = self.next_request_id.wrapping_add(1);
        let req_id = self.next_request_id;
        let query = self.state.info_db_query.trim().to_string();
        let filter = self.state.info_db_filter;
        self.state.info_db_request_id = req_id;
        self.state.info_db_is_searching = true;
        self.state.info_db_search_started_at = Some(Instant::now());
        self.state.info_db_error = None;
        self.state.info_db_scroll = 0;
        self.state.info_subtab = InfoSubTab::Results;
        self.state.text_focus = TextFocus::None;

        let label = if query.is_empty() {
            format!("Browse: {}", filter.label())
        } else if filter == InfoDbFilter::All {
            query.clone()
        } else {
            format!("{query} ({})", filter.label())
        };
        let hist = InfoDbHistoryEntry {
            query: query.clone(),
            filter_id: filter.id().to_string(),
            label: label.clone(),
            summary: format!("{} · Searching...", filter.label()),
            timestamp: chrono::Local::now().format("%b %d %H:%M").to_string(),
        };
        self.state.widgets.info_db_history.retain(|h| {
            !(h.query.eq_ignore_ascii_case(&hist.query) && h.filter_id == hist.filter_id)
        });
        self.state.widgets.info_db_history.insert(0, hist);
        self.state.widgets.info_db_history.truncate(15);
        let _ = save_widgets_config(&self.state.widgets);

        let _ = self.trade_tx.send(TradeWorkReq::SearchWikiDb {
            request_id: req_id,
            query,
            filter,
        });
    }

    fn snapshot_current_market_search(&self) -> SavedMarketSearch {
        let label = self.state.market_query.summary_title();
        let custom_stats = self
            .state
            .market_query
            .custom_stats
            .iter()
            .filter(|s| s.enabled)
            .map(|s| {
                (
                    s.trade_stat_id.clone(),
                    s.group.clone(),
                    s.label.clone(),
                    s.min_value,
                    s.max_value,
                )
            })
            .collect();
        SavedMarketSearch {
            label,
            timestamp: chrono::Local::now().format("%b %d %H:%M").to_string(),
            name_query: self.state.search_query.clone(),
            category_id: self.state.market_query.category.id().to_string(),
            rarity: self.state.market_query.rarity.id().to_string(),
            max_price: self.state.market_query.max_price.as_ref().map(|(a, _)| *a),
            max_price_currency: self.state.market_query.max_price_currency.clone(),
            use_my_level: self.state.market_query.use_my_level,
            max_req_level: self.state.market_query.max_req_level,
            min_ilvl: self.state.market_query.min_ilvl,
            min_sockets: self.state.market_query.min_sockets,
            min_dps: self.state.market_query.min_dps,
            min_armour: self.state.market_query.min_armour,
            min_evasion: self.state.market_query.min_evasion,
            min_es: self.state.market_query.min_es,
            instant_buyout_only: self.state.market_query.status
                == MarketStatusFilter::InstantBuyout,
            sort_id: self.state.market_query.sort.id().to_string(),
            active_stats: Vec::new(),
            custom_stats,
        }
    }

    fn apply_saved_market_search(&mut self, s: SavedMarketSearch) {
        self.state.search_query = s.name_query;
        self.state.market_query.category = MarketCategory::from_id(&s.category_id);
        self.state.market_query.rarity = MarketRarityFilter::from_id(&s.rarity);
        let cur = if s.max_price_currency.is_empty()
            || (s.max_price.is_none()
                && ((s.max_price_currency == "exalted" && !s.label.contains("ex only"))
                    || (s.max_price_currency == "regal" && !s.label.contains("regal only"))))
        {
            "any".to_string()
        } else {
            s.max_price_currency
        };
        self.state.market_query.max_price_currency = cur.clone();
        self.state.market_query.max_price = s.max_price.map(|a| (a, cur));
        self.state.market_query.use_my_level = s.use_my_level;
        self.state.market_query.max_req_level = s.max_req_level;
        self.state.market_query.min_ilvl = s.min_ilvl;
        self.state.market_query.min_sockets = s.min_sockets;
        self.state.market_query.min_dps = s.min_dps;
        self.state.market_query.min_armour = s.min_armour;
        self.state.market_query.min_evasion = s.min_evasion;
        self.state.market_query.min_es = s.min_es;
        self.state.market_query.status = if s.instant_buyout_only {
            MarketStatusFilter::InstantBuyout
        } else {
            MarketStatusFilter::Available
        };
        self.state.market_query.sort = MarketSort::from_id(&s.sort_id);
        self.state.market_query.custom_stats = s
            .custom_stats
            .into_iter()
            .map(|(id, group, label, min_value, max_value)| MarketStatEntry {
                trade_stat_id: id,
                group,
                label,
                min_value,
                max_value,
                enabled: true,
            })
            .collect();
        self.dispatch_market_search();
    }

    fn apply_numeric_buffer(&mut self) {
        let val = self.state.num_edit_buf.trim().parse::<f64>().ok().filter(|v| *v > 0.0);
        match self.state.text_focus {
            TextFocus::MarketNumeric(field) => match field {
                MarketNumericField::MaxPrice => {
                    let cur = self.state.market_query.max_price_currency.clone();
                    self.state.market_query.max_price = val.map(|v| (v, cur));
                }
                MarketNumericField::MinDps => {
                    self.state.market_query.min_dps = val;
                }
                MarketNumericField::MinArmour => {
                    self.state.market_query.min_armour = val.map(|v| v.round() as u32);
                }
                MarketNumericField::MinEvasion => {
                    self.state.market_query.min_evasion = val.map(|v| v.round() as u32);
                }
                MarketNumericField::MinEs => {
                    self.state.market_query.min_es = val.map(|v| v.round() as u32);
                }
                MarketNumericField::MinIlvl => {
                    self.state.market_query.min_ilvl = val.map(|v| v.round() as u32);
                }
                MarketNumericField::MaxReqLevel => {
                    self.state.market_query.max_req_level = val.map(|v| v.round() as u32);
                    if self.state.market_query.max_req_level.is_some() {
                        self.state.market_query.use_my_level = false;
                    }
                }
            },
            TextFocus::CustomStatMin(idx) => {
                if let Some(st) = self.state.market_query.custom_stats.get_mut(idx) {
                    st.min_value = val;
                }
            }
            TextFocus::CustomStatMax(idx) => {
                if let Some(st) = self.state.market_query.custom_stats.get_mut(idx) {
                    st.max_value = val;
                }
            }
            _ => {}
        }
    }

    fn seed_numeric_buffer(&mut self, focus: TextFocus) {
        self.state.num_edit_buf = match focus {
            TextFocus::MarketNumeric(f) => match f {
                MarketNumericField::MaxPrice => self
                    .state
                    .market_query
                    .max_price
                    .as_ref()
                    .map(|(a, _)| format!("{a:.0}"))
                    .unwrap_or_default(),
                MarketNumericField::MinDps => self
                    .state
                    .market_query
                    .min_dps
                    .map(|v| format!("{v:.0}"))
                    .unwrap_or_default(),
                MarketNumericField::MinArmour => self
                    .state
                    .market_query
                    .min_armour
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                MarketNumericField::MinEvasion => self
                    .state
                    .market_query
                    .min_evasion
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                MarketNumericField::MinEs => self
                    .state
                    .market_query
                    .min_es
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                MarketNumericField::MinIlvl => self
                    .state
                    .market_query
                    .min_ilvl
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                MarketNumericField::MaxReqLevel => self
                    .state
                    .market_query
                    .max_req_level
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
            },
            TextFocus::CustomStatMin(i) => self
                .state
                .market_query
                .custom_stats
                .get(i)
                .and_then(|s| s.min_value)
                .map(|v| format!("{v:.0}"))
                .unwrap_or_default(),
            TextFocus::CustomStatMax(i) => self
                .state
                .market_query
                .custom_stats
                .get(i)
                .and_then(|s| s.max_value)
                .map(|v| format!("{v:.0}"))
                .unwrap_or_default(),
            _ => String::new(),
        };
    }

    fn dispatch_market_load_more(&mut self) {
        let Some(ref prev) = self.state.market_result else {
            return;
        };
        if !prev.has_more() || self.state.market_is_searching {
            return;
        }
        self.next_request_id = self.next_request_id.wrapping_add(1);
        let req_id = self.next_request_id;
        self.state.market_request_id = req_id;
        self.state.market_is_searching = true;
        self.state.market_search_started_at = Some(Instant::now());
        self.state.market_error = None;
        let _ = self.trade_tx.send(TradeWorkReq::LoadMoreMarket {
            request_id: req_id,
            prev: Box::new(prev.clone()),
            core_currency: self.state.widgets.core_currency.clone(),
            div_to_ex: self.state.market_query.divine_to_exalted,
            div_to_chaos: self.state.market_query.divine_to_chaos,
        });
    }

    fn handle_command(&mut self, cmd: DashboardCommand) -> bool {
        match cmd {
            DashboardCommand::Shutdown => return false,
            DashboardCommand::ToggleInteractive { anchor } => {
                if anchor.is_some() {
                    self.last_anchor = anchor;
                }
                self.anchor_stale = true;
                self.user_opened_once = true;
                self.state.interactive = !self.state.interactive;
                if self.state.interactive {
                    self.in_tray = false;
                    self.state.equipped_store = load_equipped_store();
                    self.ensure_economy_loaded(false);
                    // Never auto-steal focus into Notes; only stay focused if explicitly clicked!
                    self.state.text_focus = TextFocus::None;
                } else {
                    self.drag_offset = None;
                    self.hud_drag = None;
                    self.hud_opacity_drag = None;
                    self.hud_resize_drag = None;
                    self.resize_drag = None;
                    self.state.note_editor.clear_selection();
                    self.state.text_focus = TextFocus::None;
                    self.restore_game_focus();
                    if self.state.widgets.minimize_to_tray {
                        self.in_tray = true;
                    }
                }
                self.sync_taskbar_visibility();
                self.dirty = true;
            }
            DashboardCommand::OpenTab { tab, anchor } => {
                if anchor.is_some() {
                    self.last_anchor = anchor;
                }
                self.anchor_stale = true;
                self.user_opened_once = true;
                self.in_tray = false;
                self.state.interactive = true;
                self.sync_taskbar_visibility();
                self.state.equipped_store = load_equipped_store();
                self.state.tab = tab;
                // Notes opens read-only by default (explicit Edit button prevents accidental focus stealing!)
                self.state.note_editor.clear_selection();
                self.state.text_focus = TextFocus::None;
                if tab == DashboardTab::CampaignNotes {
                    let loaded = load_notes_from_drive(&self.state.widgets.notepad_text);
                    if loaded != self.state.widgets.notepad_text {
                        self.state.widgets.notepad_text = loaded;
                        self.state
                            .note_editor
                            .reset_for_external_load(&self.state.widgets.notepad_text);
                    }
                }
                if matches!(tab, DashboardTab::ItemSearch | DashboardTab::PriceCheck | DashboardTab::Settings) {
                    self.ensure_economy_loaded(false);
                }
                self.dirty = true;
            }
            DashboardCommand::ShowPriceCheck {
                raw_text,
                item,
                anchor,
            } => {
                if anchor.is_some() {
                    self.last_anchor = anchor;
                }
                self.anchor_stale = true;
                self.user_opened_once = true;
                self.state.price_scroll = 0;
                self.state.price_listing_scroll = 0;
                self.state.price_loading_more = false;
                self.state.price_selected_listing = None;
                self.state.price_stat_picker_open = false;
                self.state.price_stat_query.clear();
                self.state.slot_picker_idx = None;
                self.state.slot_picker_query.clear();
                self.state.slot_picker_scroll = 0;
                self.state.equipped_store = load_equipped_store();
                // Instant (<0.2ms) disk cache hit for the item's official PoE2 PNG icon!
                let key = icon_cache_key(&item);
                if !self.state.icon_surfaces.contains_key(&key) {
                    if let Some(bytes) = load_cached_item_icon(&key) {
                        if let Ok(surf) = ImageSurface::create_from_png(&mut Cursor::new(bytes)) {
                            self.state.insert_icon_surface(key, surf);
                        }
                    }
                } else {
                    self.state.touch_icon(&key);
                }
                // INSTANT (<5ms!) UI presentation with cached economy/sparkline + async Trade2 search!
                let hist_summary = format!(
                    "{}{}",
                    item.slot,
                    item.item_level
                        .map(|lv| format!(" · iLvl {lv}"))
                        .unwrap_or_default()
                );
                let hist_entry = ItemHistoryEntry {
                    title: item.display_title(),
                    base_type: item.base_type.clone().unwrap_or_else(|| item.name.clone()),
                    rarity: item.rarity.clone(),
                    slot: item.slot.clone(),
                    summary: hist_summary,
                    timestamp: chrono::Local::now().format("%b %d %H:%M").to_string(),
                    raw_text: raw_text.clone(),
                };
                self.state
                    .widgets
                    .price_history
                    .retain(|h| h.raw_text != hist_entry.raw_text);
                self.state.widgets.price_history.insert(0, hist_entry);
                self.state.widgets.price_history.truncate(15);
                let _ = save_widgets_config(&self.state.widgets);

                let pc = PriceCheckState::build(
                    raw_text.clone(),
                    item.clone(),
                    self.state.widgets.trade_league.clone(),
                    self.state.widgets.core_currency.clone(),
                    self.state.economy.as_ref(),
                    &self.stat_index,
                );
                let eco_ex = pc
                    .economy_match
                    .as_ref()
                    .map(|m| m.primary_value_div * pc.divine_to_exalted.max(1.0))
                    .unwrap_or(0.0);
                let _ = self
                    .state
                    .runs
                    .maybe_auto_log_price_checked_item(&raw_text, &item, eco_ex);
                self.state.price_check = Some(pc);
                self.state.tab = DashboardTab::PriceCheck;
                self.in_tray = false;
                self.state.interactive = true;
                self.sync_taskbar_visibility();
                self.state.text_focus = TextFocus::None;
                self.dispatch_trade_search();
                self.dirty = true;
            }
            DashboardCommand::ShowItemOrWaystone {
                raw_text,
                item,
                anchor,
            } => {
                if anchor.is_some() {
                    self.last_anchor = anchor;
                }
                self.anchor_stale = true;
                self.user_opened_once = true;
                self.state.waystone_scroll = 0;
                let info_summary = if item.category == ItemCategory::Waystone {
                    let rep = analyze_waystone(&raw_text, &self.state.widgets.waystone_rules);
                    let tag = match rep.overall {
                        crate::map_check::ModSeverity::Deadly => {
                            format!("DEADLY · {} red flags", rep.deadly_count)
                        }
                        crate::map_check::ModSeverity::Caution => {
                            format!("CAUTION · {} watch", rep.caution_count)
                        }
                        _ => "SAFE".to_string(),
                    };
                    let tier_s = rep
                        .tier
                        .map(|t| format!("T{t} · "))
                        .unwrap_or_default();
                    self.state.runs.note_inspected_waystone(&rep);
                    self.state.waystone_report = Some(rep);
                    format!("{tier_s}{tag}")
                } else {
                    self.state.waystone_report = None;
                    if let Some(&dps) = item.stats.get(&StatId::TotalDps) {
                        format!("{} · {:.0} DPS", item.slot, dps)
                    } else {
                        format!(
                            "{}{}",
                            item.slot,
                            item.item_level
                                .map(|lv| format!(" · iLvl {lv}"))
                                .unwrap_or_default()
                        )
                    }
                };
                let info_entry = ItemHistoryEntry {
                    title: item.display_title(),
                    base_type: item.base_type.clone().unwrap_or_else(|| item.name.clone()),
                    rarity: item.rarity.clone(),
                    slot: item.slot.clone(),
                    summary: info_summary,
                    timestamp: chrono::Local::now().format("%b %d %H:%M").to_string(),
                    raw_text: raw_text.clone(),
                };
                self.state
                    .widgets
                    .info_history
                    .retain(|h| h.raw_text != info_entry.raw_text);
                self.state.widgets.info_history.insert(0, info_entry);
                self.state.widgets.info_history.truncate(15);
                let _ = save_widgets_config(&self.state.widgets);

                self.state.item_info_raw = Some(raw_text);
                self.state.item_info_parsed = Some(item);
                self.state.info_subtab = InfoSubTab::Inspect;
                self.state.tab = DashboardTab::ItemInfo;
                self.in_tray = false;
                self.state.interactive = true;
                self.sync_taskbar_visibility();
                self.state.text_focus = TextFocus::None;
                self.dirty = true;
            }
            DashboardCommand::UpdateLiveCharacter {
                char_name,
                level,
                area_level,
                zone,
                league,
                anchor,
            } => {
                let mut changed = false;
                if let Some(nm) = char_name {
                    if self.state.live_char_name.as_deref() != Some(nm.as_str()) {
                        self.state.live_char_name = Some(nm);
                    }
                }
                if let Some(l) = level {
                    if self.state.live_level != l {
                        self.state.live_level = l;
                        self.state.market_query.player_level = Some(self.state.effective_level());
                        self.state.runs.set_player_level(self.state.effective_level());
                        changed = true;
                    }
                }
                if let Some(al) = area_level {
                    if self.state.live_area_level != al {
                        self.state.live_area_level = al;
                        changed = true;
                    }
                }
                if let Some(z) = zone {
                    if self.state.live_zone != z {
                        self.state.live_zone = z;
                        changed = true;
                    }
                }
                if let Some(lg) = league {
                    let trade_lg = crate::trade::map_ssf_to_trade_league(&lg);
                    if !trade_lg.is_empty() && self.state.widgets.trade_league.is_empty() {
                        self.state.widgets.trade_league = trade_lg;
                        changed = true;
                    }
                }
                if anchor.is_some() {
                    self.last_anchor = anchor;
                    self.anchor_stale = true;
                    if self.state.has_any_pinned_hud() {
                        changed = true;
                    }
                }
                if changed && (self.state.interactive || self.state.has_any_pinned_hud()) {
                    self.dirty = true;
                }
            }
            DashboardCommand::ClientLogLines { lines, anchor } => {
                if anchor.is_some() {
                    self.last_anchor = anchor;
                    self.anchor_stale = true;
                }
                let changed = self.state.runs.feed_log_lines(
                    &lines,
                    self.state.effective_level(),
                    self.state.live_char_name.as_deref(),
                );
                if changed {
                    if !self.state.runs.current_zone_name.is_empty()
                        && self.state.runs.current_zone_name != "Unknown"
                    {
                        self.state.live_zone = self.state.runs.current_zone_name.clone();
                    }
                    if self.state.runs.current_area_level > 0 {
                        self.state.live_area_level = self.state.runs.current_area_level;
                    }
                    self.dirty = true;
                }
            }
            DashboardCommand::ToggleStopwatch => {
                let z = self.state.live_zone.clone();
                let alvl = self.state.live_area_level;
                let plvl = self.state.effective_level();
                self.state.runs.manual_start_or_toggle(&z, alvl, plvl);
                self.dirty = true;
            }
            DashboardCommand::ResetStopwatch => {
                if let Some(done) = self.state.runs.end_and_save_run() {
                    self.state.status_banner = Some(format!(
                        "Saved run: {} ({})",
                        done.zone_name,
                        format_duration_mmss(done.active_secs)
                    ));
                }
                self.dirty = true;
            }
            DashboardCommand::PasteText(raw) => {
                if self.state.interactive && self.state.text_focus != TextFocus::None {
                    self.paste_into_active_text_field(&raw);
                    self.dirty = true;
                }
            }
        }
        true
    }

    fn paste_into_active_text_field(&mut self, raw: &str) {
        self.state.cursor_visible = true;
        self.last_cursor_blink = Instant::now();
        if self.state.text_focus == TextFocus::Notepad {
            let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
            let mut clean = String::with_capacity(normalized.len());
            for ch in normalized.chars() {
                if ch == '\t' {
                    clean.push_str("  ");
                } else if ch == '\n' || !ch.is_control() {
                    clean.push(ch);
                }
            }
            if !clean.is_empty()
                && self.state.note_editor.insert_str(
                    &mut self.state.widgets.notepad_text,
                    &clean,
                    NOTE_MAX_BYTES,
                )
            {
                self.state.text_selected_all = false;
                let _ = save_widgets_config(&self.state.widgets);
                self.ensure_notes_cursor_visible();
            }
            return;
        }
        let single_line: String = raw
            .replace("\r\n", " ")
            .replace(['\r', '\n', '\t'], " ")
            .chars()
            .filter(|c| !c.is_control())
            .collect();
        let trimmed = single_line.trim();
        if trimmed.is_empty() {
            return;
        }
        match self.state.text_focus {
            TextFocus::PriceStatSearch => {
                if self.state.text_selected_all {
                    self.state.price_stat_query.clear();
                    self.state.text_selected_all = false;
                }
                for ch in trimmed.chars() {
                    if self.state.price_stat_query.len() + ch.len_utf8() <= 44 {
                        self.state.price_stat_query.push(ch);
                    }
                }
            }
            TextFocus::SlotAugmentSearch => {
                if self.state.text_selected_all {
                    self.state.slot_picker_query.clear();
                    self.state.text_selected_all = false;
                }
                for ch in trimmed.chars() {
                    if self.state.slot_picker_query.len() + ch.len_utf8() <= 36 {
                        self.state.slot_picker_query.push(ch);
                    }
                }
                self.state.slot_picker_scroll = 0;
            }
            TextFocus::InfoDbSearch => {
                if self.state.text_selected_all {
                    self.state.info_db_query.clear();
                    self.state.text_selected_all = false;
                }
                for ch in trimmed.chars() {
                    if self.state.info_db_query.len() + ch.len_utf8() <= 56 {
                        self.state.info_db_query.push(ch);
                    }
                }
            }
            TextFocus::ItemSearch => {
                if self.state.text_selected_all {
                    self.state.search_query.clear();
                    self.state.text_selected_all = false;
                }
                for ch in trimmed.chars() {
                    if self.state.search_query.len() + ch.len_utf8() <= 48 {
                        self.state.search_query.push(ch);
                    }
                }
                self.state.search_scroll = 0;
            }
            TextFocus::StatFilterSearch => {
                if self.state.text_selected_all {
                    self.state.stat_search_query.clear();
                    self.state.text_selected_all = false;
                }
                for ch in trimmed.chars() {
                    if self.state.stat_search_query.len() + ch.len_utf8() <= 44 {
                        self.state.stat_search_query.push(ch);
                    }
                }
            }
            TextFocus::MarketNumeric(_)
            | TextFocus::CustomStatMin(_)
            | TextFocus::CustomStatMax(_) => {
                if self.state.text_selected_all {
                    self.state.num_edit_buf.clear();
                    self.state.text_selected_all = false;
                }
                for ch in trimmed.chars() {
                    if self.state.num_edit_buf.len() >= 6 {
                        break;
                    }
                    if ch.is_ascii_digit() || (ch == '.' && !self.state.num_edit_buf.contains('.')) {
                        self.state.num_edit_buf.push(ch);
                    }
                }
                self.apply_numeric_buffer();
            }
            TextFocus::Notepad | TextFocus::None => {}
        }
    }

    fn ensure_notes_cursor_visible(&mut self) {
        self.state
            .note_editor
            .clamp(&self.state.widgets.notepad_text);
        let (cur_line, _) = NoteEditorState::line_and_col(
            &self.state.widgets.notepad_text,
            self.state.note_editor.cursor,
        );
        let rect = notes_layout_rect_for_window(self.width as f64, self.height as f64);
        let approx_lh = match self.state.widgets.notepad_font_size {
            0 => 18.0,
            2 => 24.0,
            _ => 20.5,
        };
        let vis_lines = (rect.body_h / approx_lh).floor().max(4.0) as usize;
        if cur_line < self.state.notes_scroll {
            self.state.notes_scroll = cur_line;
        } else if cur_line >= self.state.notes_scroll + vis_lines.saturating_sub(1) {
            self.state.notes_scroll = cur_line.saturating_sub(vis_lines.saturating_sub(2));
        }
        let total_lines = self.state.widgets.notepad_text.split('\n').count();
        let max_s = total_lines.saturating_sub(1);
        if self.state.notes_scroll > max_s {
            self.state.notes_scroll = max_s;
        }
    }

    fn notes_byte_index_at(&self, mx: f64, my: f64) -> usize {
        let text = &self.state.widgets.notepad_text;
        if text.is_empty() {
            return 0;
        }
        let rect = notes_layout_rect_for_window(self.width as f64, self.height as f64);
        let slice_start = notes_slice_start_byte(text, self.state.notes_scroll);
        let visible = &text[slice_start..];
        let Ok(surf) = ImageSurface::create(Format::ARgb32, 1, 1) else {
            return text.len();
        };
        let Ok(cr) = CairoCtx::new(&surf) else {
            return text.len();
        };
        let lay = pangocairo::functions::create_layout(&cr);
        lay.set_font_description(Some(&cached_font_desc(notes_font_desc_str(
            self.state.widgets.notepad_font_size,
        ))));
        lay.set_width((rect.text_w as i32) * pango::SCALE);
        lay.set_wrap(pango::WrapMode::WordChar);
        lay.set_text(visible);

        let lx = ((mx - rect.text_x) * pango::SCALE as f64).round() as i32;
        let ly = ((my - rect.text_y) * pango::SCALE as f64).round() as i32;
        if ly < 0 {
            return slice_start;
        }
        let (_, lay_h) = lay.size();
        if ly >= lay_h {
            return text.len();
        }
        let (_inside, idx, trailing) = lay.xy_to_index(lx.max(0), ly);
        let mut b = NoteEditorState::snap_boundary(visible, idx.max(0) as usize);
        for _ in 0..trailing.max(0) {
            if visible[b..].starts_with('\n') {
                break;
            }
            b = NoteEditorState::next_char(visible, b);
        }
        (slice_start + b).min(text.len())
    }

    fn ensure_economy_loaded(&mut self, force: bool) {
        let league = self.state.widgets.trade_league.clone();
        if force
            || self
                .state
                .economy
                .as_ref()
                .map(|db| !db.is_fresh(&league))
                .unwrap_or(true)
        {
            let _ = self.trade_tx.send(TradeWorkReq::Warmup { league, force });
        }
    }

    fn on_focus_out(&mut self) {
        if self.state.recording_hotkey.is_some() {
            self.cancel_hotkey_recording(false);
            self.dirty = true;
        }
        if self.state.text_focus != TextFocus::None {
            if self.state.text_focus == TextFocus::Notepad {
                self.state.note_editor.clear_selection();
                let _ = save_widgets_config(&self.state.widgets);
            }
            self.state.text_focus = TextFocus::None;
            self.dirty = true;
        }
    }

    fn cancel_hotkey_recording(&mut self, show_msg: bool) {
        if self.state.recording_hotkey.take().is_some() {
            let _ = self.effect_tx.send(DashboardEffect::HotkeyRecording(false));
            if show_msg {
                self.state.status_banner = Some("Shortcut recording cancelled".to_string());
            }
        }
    }

    fn commit_recorded_hotkey(
        &mut self,
        action: HotkeyAction,
        (ctrl, alt, shift): (bool, bool, bool),
        key: Option<&str>,
        is_escape: bool,
        is_clear: bool,
    ) {
        if is_escape {
            self.cancel_hotkey_recording(true);
            return;
        }
        if is_clear && !ctrl && !alt && !shift {
            self.state.widgets.hotkeys.set(action, KeyBinding::disabled());
            let _ = save_widgets_config(&self.state.widgets);
            let _ = self.effect_tx.send(DashboardEffect::HotkeysChanged(Box::new(
                self.state.widgets.hotkeys.clone(),
            )));
            self.state.recording_hotkey = None;
            let _ = self.effect_tx.send(DashboardEffect::HotkeyRecording(false));
            self.state.status_banner = Some(format!("{} shortcut unbound", action.label()));
            return;
        }
        let Some(key_name) = key else {
            return;
        };
        let candidate = KeyBinding::new(ctrl, alt, shift, key_name);
        if !candidate.is_safe_global_hotkey() {
            self.state.status_banner = Some(
                "Use Ctrl, Alt, or a Function key (F1–F12) so it won't interfere with typing"
                    .to_string(),
            );
            return;
        }
        if let Some(conflict) = self.state.widgets.hotkeys.find_conflict(action, &candidate) {
            self.state.status_banner = Some(format!(
                "{} is already assigned to {} — pick another key or unbind it first",
                candidate.display_label(),
                conflict.label()
            ));
            return;
        }
        let label = candidate.display_label();
        self.state.widgets.hotkeys.set(action, candidate);
        let _ = save_widgets_config(&self.state.widgets);
        let _ = self.effect_tx.send(DashboardEffect::HotkeysChanged(Box::new(
            self.state.widgets.hotkeys.clone(),
        )));
        self.state.recording_hotkey = None;
        let _ = self.effect_tx.send(DashboardEffect::HotkeyRecording(false));
        self.state.status_banner = Some(format!("{} bound to {label}", action.label()));
    }

    fn on_mouse_move(&mut self, event_x: i32, event_y: i32, root_x: i32, root_y: i32) {
        if !self.state.interactive {
            if let Some((edge, sx, sy, s_bw, s_bh, s_scale)) = self.hud_resize_drag {
                let dx = root_x - sx;
                let dy = root_y - sy;
                let vertical = self.state.widgets.hud_orientation == HudOrientation::Vertical;
                let mut changed = false;
                if vertical {
                    if matches!(edge, ResizeEdge::Bottom | ResizeEdge::BottomRight) {
                        let (_, sh_scr) = self.screen_dims();
                        let max_h = (sh_scr - 16).max(320);
                        let nh = (s_bh + dy).clamp(132, max_h);
                        if self.state.widgets.hud_custom_height != Some(nh) {
                            self.state.widgets.hud_custom_height = Some(nh);
                            changed = true;
                        }
                    }
                    if matches!(edge, ResizeEdge::Right | ResizeEdge::BottomRight) {
                        let ratio = ((s_bw + dx) as f64 / s_bw.max(24) as f64).clamp(0.55, 2.2);
                        let next_scale = ((s_scale * ratio) * 20.0).round() / 20.0;
                        let clamped = next_scale.clamp(0.75, 1.60);
                        if (clamped - self.state.widgets.hud_scale).abs() > 0.005 {
                            self.state.widgets.hud_scale = clamped;
                            self.state.widgets.hud_custom_width = None;
                            changed = true;
                        }
                    }
                } else {
                    if matches!(edge, ResizeEdge::Right | ResizeEdge::BottomRight) {
                        let (sw_scr, _) = self.screen_dims();
                        let max_w = (sw_scr - 16).max(320);
                        let nw = (s_bw + dx).clamp(132, max_w);
                        if self.state.widgets.hud_custom_width != Some(nw) {
                            self.state.widgets.hud_custom_width = Some(nw);
                            changed = true;
                        }
                    }
                    if matches!(edge, ResizeEdge::Bottom | ResizeEdge::BottomRight) {
                        let ratio = ((s_bh + dy) as f64 / s_bh.max(24) as f64).clamp(0.55, 2.2);
                        let next_scale = ((s_scale * ratio) * 20.0).round() / 20.0;
                        let clamped = next_scale.clamp(0.75, 1.60);
                        if (clamped - self.state.widgets.hud_scale).abs() > 0.005 {
                            self.state.widgets.hud_scale = clamped;
                            self.state.widgets.hud_custom_height = None;
                            changed = true;
                        }
                    }
                }
                if changed && self.last_resize_paint.elapsed() >= Duration::from_millis(16) {
                    self.last_resize_paint = Instant::now();
                    self.dirty = true;
                }
                return;
            }
            if let Some((origin, span, vert)) = self.hud_opacity_drag {
                let next = hud_opacity_from_pointer(
                    origin,
                    span,
                    vert,
                    event_x as f64,
                    event_y as f64,
                );
                if (next - self.state.widgets.hud_opacity).abs() > 0.005 {
                    self.state.widgets.hud_opacity = next;
                    self.dirty = true;
                }
                return;
            }
            if let Some((sx, sy, swx, swy, _, ref mut moved)) = self.hud_drag {
                let dx = root_x - sx;
                let dy = root_y - sy;
                if !*moved && (dx.abs() >= 5 || dy.abs() >= 5) {
                    *moved = true;
                }
                if *moved {
                    let (sw, sh) = self.screen_dims();
                    let max_x = (sw - self.width as i32).max(0);
                    let max_y = (sh - 32).max(0);
                    let new_x = (swx + dx).clamp(0, max_x);
                    let new_y = (swy + dy).clamp(0, max_y);
                    if new_x != self.win_x || new_y != self.win_y {
                        self.state.widgets.hud_pos_x = Some(new_x);
                        self.state.widgets.hud_pos_y = Some(new_y);
                        self.move_win_fast(new_x, new_y);
                    }
                }
                return;
            }
        }
        if self.state.interactive {
            if let Some((origin, span, vert)) = self.hud_opacity_drag {
                let next = hud_opacity_from_pointer(
                    origin,
                    span,
                    vert,
                    event_x as f64,
                    event_y as f64,
                );
                if (next - self.state.widgets.hud_opacity).abs() > 0.005 {
                    self.state.widgets.hud_opacity = next;
                    self.dirty = true;
                }
                return;
            }
            if let Some((edge, sx, sy, sw, sh)) = self.resize_drag {
                let dx = root_x - sx;
                let dy = root_y - sy;
                let nw = match edge {
                    ResizeEdge::Right | ResizeEdge::BottomRight => (sw + dx).clamp(680, 1280),
                    ResizeEdge::Bottom => sw,
                };
                let nh = match edge {
                    ResizeEdge::Bottom | ResizeEdge::BottomRight => (sh + dy).clamp(480, 940),
                    ResizeEdge::Right => sh,
                };
                if nw != self.state.widgets.window_width || nh != self.state.widgets.window_height {
                    self.state.widgets.window_width = nw;
                    self.state.widgets.window_height = nh;
                    if self.last_resize_paint.elapsed() >= Duration::from_millis(16) {
                        self.last_resize_paint = Instant::now();
                        self.dirty = true;
                    }
                }
                return;
            }
            if let Some((ox, oy)) = self.drag_offset {
                let new_x = root_x - ox;
                let new_y = root_y - oy;
                if new_x != self.win_x || new_y != self.win_y {
                    self.custom_pos = Some((new_x, new_y));
                    self.move_win_fast(new_x, new_y);
                }
                return;
            }
            if self.state.text_focus == TextFocus::Notepad
                && self.state.tab == DashboardTab::CampaignNotes
                && self.state.guide_subtab == GuideSubTab::MyNotes
                && self.state.note_editor.mouse_selecting
            {
                let byte_pos = self.notes_byte_index_at(event_x as f64, event_y as f64);
                if self
                    .state
                    .note_editor
                    .on_mouse_drag(&self.state.widgets.notepad_text, byte_pos)
                {
                    self.state.cursor_visible = true;
                    self.last_cursor_blink = Instant::now();
                    self.ensure_notes_cursor_visible();
                    self.dirty = true;
                }
                return;
            }
        }
        let prev_hit = self.state.hover_pos.and_then(|(px, py)| {
            self.hitboxes
                .iter()
                .rposition(|h| px >= h.x && px <= h.x + h.w && py >= h.y && py <= h.y + h.h)
        });
        let nx = event_x as f64;
        let ny = event_y as f64;
        let new_hit = self
            .hitboxes
            .iter()
            .rposition(|h| nx >= h.x && nx <= h.x + h.w && ny >= h.y && ny <= h.y + h.h);
        let prev_grip = self
            .state
            .hover_pos
            .is_some_and(|(px, py)| px >= self.width as f64 - 22.0 && py >= self.height as f64 - 22.0);
        let new_grip = nx >= self.width as f64 - 22.0 && ny >= self.height as f64 - 22.0;
        let prev_hover_none = self.state.hover_pos.is_none();
        self.state.hover_pos = Some((nx, ny));
        if self.state.interactive && prev_hover_none {
            // Take focus from Path of Exile 2 the moment cursor enters the open overlay so even
            // the very first click never passes through into the game behind the window!
            self.claim_focus_from_game_if_needed();
        }
        if prev_hit != new_hit || prev_grip != new_grip {
            self.dirty = true;
        }
    }

    fn on_mouse_leave(&mut self) {
        if self.state.hover_pos.is_some() {
            self.state.hover_pos = None;
            self.dirty = true;
        }
    }

    fn on_mouse_up(&mut self) {
        self.state.note_editor.mouse_selecting = false;
        if self.drag_offset.take().is_some() {
            if let Some((cx, cy)) = self.custom_pos {
                self.state.widgets.window_pos_x = Some(cx);
                self.state.widgets.window_pos_y = Some(cy);
                let _ = save_widgets_config(&self.state.widgets);
            }
        }
        if self.hud_resize_drag.take().is_some() {
            let _ = save_widgets_config(&self.state.widgets);
            self.dirty = true;
        }
        if self.hud_opacity_drag.take().is_some() {
            let _ = save_widgets_config(&self.state.widgets);
            self.dirty = true;
        }
        if let Some((_, _, _, _, pending_action, moved)) = self.hud_drag.take() {
            if moved {
                self.state.widgets.hud_pos_x = Some(self.win_x);
                self.state.widgets.hud_pos_y = Some(self.win_y);
                let _ = save_widgets_config(&self.state.widgets);
            } else if let Some(act) = pending_action {
                self.execute_action(act);
                self.dirty = true;
            }
        }
        if self.resize_drag.take().is_some() {
            let _ = save_widgets_config(&self.state.widgets);
            self.dirty = true;
        }
    }

    fn on_mouse_wheel(&mut self, down: bool, event_x: i32) {
        if !self.state.interactive {
            return;
        }
        if self.state.changelog_open {
            let max_s = EMBEDDED_CHANGELOG.lines().count().saturating_sub(8);
            if down {
                self.state.changelog_scroll = (self.state.changelog_scroll + 3).min(max_s);
            } else {
                self.state.changelog_scroll = self.state.changelog_scroll.saturating_sub(3);
            }
            self.dirty = true;
            return;
        }
        match self.state.tab {
            DashboardTab::ItemSearch => {
                match self.state.search_subtab {
                    SearchSubTab::Results => {
                        let max_s = self
                            .state
                            .market_result
                            .as_ref()
                            .map(|r| r.listings.len().saturating_sub(6))
                            .unwrap_or(0);
                        if down {
                            self.state.market_scroll = (self.state.market_scroll + 1).min(max_s);
                        } else {
                            self.state.market_scroll = self.state.market_scroll.saturating_sub(1);
                        }
                    }
                    SearchSubTab::History => {
                        let max_s = self.state.widgets.market_history.len().saturating_sub(6);
                        if down {
                            self.state.market_history_scroll =
                                (self.state.market_history_scroll + 1).min(max_s);
                        } else {
                            self.state.market_history_scroll =
                                self.state.market_history_scroll.saturating_sub(1);
                        }
                    }
                    SearchSubTab::Catalog => {
                        if down {
                            self.state.search_scroll = (self.state.search_scroll + 1).min(30);
                        } else {
                            self.state.search_scroll = self.state.search_scroll.saturating_sub(1);
                        }
                    }
                    SearchSubTab::Filters => {}
                }
                self.dirty = true;
            }
            DashboardTab::PriceCheck => {
                if self.state.slot_picker_idx.is_some() {
                    let is_w = self
                        .state
                        .price_check
                        .as_ref()
                        .is_some_and(|pc| pc.editor.is_weapon);
                    let total = search_augments(&self.state.slot_picker_query, is_w).len();
                    let max_s = total.saturating_sub(7);
                    if down {
                        self.state.slot_picker_scroll =
                            (self.state.slot_picker_scroll + 1).min(max_s);
                    } else {
                        self.state.slot_picker_scroll =
                            self.state.slot_picker_scroll.saturating_sub(1);
                    }
                    self.dirty = true;
                    return;
                }
                if self.state.price_check.is_none() {
                    let max_h = self.state.widgets.price_history.len().saturating_sub(6);
                    if down {
                        self.state.price_history_scroll =
                            (self.state.price_history_scroll + 1).min(max_h);
                    } else {
                        self.state.price_history_scroll =
                            self.state.price_history_scroll.saturating_sub(1);
                    }
                    self.dirty = true;
                    return;
                }
                let mx = event_x as f64;
                let split_x = ((self.width as f64 - 28.0) * 0.47).clamp(335.0, 440.0) + 20.0;
                if mx >= split_x && self.state.price_selected_listing.is_none() {
                    let max_l = self
                        .state
                        .price_check
                        .as_ref()
                        .and_then(|pc| pc.trade_result.as_ref())
                        .map(|r| r.listings.len().saturating_sub(5))
                        .unwrap_or(0);
                    if down {
                        self.state.price_listing_scroll =
                            (self.state.price_listing_scroll + 1).min(max_l);
                    } else {
                        self.state.price_listing_scroll =
                            self.state.price_listing_scroll.saturating_sub(1);
                    }
                } else {
                    let max_s = self
                        .state
                        .price_check
                        .as_ref()
                        .map(|pc| pc.stat_filters.len().saturating_sub(5))
                        .unwrap_or(0);
                    if down {
                        self.state.price_scroll = (self.state.price_scroll + 1).min(max_s);
                    } else {
                        self.state.price_scroll = self.state.price_scroll.saturating_sub(1);
                    }
                }
                self.dirty = true;
            }
            DashboardTab::ItemInfo => {
                match self.state.info_subtab {
                    InfoSubTab::Search | InfoSubTab::History => {
                        let total_hist = self.state.widgets.info_db_history.len()
                            + self.state.widgets.info_history.len();
                        let max_h = total_hist.saturating_sub(5);
                        if down {
                            self.state.info_history_scroll =
                                (self.state.info_history_scroll + 1).min(max_h);
                        } else {
                            self.state.info_history_scroll =
                                self.state.info_history_scroll.saturating_sub(1);
                        }
                    }
                    InfoSubTab::Results => {
                        let max_r = self
                            .state
                            .info_db_result
                            .as_ref()
                            .map(|r| r.entries.len().saturating_sub(6))
                            .unwrap_or(0);
                        if down {
                            self.state.info_db_scroll =
                                (self.state.info_db_scroll + 1).min(max_r);
                        } else {
                            self.state.info_db_scroll =
                                self.state.info_db_scroll.saturating_sub(1);
                        }
                    }
                    InfoSubTab::Inspect => {
                        let max_s = self
                            .state
                            .waystone_report
                            .as_ref()
                            .map(|r| r.mods.len().saturating_sub(8))
                            .unwrap_or(0);
                        if down {
                            self.state.waystone_scroll =
                                (self.state.waystone_scroll + 1).min(max_s);
                        } else {
                            self.state.waystone_scroll =
                                self.state.waystone_scroll.saturating_sub(1);
                        }
                    }
                }
                self.dirty = true;
            }
            DashboardTab::XpAndTimer => {
                match self.state.runs_subtab {
                    RunsSubTab::Live => {
                        let max_l = self
                            .state
                            .runs
                            .active
                            .as_ref()
                            .map(|r| r.loot.len().saturating_sub(6))
                            .unwrap_or(0);
                        if down {
                            self.state.runs_loot_scroll =
                                (self.state.runs_loot_scroll + 1).min(max_l);
                        } else {
                            self.state.runs_loot_scroll =
                                self.state.runs_loot_scroll.saturating_sub(1);
                        }
                    }
                    RunsSubTab::Rankings => {
                        let (rows, _) = self
                            .state
                            .runs
                            .compute_rankings(self.state.runs_ranking_sort);
                        let max_r = rows.len().saturating_sub(6);
                        if down {
                            self.state.runs_rankings_scroll =
                                (self.state.runs_rankings_scroll + 1).min(max_r);
                        } else {
                            self.state.runs_rankings_scroll =
                                self.state.runs_rankings_scroll.saturating_sub(1);
                        }
                    }
                    RunsSubTab::History => {
                        let max_h = self.state.runs.store.completed.len().saturating_sub(6);
                        if down {
                            self.state.runs_history_scroll =
                                (self.state.runs_history_scroll + 1).min(max_h);
                        } else {
                            self.state.runs_history_scroll =
                                self.state.runs_history_scroll.saturating_sub(1);
                        }
                    }
                }
                self.dirty = true;
            }
            DashboardTab::CampaignNotes => {
                match self.state.guide_subtab {
                    GuideSubTab::MyNotes => {
                        let total_lines = self.state.widgets.notepad_text.split('\n').count();
                        let max_s = total_lines.saturating_sub(6);
                        if down {
                            self.state.notes_scroll = (self.state.notes_scroll + 1).min(max_s);
                        } else {
                            self.state.notes_scroll = self.state.notes_scroll.saturating_sub(1);
                        }
                    }
                    GuideSubTab::CampaignRewards => {
                        let total_rows: usize = POE2_ACT_REWARDS
                            .iter()
                            .filter(|s| {
                                self.state.widgets.sheet_act_filter == 0
                                    || s.id == self.state.widgets.sheet_act_filter
                            })
                            .map(|s| s.entries.len() + 2)
                            .sum();
                        let max_s = total_rows.saturating_sub(10);
                        if down {
                            self.state.sheet_scroll = (self.state.sheet_scroll + 1).min(max_s);
                        } else {
                            self.state.sheet_scroll = self.state.sheet_scroll.saturating_sub(1);
                        }
                    }
                }
                self.dirty = true;
            }
            _ => {}
        }
    }

    fn on_left_mouse_down(
        &mut self,
        event_x: i32,
        event_y: i32,
        root_x: i32,
        root_y: i32,
        shift: bool,
    ) {
        self.state.text_selected_all = false;
        let mx = event_x as f64;
        let my = event_y as f64;
        let wf = self.width as f64;
        let hf = self.height as f64;
        if self.state.interactive {
            self.focus_overlay_window();
        }
        if !self.state.interactive {
            if self.state.widgets.floating_bar_hidden {
                self.execute_action(UiAction::ToggleHideFloatingBar);
                self.dirty = true;
                return;
            }
            let lay = measure_pinned_hud_layout(&self.state);
            let bw = lay.bar_w as f64;
            let bh = lay.bar_h as f64;
            let vertical = self.state.widgets.hud_orientation == HudOrientation::Vertical;
            let (in_bar_corner, on_bar_right, on_bar_bottom) = if vertical {
                (
                    mx >= bw - 10.0 && mx <= bw + 2.0 && my >= bh - 10.0 && my <= bh + 2.0,
                    mx >= bw - 4.0 && mx <= bw + 2.0 && my >= 0.0 && my <= bh,
                    my >= bh - 6.0 && my <= bh + 2.0 && mx >= 0.0 && mx <= bw,
                )
            } else {
                (
                    mx >= bw - 12.0 && mx <= bw + 2.0 && my >= bh - 10.0 && my <= bh + 2.0,
                    mx >= bw - 7.0 && mx <= bw + 2.0 && my >= 0.0 && my <= bh,
                    my >= bh - 4.0 && my <= bh + 2.0 && mx >= 0.0 && mx <= bw,
                )
            };
            if bw > 0.0 && bh > 0.0 && (in_bar_corner || on_bar_right || on_bar_bottom) {
                let now = Instant::now();
                if self
                    .last_hud_resize_click
                    .map(|t| now.duration_since(t) < Duration::from_millis(340))
                    .unwrap_or(false)
                {
                    self.state.widgets.hud_custom_width = None;
                    self.state.widgets.hud_custom_height = None;
                    self.state.widgets.hud_scale = 1.0;
                    let _ = save_widgets_config(&self.state.widgets);
                    self.last_hud_resize_click = None;
                    self.hud_resize_drag = None;
                    self.dirty = true;
                    return;
                }
                self.last_hud_resize_click = Some(now);
                let edge = if in_bar_corner {
                    ResizeEdge::BottomRight
                } else if on_bar_right {
                    ResizeEdge::Right
                } else {
                    ResizeEdge::Bottom
                };
                self.hud_resize_drag = Some((
                    edge,
                    root_x,
                    root_y,
                    lay.bar_w,
                    lay.bar_h,
                    self.state.widgets.hud_scale.clamp(0.75, 1.60),
                ));
                return;
            }
            let grip_span = (20.0 * self.state.widgets.hud_scale.clamp(0.75, 1.60)).max(16.0);
            let in_grip = if vertical {
                my >= bh - grip_span - 6.0 && my < bh - 6.0
            } else {
                mx <= grip_span
            };
            if in_grip {
                let now = Instant::now();
                if self
                    .last_hud_grip_click
                    .map(|t| now.duration_since(t) < Duration::from_millis(340))
                    .unwrap_or(false)
                {
                    self.state.widgets.hud_pos_x = None;
                    self.state.widgets.hud_pos_y = None;
                    let _ = save_widgets_config(&self.state.widgets);
                    self.last_hud_grip_click = None;
                    self.hud_drag = None;
                    self.dirty = true;
                    return;
                }
                self.last_hud_grip_click = Some(now);
                self.hud_drag = Some((root_x, root_y, self.win_x, self.win_y, None, false));
            } else {
                let pending_action = self
                    .hitboxes
                    .iter()
                    .rev()
                    .find(|h| mx >= h.x && mx <= h.x + h.w && my >= h.y && my <= h.y + h.h)
                    .map(|h| h.action.clone());
                if let Some(UiAction::HudOpacitySlider {
                    origin,
                    span,
                    vertical: sl_vert,
                }) = pending_action
                {
                    self.hud_opacity_drag = Some((origin, span, sl_vert));
                    self.state.widgets.hud_opacity =
                        hud_opacity_from_pointer(origin, span, sl_vert, mx, my);
                    self.dirty = true;
                    return;
                }
                self.hud_drag = Some((
                    root_x,
                    root_y,
                    self.win_x,
                    self.win_y,
                    pending_action,
                    false,
                ));
            }
            return;
        }
        let in_corner = mx >= wf - 20.0 && my >= hf - 20.0;
        let on_right = mx >= wf - 6.0 && my > 35.0;
        let on_bottom = my >= hf - 6.0;
        if in_corner || on_right || on_bottom {
            let now = Instant::now();
            if in_corner
                && self
                    .last_grip_click
                    .map(|t| now.duration_since(t) < Duration::from_millis(320))
                    .unwrap_or(false)
            {
                self.state.widgets.window_width = 760;
                self.state.widgets.window_height = 560;
                let _ = save_widgets_config(&self.state.widgets);
                self.last_grip_click = None;
                self.dirty = true;
                return;
            }
            if in_corner {
                self.last_grip_click = Some(now);
            }
            let edge = if in_corner {
                ResizeEdge::BottomRight
            } else if on_right {
                ResizeEdge::Right
            } else {
                ResizeEdge::Bottom
            };
            self.resize_drag = Some((
                edge,
                root_x,
                root_y,
                self.state.widgets.window_width,
                self.state.widgets.window_height,
            ));
            return;
        }
        if let Some(hb) = self
            .hitboxes
            .iter()
            .rev()
            .find(|h| mx >= h.x && mx <= h.x + h.w && my >= h.y && my <= h.y + h.h)
            .cloned()
        {
            if let UiAction::HudOpacitySlider {
                origin,
                span,
                vertical: sl_vert,
            } = hb.action
            {
                self.hud_opacity_drag = Some((origin, span, sl_vert));
                self.state.widgets.hud_opacity =
                    hud_opacity_from_pointer(origin, span, sl_vert, mx, my);
                self.dirty = true;
                return;
            }
            self.execute_action(hb.action);
            self.dirty = true;
        } else if my <= 35.0 {
            let now = Instant::now();
            if self
                .last_title_click
                .map(|t| now.duration_since(t) < Duration::from_millis(320))
                .unwrap_or(false)
            {
                self.custom_pos = None;
                self.state.widgets.window_pos_x = None;
                self.state.widgets.window_pos_y = None;
                let _ = save_widgets_config(&self.state.widgets);
                self.last_title_click = None;
                self.dirty = true;
            } else {
                self.last_title_click = Some(now);
                self.drag_offset = Some((event_x, event_y));
            }
        } else if self.state.recording_hotkey.is_some() {
            self.cancel_hotkey_recording(true);
            self.dirty = true;
        } else if self.state.slot_picker_idx.is_some() {
            self.state.slot_picker_idx = None;
            self.state.slot_picker_query.clear();
            self.state.slot_picker_scroll = 0;
            if self.state.text_focus == TextFocus::SlotAugmentSearch {
                self.state.text_focus = TextFocus::None;
            }
            self.dirty = true;
        } else if self.state.text_focus == TextFocus::Notepad
            && self.state.tab == DashboardTab::CampaignNotes
            && self.state.guide_subtab == GuideSubTab::MyNotes
            && {
                let nr = notes_layout_rect_for_window(wf, hf);
                mx >= nr.body_x
                    && mx <= nr.body_x + nr.body_w
                    && my >= nr.body_y
                    && my <= nr.body_y + nr.body_h
            }
        {
            let byte_pos = self.notes_byte_index_at(mx, my);
            self.state
                .note_editor
                .on_mouse_down(&self.state.widgets.notepad_text, byte_pos, shift);
            self.state.cursor_visible = true;
            self.last_cursor_blink = Instant::now();
            self.dirty = true;
        } else if self.state.text_focus != TextFocus::None {
            if self.state.text_focus == TextFocus::Notepad {
                self.state.note_editor.clear_selection();
                let _ = save_widgets_config(&self.state.widgets);
            }
            self.state.text_focus = TextFocus::None;
            self.dirty = true;
        }
    }

    #[cfg(target_os = "windows")]
    fn handle_win32_event(&mut self, ev: crate::win32_overlay::Win32Event) {
        use crate::win32_overlay::Win32Event;
        let can_interact = self.state.interactive || self.state.has_any_pinned_hud();
        match ev {
            Win32Event::Paint => self.dirty = true,
            Win32Event::FocusOut => self.on_focus_out(),
            Win32Event::MouseMove {
                x,
                y,
                root_x,
                root_y,
            } if can_interact => self.on_mouse_move(x, y, root_x, root_y),
            Win32Event::MouseLeave if can_interact => self.on_mouse_leave(),
            Win32Event::MouseUp { .. } => self.on_mouse_up(),
            Win32Event::MouseWheel { delta, x, .. } if self.state.interactive => {
                self.on_mouse_wheel(delta < 0, x);
            }
            Win32Event::MouseDown {
                x,
                y,
                root_x,
                root_y,
                shift,
            } if can_interact => self.on_left_mouse_down(x, y, root_x, root_y, shift),
            Win32Event::RawKeyDown {
                vk,
                ctrl,
                alt,
                shift,
            } if self.state.interactive && self.state.recording_hotkey.is_some() => {
                if let Some(action) = self.state.recording_hotkey {
                    let is_esc = vk == 0x1B;
                    let is_clear = vk == 0x08 || vk == 0x2E;
                    let key_name = crate::input::win_vk_to_key_name(vk);
                    self.commit_recorded_hotkey(
                        action,
                        (ctrl, alt, shift),
                        key_name,
                        is_esc,
                        is_clear,
                    );
                    self.dirty = true;
                }
            }
            Win32Event::KeySym { keysym, ctrl, shift }
                if self.state.interactive && self.state.recording_hotkey.is_none() =>
            {
                self.handle_keypress(keysym, ctrl, shift);
                self.dirty = true;
            }
            Win32Event::TaskbarRestore => {
                self.restore_from_taskbar_or_tray(false);
            }
            Win32Event::TrayRestore => {
                self.restore_from_taskbar_or_tray(false);
            }
            Win32Event::TrayToggleTopBar => {
                self.execute_action(UiAction::ToggleFloatingTab);
                self.dirty = true;
            }
            Win32Event::TrayOpenTab(tab_idx) => {
                let tab = match tab_idx {
                    0 => DashboardTab::PriceCheck,
                    1 => DashboardTab::ItemInfo,
                    2 => DashboardTab::ItemSearch,
                    _ => DashboardTab::Settings,
                };
                self.restore_from_taskbar_or_tray(false);
                self.state.tab = tab;
                self.dirty = true;
            }
            Win32Event::TrayToggleShowInTaskbar => {
                self.execute_action(UiAction::ToggleShowInTaskbarAlways);
                self.dirty = true;
            }
            Win32Event::TrayCheckUpdates => {
                self.restore_from_taskbar_or_tray(false);
                self.state.tab = DashboardTab::Settings;
                self.state.settings_subtab = SettingsSubTab::About;
                self.execute_action(UiAction::CheckForUpdates);
                self.dirty = true;
            }
            Win32Event::TaskbarClose => {
                self.execute_action(UiAction::ExitApp);
            }
            _ => {}
        }
    }

    #[cfg(target_os = "linux")]
    fn handle_x11_event(&mut self, ev: Event) {
        let tb_ev = if let Some(ref mut tb) = self.linux_taskbar {
            tb.handle_event(&self.conn, self.screen_num, &ev)
        } else {
            LinuxTaskbarEvent::None
        };
        match tb_ev {
            LinuxTaskbarEvent::RestoreDashboard => {
                self.restore_from_taskbar_or_tray(false);
                return;
            }
            LinuxTaskbarEvent::ToggleTopBar => {
                self.execute_action(UiAction::ToggleFloatingTab);
                self.dirty = true;
                return;
            }
            LinuxTaskbarEvent::OpenTab(tab) => {
                self.restore_from_taskbar_or_tray(false);
                self.state.tab = tab;
                self.dirty = true;
                return;
            }
            LinuxTaskbarEvent::ToggleShowInTaskbarAlways => {
                self.execute_action(UiAction::ToggleShowInTaskbarAlways);
                self.dirty = true;
                return;
            }
            LinuxTaskbarEvent::CheckForUpdates => {
                self.restore_from_taskbar_or_tray(false);
                self.state.tab = DashboardTab::Settings;
                self.state.settings_subtab = SettingsSubTab::About;
                self.execute_action(UiAction::CheckForUpdates);
                self.dirty = true;
                return;
            }
            LinuxTaskbarEvent::ExitApp => {
                self.execute_action(UiAction::ExitApp);
                return;
            }
            LinuxTaskbarEvent::None => {}
        }
        let can_interact = self.state.interactive || self.state.has_any_pinned_hud();
        match ev {
            Event::Expose(_) => self.dirty = true,
            Event::FocusOut(_) => {
                self.state.text_selected_all = false;
                self.on_focus_out();
            }
            Event::EnterNotify(_) if self.state.interactive => {
                // Take focus away from Proton/Wine Path of Exile 2 BEFORE a click happens so
                // XInput2 raw clicks never fire into items/ground behind Exalted-UI!
                self.claim_focus_from_game_if_needed();
            }
            Event::MotionNotify(m) if can_interact => {
                self.on_mouse_move(m.event_x as i32, m.event_y as i32, m.root_x as i32, m.root_y as i32);
            }
            Event::LeaveNotify(_) if can_interact => self.on_mouse_leave(),
            Event::ButtonRelease(b) if b.detail == 1 => self.on_mouse_up(),
            Event::ButtonPress(b) if self.state.interactive && (b.detail == 4 || b.detail == 5) => {
                self.focus_overlay_window();
                self.on_mouse_wheel(b.detail == 5, b.event_x as i32);
            }
            Event::ButtonPress(b) if can_interact && b.detail == 1 => {
                let shift = (u16::from(b.state) & 1) != 0;
                self.on_left_mouse_down(
                    b.event_x as i32,
                    b.event_y as i32,
                    b.root_x as i32,
                    b.root_y as i32,
                    shift,
                );
            }
            Event::ButtonPress(_) if self.state.interactive => {
                // Swallow right/middle/side clicks inside the overlay window so they never click behind it!
                self.focus_overlay_window();
            }
            Event::KeyPress(k) if self.state.interactive => {
                let st = u16::from(k.state);
                let shift = (st & 1) != 0;
                let ctrl = (st & 4) != 0;
                let alt = (st & 8) != 0;
                if let Some(&(sym_plain, sym_shift)) = self.keymap.get(&k.detail) {
                    if let Some(action) = self.state.recording_hotkey {
                        let is_esc = sym_plain == 0xff1b;
                        let is_clear = sym_plain == 0xff08 || sym_plain == 0xffff;
                        let key_name = x11_keysym_to_key_name(sym_plain);
                        self.commit_recorded_hotkey(
                            action,
                            (ctrl, alt, shift),
                            key_name,
                            is_esc,
                            is_clear,
                        );
                    } else {
                        let sym = if shift && sym_shift != 0 {
                            sym_shift
                        } else {
                            sym_plain
                        };
                        self.handle_keypress(sym, ctrl, shift);
                    }
                    self.dirty = true;
                }
            }
            _ => {}
        }
    }

    fn handle_keypress(&mut self, keysym: u32, ctrl: bool, shift: bool) {
        const XK_ESCAPE: u32 = 0xff1b;
        const XK_BACKSPACE: u32 = 0xff08;
        const XK_DELETE: u32 = 0xffff;
        const XK_RETURN: u32 = 0xff0d;
        const XK_KP_ENTER: u32 = 0xff8d;
        const XK_TAB: u32 = 0xff09;
        const XK_ISO_LEFT_TAB: u32 = 0xfe20;
        const XK_HOME: u32 = 0xff50;
        const XK_LEFT: u32 = 0xff51;
        const XK_UP: u32 = 0xff52;
        const XK_RIGHT: u32 = 0xff53;
        const XK_DOWN: u32 = 0xff54;
        const XK_PRIOR: u32 = 0xff55;
        const XK_NEXT: u32 = 0xff56;
        const XK_END: u32 = 0xff57;

        // Normalize Linux keypad navigation keysyms (when NumLock is off) to standard nav keysyms.
        let keysym = match keysym {
            0xff95 => XK_HOME,
            0xff96 => XK_LEFT,
            0xff97 => XK_UP,
            0xff98 => XK_RIGHT,
            0xff99 => XK_DOWN,
            0xff9a => XK_PRIOR,
            0xff9b => XK_NEXT,
            0xff9c => XK_END,
            0xff9f => XK_DELETE,
            other => other,
        };

        if keysym == XK_ESCAPE {
            self.state.text_selected_all = false;
            if self.state.changelog_open {
                self.state.changelog_open = false;
                return;
            }
            if self.state.category_picker_open {
                self.state.category_picker_open = false;
                return;
            }
            if self.state.slot_picker_idx.is_some() {
                self.state.slot_picker_idx = None;
                self.state.slot_picker_query.clear();
                self.state.slot_picker_scroll = 0;
                self.state.text_focus = TextFocus::None;
                return;
            }
            if self.state.price_stat_picker_open {
                self.state.price_stat_picker_open = false;
                self.state.price_stat_query.clear();
                self.state.text_focus = TextFocus::None;
                return;
            }
            if self.state.text_focus == TextFocus::Notepad {
                // Pressing Esc while editing Notes saves cleanly to drive & returns to Read-Only mode!
                self.state.note_editor.clear_selection();
                self.state.text_focus = TextFocus::None;
                let _ = save_widgets_config(&self.state.widgets);
                self.state.status_banner =
                    Some(format!("Saved notes to {}", notes_display_path()));
                return;
            }
            if self.state.text_focus != TextFocus::None {
                self.state.text_focus = TextFocus::None;
                return;
            }
            // Never auto-hide the Dashboard window on Esc — click `Hide` or press Shift+Space!
            return;
        }
        if self.state.changelog_open {
            let max_s = EMBEDDED_CHANGELOG.lines().count().saturating_sub(8);
            match keysym {
                XK_DOWN => {
                    self.state.changelog_scroll = (self.state.changelog_scroll + 2).min(max_s);
                }
                XK_UP => {
                    self.state.changelog_scroll = self.state.changelog_scroll.saturating_sub(2);
                }
                XK_NEXT => {
                    self.state.changelog_scroll = (self.state.changelog_scroll + 10).min(max_s);
                }
                XK_PRIOR => {
                    self.state.changelog_scroll = self.state.changelog_scroll.saturating_sub(10);
                }
                _ => {}
            }
            return;
        }

        let is_enter = keysym == XK_RETURN || keysym == XK_KP_ENTER;
        let ctrl_ascii = if ctrl && keysym <= 0x7f {
            Some((keysym as u8).to_ascii_lowercase())
        } else {
            None
        };

        // Full-featured multi-line desktop text editor when My Notes is in Edit mode!
        if self.state.text_focus == TextFocus::Notepad {
            self.state.cursor_visible = true;
            self.last_cursor_blink = Instant::now();
            self.state.text_selected_all = false;

            if let Some(low) = ctrl_ascii {
                match low {
                    b'a' => {
                        self.state
                            .note_editor
                            .select_all(&self.state.widgets.notepad_text);
                    }
                    b'c' => {
                        if let Some(txt) = self
                            .state
                            .note_editor
                            .copy_text(&self.state.widgets.notepad_text)
                        {
                            let _ = self.effect_tx.send(DashboardEffect::CopyText(txt));
                        }
                    }
                    b'x' => {
                        if let Some(txt) = self
                            .state
                            .note_editor
                            .cut_text(&mut self.state.widgets.notepad_text)
                        {
                            let _ = self.effect_tx.send(DashboardEffect::CopyText(txt));
                            let _ = save_widgets_config(&self.state.widgets);
                            self.ensure_notes_cursor_visible();
                        }
                    }
                    b'v' => {
                        let _ = self.effect_tx.send(DashboardEffect::RequestClipboardPaste);
                    }
                    b'z' => {
                        let changed = if shift {
                            self.state
                                .note_editor
                                .redo(&mut self.state.widgets.notepad_text)
                        } else {
                            self.state
                                .note_editor
                                .undo(&mut self.state.widgets.notepad_text)
                        };
                        if changed {
                            let _ = save_widgets_config(&self.state.widgets);
                            self.ensure_notes_cursor_visible();
                        }
                    }
                    b'y' if self
                        .state
                        .note_editor
                        .redo(&mut self.state.widgets.notepad_text) =>
                    {
                        let _ = save_widgets_config(&self.state.widgets);
                        self.ensure_notes_cursor_visible();
                    }
                    _ => {}
                }
                return;
            }

            let mut edited = false;
            let mut moved = false;
            match keysym {
                XK_LEFT => {
                    self.state.note_editor.move_left(
                        &self.state.widgets.notepad_text,
                        ctrl,
                        shift,
                    );
                    moved = true;
                }
                XK_RIGHT => {
                    self.state.note_editor.move_right(
                        &self.state.widgets.notepad_text,
                        ctrl,
                        shift,
                    );
                    moved = true;
                }
                XK_UP => {
                    self.state.note_editor.move_vertical(
                        &self.state.widgets.notepad_text,
                        -1,
                        shift,
                    );
                    moved = true;
                }
                XK_DOWN => {
                    self.state.note_editor.move_vertical(
                        &self.state.widgets.notepad_text,
                        1,
                        shift,
                    );
                    moved = true;
                }
                XK_PRIOR => {
                    self.state.note_editor.move_vertical(
                        &self.state.widgets.notepad_text,
                        -12,
                        shift,
                    );
                    moved = true;
                }
                XK_NEXT => {
                    self.state.note_editor.move_vertical(
                        &self.state.widgets.notepad_text,
                        12,
                        shift,
                    );
                    moved = true;
                }
                XK_HOME => {
                    self.state.note_editor.move_home(
                        &self.state.widgets.notepad_text,
                        ctrl,
                        shift,
                    );
                    moved = true;
                }
                XK_END => {
                    self.state.note_editor.move_end(
                        &self.state.widgets.notepad_text,
                        ctrl,
                        shift,
                    );
                    moved = true;
                }
                XK_BACKSPACE => {
                    edited = self
                        .state
                        .note_editor
                        .backspace(&mut self.state.widgets.notepad_text, ctrl);
                }
                XK_DELETE => {
                    edited = self
                        .state
                        .note_editor
                        .delete_forward(&mut self.state.widgets.notepad_text, ctrl);
                }
                XK_RETURN | XK_KP_ENTER if !ctrl => {
                    edited = self.state.note_editor.insert_str(
                        &mut self.state.widgets.notepad_text,
                        "\n",
                        NOTE_MAX_BYTES,
                    );
                }
                XK_TAB | XK_ISO_LEFT_TAB if !ctrl => {
                    edited = self.state.note_editor.indent_tab(
                        &mut self.state.widgets.notepad_text,
                        shift || keysym == XK_ISO_LEFT_TAB,
                        NOTE_MAX_BYTES,
                    );
                }
                _ if !ctrl => {
                    if let Some(ch) = keysym_to_char(keysym) {
                        let mut buf = [0u8; 4];
                        let s = ch.encode_utf8(&mut buf);
                        edited = self.state.note_editor.insert_str(
                            &mut self.state.widgets.notepad_text,
                            s,
                            NOTE_MAX_BYTES,
                        );
                    }
                }
                _ => {}
            }
            if edited {
                let _ = save_widgets_config(&self.state.widgets);
                self.ensure_notes_cursor_visible();
            } else if moved {
                self.ensure_notes_cursor_visible();
            }
            return;
        }

        if self.state.text_focus != TextFocus::None {
            self.state.cursor_visible = true;
            self.last_cursor_blink = Instant::now();

            // Native Ctrl+A (Select All), Ctrl+C (Copy), Ctrl+X (Cut), Ctrl+V (Paste), and arrow deselect across ALL single-line text fields!
            if ctrl {
                match ctrl_ascii {
                    Some(b'a') => {
                        let non_empty = self.active_text_snapshot().is_some_and(|s| !s.is_empty());
                        self.state.text_selected_all = non_empty;
                    }
                    Some(b'c') => {
                        if let Some(txt) = self.active_text_snapshot().filter(|s| !s.is_empty()) {
                            let _ = self.effect_tx.send(DashboardEffect::CopyText(txt));
                        }
                    }
                    Some(b'x') => {
                        if let Some(txt) = self.active_text_snapshot().filter(|s| !s.is_empty()) {
                            let _ = self.effect_tx.send(DashboardEffect::CopyText(txt));
                            self.clear_active_text_field();
                        }
                        self.state.text_selected_all = false;
                    }
                    Some(b'v') => {
                        let _ = self.effect_tx.send(DashboardEffect::RequestClipboardPaste);
                    }
                    _ => {}
                }
                return;
            }

            if matches!(keysym, XK_LEFT | XK_RIGHT | XK_HOME | XK_END) {
                self.state.text_selected_all = false;
                return;
            }

            // Backspace or Delete when all text is selected clears the entire field immediately!
            if self.state.text_selected_all && (keysym == XK_BACKSPACE || keysym == XK_DELETE) {
                self.clear_active_text_field();
                self.state.text_selected_all = false;
                return;
            }
        }

        match self.state.text_focus {
            TextFocus::PriceStatSearch => {
                if keysym == XK_BACKSPACE {
                    self.state.price_stat_query.pop();
                } else if is_enter {
                    self.state.text_selected_all = false;
                    let top = search_stat_index(
                        &self.state.stat_index,
                        &self.state.price_stat_query,
                        1,
                    );
                    if let Some((id, group, label)) = top.into_iter().next() {
                        self.execute_action(UiAction::AddCustomPriceStat { id, group, label });
                    }
                } else if (0x20..=0x7e).contains(&keysym) {
                    if self.state.text_selected_all {
                        self.state.price_stat_query.clear();
                        self.state.text_selected_all = false;
                    }
                    if self.state.price_stat_query.len() < 44 {
                        self.state.price_stat_query.push((keysym as u8) as char);
                    }
                }
            }
            TextFocus::SlotAugmentSearch => {
                if keysym == XK_BACKSPACE {
                    self.state.slot_picker_query.pop();
                    self.state.slot_picker_scroll = 0;
                } else if is_enter {
                    self.state.text_selected_all = false;
                    if let Some(slot_idx) = self.state.slot_picker_idx {
                        let is_w = self
                            .state
                            .price_check
                            .as_ref()
                            .is_some_and(|pc| pc.editor.is_weapon);
                        if let Some(&aug) =
                            search_augments(&self.state.slot_picker_query, is_w).first()
                        {
                            self.execute_action(UiAction::SelectSlotAugment { slot_idx, aug });
                        }
                    }
                } else if (0x20..=0x7e).contains(&keysym) {
                    if self.state.text_selected_all {
                        self.state.slot_picker_query.clear();
                        self.state.text_selected_all = false;
                    }
                    if self.state.slot_picker_query.len() < 36 {
                        self.state.slot_picker_query.push((keysym as u8) as char);
                        self.state.slot_picker_scroll = 0;
                    }
                }
            }
            TextFocus::InfoDbSearch => {
                if keysym == XK_BACKSPACE {
                    self.state.info_db_query.pop();
                } else if is_enter {
                    self.state.text_selected_all = false;
                    self.dispatch_info_db_search();
                } else if (0x20..=0x7e).contains(&keysym) {
                    if self.state.text_selected_all {
                        self.state.info_db_query.clear();
                        self.state.text_selected_all = false;
                    }
                    if self.state.info_db_query.len() < 56 {
                        self.state.info_db_query.push((keysym as u8) as char);
                    }
                }
            }
            TextFocus::ItemSearch => {
                if keysym == XK_BACKSPACE {
                    self.state.search_query.pop();
                    self.state.search_scroll = 0;
                } else if is_enter && self.state.search_subtab != SearchSubTab::Catalog {
                    self.state.text_selected_all = false;
                    self.dispatch_market_search();
                } else if (0x20..=0x7e).contains(&keysym) {
                    if self.state.text_selected_all {
                        self.state.search_query.clear();
                        self.state.text_selected_all = false;
                    }
                    if self.state.search_query.len() < 48 {
                        self.state.search_query.push((keysym as u8) as char);
                        self.state.search_scroll = 0;
                    }
                }
            }
            TextFocus::StatFilterSearch => {
                if keysym == XK_BACKSPACE {
                    self.state.stat_search_query.pop();
                } else if is_enter {
                    self.state.text_selected_all = false;
                    // Press Enter -> add top autocomplete stat immediately!
                    let top = search_stat_index(&self.state.stat_index, &self.state.stat_search_query, 1);
                    if let Some((id, group, label)) = top.into_iter().next() {
                        self.execute_action(UiAction::AddCustomMarketStat { id, group, label });
                    }
                } else if (0x20..=0x7e).contains(&keysym) {
                    if self.state.text_selected_all {
                        self.state.stat_search_query.clear();
                        self.state.text_selected_all = false;
                    }
                    if self.state.stat_search_query.len() < 44 {
                        self.state.stat_search_query.push((keysym as u8) as char);
                    }
                }
            }
            TextFocus::MarketNumeric(_) | TextFocus::CustomStatMin(_) | TextFocus::CustomStatMax(_) => {
                if keysym == XK_BACKSPACE {
                    self.state.num_edit_buf.pop();
                    self.apply_numeric_buffer();
                } else if is_enter {
                    self.state.text_selected_all = false;
                    self.apply_numeric_buffer();
                    self.state.text_focus = TextFocus::None;
                    self.dispatch_market_search();
                } else if (b'0' as u32..=b'9' as u32).contains(&keysym) || keysym == b'.' as u32 {
                    if self.state.text_selected_all {
                        self.state.num_edit_buf.clear();
                        self.state.text_selected_all = false;
                    }
                    let ch = (keysym as u8) as char;
                    if self.state.num_edit_buf.len() < 6
                        && (ch != '.' || !self.state.num_edit_buf.contains('.'))
                    {
                        self.state.num_edit_buf.push(ch);
                        self.apply_numeric_buffer();
                    }
                }
            }
            TextFocus::Notepad => {}
            TextFocus::None => {
                // Ultra-snappy pro keyboard navigation when not typing!
                if !ctrl && (keysym == XK_TAB || keysym == XK_ISO_LEFT_TAB) {
                    let cur = DashboardTab::ALL
                        .iter()
                        .position(|(t, _)| *t == self.state.tab)
                        .unwrap_or(0);
                    let len = DashboardTab::ALL.len();
                    let next = if shift || keysym == XK_ISO_LEFT_TAB {
                        (cur + len - 1) % len
                    } else {
                        (cur + 1) % len
                    };
                    self.execute_action(UiAction::SelectTab(DashboardTab::ALL[next].0));
                } else if !ctrl && (b'1' as u32..=b'7' as u32).contains(&keysym) {
                    let idx = (keysym - b'1' as u32) as usize;
                    if let Some(&(tab, _)) = DashboardTab::ALL.get(idx) {
                        self.execute_action(UiAction::SelectTab(tab));
                    }
                } else if !ctrl && keysym == b'/' as u32 {
                    self.execute_action(UiAction::SelectTab(DashboardTab::ItemSearch));
                    self.grab_keyboard_focus();
                } else if !ctrl
                    && (keysym == b'r' as u32 || keysym == b'R' as u32)
                    && self.state.tab == DashboardTab::PriceCheck
                {
                    self.execute_action(UiAction::ExecuteTradeSearch);
                } else if !ctrl && (keysym == b't' as u32 || keysym == b'T' as u32) {
                    self.execute_action(UiAction::ToggleDarkMode);
                }
            }
        }
    }

    fn active_text_snapshot(&self) -> Option<String> {
        match self.state.text_focus {
            TextFocus::PriceStatSearch => Some(self.state.price_stat_query.clone()),
            TextFocus::SlotAugmentSearch => Some(self.state.slot_picker_query.clone()),
            TextFocus::InfoDbSearch => Some(self.state.info_db_query.clone()),
            TextFocus::ItemSearch => Some(self.state.search_query.clone()),
            TextFocus::StatFilterSearch => Some(self.state.stat_search_query.clone()),
            TextFocus::MarketNumeric(_)
            | TextFocus::CustomStatMin(_)
            | TextFocus::CustomStatMax(_) => Some(self.state.num_edit_buf.clone()),
            TextFocus::Notepad => Some(self.state.widgets.notepad_text.clone()),
            TextFocus::None => None,
        }
    }

    fn clear_active_text_field(&mut self) {
        match self.state.text_focus {
            TextFocus::PriceStatSearch => self.state.price_stat_query.clear(),
            TextFocus::SlotAugmentSearch => {
                self.state.slot_picker_query.clear();
                self.state.slot_picker_scroll = 0;
            }
            TextFocus::InfoDbSearch => self.state.info_db_query.clear(),
            TextFocus::ItemSearch => {
                self.state.search_query.clear();
                self.state.search_scroll = 0;
            }
            TextFocus::StatFilterSearch => self.state.stat_search_query.clear(),
            TextFocus::MarketNumeric(_)
            | TextFocus::CustomStatMin(_)
            | TextFocus::CustomStatMax(_) => {
                self.state.num_edit_buf.clear();
                self.apply_numeric_buffer();
            }
            TextFocus::Notepad => {
                self.state.widgets.notepad_text.clear();
                let _ = save_widgets_config(&self.state.widgets);
            }
            TextFocus::None => {}
        }
    }

    fn execute_action(&mut self, action: UiAction) {
        self.state.status_banner = None;
        if !matches!(action, UiAction::StartRecordHotkey(_))
            && self.state.recording_hotkey.is_some()
        {
            self.cancel_hotkey_recording(false);
        }
        match action {
            UiAction::CloseInteractive => {
                self.state.interactive = false;
                self.state.hover_pos = None;
                self.state.note_editor.clear_selection();
                self.state.text_focus = TextFocus::None;
                self.restore_game_focus();
                if self.state.widgets.minimize_to_tray {
                    self.in_tray = true;
                }
                self.sync_taskbar_visibility();
            }
            UiAction::MinimizeToTray => {
                self.state.interactive = false;
                self.state.hover_pos = None;
                self.state.note_editor.clear_selection();
                self.state.text_focus = TextFocus::None;
                self.restore_game_focus();
                self.set_tray_mode(true);
            }
            UiAction::SetMinimizeToTray(to_tray) => {
                self.state.widgets.minimize_to_tray = to_tray;
                let _ = save_widgets_config(&self.state.widgets);
                if !to_tray {
                    self.in_tray = false;
                }
                self.sync_taskbar_visibility();
                self.state.status_banner = Some(if to_tray {
                    "Hide will minimize Exalted-UI into the system tray".to_string()
                } else {
                    "Taskbar follows window state (enable Show in Taskbar Always to keep it pinned)".to_string()
                });
            }
            UiAction::ToggleShowInTaskbarAlways => {
                self.state.widgets.show_in_taskbar_always =
                    !self.state.widgets.show_in_taskbar_always;
                if self.state.widgets.show_in_taskbar_always {
                    self.in_tray = false;
                }
                let _ = save_widgets_config(&self.state.widgets);
                self.sync_taskbar_visibility();
                self.state.status_banner = Some(if self.state.widgets.show_in_taskbar_always {
                    "Show in taskbar always enabled".to_string()
                } else {
                    "Taskbar icon shown only while the Exalted-UI window is open".to_string()
                });
            }
            UiAction::ExitApp => {
                self.cancel_hotkey_recording(false);
                let _ = save_widgets_config(&self.state.widgets);
                let _ = self.effect_tx.send(DashboardEffect::ExitApp);
            }
            UiAction::RestartToApplyUpdate => {
                if let UpdateCheckStatus::ReadyToRestart(staged) = self.state.update_status.clone() {
                    let ver = staged.version.clone();
                    self.state.update_status = UpdateCheckStatus::Installing(ver.clone());
                    self.state.status_banner =
                        Some(format!("Restarting to apply Exalted-UI v{ver}..."));
                    let _ = self
                        .trade_tx
                        .send(TradeWorkReq::ApplyStagedUpdate(Box::new(staged)));
                }
            }
            UiAction::OpenFromFloatingTab(maybe_tab) => {
                self.in_tray = false;
                self.user_opened_once = true;
                self.state.interactive = true;
                self.sync_taskbar_visibility();
                self.state.hover_pos = None;
                self.state.equipped_store = load_equipped_store();
                if let Some(t) = maybe_tab {
                    self.state.tab = t;
                    if t == DashboardTab::CampaignNotes {
                        let loaded = load_notes_from_drive(&self.state.widgets.notepad_text);
                        if loaded != self.state.widgets.notepad_text {
                            self.state.widgets.notepad_text = loaded;
                            self.state
                                .note_editor
                                .reset_for_external_load(&self.state.widgets.notepad_text);
                        }
                    }
                }
                self.state.note_editor.clear_selection();
                self.state.text_focus = TextFocus::None;
                self.ensure_economy_loaded(false);
            }
            UiAction::ToggleHideFloatingBar => {
                self.state.widgets.floating_bar_hidden = !self.state.widgets.floating_bar_hidden;
                self.state.hover_pos = None;
                let _ = save_widgets_config(&self.state.widgets);
            }
            UiAction::ToggleCollapsePinnedHud => {
                self.state.widgets.pinned_hud_collapsed = !self.state.widgets.pinned_hud_collapsed;
                self.state.hover_pos = None;
                let _ = save_widgets_config(&self.state.widgets);
            }
            UiAction::HudOpacitySlider { .. } => {}
            UiAction::ToggleHudPreview => {
                self.state.hud_preview_enabled = !self.state.hud_preview_enabled;
                if !self.state.hud_preview_enabled {
                    self.hide_live_preview();
                }
            }
            UiAction::OpenPriceHistoryItem(idx) => {
                if let Some(entry) = self.state.widgets.price_history.get(idx).cloned() {
                    let parsed = crate::parser::parse_poe2_item(&entry.raw_text, None);
                    let anchor = self.last_anchor;
                    self.handle_command(DashboardCommand::ShowPriceCheck {
                        raw_text: entry.raw_text,
                        item: parsed,
                        anchor,
                    });
                }
            }
            UiAction::DeletePriceHistoryItem(idx) => {
                if idx < self.state.widgets.price_history.len() {
                    self.state.widgets.price_history.remove(idx);
                    let _ = save_widgets_config(&self.state.widgets);
                }
            }
            UiAction::ClearPriceHistory => {
                self.state.widgets.price_history.clear();
                self.state.price_history_scroll = 0;
                let _ = save_widgets_config(&self.state.widgets);
                self.state.status_banner = Some("Cleared Price Check history".to_string());
            }
            UiAction::ClearActivePriceCheck => {
                self.state.price_check = None;
                self.state.price_selected_listing = None;
                self.state.price_stat_picker_open = false;
                self.state.slot_picker_idx = None;
                self.state.slot_picker_query.clear();
                self.state.slot_picker_scroll = 0;
                self.state.price_history_scroll = 0;
            }
            UiAction::SetInfoSubTab(sub) => {
                self.state.info_subtab = sub;
                if sub != InfoSubTab::Search && self.state.text_focus == TextFocus::InfoDbSearch {
                    self.state.text_focus = TextFocus::None;
                }
            }
            UiAction::FocusInfoDbSearch => {
                self.state.text_focus = TextFocus::InfoDbSearch;
                self.grab_keyboard_focus();
            }
            UiAction::ClearInfoDbSearch => {
                self.state.info_db_query.clear();
                self.state.info_db_filter = InfoDbFilter::All;
                self.state.info_db_result = None;
                self.state.info_db_selected_idx = None;
                self.state.info_db_error = None;
                self.state.info_db_scroll = 0;
                self.state.info_subtab = InfoSubTab::Search;
                self.state.text_focus = TextFocus::InfoDbSearch;
                self.grab_keyboard_focus();
            }
            UiAction::SetInfoDbFilter(f) => {
                self.state.info_db_filter = f;
                if self.state.info_subtab == InfoSubTab::Results {
                    self.dispatch_info_db_search();
                }
            }
            UiAction::ExecuteInfoDbSearch => {
                self.dispatch_info_db_search();
            }
            UiAction::QuickInfoDbSearch { query, filter } => {
                self.state.tab = DashboardTab::ItemInfo;
                self.state.info_db_query = query;
                self.state.info_db_filter = filter;
                self.dispatch_info_db_search();
            }
            UiAction::SelectInfoDbEntry(idx) => {
                self.state.info_db_selected_idx = Some(idx);
                let page_to_fetch = self
                    .state
                    .info_db_result
                    .as_ref()
                    .and_then(|r| r.entries.get(idx))
                    .map(|e| e.page_name.clone());
                if let Some(pg) = page_to_fetch {
                    self.maybe_fetch_wiki_notes(&pg);
                }
            }
            UiAction::RunInfoDbHistoryItem(idx) => {
                if let Some(h) = self.state.widgets.info_db_history.get(idx).cloned() {
                    self.state.info_db_query = h.query;
                    self.state.info_db_filter = InfoDbFilter::from_id(&h.filter_id);
                    self.dispatch_info_db_search();
                }
            }
            UiAction::DeleteInfoDbHistoryItem(idx) => {
                if idx < self.state.widgets.info_db_history.len() {
                    self.state.widgets.info_db_history.remove(idx);
                    let _ = save_widgets_config(&self.state.widgets);
                }
            }
            UiAction::ClearInfoDbHistory => {
                self.state.widgets.info_db_history.clear();
                self.state.widgets.info_history.clear();
                self.state.info_history_scroll = 0;
                let _ = save_widgets_config(&self.state.widgets);
                self.state.status_banner = Some("Cleared Info search & inspect history".to_string());
            }
            UiAction::OpenInfoHistoryItem(idx) => {
                if let Some(entry) = self.state.widgets.info_history.get(idx).cloned() {
                    let parsed = crate::parser::parse_poe2_item(&entry.raw_text, None);
                    let anchor = self.last_anchor;
                    self.handle_command(DashboardCommand::ShowItemOrWaystone {
                        raw_text: entry.raw_text,
                        item: parsed,
                        anchor,
                    });
                }
            }
            UiAction::DeleteInfoHistoryItem(idx) => {
                if idx < self.state.widgets.info_history.len() {
                    self.state.widgets.info_history.remove(idx);
                    let _ = save_widgets_config(&self.state.widgets);
                }
            }
            UiAction::ClearInfoHistory => {
                self.state.widgets.info_history.clear();
                self.state.info_history_scroll = 0;
                let _ = save_widgets_config(&self.state.widgets);
                self.state.status_banner = Some("Cleared Info history".to_string());
            }
            UiAction::ClearActiveItemInfo => {
                self.state.item_info_raw = None;
                self.state.item_info_parsed = None;
                self.state.waystone_report = None;
                self.state.info_subtab = InfoSubTab::Search;
                self.state.info_history_scroll = 0;
            }
            UiAction::RunMarketHistoryItem(idx) => {
                if let Some(s) = self.state.widgets.market_history.get(idx).cloned() {
                    self.apply_saved_market_search(s);
                }
            }
            UiAction::SaveMarketHistoryItem(idx) => {
                if let Some(s) = self.state.widgets.market_history.get(idx).cloned() {
                    let lbl = s.label.clone();
                    self.state
                        .widgets
                        .saved_market_searches
                        .retain(|x| !x.label.eq_ignore_ascii_case(&lbl));
                    self.state.widgets.saved_market_searches.insert(0, s);
                    self.state.widgets.saved_market_searches.truncate(8);
                    let _ = save_widgets_config(&self.state.widgets);
                    self.state.status_banner = Some(format!("Saved search: {lbl}"));
                }
            }
            UiAction::DeleteMarketHistoryItem(idx) => {
                if idx < self.state.widgets.market_history.len() {
                    self.state.widgets.market_history.remove(idx);
                    let _ = save_widgets_config(&self.state.widgets);
                }
            }
            UiAction::ClearMarketHistory => {
                self.state.widgets.market_history.clear();
                self.state.market_history_scroll = 0;
                let _ = save_widgets_config(&self.state.widgets);
                self.state.status_banner = Some("Cleared Market search history".to_string());
            }
            UiAction::SelectTab(t) => {
                if self.state.text_focus == TextFocus::Notepad {
                    self.state.note_editor.clear_selection();
                    let _ = save_widgets_config(&self.state.widgets);
                }
                self.state.tab = t;
                self.state.slot_picker_idx = None;
                self.state.slot_picker_query.clear();
                // Explicit edit/input clicks grab focus; switching tabs never steals keyboard focus!
                self.state.text_focus = TextFocus::None;
                if t == DashboardTab::CampaignNotes {
                    let loaded = load_notes_from_drive(&self.state.widgets.notepad_text);
                    if loaded != self.state.widgets.notepad_text {
                        self.state.widgets.notepad_text = loaded;
                        self.state
                            .note_editor
                            .reset_for_external_load(&self.state.widgets.notepad_text);
                    }
                }
                if matches!(t, DashboardTab::ItemSearch | DashboardTab::PriceCheck | DashboardTab::Settings) {
                    self.ensure_economy_loaded(false);
                }
            }
            UiAction::SetGuideSubTab(sub) => {
                if self.state.text_focus == TextFocus::Notepad {
                    self.state.note_editor.clear_selection();
                    let _ = save_widgets_config(&self.state.widgets);
                }
                self.state.text_focus = TextFocus::None;
                self.state.guide_subtab = sub;
                if sub == GuideSubTab::MyNotes {
                    let loaded = load_notes_from_drive(&self.state.widgets.notepad_text);
                    if loaded != self.state.widgets.notepad_text {
                        self.state.widgets.notepad_text = loaded;
                        self.state
                            .note_editor
                            .reset_for_external_load(&self.state.widgets.notepad_text);
                    }
                }
            }
            UiAction::ToggleStatFilter(idx) => {
                if let Some(ref mut pc) = self.state.price_check {
                    if let Some(f) = pc.stat_filters.get_mut(idx) {
                        f.enabled = !f.enabled;
                    }
                }
            }
            UiAction::AdjustStatMin(idx, delta) => {
                if let Some(ref mut pc) = self.state.price_check {
                    pc.adjust_filter_min(idx, delta);
                }
            }
            UiAction::TogglePriceStatPicker => {
                self.state.price_stat_picker_open = !self.state.price_stat_picker_open;
                if self.state.slot_picker_idx.is_some() {
                self.state.slot_picker_idx = None;
                self.state.slot_picker_query.clear();
                self.state.slot_picker_scroll = 0;
                self.state.text_focus = TextFocus::None;
                return;
            }
            if self.state.price_stat_picker_open {
                    self.state.price_stat_query.clear();
                    self.state.text_focus = TextFocus::PriceStatSearch;
                    self.ensure_economy_loaded(false);
                    self.grab_keyboard_focus();
                } else {
                    self.state.price_stat_query.clear();
                    if self.state.text_focus == TextFocus::PriceStatSearch {
                        self.state.text_focus = TextFocus::None;
                    }
                }
            }
            UiAction::FocusPriceStatSearch => {
                self.state.price_stat_picker_open = true;
                self.state.text_focus = TextFocus::PriceStatSearch;
                self.ensure_economy_loaded(false);
                self.grab_keyboard_focus();
            }
            UiAction::AddCustomPriceStat { id, group, label } => {
                if let Some(ref mut pc) = self.state.price_check {
                    let idx = pc.add_custom_stat(id, &group, label.clone());
                    self.state.price_scroll = idx;
                    self.state.status_banner = Some(format!(
                        "Added stat filter: {label} (click Search PoE2 Trade2 to search)"
                    ));
                }
                self.state.price_stat_query.clear();
                self.state.price_stat_picker_open = false;
                self.state.text_focus = TextFocus::None;
            }
            UiAction::QuickAddPriceStat(needle) => {
                let top = search_stat_index(&self.state.stat_index, needle, 1);
                if let Some((id, group, label)) = top.into_iter().next() {
                    self.execute_action(UiAction::AddCustomPriceStat { id, group, label });
                } else {
                    self.state.status_banner =
                        Some("Stat catalog still syncing — try again in a second!".to_string());
                }
            }
            UiAction::RemovePriceStatFilter(idx) => {
                if let Some(ref mut pc) = self.state.price_check {
                    pc.remove_stat_filter(idx);
                    self.state.price_scroll =
                        self.state.price_scroll.min(pc.stat_filters.len().saturating_sub(1));
                }
            }
            UiAction::ApplyFilterPreset(preset) => {
                if let Some(ref mut pc) = self.state.price_check {
                    pc.apply_preset(preset);
                }
                self.dispatch_trade_search();
            }
            UiAction::ToggleFilterIlvl => {
                if let Some(ref mut pc) = self.state.price_check {
                    pc.filter_ilvl = !pc.filter_ilvl;
                }
            }
            UiAction::ToggleFilterDps => {
                if let Some(ref mut pc) = self.state.price_check {
                    pc.filter_dps = !pc.filter_dps;
                }
            }
            UiAction::ToggleFilterSockets => {
                if let Some(ref mut pc) = self.state.price_check {
                    pc.filter_sockets = !pc.filter_sockets;
                }
            }
            UiAction::CycleCorruptedFilter => {
                if let Some(ref mut pc) = self.state.price_check {
                    pc.corrupted_filter = pc.corrupted_filter.cycle();
                }
            }
            UiAction::CyclePriceCurrency => {
                if let Some(ref mut pc) = self.state.price_check {
                    pc.cycle_price_currency();
                }
                self.dispatch_trade_search();
            }
            UiAction::ToggleInstantBuyout => {
                if let Some(ref mut pc) = self.state.price_check {
                    pc.instant_buyout_only = !pc.instant_buyout_only;
                }
                self.dispatch_trade_search();
            }
            UiAction::TogglePriceOnlineOnly => {
                if let Some(ref mut pc) = self.state.price_check {
                    pc.online_only = !pc.online_only;
                    self.state.price_listing_scroll = 0;
                    if pc.online_only {
                        if let (Some(sel), Some(ref res)) =
                            (self.state.price_selected_listing, &pc.trade_result)
                        {
                            if res.listings.get(sel).is_some_and(|l| !l.online) {
                                self.state.price_selected_listing = None;
                            }
                        }
                    }
                }
            }
            UiAction::ToggleQ20 => {
                if let Some(ref mut pc) = self.state.price_check {
                    pc.editor.toggle_q20();
                }
            }
            UiAction::OpenSlotPicker => {
                if let Some(ref mut pc) = self.state.price_check {
                    pc.editor.open_slot_picker();
                }
            }
            UiAction::CancelSlotPicker => {
                if let Some(ref mut pc) = self.state.price_check {
                    pc.editor.cancel_slot_picker();
                }
            }
            UiAction::SetSlotCount(n) => {
                if let Some(ref mut pc) = self.state.price_check {
                    pc.editor.set_slot_count(n);
                }
                if self.state.slot_picker_idx.is_some_and(|idx| idx >= n) {
                    self.state.slot_picker_idx = None;
                    self.state.slot_picker_query.clear();
                    self.state.slot_picker_scroll = 0;
                    if self.state.text_focus == TextFocus::SlotAugmentSearch {
                        self.state.text_focus = TextFocus::None;
                    }
                }
            }
            UiAction::OpenSlotAugmentPicker(idx) => {
                if self.state.slot_picker_idx == Some(idx) {
                    self.state.slot_picker_idx = None;
                    self.state.slot_picker_query.clear();
                    self.state.slot_picker_scroll = 0;
                    if self.state.text_focus == TextFocus::SlotAugmentSearch {
                        self.state.text_focus = TextFocus::None;
                    }
                } else {
                    self.state.price_stat_picker_open = false;
                    self.state.slot_picker_idx = Some(idx);
                    self.state.slot_picker_query.clear();
                    self.state.slot_picker_scroll = 0;
                    self.state.text_focus = TextFocus::SlotAugmentSearch;
                    self.grab_keyboard_focus();
                }
            }
            UiAction::FocusSlotAugmentSearch => {
                if self.state.slot_picker_idx.is_some() {
                    self.state.text_focus = TextFocus::SlotAugmentSearch;
                    self.grab_keyboard_focus();
                }
            }
            UiAction::SelectSlotAugment { slot_idx, aug } => {
                if let Some(ref mut pc) = self.state.price_check {
                    pc.editor.set_socket(slot_idx, aug);
                }
                self.state.slot_picker_idx = None;
                self.state.slot_picker_query.clear();
                self.state.slot_picker_scroll = 0;
                if self.state.text_focus == TextFocus::SlotAugmentSearch {
                    self.state.text_focus = TextFocus::None;
                }
            }
            UiAction::CloseSlotAugmentPicker => {
                self.state.slot_picker_idx = None;
                self.state.slot_picker_query.clear();
                self.state.slot_picker_scroll = 0;
                if self.state.text_focus == TextFocus::SlotAugmentSearch {
                    self.state.text_focus = TextFocus::None;
                }
            }
            UiAction::ExecuteTradeSearch => {
                self.dispatch_trade_search();
            }
            UiAction::LoadMorePrice => {
                self.dispatch_price_load_more();
            }
            UiAction::InspectPriceListing(idx_opt) => {
                self.state.price_selected_listing = idx_opt;
                if idx_opt.is_some() {
                    self.ensure_visible_icons_queued();
                }
            }
            UiAction::CopyListingWhisper(txt) => {
                let _ = self.effect_tx.send(DashboardEffect::CopyText(txt));
                self.state.status_banner = Some("Copied trade whisper to clipboard!".to_string());
            }
            UiAction::WhisperSeller {
                whisper,
                seller,
                item_name,
                price,
                online,
                afk,
            } => {
                // Seamless 1-click legal in-game buy PM (zero browser, zero alt-tab!):
                // Sends native game chat whisper & opens the Trade Chat window without closing the Dashboard!
                self.state.text_focus = TextFocus::None;
                self.state.status_banner = Some(format!("Sent trade whisper to {seller}!"));
                self.restore_game_focus();
                let _ = self.effect_tx.send(DashboardEffect::WhisperTradeSeller {
                    whisper,
                    seller,
                    item_name,
                    price,
                    online,
                    afk,
                });
            }
            UiAction::SetSearchSubTab(sub) => {
                self.state.search_subtab = sub;
                self.state.category_picker_open = false;
                if sub == SearchSubTab::Results {
                    self.state.text_focus = TextFocus::None;
                }
            }
            UiAction::ToggleMarketAdvanced => {
                self.state.market_advanced_open = !self.state.market_advanced_open;
                self.state.category_picker_open = false;
                self.state.text_focus = TextFocus::None;
            }
            UiAction::ToggleCategoryPicker => {
                self.state.category_picker_open = !self.state.category_picker_open;
                self.state.text_focus = TextFocus::None;
            }
            UiAction::PickMarketCategory(cat) => {
                self.state.market_query.category = cat;
                self.state.category_picker_open = false;
            }
            UiAction::PickItemAutocomplete(name) => {
                self.state.search_query = name;
                self.state.text_focus = TextFocus::None;
                self.dispatch_market_search();
            }
            UiAction::ExecuteMarketSearch => {
                self.state.text_focus = TextFocus::None;
                self.dispatch_market_search();
            }
            UiAction::ResetMarketFilters => {
                self.state.search_query.clear();
                self.state.stat_search_query.clear();
                self.state.num_edit_buf.clear();
                self.state.category_picker_open = false;
                self.state.market_query.reset_filters();
                self.state.status_banner = Some("Reset all Market Search filters".to_string());
            }
            UiAction::LoadMoreMarket => {
                self.dispatch_market_load_more();
            }
            UiAction::SelectMarketListing(idx) => {
                self.state.market_selected_idx = Some(idx);
                self.ensure_visible_icons_queued();
            }
            UiAction::SetMarketRarity(rar) => {
                self.state.market_query.rarity = rar;
            }
            UiAction::CycleMarketRarity => {
                self.state.market_query.rarity = match self.state.market_query.rarity {
                    MarketRarityFilter::Any => MarketRarityFilter::Rare,
                    MarketRarityFilter::Rare => MarketRarityFilter::Unique,
                    MarketRarityFilter::Unique => MarketRarityFilter::Magic,
                    MarketRarityFilter::Magic | MarketRarityFilter::NonUnique => {
                        MarketRarityFilter::Any
                    }
                };
            }
            UiAction::CycleMarketBudgetCurrency => {
                self.state.market_query.cycle_budget_currency();
            }
            UiAction::CycleMarketSockets => {
                self.state.market_query.min_sockets = match self.state.market_query.min_sockets {
                    None => Some(1),
                    Some(1) => Some(2),
                    Some(2) => Some(3),
                    _ => None,
                };
            }
            UiAction::ToggleMarketMyLevel => {
                self.state.market_query.use_my_level = !self.state.market_query.use_my_level;
                self.state.market_query.player_level = Some(self.state.effective_level());
                if self.state.market_query.use_my_level {
                    self.state.market_query.max_req_level = None;
                }
            }
            UiAction::CycleMarketStatus => {
                self.state.market_query.status = self.state.market_query.status.cycle();
                self.state.market_query.instant_buyout_only =
                    self.state.market_query.status == MarketStatusFilter::InstantBuyout;
                self.state.market_online_only =
                    self.state.market_query.status == MarketStatusFilter::Online;
            }
            UiAction::ToggleMarketOnlineOnly => {
                self.state.market_online_only = !self.state.market_online_only;
                self.state.market_scroll = 0;
                if self.state.market_online_only {
                    let mut first_online = None;
                    if let Some(ref res) = self.state.market_result {
                        for (idx, l) in res.listings.iter().enumerate() {
                            if l.online {
                                first_online = Some(idx);
                                break;
                            }
                        }
                        if let Some(sel) = self.state.market_selected_idx {
                            if res.listings.get(sel).is_some_and(|l| !l.online) {
                                self.state.market_selected_idx = first_online;
                            }
                        } else {
                            self.state.market_selected_idx = first_online;
                        }
                    }
                }
            }
            UiAction::CycleMarketCorrupted => {
                self.state.market_query.corrupted = self.state.market_query.corrupted.cycle();
            }
            UiAction::CycleMarketSort => {
                self.state.market_query.sort = self.state.market_query.sort.cycle();
                if self.state.search_subtab == SearchSubTab::Results {
                    self.dispatch_market_search();
                }
            }
            UiAction::FocusMarketNumeric(field) => {
                self.state.category_picker_open = false;
                let focus = TextFocus::MarketNumeric(field);
                self.state.text_focus = focus;
                self.seed_numeric_buffer(focus);
                self.grab_keyboard_focus();
            }
            UiAction::FocusStatFilterSearch => {
                self.state.category_picker_open = false;
                self.state.text_focus = TextFocus::StatFilterSearch;
                self.grab_keyboard_focus();
            }
            UiAction::AddCustomMarketStat { id, group, label } => {
                self.state.stat_search_query.clear();
                if let Some(pos) = self
                    .state
                    .market_query
                    .custom_stats
                    .iter()
                    .position(|s| s.trade_stat_id == id)
                {
                    self.state.market_query.custom_stats[pos].enabled = true;
                    let focus = TextFocus::CustomStatMin(pos);
                    self.state.text_focus = focus;
                    self.seed_numeric_buffer(focus);
                } else if self.state.market_query.custom_stats.len() < 8 {
                    let idx = self.state.market_query.custom_stats.len();
                    self.state.market_query.custom_stats.push(MarketStatEntry {
                        trade_stat_id: id,
                        group,
                        label,
                        min_value: None,
                        max_value: None,
                        enabled: true,
                    });
                    let focus = TextFocus::CustomStatMin(idx);
                    self.state.text_focus = focus;
                    self.seed_numeric_buffer(focus);
                }
                self.grab_keyboard_focus();
            }
            UiAction::QuickAddPopularStat(needle) => {
                let top = search_stat_index(&self.state.stat_index, needle, 1);
                if let Some((id, group, label)) = top.into_iter().next() {
                    self.execute_action(UiAction::AddCustomMarketStat { id, group, label });
                } else {
                    self.state.status_banner =
                        Some("Syncing PoE2 stat catalog — try again in a moment!".to_string());
                }
            }
            UiAction::ToggleCustomMarketStat(idx) => {
                if let Some(s) = self.state.market_query.custom_stats.get_mut(idx) {
                    s.enabled = !s.enabled;
                }
            }
            UiAction::RemoveCustomMarketStat(idx) => {
                if idx < self.state.market_query.custom_stats.len() {
                    self.state.market_query.custom_stats.remove(idx);
                    self.state.text_focus = TextFocus::None;
                }
            }
            UiAction::ClearCustomMarketStats => {
                self.state.market_query.custom_stats.clear();
                self.state.stat_search_query.clear();
                self.state.text_focus = TextFocus::None;
            }
            UiAction::FocusCustomStatMin(idx) => {
                let focus = TextFocus::CustomStatMin(idx);
                self.state.text_focus = focus;
                self.seed_numeric_buffer(focus);
                self.grab_keyboard_focus();
            }
            UiAction::FocusCustomStatMax(idx) => {
                let focus = TextFocus::CustomStatMax(idx);
                self.state.text_focus = focus;
                self.seed_numeric_buffer(focus);
                self.grab_keyboard_focus();
            }
            UiAction::SaveMarketSearch => {
                self.state.market_query.name_query = self.state.search_query.clone();
                let saved = self.snapshot_current_market_search();
                let label = saved.label.clone();
                self.state
                    .widgets
                    .saved_market_searches
                    .retain(|s| !s.label.eq_ignore_ascii_case(&label));
                self.state.widgets.saved_market_searches.insert(0, saved);
                self.state.widgets.saved_market_searches.truncate(8);
                let _ = save_widgets_config(&self.state.widgets);
                self.state.status_banner = Some(format!("Saved market search: {label}"));
            }
            UiAction::RunSavedMarketSearch(idx) => {
                if let Some(s) = self.state.widgets.saved_market_searches.get(idx).cloned() {
                    self.apply_saved_market_search(s);
                }
            }
            UiAction::DeleteSavedMarketSearch(idx) => {
                if idx < self.state.widgets.saved_market_searches.len() {
                    self.state.widgets.saved_market_searches.remove(idx);
                    let _ = save_widgets_config(&self.state.widgets);
                }
            }
            UiAction::ShopCatalogItemLive(name) => {
                self.state.tab = DashboardTab::ItemSearch;
                self.state.search_query = name;
                self.state.market_query.reset_filters();
                self.state.market_online_only = false;
                self.dispatch_market_search();
            }
            UiAction::ShopPriceCheckInMarket => {
                let Some(pc) = self.state.price_check.clone() else {
                    return;
                };
                self.state.tab = DashboardTab::ItemSearch;
                self.state.text_focus = TextFocus::None;
                self.state.text_selected_all = false;
                self.state.category_picker_open = false;
                self.state.stat_search_query.clear();
                self.state.market_result = None;
                self.state.market_selected_idx = None;
                self.state.search_query = self
                    .state
                    .market_query
                    .apply_from_price_check(&pc, &self.state.stat_index);
                self.state.market_online_only = pc.online_only;
                self.state.market_advanced_open =
                    self.state.market_query.advanced_filter_count() > 0;
                self.dispatch_market_search();
            }
            UiAction::OpenTradeUrl(url) | UiAction::OpenUrl(url) => {
                let _ = open_url(&url);
                self.state.status_banner = Some("Opened in browser".to_string());
            }
            UiAction::StashSearch(query) => {
                // Keep Dashboard open — just focus PoE2 so Ctrl+F highlights matching items in your Stash!
                self.state.text_focus = TextFocus::None;
                self.state.status_banner = Some(
                    "Stash search sent — make sure your Stash is open in Path of Exile 2!"
                        .to_string(),
                );
                self.restore_game_focus();
                let _ = self.effect_tx.send(DashboardEffect::RunStashSearch(query));
            }
            UiAction::SwitchToPriceCheckFromItem => {
                if let (Some(raw), Some(item)) = (
                    self.state.item_info_raw.clone(),
                    self.state.item_info_parsed.clone(),
                ) {
                    let anchor = self.last_anchor;
                    self.handle_command(DashboardCommand::ShowPriceCheck {
                        raw_text: raw,
                        item,
                        anchor,
                    });
                }
            }
            UiAction::CycleWaystoneMod(rule_key) => {
                let cur = self
                    .state
                    .waystone_report
                    .as_ref()
                    .and_then(|r| r.mods.iter().find(|m| m.rule_key == rule_key))
                    .map(|m| m.severity)
                    .unwrap_or(crate::map_check::ModSeverity::Ignore);
                let next = cur.cycle();
                self.state.widgets.waystone_rules.insert(rule_key, next);
                let _ = save_widgets_config(&self.state.widgets);
                if let Some(ref raw) = self.state.item_info_raw {
                    self.state.waystone_report =
                        Some(analyze_waystone(raw, &self.state.widgets.waystone_rules));
                }
            }
            UiAction::ApplySafeWaystoneRegexStash => {
                let rx = build_safe_waystone_regex(&self.state.widgets.waystone_rules, false);
                if !rx.is_empty() {
                    self.state.text_focus = TextFocus::None;
                    self.state.status_banner = Some(
                        "Safe Waystone filter sent — make sure your Stash is open in PoE2!"
                            .to_string(),
                    );
                    self.restore_game_focus();
                    let _ = self.effect_tx.send(DashboardEffect::RunStashSearch(rx));
                }
            }
            UiAction::CopySafeWaystoneRegex => {
                let rx = build_safe_waystone_regex(&self.state.widgets.waystone_rules, false);
                let len = rx.len();
                let _ = self.effect_tx.send(DashboardEffect::CopyText(rx));
                self.state.status_banner = Some(format!(
                    "Copied safe Waystone stash regex ({len} chars) — paste in Stash search!"
                ));
            }
            UiAction::FocusSearchInput => {
                self.state.text_focus = TextFocus::ItemSearch;
                self.grab_keyboard_focus();
            }
            UiAction::ClearSearchInput => {
                self.state.search_query.clear();
                self.state.text_focus = TextFocus::ItemSearch;
            }
            UiAction::XpLevelDelta(delta) => {
                let cur = self.state.effective_level() as i32;
                let next_lv = (cur + delta).clamp(1, 100) as u32;
                self.state.widgets.xp_manual_level = Some(next_lv);
                self.state.runs.set_player_level(next_lv);
                let _ = save_widgets_config(&self.state.widgets);
            }
            UiAction::XpLevelAuto => {
                self.state.widgets.xp_manual_level = None;
                self.state.runs.set_player_level(self.state.effective_level());
                let _ = save_widgets_config(&self.state.widgets);
            }
            UiAction::TogglePinXp => {
                self.state.widgets.xp_pinned = !self.state.widgets.xp_pinned;
                let _ = save_widgets_config(&self.state.widgets);
                self.state.status_banner = Some(if self.state.widgets.xp_pinned {
                    "XP Efficiency pinned to game HUD".to_string()
                } else {
                    "XP Efficiency unpinned from HUD".to_string()
                });
            }
            UiAction::TogglePinStopwatch => {
                self.state.widgets.stopwatch_pinned = !self.state.widgets.stopwatch_pinned;
                let _ = save_widgets_config(&self.state.widgets);
                self.state.status_banner = Some(if self.state.widgets.stopwatch_pinned {
                    "Live Run Timer pinned to game HUD".to_string()
                } else {
                    "Live Run Timer unpinned from HUD".to_string()
                });
            }
            UiAction::SetRunsSubTab(sub) => {
                self.state.runs_subtab = sub;
                if sub == RunsSubTab::History
                    && self.state.runs_selected_history.is_none()
                    && !self.state.runs.store.completed.is_empty()
                {
                    self.state.runs_selected_history = Some(0);
                }
            }
            UiAction::ToggleRunsAutoDetect => {
                self.state.runs.store.auto_detect = !self.state.runs.store.auto_detect;
                self.state.runs.save_settings();
                self.state.status_banner = Some(if self.state.runs.store.auto_detect {
                    "Auto-detect enabled: starts on dungeon entry & pauses in town/hideout"
                        .to_string()
                } else {
                    "Auto-detect paused: use Start / Pause / End manually".to_string()
                });
            }
            UiAction::ToggleRunsAutoLogDrops => {
                self.state.runs.store.auto_log_price_checks =
                    !self.state.runs.store.auto_log_price_checks;
                self.state.runs.save_settings();
            }
            UiAction::RunStartOrPause => {
                let z = self.state.live_zone.clone();
                let alvl = self.state.live_area_level;
                let plvl = self.state.effective_level();
                self.state.runs.manual_start_or_toggle(&z, alvl, plvl);
            }
            UiAction::RunEndAndSave => {
                if let Some(done) = self.state.runs.end_and_save_run() {
                    self.state.runs_loot_scroll = 0;
                    self.state.runs_selected_history = Some(0);
                    self.state.status_banner = Some(format!(
                        "Saved run: {} ({} · {})",
                        done.zone_name,
                        format_duration_mmss(done.active_secs),
                        format_ex_value(
                            done.total_value_ex,
                            self.state
                                .economy
                                .as_ref()
                                .map(|d| d.divine_to_exalted)
                                .unwrap_or(120.0)
                        )
                    ));
                }
            }
            UiAction::RunDiscard => {
                self.state.runs.discard_active_run();
                self.state.runs_loot_scroll = 0;
                self.state.status_banner = Some("Discarded active run".to_string());
            }
            UiAction::RunLogQuickDrop(idx) => {
                let z = self.state.live_zone.clone();
                let alvl = self.state.live_area_level;
                let plvl = self.state.effective_level();
                let eco = self.state.economy.clone();
                if let Some(msg) =
                    self.state
                        .runs
                        .log_quick_drop(idx, eco.as_ref(), &z, alvl, plvl)
                {
                    self.state.status_banner = Some(msg);
                }
            }
            UiAction::RunAdjustLootQty(idx, delta) => {
                self.state.runs.adjust_active_loot_qty(idx, delta);
            }
            UiAction::RunRemoveLoot(idx) => {
                self.state.runs.remove_active_loot(idx);
            }
            UiAction::SetRankingSort(s) => {
                self.state.runs_ranking_sort = s;
                self.state.runs_rankings_scroll = 0;
            }
            UiAction::SelectCompletedRun(idx) => {
                self.state.runs_selected_history = Some(idx);
            }
            UiAction::DeleteCompletedRun(idx) => {
                self.state.runs.delete_completed_run(idx);
                if self.state.runs.store.completed.is_empty() {
                    self.state.runs_selected_history = None;
                } else if let Some(sel) = self.state.runs_selected_history {
                    self.state.runs_selected_history =
                        Some(sel.min(self.state.runs.store.completed.len() - 1));
                }
            }
            UiAction::ClearCompletedRuns => {
                self.state.runs.clear_completed_runs();
                self.state.runs_selected_history = None;
                self.state.runs_history_scroll = 0;
                self.state.status_banner = Some("Cleared all saved dungeon runs".to_string());
            }
            UiAction::LogActivePriceCheckToRun => {
                if let Some(ref pc) = self.state.price_check {
                    let est_ex = pc
                        .trade_result
                        .as_ref()
                        .and_then(|r| r.estimate.as_ref())
                        .map(|e| {
                            parse_estimate_label_to_ex(
                                &e.median_label,
                                pc.divine_to_exalted,
                                pc.divine_to_chaos,
                            )
                        })
                        .or_else(|| {
                            pc.economy_match
                                .as_ref()
                                .map(|m| m.primary_value_div * pc.divine_to_exalted.max(1.0))
                        })
                        .unwrap_or(0.0);
                    let z = self.state.live_zone.clone();
                    let alvl = self.state.live_area_level;
                    let plvl = self.state.effective_level();
                    if self.state.runs.active.is_none() {
                        self.state.runs.manual_start_or_toggle(&z, alvl, plvl);
                    }
                    let kind = crate::runs::classify_item_drop_kind(&pc.item);
                    let title = pc.item.display_title();
                    if let Some(ref mut run) = self.state.runs.active {
                        run.add_loot(&title, kind, 1, est_ex, None);
                    }
                    self.state.status_banner = Some(format!(
                        "Logged to active run: {title} ({})",
                        format_ex_value(est_ex, pc.divine_to_exalted)
                    ));
                }
            }
            UiAction::ToggleEditNotepad => {
                if self.state.text_focus == TextFocus::Notepad {
                    self.state.note_editor.clear_selection();
                    self.state.text_focus = TextFocus::None;
                    let _ = save_widgets_config(&self.state.widgets);
                    self.state.status_banner =
                        Some(format!("Saved notes to {}", notes_display_path()));
                } else {
                    self.state
                        .note_editor
                        .sync_to_end(&self.state.widgets.notepad_text);
                    self.state.text_focus = TextFocus::Notepad;
                    self.state.cursor_visible = true;
                    self.last_cursor_blink = Instant::now();
                    self.grab_keyboard_focus();
                    self.ensure_notes_cursor_visible();
                    self.state.status_banner =
                        Some("Editing notes — click Done or press Esc when finished".to_string());
                }
            }
            UiAction::OpenNotesFile => {
                self.state.note_editor.clear_selection();
                self.state.text_focus = TextFocus::None;
                if let Ok(path) = save_notes_to_drive(&self.state.widgets.notepad_text) {
                    let _ = open_path_in_system(&path);
                    self.state.status_banner =
                        Some(format!("Opened {}", notes_display_path()));
                }
            }
            UiAction::ReloadNotesFromDrive => {
                self.state.text_focus = TextFocus::None;
                self.state.widgets.notepad_text =
                    load_notes_from_drive(&self.state.widgets.notepad_text);
                self.state
                    .note_editor
                    .reset_for_external_load(&self.state.widgets.notepad_text);
                self.state.notes_scroll = 0;
                self.state.status_banner =
                    Some(format!("Reloaded notes from {}", notes_display_path()));
            }
            UiAction::NotepadFontSize(sz) => {
                self.state.widgets.notepad_font_size = sz.min(2);
                let _ = save_widgets_config(&self.state.widgets);
            }
            UiAction::ClearNotepad => {
                self.state
                    .note_editor
                    .clear_all(&mut self.state.widgets.notepad_text);
                self.state.notes_scroll = 0;
                let _ = save_widgets_config(&self.state.widgets);
                self.state.status_banner =
                    Some(format!("Cleared notes in {} (Ctrl+Z in Edit to undo)", notes_display_path()));
            }
            UiAction::TogglePinNotepad => {
                self.state.widgets.notepad_pinned = !self.state.widgets.notepad_pinned;
                let _ = save_widgets_config(&self.state.widgets);
                self.state.status_banner = Some(if self.state.widgets.notepad_pinned {
                    "My Notes pinned to game HUD (click Hide to view in-game)".to_string()
                } else {
                    "My Notes unpinned from HUD".to_string()
                });
            }
            UiAction::SelectSheet(idx) => {
                if idx < self.state.sheets.len() {
                    self.state.active_sheet_idx = idx;
                    self.state.sheet_scroll = 0;
                }
            }
            UiAction::SetSheetActFilter(act) => {
                self.state.widgets.sheet_act_filter = act.min(5);
                self.state.sheet_scroll = 0;
                let _ = save_widgets_config(&self.state.widgets);
            }
            UiAction::ReloadSheets => {
                self.state.sheets = load_cheat_sheet_images();
                self.state.active_sheet_idx = 0;
                self.state.sheet_scroll = 0;
                self.state.status_banner = Some(format!(
                    "Loaded {} Campaign Rewards / reference guide(s)",
                    self.state.sheets.len()
                ));
            }
            UiAction::TogglePinSheets => {
                self.state.widgets.image_strip_pinned = !self.state.widgets.image_strip_pinned;
                let _ = save_widgets_config(&self.state.widgets);
                self.state.status_banner = Some(if self.state.widgets.image_strip_pinned {
                    "Campaign Rewards pinned to game HUD (click Hide to view in-game)".to_string()
                } else {
                    "Campaign Rewards unpinned from HUD".to_string()
                });
            }
            UiAction::SetSettingsSubTab(sub) => {
                self.state.settings_subtab = sub;
            }
            UiAction::CheckForUpdates => {
                if !matches!(
                    self.state.update_status,
                    UpdateCheckStatus::Checking
                        | UpdateCheckStatus::DownloadingBg(_)
                        | UpdateCheckStatus::Installing(_)
                ) {
                    self.manual_update_check = true;
                    self.state.update_status = UpdateCheckStatus::Checking;
                    self.state.status_banner =
                        Some("Checking CanaryBuilds GitHub Releases for updates...".to_string());
                    let _ = self.trade_tx.send(TradeWorkReq::CheckForUpdates);
                }
            }
            UiAction::ToggleAutoUpdate => {
                self.state.widgets.auto_update_enabled = !self.state.widgets.auto_update_enabled;
                let _ = save_widgets_config(&self.state.widgets);
                self.state.status_banner = Some(if self.state.widgets.auto_update_enabled {
                    "Auto-install updates enabled".to_string()
                } else {
                    "Auto-install updates disabled (manual install only)".to_string()
                });
            }
            UiAction::OpenChangelog => {
                self.state.changelog_open = true;
                self.state.changelog_scroll = 0;
            }
            UiAction::CloseChangelog => {
                self.state.changelog_open = false;
            }
            UiAction::StartRecordHotkey(hk_action) => {
                if self.state.recording_hotkey == Some(hk_action) {
                    self.cancel_hotkey_recording(true);
                } else {
                    self.state.text_focus = TextFocus::None;
                    self.state.recording_hotkey = Some(hk_action);
                    let _ = self.effect_tx.send(DashboardEffect::HotkeyRecording(true));
                    self.grab_keyboard_focus();
                    self.state.status_banner = Some(format!(
                        "Press new shortcut for {} (Esc cancels · Backspace unbinds)",
                        hk_action.label()
                    ));
                }
            }
            UiAction::ResetHotkeys => {
                self.cancel_hotkey_recording(false);
                self.state.widgets.hotkeys = CustomHotkeys::default();
                let _ = save_widgets_config(&self.state.widgets);
                let _ = self.effect_tx.send(DashboardEffect::HotkeysChanged(Box::new(
                    self.state.widgets.hotkeys.clone(),
                )));
                self.state.status_banner =
                    Some("Keyboard shortcuts reset to defaults".to_string());
            }
            UiAction::InstallUpdate => {
                match self.state.update_status.clone() {
                    UpdateCheckStatus::ReadyToRestart(staged) => {
                        let ver = staged.version.clone();
                        self.state.update_status = UpdateCheckStatus::Installing(ver.clone());
                        self.state.status_banner =
                            Some(format!("Restarting to apply Exalted-UI v{ver}..."));
                        let _ = self
                            .trade_tx
                            .send(TradeWorkReq::ApplyStagedUpdate(Box::new(staged)));
                    }
                    UpdateCheckStatus::UpdateAvailable(info) => {
                        let ver = info.version.clone();
                        self.state.update_status = UpdateCheckStatus::Installing(ver.clone());
                        self.state.status_banner =
                            Some(format!("Downloading & installing Exalted-UI v{ver}..."));
                        let _ = self
                            .trade_tx
                            .send(TradeWorkReq::InstallUpdate(Box::new(info)));
                    }
                    UpdateCheckStatus::UpToDate(_) => {
                        self.state.status_banner = Some(format!(
                            "Already on latest version v{APP_VERSION} (click Releases to inspect)"
                        ));
                    }
                    UpdateCheckStatus::Checking
                    | UpdateCheckStatus::DownloadingBg(_)
                    | UpdateCheckStatus::Installing(_) => {}
                    _ => {
                        // Not checked yet -> run a live update check first!
                        self.manual_update_check = true;
                        self.state.update_status = UpdateCheckStatus::Checking;
                        self.state.status_banner = Some(
                            "Checking CanaryBuilds GitHub Releases for updates...".to_string(),
                        );
                        let _ = self.trade_tx.send(TradeWorkReq::CheckForUpdates);
                    }
                }
            }
            UiAction::CycleLeague => {
                if !self.state.leagues.is_empty() {
                    let cur_idx = self
                        .state
                        .leagues
                        .iter()
                        .position(|l| l == &self.state.widgets.trade_league)
                        .unwrap_or(0);
                    let next = self.state.leagues[(cur_idx + 1) % self.state.leagues.len()].clone();
                    self.state.widgets.trade_league = next;
                    let _ = save_widgets_config(&self.state.widgets);
                    self.ensure_economy_loaded(true);
                }
            }
            UiAction::ToggleStashScroll => {
                self.state.widgets.stash_scroll_enabled = !self.state.widgets.stash_scroll_enabled;
                let _ = save_widgets_config(&self.state.widgets);
                let _ = self
                    .effect_tx
                    .send(DashboardEffect::StashScrollToggle(self.state.widgets.stash_scroll_enabled));
            }
            UiAction::ToggleTradeWhispers => {
                self.state.widgets.trade_whisper_enabled = !self.state.widgets.trade_whisper_enabled;
                let _ = save_widgets_config(&self.state.widgets);
                let _ = self.effect_tx.send(DashboardEffect::TradeWhisperToggle(
                    self.state.widgets.trade_whisper_enabled,
                ));
                self.state.status_banner = Some(if self.state.widgets.trade_whisper_enabled {
                    "Floating Trade Whisper overlay enabled".to_string()
                } else {
                    "Floating Trade Whisper overlay paused".to_string()
                });
            }
            UiAction::ToggleFloatingTab => {
                self.state.widgets.floating_tab_enabled = !self.state.widgets.floating_tab_enabled;
                let _ = save_widgets_config(&self.state.widgets);
                self.state.status_banner = Some(if self.state.widgets.floating_tab_enabled {
                    "Clickable Floating Top Bar enabled".to_string()
                } else {
                    "Floating Top Bar hidden (Shift+Space still opens menu)".to_string()
                });
            }
            UiAction::SetFloatingTab(enabled) => {
                if self.state.widgets.floating_tab_enabled != enabled {
                    self.state.widgets.floating_tab_enabled = enabled;
                    let _ = save_widgets_config(&self.state.widgets);
                    self.state.status_banner = Some(if enabled {
                        "Floating Top Bar enabled".to_string()
                    } else {
                        "Floating Top Bar hidden (Shift+Space still opens menu)".to_string()
                    });
                }
            }
            UiAction::SetHudOrientation(orient) => {
                if self.state.widgets.hud_orientation != orient {
                    self.state.widgets.hud_orientation = orient;
                    // Clear incompatible custom dimensions when flipping Horizontal <-> Vertical
                    self.state.widgets.hud_custom_width = None;
                    self.state.widgets.hud_custom_height = None;
                    let _ = save_widgets_config(&self.state.widgets);
                    self.state.status_banner = Some(match orient {
                        HudOrientation::Horizontal => "Top Bar switched to Horizontal layout".to_string(),
                        HudOrientation::Vertical => "Top Bar switched to Vertical dock layout".to_string(),
                    });
                }
            }
            UiAction::SetHudScale(scale) => {
                let clamped = scale.clamp(0.75, 1.60);
                self.state.widgets.hud_scale = clamped;
                self.state.widgets.hud_custom_width = None;
                self.state.widgets.hud_custom_height = None;
                let _ = save_widgets_config(&self.state.widgets);
                self.state.status_banner = Some(format!(
                    "Top Bar size set to {}%",
                    (clamped * 100.0).round() as i32
                ));
            }
            UiAction::NudgeHudScale(delta) => {
                let next = ((self.state.widgets.hud_scale + delta) * 20.0).round() / 20.0;
                let clamped = next.clamp(0.75, 1.60);
                self.state.widgets.hud_scale = clamped;
                self.state.widgets.hud_custom_height = None;
                let _ = save_widgets_config(&self.state.widgets);
                self.state.status_banner = Some(format!(
                    "Top Bar size set to {}%",
                    (clamped * 100.0).round() as i32
                ));
            }
            UiAction::ToggleHudButton(kind) => {
                let on = self.state.widgets.hud_buttons.toggle(kind);
                let _ = save_widgets_config(&self.state.widgets);
                let name = match kind {
                    HudBarButtonKind::Brand => "Brand icon",
                    HudBarButtonKind::LeagueRate => "Divine rate pill",
                    HudBarButtonKind::Price => "Price button",
                    HudBarButtonKind::Info => "Info button",
                    HudBarButtonKind::Market => "Market button",
                    HudBarButtonKind::Runs => "Runs button",
                    HudBarButtonKind::Notes => "Notes button",
                    HudBarButtonKind::Settings => "Settings button",
                    HudBarButtonKind::Menu => "Menu button",
                    HudBarButtonKind::OpacitySlider => "Transparency slider",
                    HudBarButtonKind::HideButton => "Hide chevron",
                };
                self.state.status_banner = Some(if on {
                    format!("{name} added to Top Bar")
                } else {
                    format!("{name} removed from Top Bar")
                });
            }
            UiAction::ApplyHudPreset(preset) => {
                self.state.widgets.floating_tab_enabled = true;
                self.state.widgets.floating_bar_hidden = false;
                self.state.widgets.hud_custom_width = None;
                self.state.widgets.hud_custom_height = None;
                match preset {
                    HudBarPreset::Minimal => {
                        self.state.widgets.hud_buttons = HudBarButtons::default();
                        self.state.widgets.xp_pinned = false;
                        self.state.widgets.stopwatch_pinned = false;
                        self.state.status_banner = Some("Applied Minimal Top Bar preset".to_string());
                    }
                    HudBarPreset::Trader => {
                        self.state.widgets.hud_buttons = HudBarButtons {
                            show_brand: true,
                            show_league_rate: true,
                            show_price_btn: true,
                            show_info_btn: false,
                            show_market_btn: true,
                            show_runs_btn: false,
                            show_notes_btn: false,
                            show_settings_btn: false,
                            show_menu_btn: true,
                            show_opacity_slider: true,
                            show_hide_btn: true,
                        };
                        self.state.status_banner = Some("Applied Trader Top Bar preset".to_string());
                    }
                    HudBarPreset::FullDock => {
                        self.state.widgets.hud_buttons = HudBarButtons {
                            show_brand: true,
                            show_league_rate: true,
                            show_price_btn: true,
                            show_info_btn: true,
                            show_market_btn: true,
                            show_runs_btn: true,
                            show_notes_btn: true,
                            show_settings_btn: true,
                            show_menu_btn: false,
                            show_opacity_slider: true,
                            show_hide_btn: true,
                        };
                        self.state.widgets.xp_pinned = true;
                        self.state.widgets.stopwatch_pinned = true;
                        self.state.status_banner = Some("Applied Full Dock Top Bar preset".to_string());
                    }
                }
                let _ = save_widgets_config(&self.state.widgets);
            }
            UiAction::ResetHudLayout => {
                self.state.widgets.hud_orientation = HudOrientation::Horizontal;
                self.state.widgets.hud_scale = 1.0;
                self.state.widgets.hud_custom_width = None;
                self.state.widgets.hud_custom_height = None;
                self.state.widgets.hud_pos_x = None;
                self.state.widgets.hud_pos_y = None;
                self.state.widgets.hud_opacity = 0.92;
                self.state.widgets.hud_buttons = HudBarButtons::default();
                let _ = save_widgets_config(&self.state.widgets);
                self.state.status_banner = Some("Top Bar layout, size, and buttons reset to default".to_string());
            }
            UiAction::SetDarkMode(dark) => {
                if self.state.widgets.dark_mode != dark {
                    self.state.widgets.dark_mode = dark;
                    let _ = save_widgets_config(&self.state.widgets);
                    self.sync_taskbar_visibility();
                    let _ = self.effect_tx.send(DashboardEffect::ThemeModeChanged(dark));
                    self.state.status_banner = Some(if dark {
                        "Switched to Dark theme".to_string()
                    } else {
                        "Switched to Light theme".to_string()
                    });
                }
            }
            UiAction::ToggleDarkMode => {
                let next = !self.state.widgets.dark_mode;
                self.execute_action(UiAction::SetDarkMode(next));
            }
        }
    }

    fn focus_overlay_window(&self) {
        #[cfg(target_os = "linux")]
        {
            let _ = self
                .conn
                .set_input_focus(InputFocus::POINTER_ROOT, self.win, CURRENT_TIME);
            let _ = self.conn.flush();
        }
        #[cfg(target_os = "windows")]
        {
            self.win.grab_keyboard_focus();
        }
    }

    fn is_game_window_focused(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            let cur_focus = self
                .conn
                .get_input_focus()
                .ok()
                .and_then(|c| c.reply().ok())
                .map(|r| r.focus)
                .unwrap_or(0);
            if cur_focus == 0 || cur_focus == self.win {
                return false;
            }
            if let Some(gw) = self.last_anchor {
                if gw.window as Window == cur_focus {
                    return true;
                }
            }
            find_game_window_x11(&self.conn, self.screen_num, &self.game_window_title)
                .ok()
                .flatten()
                .is_some_and(|gw| gw.focused)
        }
        #[cfg(target_os = "windows")]
        {
            if crate::win32_overlay::is_foreground_our_process() {
                return false;
            }
            find_game_window_win32(&self.game_window_title)
                .ok()
                .flatten()
                .is_some_and(|gw| gw.focused)
        }
    }

    /// Move focus from Path of Exile 2 to Exalted-UI (NEVER stealing focus from other desktop apps!)
    /// so Proton/Wine XI2 raw clicks and Win32 DirectInput clicks never pass through into the game.
    fn claim_focus_from_game_if_needed(&self) {
        if self
            .just_closed_to_game
            .is_some_and(|t| t.elapsed() < Duration::from_millis(650))
        {
            return;
        }
        if self.is_game_window_focused() {
            self.focus_overlay_window();
        }
    }

    fn grab_keyboard_focus(&mut self) {
        self.state.cursor_visible = true;
        self.last_cursor_blink = Instant::now();
        self.focus_overlay_window();
    }

    fn restore_game_focus(&mut self) {
        self.just_closed_to_game = Some(Instant::now());
        self.anchor_stale = true;
        if let Some(gw) = self.last_anchor {
            #[cfg(target_os = "linux")]
            {
                let _ = self.conn.set_input_focus(
                    InputFocus::POINTER_ROOT,
                    gw.window as Window,
                    CURRENT_TIME,
                );
                let _ = self.conn.sync();
            }
            #[cfg(target_os = "windows")]
            {
                crate::win32_overlay::focus_hwnd(gw.window);
            }
        }
        let _ = self.effect_tx.send(DashboardEffect::FocusGameWindow);
    }

    fn compute_live_preview_pos(&self, pw: i32, ph: i32) -> (i32, i32) {
        let (sw, sh) = self.screen_dims();
        let max_x = (sw - pw).max(0);
        let max_y = (sh - ph.max(32)).max(0);
        // Show the real Top Bar at its exact real position on screen (identical to when Settings is closed!)
        if let (Some(hx), Some(hy)) = (self.state.widgets.hud_pos_x, self.state.widgets.hud_pos_y) {
            return (hx.clamp(0, max_x), hy.clamp(0, max_y));
        }
        if let Some(gw) = self.last_anchor {
            if self.state.widgets.hud_orientation == HudOrientation::Vertical {
                let rx = (gw.x as i32 + gw.width as i32 - pw - 10).clamp(0, max_x);
                return (rx, (gw.y as i32 + 72).clamp(0, max_y));
            }
            let cx = gw.x as i32 + ((gw.width as i32 - pw) / 2).max(16);
            let cy = gw.y as i32 + 8;
            return (cx.clamp(0, max_x), cy.clamp(0, max_y));
        }
        if self.state.widgets.hud_orientation == HudOrientation::Vertical {
            ((sw - pw - 12).clamp(0, max_x), 72.min(max_y))
        } else {
            (80.min(max_x), 12.min(max_y))
        }
    }

    fn hide_live_preview(&mut self) {
        if self.preview_mapped {
            #[cfg(target_os = "linux")]
            if let Some(pwin) = self.preview_win {
                let _ = self.conn.unmap_window(pwin);
                let _ = self.conn.flush();
            }
            #[cfg(target_os = "windows")]
            if let Some(ref mut pwin) = self.preview_win {
                pwin.hide();
            }
            self.preview_mapped = false;
        }
    }

    fn present_live_preview(&mut self) -> Result<()> {
        let lay = measure_pinned_hud_layout_ex(&self.state, true);
        if lay.bar_w <= 0 || lay.bar_h <= 0 {
            self.hide_live_preview();
            return Ok(());
        }
        let target_w = lay.bar_w;
        let target_h = lay.bar_h;
        let need_new_surf = match self.preview_surface {
            Some(ref s) => s.width() != target_w || s.height() != target_h,
            None => true,
        };
        let mut psurf = if need_new_surf {
            ImageSurface::create(Format::ARgb32, target_w, target_h)?
        } else {
            self.preview_surface.take().unwrap()
        };
        let _ = render_pinned_hud_surface(&mut psurf, &self.state, self.opacity, true)?;

        let pw = psurf.width() as u16;
        let ph = psurf.height() as u16;
        let (px, py) = self.compute_live_preview_pos(pw as i32, ph as i32);

        #[cfg(target_os = "linux")]
        {
            let size_changed = pw != self.preview_w || ph != self.preview_h;
            if self.preview_win.is_none() {
                let pwin = self.conn.generate_id()?;
                let root = self.conn.setup().roots[self.screen_num].root;
                let mut aux = CreateWindowAux::new()
                    .background_pixel(0)
                    .border_pixel(0)
                    .override_redirect(1);
                if let Some(cmap) = self.preview_colormap {
                    aux = aux.colormap(cmap);
                }
                self.conn.create_window(
                    self.preview_depth,
                    pwin,
                    root,
                    px as i16,
                    py as i16,
                    pw,
                    ph,
                    0,
                    WindowClass::INPUT_OUTPUT,
                    self.preview_visual,
                    &aux,
                )?;
                if let Ok(region) = self.conn.generate_id() {
                    let _ = self.conn.xfixes_create_region(region, &[]);
                    let _ = self.conn.xfixes_set_window_shape_region(
                        pwin,
                        ShapeKind::INPUT,
                        0,
                        0,
                        region,
                    );
                    let _ = self.conn.xfixes_destroy_region(region);
                }
                let pgc = self.conn.generate_id()?;
                self.conn.create_gc(pgc, pwin, &CreateGCAux::new())?;
                self.preview_win = Some(pwin);
                self.preview_gc = Some(pgc);
            }
            if let (Some(pwin), Some(pgc)) = (self.preview_win, self.preview_gc) {
                let was_mapped = self.preview_mapped;
                if size_changed && self.preview_mapped {
                    let _ = self.conn.unmap_window(pwin);
                    self.preview_mapped = false;
                }
                self.preview_w = pw;
                self.preview_h = ph;
                self.conn.configure_window(
                    pwin,
                    &ConfigureWindowAux::new()
                        .x(px)
                        .y(py)
                        .width(pw as u32)
                        .height(ph as u32)
                        .stack_mode(StackMode::ABOVE),
                )?;
                if !self.preview_mapped {
                    self.conn.map_window(pwin)?;
                    self.preview_mapped = true;
                }
                if !was_mapped || size_changed {
                    let _ = self.conn.get_geometry(pwin)?.reply();
                }
                psurf.flush();
                {
                    let data = psurf
                        .data()
                        .map_err(|e| anyhow!("failed accessing preview surface pixels: {e}"))?;
                    let stride = (pw as usize) * 4;
                    let chunk_rows = (200_000 / stride.max(1)).max(1).min(ph as usize);
                    let mut row = 0usize;
                    while row < ph as usize {
                        let take = (ph as usize - row).min(chunk_rows);
                        let slice = &data[row * stride..(row + take) * stride];
                        self.conn.put_image(
                            ImageFormat::Z_PIXMAP,
                            pwin,
                            pgc,
                            pw,
                            take as u16,
                            0,
                            row as i16,
                            0,
                            self.preview_depth,
                            slice,
                        )?;
                        row += take;
                    }
                }
                self.conn.flush()?;
            }
        }

        #[cfg(target_os = "windows")]
        {
            if self.preview_win.is_none() {
                self.preview_win = crate::win32_overlay::Win32LayeredWindow::create(
                    pw as i32,
                    ph as i32,
                    crate::win32_overlay::Win32InputMode::ClickThrough,
                )
                .ok();
            }
            psurf.flush();
            if let Some(ref mut pwin) = self.preview_win {
                let data = psurf
                    .data()
                    .map_err(|e| anyhow!("failed accessing preview surface pixels: {e}"))?;
                pwin.blit_argb32(px, py, pw as i32, ph as i32, &data)?;
                self.preview_mapped = true;
            }
        }

        self.preview_surface = Some(psurf);
        Ok(())
    }

    fn unmap(&mut self) {
        self.hide_live_preview();
        if self.mapped {
            #[cfg(target_os = "linux")]
            {
                let _ = self.conn.unmap_window(self.win);
                let _ = self.conn.flush();
            }
            #[cfg(target_os = "windows")]
            {
                self.win.hide();
            }
            self.mapped = false;
        }
    }

    fn render_and_present(&mut self) -> Result<()> {
        let show_interactive = self.state.interactive;
        let show_hud = !show_interactive && self.state.has_any_pinned_hud();

        if !show_interactive && !show_hud {
            self.unmap();
            return Ok(());
        }

        if show_interactive {
            self.ensure_visible_icons_queued();
        }

        let live_anchor = if self.anchor_stale || show_hud || self.last_anchor.is_none() {
            self.anchor_stale = false;
            #[cfg(target_os = "linux")]
            {
                find_game_window_x11(&self.conn, self.screen_num, &self.game_window_title)
                    .ok()
                    .flatten()
            }
            #[cfg(target_os = "windows")]
            {
                find_game_window_win32(&self.game_window_title)
                    .ok()
                    .flatten()
            }
        } else {
            self.last_anchor
        };
        let anchor = live_anchor.or(self.last_anchor);
        if show_hud && live_anchor.is_none() && !self.user_opened_once {
            self.unmap();
            return Ok(());
        }
        self.last_anchor = anchor;

        let (target_w, target_h, hud_bar_w, hud_bar_h) = if show_interactive {
            (
                self.state.widgets.window_width.clamp(680, 1280),
                self.state.widgets.window_height.clamp(480, 940),
                0i32,
                0i32,
            )
        } else {
            let lay = measure_pinned_hud_layout(&self.state);
            (lay.total_w, lay.total_h, lay.bar_w, lay.bar_h)
        };

        let need_new_surf = match self.cached_surface {
            Some(ref s) => s.width() != target_w || s.height() != target_h,
            None => true,
        };
        let mut surface = if need_new_surf {
            ImageSurface::create(Format::ARgb32, target_w, target_h)?
        } else {
            self.cached_surface.take().unwrap()
        };
        let hitboxes = if show_interactive {
            render_interactive_dashboard_into(&mut surface, &self.state, self.opacity)?
        } else {
            render_pinned_hud_into(&mut surface, &self.state, self.opacity)?
        };
        self.hitboxes = hitboxes;

        let w = surface.width() as u16;
        let h = surface.height() as u16;
        let (sw, sh) = self.screen_dims();
        let max_x = (sw - w as i32).max(0);
        let max_y = (sh - 32).max(0);
        let (x, y) = if show_interactive {
            if let Some((cx, cy)) = self.custom_pos {
                (cx.clamp(0, max_x), cy.clamp(0, max_y))
            } else if let Some(gw) = anchor {
                let cx = gw.x as i32 + ((gw.width as i32 - w as i32) / 2).max(16);
                let cy = gw.y as i32 + 44;
                (cx, cy)
            } else {
                (80, 50)
            }
        } else if self.state.widgets.floating_bar_hidden {
            if self.state.widgets.hud_orientation == HudOrientation::Vertical {
                // Vertical bar tucks cleanly into the right edge of the game window (or monitor)
                let edge_x = anchor
                    .map(|gw| gw.x as i32 + gw.width as i32 - w as i32)
                    .unwrap_or(sw - w as i32);
                let cy = if let Some(hy) = self.state.widgets.hud_pos_y {
                    (hy + 24).clamp(0, max_y)
                } else if let Some(gw) = anchor {
                    gw.y as i32 + ((gw.height as i32 - h as i32) / 3).max(40)
                } else {
                    120
                };
                (edge_x.clamp(0, max_x), cy.clamp(0, max_y))
            } else {
                let top_y = anchor.map(|gw| gw.y as i32).unwrap_or(0);
                let cx = if let Some(hx) = self.state.widgets.hud_pos_x {
                    (hx + 64).clamp(0, max_x)
                } else if let Some(gw) = anchor {
                    gw.x as i32 + ((gw.width as i32 - w as i32) / 2).max(16)
                } else {
                    (sw - w as i32) / 2
                };
                (cx.clamp(0, max_x), top_y.clamp(0, max_y))
            }
        } else if let (Some(hx), Some(hy)) =
            (self.state.widgets.hud_pos_x, self.state.widgets.hud_pos_y)
        {
            (hx.clamp(0, max_x), hy.clamp(0, max_y))
        } else if let Some(gw) = anchor {
            if self.state.widgets.hud_orientation == HudOrientation::Vertical {
                let rx = (gw.x as i32 + gw.width as i32 - w as i32 - 10).clamp(0, max_x);
                (rx, gw.y as i32 + 72)
            } else {
                let cx = gw.x as i32 + ((gw.width as i32 - w as i32) / 2).max(16);
                let cy = gw.y as i32 + 8;
                (cx, cy)
            }
        } else if self.state.widgets.hud_orientation == HudOrientation::Vertical {
            ((sw - w as i32 - 12).clamp(0, max_x), 72)
        } else {
            (80, 12)
        };
        self.win_x = x;
        self.win_y = y;

        let was_mapped = self.mapped;
        let prev_shape = self.input_shape;
        let size_changed = w != self.width || h != self.height;
        let want_shape = if show_interactive {
            InputShape::FullWindow
        } else if hud_bar_w > 0 && hud_bar_h > 0 {
            InputShape::TopBar(hud_bar_w as u16, hud_bar_h as u16)
        } else {
            InputShape::ClickThrough
        };

        #[cfg(target_os = "linux")]
        {
            if size_changed
                && self.mapped
                && self.resize_drag.is_none()
                && self.hud_resize_drag.is_none()
            {
                let _ = self.conn.unmap_window(self.win);
                self.mapped = false;
            }
            self.width = w;
            self.height = h;
            self.conn.configure_window(
                self.win,
                &ConfigureWindowAux::new()
                    .x(x)
                    .y(y)
                    .width(w as u32)
                    .height(h as u32)
                    .stack_mode(StackMode::ABOVE),
            )?;
            if !self.mapped {
                self.conn.map_window(self.win)?;
                self.mapped = true;
            }
            if size_changed {
                let _ = self.conn.get_geometry(self.win)?.reply();
            }
            if !was_mapped || size_changed || self.input_shape != want_shape {
                self.apply_input_shape(want_shape);
            }
            surface.flush();
            {
                let data = surface
                    .data()
                    .map_err(|e| anyhow!("failed accessing dashboard surface pixels: {e}"))?;
                let stride = (w as usize) * 4;
                let chunk_rows = (200_000 / stride.max(1)).max(1).min(h as usize);
                let mut row = 0usize;
                while row < h as usize {
                    let take = (h as usize - row).min(chunk_rows);
                    let slice = &data[row * stride..(row + take) * stride];
                    self.conn.put_image(
                        ImageFormat::Z_PIXMAP,
                        self.win,
                        self.gc,
                        w,
                        take as u16,
                        0,
                        row as i16,
                        0,
                        32,
                        slice,
                    )?;
                    row += take;
                }
            }
            self.conn.flush()?;
        }

        #[cfg(target_os = "windows")]
        {
            self.width = w;
            self.height = h;
            if !was_mapped || size_changed || self.input_shape != want_shape {
                self.apply_input_shape(want_shape);
            }
            surface.flush();
            {
                let data = surface
                    .data()
                    .map_err(|e| anyhow!("failed accessing dashboard surface pixels: {e}"))?;
                self.win.blit_argb32(x, y, w as i32, h as i32, &data)?;
            }
            self.mapped = true;
        }

        if show_interactive && (!was_mapped || prev_shape != InputShape::FullWindow) {
            self.claim_focus_from_game_if_needed();
        }

        let want_live_preview = show_interactive
            && self.state.tab == DashboardTab::Settings
            && self.state.settings_subtab == SettingsSubTab::TopBar
            && self.state.hud_preview_enabled
            && (self.state.widgets.floating_tab_enabled || self.state.has_pinned_widgets());
        if want_live_preview {
            let _ = self.present_live_preview();
        } else {
            self.hide_live_preview();
        }

        self.cached_surface = Some(surface);
        Ok(())
    }
}

/// Compute `(width, height, clickable_bar_height)` for the floating top HUD / launcher tab.
fn measure_pinned_sheet_dims(state: &DashboardState) -> (i32, i32) {
    if !state.widgets.image_strip_pinned {
        return (0, 0);
    }
    let Some(sheet) = state.sheets.get(state.active_sheet_idx) else {
        return (0, 0);
    };
    if let Some(ref path) = sheet.path {
        if let Ok(mut f) = File::open(path) {
            if let Ok(png) = ImageSurface::create_from_png(&mut f) {
                let pw = png.width() as f64;
                let ph = png.height() as f64;
                if pw > 0.0 && ph > 0.0 {
                    let scale = (540.0 / pw).min(260.0 / ph).min(1.0);
                    let w = (pw * scale).ceil() as i32 + 16;
                    let h = (ph * scale).ceil() as i32 + 34;
                    return (w.clamp(280, 560), h.clamp(90, 296));
                }
            }
        }
        return (0, 0);
    }
    // Built-in live-themed PoE2 Act Rewards compact HUD card!
    let act_filter = state.widgets.sheet_act_filter;
    if act_filter == 0 {
        // Compact 5-Act summary card (1 header + 5 crisp Act summary lines)
        (600, 26 + 5 * 22 + 12)
    } else if let Some(sec) = POE2_ACT_REWARDS.iter().find(|s| s.id == act_filter) {
        let rows = sec.entries.len() as i32;
        (648, 26 + 18 + rows * 20 + 12)
    } else {
        (600, 148)
    }
}

#[derive(Debug, Clone, Copy)]
struct HudLayoutMetrics {
    total_w: i32,
    total_h: i32,
    bar_w: i32,
    bar_h: i32,
}

fn enabled_hud_quick_buttons(btns: &HudBarButtons) -> Vec<(&'static str, &'static str, DashboardTab)> {
    let mut out = Vec::with_capacity(6);
    if btns.show_price_btn {
        out.push(("Price", "Prc", DashboardTab::PriceCheck));
    }
    if btns.show_info_btn {
        out.push(("Info", "Inf", DashboardTab::ItemInfo));
    }
    if btns.show_market_btn {
        out.push(("Market", "Mkt", DashboardTab::ItemSearch));
    }
    if btns.show_runs_btn {
        out.push(("Runs", "Run", DashboardTab::XpAndTimer));
    }
    if btns.show_notes_btn {
        out.push(("Notes", "Not", DashboardTab::CampaignNotes));
    }
    if btns.show_settings_btn {
        out.push(("Settings", "Set", DashboardTab::Settings));
    }
    out
}

fn hud_scaled_font(family: &str, base_pt: f64, scale: f64) -> String {
    let pt = (base_pt * scale).clamp(6.8, 15.5);
    format!("{family} {pt:.1}")
}

fn hud_opacity_from_pointer(
    origin: f64,
    span: f64,
    vertical: bool,
    mx: f64,
    my: f64,
) -> f64 {
    let frac = if vertical {
        (1.0 - (my - origin) / span.max(1.0)).clamp(0.0, 1.0)
    } else {
        ((mx - origin) / span.max(1.0)).clamp(0.0, 1.0)
    };
    (0.20 + frac * 0.80).clamp(0.20, 1.00)
}

fn build_hud_telemetry_parts(
    state: &DashboardState,
    vertical: bool,
    compact: bool,
    pal: &ThemePalette,
) -> (Vec<(String, Rgb)>, bool) {
    let mut parts: Vec<(String, Rgb)> = Vec::new();
    let mut xp_ok = true;
    if state.widgets.xp_pinned {
        let xp = calc_xp_penalty(state.effective_level(), state.live_area_level);
        xp_ok = (xp.exp_multiplier_pct - 100.0).abs() < 0.05 && xp.over_ideal >= 0;
        let col = if xp_ok { pal.good } else { pal.bad };
        let xp_txt = if compact {
            format!(
                "Lv{}·A{} {:.0}%",
                xp.player_level, xp.area_level, xp.exp_multiplier_pct
            )
        } else if vertical {
            format!(
                "Lv {} · A{} · XP {:.0}% ({:+})",
                xp.player_level, xp.area_level, xp.exp_multiplier_pct, xp.over_ideal
            )
        } else {
            format!(
                "Lv {} · Area {} · XP {:.1}%{} · Over {:+}",
                xp.player_level,
                xp.area_level,
                xp.exp_multiplier_pct,
                if xp.has_high_level_caveat { "*" } else { "" },
                xp.over_ideal
            )
        };
        parts.push((xp_txt, col));
    }

    if state.widgets.stopwatch_pinned {
        let div_ex = state
            .economy
            .as_ref()
            .map(|d| d.divine_to_exalted)
            .unwrap_or(120.0);
        if let Some(ref run) = state.runs.active {
            let timer_s = format_duration_mmss(run.active_secs());
            let val_s = format_ex_value(run.total_value_ex(), div_ex);
            let (icon, col) = match run.status {
                RunStatus::Running => ("▶", pal.good),
                RunStatus::PausedTown => (if compact { "⏸" } else { "⏸ TOWN" }, pal.warn),
                RunStatus::PausedAfk => (if compact { "⏸" } else { "⏸ AFK" }, pal.warn),
                RunStatus::PausedManual => ("⏸", pal.ink_2),
            };
            let run_txt = if compact {
                format!("{icon} {timer_s} · {val_s}")
            } else {
                let short_zone: String = run
                    .zone_name
                    .chars()
                    .take(if vertical { 12 } else { 16 })
                    .collect();
                format!("{icon} {short_zone} {timer_s} · {val_s}")
            };
            parts.push((run_txt, col));
        } else {
            parts.push((
                if compact {
                    "RUNS".to_string()
                } else {
                    "RUNS (F7)".to_string()
                },
                pal.ink_2,
            ));
        }
    }
    (parts, xp_ok)
}

fn measure_hud_telemetry_span(
    cr: &CairoCtx,
    parts: &[(String, Rgb)],
    mono_font: &str,
    sep_gap: f64,
    dot_gap: f64,
    item_gap: f64,
) -> f64 {
    if parts.is_empty() {
        return 0.0;
    }
    let mut total = dot_gap;
    for (i, (txt, _)) in parts.iter().enumerate() {
        if i > 0 {
            total += sep_gap;
        }
        let lay = pangocairo::functions::create_layout(cr);
        lay.set_font_description(Some(&cached_font_desc(mono_font)));
        lay.set_text(txt);
        let (tw, _) = lay.pixel_size();
        total += tw as f64 + item_gap;
    }
    total
}

fn measure_pinned_hud_layout(state: &DashboardState) -> HudLayoutMetrics {
    measure_pinned_hud_layout_ex(state, false)
}

fn measure_pinned_hud_layout_ex(
    state: &DashboardState,
    preview_bar_only: bool,
) -> HudLayoutMetrics {
    let vertical = state.widgets.hud_orientation == HudOrientation::Vertical;
    // Slid up / tucked away: crisp small chevron tab sticking out at the screen edge!
    if !preview_bar_only && state.widgets.floating_bar_hidden {
        return if vertical {
            HudLayoutMetrics {
                total_w: 16,
                total_h: 58,
                bar_w: 16,
                bar_h: 58,
            }
        } else {
            HudLayoutMetrics {
                total_w: 58,
                total_h: 16,
                bar_w: 58,
                bar_h: 16,
            }
        };
    }

    let s = state.widgets.hud_scale.clamp(0.75, 1.60);
    let sc = |v: f64| -> i32 { (v * s).round() as i32 };
    let btns = &state.widgets.hud_buttons;
    let quick_btns = enabled_hud_quick_buttons(btns);

    let has_pinned = state.has_pinned_widgets();
    let has_expandable = state.has_expandable_pinned_panels();
    // Only expandable cards (Notes / Campaign Rewards) collapse; single-line indicators stay clean!
    let collapsed = has_expandable && state.widgets.pinned_hud_collapsed;
    let show_stats = state.widgets.xp_pinned || state.widgets.stopwatch_pinned;
    let show_notes = !preview_bar_only
        && !collapsed
        && state.widgets.notepad_pinned
        && !state.widgets.notepad_text.trim().is_empty();
    let (sheet_w, sheet_h) = if preview_bar_only || collapsed {
        (0, 0)
    } else {
        measure_pinned_sheet_dims(state)
    };
    let has_bar = if preview_bar_only {
        true
    } else {
        state.widgets.floating_tab_enabled || has_pinned
    };
    let note_lines = if show_notes {
        state.widgets.notepad_text.lines().take(5).count() as i32
    } else {
        0
    };
    let notes_h = if show_notes { 14 + note_lines * 17 } else { 0 };
    let has_update_ready = matches!(state.update_status, UpdateCheckStatus::ReadyToRestart(_));

    // Symmetric slim thickness (`32px` at 100%, 4px-grid aligned) shared identically by Horizontal & Vertical!
    let auto_thick = sc(32.0).max(26);

    let show_menu = (preview_bar_only || state.widgets.floating_tab_enabled)
        && btns.show_menu_btn
        && (show_stats || !quick_btns.is_empty() || btns.show_league_rate || !btns.show_brand);

    let mut auto_len = sc(20.0); // drag grip
    if btns.show_brand {
        auto_len += sc(24.0);
        if !show_stats && quick_btns.is_empty() && !btns.show_league_rate {
            auto_len += sc(76.0); // "Exalted-UI" label
        }
    }
    if show_stats {
        let dummy_pal = ThemePalette::for_dark(state.widgets.dark_mode);
        let (stat_parts, _) = build_hud_telemetry_parts(state, vertical, false, &dummy_pal);
        let chars_est: f64 = stat_parts
            .iter()
            .map(|(t, _)| t.chars().count() as f64 * 7.1 + 14.0)
            .sum();
        let min_floor = if vertical {
            if state.widgets.xp_pinned && state.widgets.stopwatch_pinned {
                320.0
            } else if state.widgets.xp_pinned {
                182.0
            } else {
                152.0
            }
        } else if state.widgets.xp_pinned && state.widgets.stopwatch_pinned {
            496.0
        } else if state.widgets.xp_pinned {
            324.0
        } else {
            196.0
        };
        auto_len += sc((chars_est + 24.0).max(min_floor));
    }
    if btns.show_league_rate {
        auto_len += sc(86.0);
    }
    for (lbl, _, _) in &quick_btns {
        let bw = sc((lbl.len() as f64 * 6.8 + 16.0).max(42.0));
        auto_len += bw + sc(4.0);
    }
    if btns.show_opacity_slider {
        auto_len += sc(68.0);
    }
    if has_expandable {
        auto_len += sc(56.0);
    }
    if show_menu {
        auto_len += sc(52.0);
    }
    if has_update_ready {
        auto_len += sc(28.0);
    }
    if btns.show_hide_btn {
        auto_len += sc(26.0);
    }
    auto_len += sc(14.0); // resize grip margin

    if vertical {
        if !has_bar {
            let side_w = (if show_notes { 360 } else { 0 }).max(sheet_w);
            let mut side_h = notes_h;
            if sheet_h > 0 {
                if side_h > 0 {
                    side_h += 6;
                }
                side_h += sheet_h;
            }
            return HudLayoutMetrics {
                total_w: side_w.max(30),
                total_h: side_h.max(30),
                bar_w: 0,
                bar_h: 0,
            };
        }

        let bar_w = state
            .widgets
            .hud_custom_width
            .map(|w| w.clamp(24, 76))
            .unwrap_or(auto_thick);
        let bar_h = state
            .widgets
            .hud_custom_height
            .map(|h| h.clamp(132, 1040))
            .unwrap_or(auto_len.clamp(132, 1040));

        if preview_bar_only {
            return HudLayoutMetrics {
                total_w: bar_w,
                total_h: bar_h,
                bar_w,
                bar_h,
            };
        }

        let side_w = (if show_notes { 360 } else { 0 }).max(sheet_w);
        let mut side_h = notes_h;
        if sheet_h > 0 {
            if side_h > 0 {
                side_h += 6;
            }
            side_h += sheet_h;
        }
        let total_w = bar_w + if side_w > 0 { 6 + side_w } else { 0 };
        let total_h = bar_h.max(side_h).max(48);
        return HudLayoutMetrics {
            total_w,
            total_h,
            bar_w,
            bar_h,
        };
    }

    // ── HORIZONTAL TOP BAR LAYOUT ──
    let bar_h = if !has_bar {
        0
    } else {
        state
            .widgets
            .hud_custom_height
            .map(|h| h.clamp(24, 76))
            .unwrap_or(auto_thick)
    };

    let notes_min_w = if show_notes { 480 } else { 0 };
    let bar_w = if !has_bar {
        0
    } else if let Some(cw) = state.widgets.hud_custom_width {
        cw.clamp(132, 1600)
    } else {
        auto_len.max(notes_min_w).max(sheet_w).clamp(132, 1600)
    };

    if preview_bar_only {
        return HudLayoutMetrics {
            total_w: bar_w,
            total_h: bar_h,
            bar_w,
            bar_h,
        };
    }

    let total_w = bar_w.max(notes_min_w).max(sheet_w).max(132);
    let mut total_h = bar_h;
    if notes_h > 0 {
        if total_h > 0 {
            total_h += 6;
        }
        total_h += notes_h;
    }
    if sheet_h > 0 {
        if total_h > 0 {
            total_h += 6;
        }
        total_h += sheet_h;
    }
    HudLayoutMetrics {
        total_w,
        total_h: total_h.max(30),
        bar_w,
        bar_h,
    }
}

#[cfg(test)]
fn measure_pinned_hud_dims(state: &DashboardState) -> (i32, i32, i32) {
    let m = measure_pinned_hud_layout(state);
    (m.total_w, m.total_h, m.bar_h)
}

#[allow(clippy::too_many_arguments)]
fn draw_hud_opacity_slider(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    hover_pos: Option<(f64, f64)>,
    pal: &ThemePalette,
    sl_x: f64,
    sl_y: f64,
    sl_w: f64,
    sl_h: f64,
    eff_opacity: f64,
    vertical: bool,
) -> Result<()> {
    let sl_hov = hover_pos.is_some_and(|(mx, my)| {
        mx >= sl_x - 2.0 && mx <= sl_x + sl_w + 2.0 && my >= sl_y - 2.0 && my <= sl_y + sl_h + 2.0
    });
    let ico_col = if sl_hov { pal.accent_strong } else { pal.ink_3 };
    let fill_col = if pal.is_dark() { pal.accent_strong } else { pal.accent };
    let frac = ((eff_opacity - 0.20) / 0.80).clamp(0.0, 1.0);

    if vertical {
        // Bottom-to-top vertical slider: `◐` icon sits cleanly at the BOTTOM start,
        // track grows UPWARD above it so the 100% knob at the top never touches `◐`!
        let mid_x = sl_x + sl_w / 2.0;
        let ico_cy = sl_y + sl_h - 6.0;
        cr.save()?;
        cr.new_sub_path();
        cr.arc(mid_x, ico_cy, 3.8, 0.0, std::f64::consts::TAU);
        cr.set_source_rgba(ico_col.0, ico_col.1, ico_col.2, 0.90);
        cr.set_line_width(1.0);
        cr.stroke()?;
        cr.new_sub_path();
        cr.arc(mid_x, ico_cy, 3.4, 0.0, std::f64::consts::PI);
        cr.close_path();
        cr.set_source_rgba(ico_col.0, ico_col.1, ico_col.2, 0.85);
        cr.fill()?;
        cr.restore()?;

        let track_y = sl_y + 5.0;
        let track_h = (sl_h - 21.0).max(18.0);
        let track_w = 3.5;
        let track_x = mid_x - track_w / 2.0;
        rounded_rect(cr, track_x, track_y, track_w, track_h, 1.75);
        cr.set_source_rgba(pal.line_2.0, pal.line_2.1, pal.line_2.2, 0.82);
        cr.fill()?;

        let fill_h = (track_h * frac).max(2.0);
        let fill_y = track_y + track_h - fill_h;
        rounded_rect(cr, track_x, fill_y, track_w, fill_h, 1.75);
        cr.set_source_rgba(fill_col.0, fill_col.1, fill_col.2, 0.96);
        cr.fill()?;

        let knob_y = track_y + track_h * (1.0 - frac);
        let knob_r = if sl_hov { 4.6 } else { 3.8 };
        cr.new_sub_path();
        cr.arc(mid_x, knob_y, knob_r, 0.0, std::f64::consts::TAU);
        cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, 0.98);
        cr.fill_preserve()?;
        cr.set_source_rgba(fill_col.0, fill_col.1, fill_col.2, 1.0);
        cr.set_line_width(1.1);
        cr.stroke()?;

        hitboxes.push(HitBox {
            x: sl_x,
            y: sl_y - 2.0,
            w: sl_w,
            h: sl_h + 4.0,
            action: UiAction::HudOpacitySlider {
                origin: track_y,
                span: track_h,
                vertical: true,
            },
        });
        return Ok(());
    }

    let mid_y = sl_y + sl_h / 2.0;
    let ico_cx = sl_x + 5.5;
    cr.save()?;
    cr.new_sub_path();
    cr.arc(ico_cx, mid_y, 3.8, 0.0, std::f64::consts::TAU);
    cr.set_source_rgba(ico_col.0, ico_col.1, ico_col.2, 0.90);
    cr.set_line_width(1.0);
    cr.stroke()?;
    cr.new_sub_path();
    cr.arc(
        ico_cx,
        mid_y,
        3.4,
        std::f64::consts::FRAC_PI_2,
        3.0 * std::f64::consts::FRAC_PI_2,
    );
    cr.close_path();
    cr.set_source_rgba(ico_col.0, ico_col.1, ico_col.2, 0.85);
    cr.fill()?;
    cr.restore()?;

    let track_x = sl_x + 14.0;
    let track_w = (sl_w - 18.0).max(16.0);
    let track_h = 3.5;
    let track_y = mid_y - track_h / 2.0;
    let fill_w = (track_w * frac).max(2.0);
    rounded_rect(cr, track_x, track_y, track_w, track_h, 1.75);
    cr.set_source_rgba(pal.line_2.0, pal.line_2.1, pal.line_2.2, 0.82);
    cr.fill()?;
    rounded_rect(cr, track_x, track_y, fill_w, track_h, 1.75);
    cr.set_source_rgba(fill_col.0, fill_col.1, fill_col.2, 0.96);
    cr.fill()?;
    let knob_x = track_x + track_w * frac;
    let knob_r = if sl_hov { 4.6 } else { 3.8 };
    cr.new_sub_path();
    cr.arc(knob_x, mid_y, knob_r, 0.0, std::f64::consts::TAU);
    cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, 0.98);
    cr.fill_preserve()?;
    cr.set_source_rgba(fill_col.0, fill_col.1, fill_col.2, 1.0);
    cr.set_line_width(1.1);
    cr.stroke()?;

    hitboxes.push(HitBox {
        x: sl_x - 2.0,
        y: sl_y,
        w: sl_w + 4.0,
        h: sl_h,
        action: UiAction::HudOpacitySlider {
            origin: track_x,
            span: track_w,
            vertical: false,
        },
    });
    Ok(())
}

/// Slim HUD bar button (borderless tonal fill at rest, interactive state border on hover;
/// supports horizontal and bottom-to-top rotated vertical orientation).
#[allow(clippy::too_many_arguments)]
fn draw_hud_bar_button(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    hover_pos: Option<(f64, f64)>,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    radius: f64,
    label: &str,
    font_str: &str,
    tone: ButtonTone,
    vertical: bool,
    action: UiAction,
) {
    let pal = active_palette();
    let is_hov = hover_pos
        .is_some_and(|(mx, my)| mx >= x && mx <= x + w && my >= y && my <= y + h);
    let (fill, bd, txt) = pal.button_colors(tone, is_hov);

    rounded_rect(cr, x, y, w, h, radius);
    let quiet_neutral = matches!(tone, ButtonTone::Neutral) && !is_hov;
    if quiet_neutral {
        let qf = if pal.is_dark() { pal.surface } else { pal.surface_2 };
        cr.set_source_rgba(qf.0, qf.1, qf.2, 0.92);
        let _ = cr.fill();
    } else {
        cr.set_source_rgba(fill.0, fill.1, fill.2, 0.98);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(bd.0, bd.1, bd.2, if is_hov { 0.95 } else { 0.80 });
        cr.set_line_width(1.0);
        let _ = cr.stroke();
    }

    let text_span = if vertical { h } else { w };
    let lay = pangocairo::functions::create_layout(cr);
    lay.set_font_description(Some(&cached_font_desc(font_str)));
    lay.set_width(((text_span - 6.0).max(12.0) * pango::SCALE as f64) as i32);
    lay.set_ellipsize(pango::EllipsizeMode::End);
    lay.set_height(-1);
    lay.set_text(label);
    let (tw, th) = lay.pixel_size();
    let text_col = if quiet_neutral { pal.ink_2 } else { txt };
    cr.set_source_rgba(text_col.0, text_col.1, text_col.2, 1.0);
    if vertical {
        let _ = cr.save();
        cr.translate(x + w / 2.0, y + h / 2.0);
        // -90° CCW (bottom-to-top, baseline facing right): standard UX orientation for left-edge vertical bars
        cr.rotate(-std::f64::consts::FRAC_PI_2);
        cr.move_to(-(tw as f64) / 2.0, -(th as f64) / 2.0);
        pangocairo::functions::show_layout(cr, &lay);
        let _ = cr.restore();
    } else {
        let tx = x + ((w - tw as f64) / 2.0).max(3.0);
        let ty = y + ((h - th as f64) / 2.0).max(1.0);
        cr.move_to(tx, ty);
        pangocairo::functions::show_layout(cr, &lay);
    }

    hitboxes.push(HitBox { x, y, w, h, action });
}

/// Crisp vector chevron hide/tuck button (`▴` for Horizontal top bar, `◂` for Vertical side bar).
#[allow(clippy::too_many_arguments)]
fn draw_hud_chevron_button(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    hover_pos: Option<(f64, f64)>,
    pal: &ThemePalette,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    radius: f64,
    vertical: bool,
    action: UiAction,
) -> Result<()> {
    let is_hov = hover_pos
        .is_some_and(|(mx, my)| mx >= x && mx <= x + w && my >= y && my <= y + h);
    rounded_rect(cr, x, y, w, h, radius);
    if is_hov {
        cr.set_source_rgba(pal.hover.0, pal.hover.1, pal.hover.2, 0.98);
        cr.fill_preserve()?;
        cr.set_source_rgba(pal.accent_line.0, pal.accent_line.1, pal.accent_line.2, 0.92);
        cr.set_line_width(1.0);
        cr.stroke()?;
    } else {
        let qf = if pal.is_dark() { pal.surface } else { pal.surface_2 };
        cr.set_source_rgba(qf.0, qf.1, qf.2, 0.90);
        cr.fill()?;
    }

    let cx = x + w / 2.0;
    let cy = y + h / 2.0;
    let ccol = if is_hov { pal.ink } else { pal.ink_2 };
    cr.save()?;
    cr.set_source_rgba(ccol.0, ccol.1, ccol.2, 0.95);
    cr.set_line_width(1.55);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    if vertical {
        // Right-pointing tuck chevron (`▸`, tucks vertical bar to the right edge)
        cr.move_to(cx - 2.0, cy - 4.0);
        cr.line_to(cx + 2.5, cy);
        cr.line_to(cx - 2.0, cy + 4.0);
    } else {
        // Up-pointing tuck chevron (`▴`)
        cr.move_to(cx - 4.0, cy + 2.0);
        cr.line_to(cx, cy - 2.5);
        cr.line_to(cx + 4.0, cy + 2.0);
    }
    cr.stroke()?;
    cr.restore()?;

    hitboxes.push(HitBox { x, y, w, h, action });
    Ok(())
}

fn draw_hud_resize_grip(
    cr: &CairoCtx,
    hover_pos: Option<(f64, f64)>,
    pal: &ThemePalette,
    bw: f64,
    bh: f64,
) -> Result<()> {
    let grip_hov = hover_pos.is_some_and(|(mx, my)| {
        mx >= bw - 14.0 && mx <= bw + 2.0 && my >= (bh - 14.0).max(0.0) && my <= bh + 2.0
    });
    let gcol = if grip_hov { pal.accent_strong } else { pal.ink_4 };
    cr.set_source_rgba(gcol.0, gcol.1, gcol.2, if grip_hov { 0.95 } else { 0.45 });
    cr.set_line_width(1.0);
    for step in [3.5f64, 6.5, 9.5] {
        cr.move_to(bw - step, bh - 2.5);
        cr.line_to(bw - 2.5, bh - step);
    }
    cr.stroke()?;
    Ok(())
}

/// Compact floating game HUD & minimized bar (resizable, customizable horizontal/vertical dock!).
#[cfg(test)]
pub fn render_pinned_hud(state: &DashboardState, opacity: f64) -> Result<ImageSurface> {
    let (width, height, _) = measure_pinned_hud_dims(state);
    let mut surface = ImageSurface::create(Format::ARgb32, width, height)?;
    let _ = render_pinned_hud_into(&mut surface, state, opacity)?;
    Ok(surface)
}

fn render_pinned_hud_into(
    surface: &mut ImageSurface,
    state: &DashboardState,
    opacity: f64,
) -> Result<Vec<HitBox>> {
    render_pinned_hud_surface(surface, state, opacity, false)
}

fn render_pinned_hud_surface(
    surface: &mut ImageSurface,
    state: &DashboardState,
    opacity: f64,
    preview_bar_only: bool,
) -> Result<Vec<HitBox>> {
    let pal = ThemePalette::for_dark(state.widgets.dark_mode);
    ACTIVE_PALETTE.with(|p| p.set(pal));
    ACTIVE_ANIM_TICK.with(|t| t.set(state.loading_anim_tick));

    let width = surface.width();
    let height = surface.height();
    let cr = CairoCtx::new(&*surface)?;
    cr.set_operator(cairo::Operator::Clear);
    cr.paint()?;
    cr.set_operator(cairo::Operator::Over);

    let mut hitboxes = Vec::new();
    let eff_opacity = state.widgets.hud_opacity.clamp(0.20, 1.00);
    let _ = opacity;
    let vertical = state.widgets.hud_orientation == HudOrientation::Vertical;
    let hover = if preview_bar_only {
        None
    } else {
        state.hover_pos
    };

    // ── SLID-UP / TUCKED HIDDEN MODE: Crisp Small Chevron Tab Sticking Out at Edge ──
    if !preview_bar_only && state.widgets.floating_bar_hidden {
        let wf = width as f64;
        let hf = height as f64;
        let hov = hover
            .is_some_and(|(mx, my)| mx >= 0.0 && mx <= wf && my >= 0.0 && my <= hf);
        let fill = if hov { pal.hover } else { pal.bg };
        let bd = if hov { pal.accent_strong } else { pal.line_2 };
        let r = 6.0;
        cr.new_sub_path();
        if vertical {
            // Flat right edge flush against screen/game right edge + smoothly rounded left corners!
            cr.move_to(wf, 1.0);
            cr.line_to(r + 1.0, 1.0);
            cr.arc_negative(
                r + 1.0,
                r + 1.0,
                r,
                -std::f64::consts::FRAC_PI_2,
                std::f64::consts::PI,
            );
            cr.line_to(1.0, hf - r - 1.0);
            cr.arc_negative(
                r + 1.0,
                hf - r - 1.0,
                r,
                std::f64::consts::PI,
                std::f64::consts::FRAC_PI_2,
            );
            cr.line_to(wf, hf - 1.0);
            cr.close_path();
        } else {
            // Flat top edge flush against screen/game top + smoothly rounded bottom corners!
            cr.move_to(1.0, 0.0);
            cr.line_to(wf - 1.0, 0.0);
            cr.line_to(wf - 1.0, hf - r - 1.0);
            cr.arc(wf - r - 1.0, hf - r - 1.0, r, 0.0, std::f64::consts::FRAC_PI_2);
            cr.line_to(r + 1.0, hf - 1.0);
            cr.arc(r + 1.0, hf - r - 1.0, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
            cr.close_path();
        }
        cr.set_source_rgba(fill.0, fill.1, fill.2, (eff_opacity * 0.96).clamp(0.32, 0.98));
        cr.fill_preserve()?;
        cr.set_source_rgba(bd.0, bd.1, bd.2, (eff_opacity * 0.96).clamp(0.40, 0.96));
        cr.set_line_width(1.1);
        cr.stroke()?;

        let cx = wf / 2.0;
        let cy = hf / 2.0;
        let ccol = if hov {
            if pal.is_dark() { pal.warn } else { pal.accent_strong }
        } else {
            pal.ink_2
        };
        cr.set_source_rgba(ccol.0, ccol.1, ccol.2, 1.0);
        cr.set_line_width(1.7);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_line_join(cairo::LineJoin::Round);
        if vertical {
            // Left-pointing expand chevron (`◂`) sticking out from the right screen edge
            cr.move_to(cx + 2.0, cy - 5.0);
            cr.line_to(cx - 3.0, cy);
            cr.line_to(cx + 2.0, cy + 5.0);
        } else {
            cr.move_to(cx - 5.0, cy - 2.5);
            cr.line_to(cx, cy + 2.5);
            cr.line_to(cx + 5.0, cy - 2.5);
        }
        cr.stroke()?;

        hitboxes.push(HitBox {
            x: 0.0,
            y: 0.0,
            w: wf,
            h: hf,
            action: UiAction::ToggleHideFloatingBar,
        });
        return Ok(hitboxes);
    }

    let s = state.widgets.hud_scale.clamp(0.75, 1.60);
    let btns = &state.widgets.hud_buttons;
    let quick_btns = enabled_hud_quick_buttons(btns);
    let lay = measure_pinned_hud_layout_ex(state, preview_bar_only);
    let has_expandable = state.has_expandable_pinned_panels();
    let collapsed = has_expandable && state.widgets.pinned_hud_collapsed;

    let (parts, xp_ok) = build_hud_telemetry_parts(state, vertical, false, &pal);
    let (compact_parts, _) = build_hud_telemetry_parts(state, vertical, true, &pal);

    let div_rate_label = state.economy.as_ref().map(|d| {
        if d.divine_to_exalted >= 1.0 {
            format!("1D = {:.0}ex", d.divine_to_exalted)
        } else {
            "Div N/A".to_string()
        }
    });

    let show_notes = !preview_bar_only
        && !collapsed
        && state.widgets.notepad_pinned
        && !state.widgets.notepad_text.trim().is_empty();
    let note_lines: Vec<&str> = if show_notes {
        state.widgets.notepad_text.lines().take(5).collect()
    } else {
        Vec::new()
    };
    let notes_h = if show_notes {
        14 + (note_lines.len() as i32 * 17)
    } else {
        0
    };

    let btn_font = hud_scaled_font("Cantarell Bold", 7.9, s);
    let mono_font = hud_scaled_font("JetBrains Mono Bold", 8.0, s);
    let title_font = hud_scaled_font("Cantarell Bold", 8.5, s);

    let bw = lay.bar_w as f64;
    let bh = lay.bar_h as f64;
    let a = (eff_opacity * 0.96).clamp(0.18, 0.98);
    let bd_a = (eff_opacity * 0.72).clamp(0.22, 0.78);
    let outer_r = (6.0 * s.min(1.15)).clamp(4.0, 7.0);
    let pad_cross = 4.0;
    let inner_r = (outer_r - pad_cross).max(2.0);
    let gap = (4.0 * s).clamp(3.0, 8.0);

    if lay.bar_w > 0 && lay.bar_h > 0 {
        rounded_rect(&cr, 0.5, 0.5, bw - 1.0, bh - 1.0, outer_r);
        cr.set_source_rgba(pal.bg.0, pal.bg.1, pal.bg.2, a);
        cr.fill_preserve()?;
        cr.set_source_rgba(pal.line_2.0, pal.line_2.1, pal.line_2.2, bd_a);
        cr.set_line_width(1.0);
        cr.stroke()?;

        // Hard interior clip so short bars with many pinned items can NEVER draw outside the bar border!
        cr.save()?;
        rounded_rect(
            &cr,
            1.0,
            1.0,
            (bw - 2.0).max(1.0),
            (bh - 2.0).max(1.0),
            (outer_r - 0.5).max(1.0),
        );
        cr.clip();

        let show_menu = (preview_bar_only || state.widgets.floating_tab_enabled)
            && btns.show_menu_btn
            && (!parts.is_empty() || !quick_btns.is_empty() || btns.show_league_rate || !btns.show_brand);

        if vertical {
            // ── TRUE SLIM BOTTOM-TO-TOP VERTICAL BAR (exact -90° CCW mirror of Horizontal!) ──
            // Bottom: grip -> orb -> buttons -> live stats (reading upward!)
            // Top:    right-facing `>` hide chevron -> update -> Menu -> HUD -> vertical slider (`◐` at bottom, knob going up!)
            let grip_h = (20.0 * s).clamp(16.0, 26.0);
            let resize_rim = 6.0;
            let grip_top = (bh - resize_rim - grip_h).max(4.0);
            let inner_w = (bw - pad_cross * 2.0).max(16.0);
            let btn_x = (bw - inner_w) / 2.0;
            let mid_x = bw / 2.0;

            if state.widgets.floating_tab_enabled {
                hitboxes.push(HitBox {
                    x: 0.0,
                    y: 4.0,
                    w: bw,
                    h: (grip_top - 4.0).max(1.0),
                    action: UiAction::OpenFromFloatingTab(None),
                });
            }

            // Bottom 6-dot drag grip (3 cols × 2 rows, cleanly above the 6px bottom resize rim)
            let grip_hov = hover.is_some_and(|(mx, my)| {
                (0.0..=bw).contains(&mx) && my >= grip_top && my < bh - resize_rim
            });
            let grip_c = if grip_hov { pal.accent_strong } else { pal.ink_4 };
            cr.set_source_rgba(grip_c.0, grip_c.1, grip_c.2, if grip_hov { 0.98 } else { 0.74 });
            let grip_mid_y = grip_top + grip_h / 2.0;
            for dx in [-4.5f64, 0.0, 4.5] {
                for dy in [-2.2f64, 2.2] {
                    cr.new_sub_path();
                    cr.arc(mid_x + dx, grip_mid_y + dy, 1.1, 0.0, std::f64::consts::TAU);
                    cr.fill()?;
                }
            }

            // Top-anchored controls (walking DOWNWARD from y = 4.0, strictly bounded above `grip_top`!)
            let mut top_edge = 4.0;
            let top_limit = (grip_top - 4.0).max(top_edge);

            // 1) VERY TOP: Right-facing Hide chevron (`▸`, tucks bar to right edge!)
            if btns.show_hide_btn {
                let hide_h = (22.0 * s).clamp(18.0, 32.0);
                if top_edge + hide_h <= top_limit {
                    draw_hud_chevron_button(
                        &cr,
                        &mut hitboxes,
                        hover,
                        &pal,
                        btn_x,
                        top_edge,
                        inner_w,
                        hide_h,
                        inner_r,
                        true,
                        UiAction::ToggleHideFloatingBar,
                    )?;
                    top_edge += hide_h + gap;
                }
            }

            // 2) Optional Update-Ready Refresh icon (`↻`)
            let mut hud_refresh_hovered = false;
            if matches!(state.update_status, UpdateCheckStatus::ReadyToRestart(_)) {
                let ref_h = (22.0 * s).clamp(18.0, 30.0);
                if top_edge + ref_h <= top_limit {
                    hud_refresh_hovered = draw_refresh_icon_button(
                        &cr,
                        &mut hitboxes,
                        hover,
                        btn_x,
                        top_edge,
                        inner_w,
                        ref_h,
                        &pal,
                    )?;
                    top_edge += ref_h + gap;
                }
            }

            // 3) Optional `Menu` button (vertical bottom-to-top)
            if show_menu {
                let menu_h = (46.0 * s).clamp(36.0, 72.0);
                if top_edge + menu_h <= top_limit {
                    draw_hud_bar_button(
                        &cr,
                        &mut hitboxes,
                        hover,
                        btn_x,
                        top_edge,
                        inner_w,
                        menu_h,
                        inner_r,
                        "Menu",
                        &btn_font,
                        ButtonTone::Neutral,
                        true,
                        UiAction::OpenFromFloatingTab(None),
                    );
                    top_edge += menu_h + gap;
                }
            }

            // 4) Expandable HUD collapse toggle ONLY when Notes/Rewards pinned
            if has_expandable {
                let hud_btn_h = (50.0 * s).clamp(42.0, 78.0);
                if top_edge + hud_btn_h <= top_limit {
                    let hud_lbl = if collapsed { "HUD ▾" } else { "HUD ▴" };
                    draw_hud_bar_button(
                        &cr,
                        &mut hitboxes,
                        hover,
                        btn_x,
                        top_edge,
                        inner_w,
                        hud_btn_h,
                        inner_r,
                        hud_lbl,
                        &btn_font,
                        if collapsed { ButtonTone::AccentSoft } else { ButtonTone::Neutral },
                        true,
                        UiAction::ToggleCollapsePinnedHud,
                    );
                    top_edge += hud_btn_h + gap;
                }
            }

            // 5) TRUE Bottom-to-Top Vertical Transparency Slider (`◐` at bottom, knob going UP to 100%!)
            if btns.show_opacity_slider {
                let slider_h = (64.0 * s).clamp(50.0, 96.0);
                if top_edge + slider_h <= grip_top - 18.0 {
                    draw_hud_opacity_slider(
                        &cr,
                        &mut hitboxes,
                        hover,
                        &pal,
                        0.0,
                        top_edge,
                        bw,
                        slider_h,
                        eff_opacity,
                        true,
                    )?;
                    top_edge += slider_h + gap + 2.0;
                }
            }

            // Bottom-to-top flow (walking UPWARD from `grip_top` toward `top_edge`!)
            let mut ly = grip_top;
            if btns.show_brand {
                let ico_sz = (18.0 * s).clamp(14.0, inner_w.max(14.0));
                if ly - ico_sz >= top_edge {
                    ly -= ico_sz;
                    draw_brand_mark(&cr, (bw - ico_sz) / 2.0, ly, ico_sz, &pal)?;
                    ly -= 5.0 * s;
                }
            }

            if hud_refresh_hovered {
                let avail = ly - top_edge;
                if avail >= 24.0 {
                    let lay_u = pangocairo::functions::create_layout(&cr);
                    lay_u.set_font_description(Some(&cached_font_desc(&title_font)));
                    lay_u.set_width((avail * pango::SCALE as f64) as i32);
                    lay_u.set_ellipsize(pango::EllipsizeMode::End);
                    lay_u.set_height(-1);
                    lay_u.set_text("Restart to apply update");
                    let (tw, th) = lay_u.pixel_size();
                    cr.save()?;
                    cr.translate(mid_x, ly - tw as f64 / 2.0);
                    cr.rotate(-std::f64::consts::FRAC_PI_2);
                    cr.move_to(-(tw as f64) / 2.0, -(th as f64) / 2.0);
                    cr.set_source_rgba(pal.good.0, pal.good.1, pal.good.2, 1.0);
                    pangocairo::functions::show_layout(&cr, &lay_u);
                    cr.restore()?;
                }
            } else {
                // Optional Divine rate pill (bottom-to-top, facing right!)
                if btns.show_league_rate && ly - 52.0 >= top_edge {
                    let rate_txt = div_rate_label.as_deref().unwrap_or("1D = --");
                    let rh = (80.0 * s).min(ly - top_edge).max(46.0);
                    ly -= rh;
                    rounded_rect(&cr, btn_x, ly, inner_w, rh, inner_r);
                    cr.set_source_rgba(pal.warn_soft.0, pal.warn_soft.1, pal.warn_soft.2, 0.94);
                    cr.fill_preserve()?;
                    cr.set_source_rgba(pal.warn_line.0, pal.warn_line.1, pal.warn_line.2, 0.78);
                    cr.set_line_width(0.85);
                    cr.stroke()?;
                    let lay_r = pangocairo::functions::create_layout(&cr);
                    lay_r.set_font_description(Some(&cached_font_desc(&hud_scaled_font(
                        "JetBrains Mono Bold",
                        7.4,
                        s,
                    ))));
                    lay_r.set_width(((rh - 8.0).max(20.0) * pango::SCALE as f64) as i32);
                    lay_r.set_ellipsize(pango::EllipsizeMode::End);
                    lay_r.set_height(-1);
                    lay_r.set_text(rate_txt);
                    let (tw, th) = lay_r.pixel_size();
                    cr.save()?;
                    cr.translate(mid_x, ly + rh / 2.0);
                    cr.rotate(-std::f64::consts::FRAC_PI_2);
                    cr.move_to(-(tw as f64) / 2.0, -(th as f64) / 2.0);
                    cr.set_source_rgba(pal.warn.0, pal.warn.1, pal.warn.2, 1.0);
                    pangocairo::functions::show_layout(&cr, &lay_r);
                    cr.restore()?;
                    ly -= gap;
                }

                // Enabled Quick-Launch Buttons (`Price`, `Info`, `Market`, `Runs`, `Notes`, `Settings`) — flowing bottom-to-top!
                for (full_lbl, _, tab) in &quick_btns {
                    let qbh = ((full_lbl.len() as f64 * 6.8 + 16.0).max(42.0) * s).round();
                    if ly - qbh < top_edge {
                        break;
                    }
                    ly -= qbh;
                    draw_hud_bar_button(
                        &cr,
                        &mut hitboxes,
                        hover,
                        btn_x,
                        ly,
                        inner_w,
                        qbh,
                        inner_r,
                        full_lbl,
                        &btn_font,
                        ButtonTone::Neutral,
                        true,
                        UiAction::OpenFromFloatingTab(Some(*tab)),
                    );
                    ly -= gap;
                }

                // Compact rotated title OR Live vertical XP / Runs telemetry (anchored right above orb/buttons, reading straight upward!)
                if parts.is_empty() && quick_btns.is_empty() && !btns.show_league_rate {
                    let avail = ly - top_edge;
                    if avail >= 36.0 {
                        let lay_t = pangocairo::functions::create_layout(&cr);
                        lay_t.set_font_description(Some(&cached_font_desc(&title_font)));
                        lay_t.set_width((avail * pango::SCALE as f64) as i32);
                        lay_t.set_ellipsize(pango::EllipsizeMode::End);
                        lay_t.set_height(-1);
                        lay_t.set_text("Exalted-UI");
                        let (tw, th) = lay_t.pixel_size();
                        cr.save()?;
                        cr.translate(mid_x, ly - tw as f64 / 2.0 - 2.0);
                        cr.rotate(-std::f64::consts::FRAC_PI_2);
                        cr.move_to(-(tw as f64) / 2.0, -(th as f64) / 2.0);
                        cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, 1.0);
                        pangocairo::functions::show_layout(&cr, &lay_t);
                        cr.restore()?;
                    }
                } else if !parts.is_empty() && ly - top_edge >= 34.0 {
                    let avail = (ly - top_edge).max(20.0);
                    let dot_gap = 11.0 * s.min(1.25);
                    let sep_gap = 10.0 * s;
                    let item_gap = 4.0 * s;
                    let full_need = measure_hud_telemetry_span(
                        &cr,
                        &parts,
                        &mono_font,
                        sep_gap + 6.0 * s,
                        dot_gap,
                        item_gap,
                    );
                    let active_parts = if full_need <= avail {
                        &parts
                    } else {
                        &compact_parts
                    };

                    cr.save()?;
                    cr.rectangle(0.0, top_edge, bw, avail);
                    cr.clip();

                    // Leading status dot right above the Exalted Orb / buttons!
                    let dot_col = if xp_ok { pal.good } else { pal.bad };
                    let dot_halo = if xp_ok { pal.good_soft } else { pal.bad_soft };
                    draw_status_dot(
                        &cr,
                        mid_x,
                        ly - 4.5,
                        2.8 * s.min(1.25),
                        dot_col,
                        Some(dot_halo),
                    )?;
                    let mut cursor_y = ly - dot_gap;
                    for (i, (txt, col)) in active_parts.iter().enumerate() {
                        if i > 0 {
                            cursor_y -= 3.0 * s;
                            if cursor_y - sep_gap - 18.0 <= top_edge {
                                break;
                            }
                            let sep = pangocairo::functions::create_layout(&cr);
                            sep.set_font_description(Some(&cached_font_desc(&title_font)));
                            sep.set_text("·");
                            let (stw, sth) = sep.pixel_size();
                            cr.save()?;
                            cr.translate(mid_x, cursor_y - sep_gap / 2.0);
                            cr.rotate(-std::f64::consts::FRAC_PI_2);
                            cr.move_to(-(stw as f64) / 2.0, -(sth as f64) / 2.0);
                            cr.set_source_rgba(pal.ink_4.0, pal.ink_4.1, pal.ink_4.2, 1.0);
                            pangocairo::functions::show_layout(&cr, &sep);
                            cr.restore()?;
                            cursor_y -= sep_gap + 3.0 * s;
                        }
                        let rem = (cursor_y - top_edge).max(0.0);
                        if rem < 18.0 {
                            break;
                        }
                        let lay_s = pangocairo::functions::create_layout(&cr);
                        lay_s.set_font_description(Some(&cached_font_desc(&mono_font)));
                        lay_s.set_width((rem * pango::SCALE as f64) as i32);
                        lay_s.set_ellipsize(pango::EllipsizeMode::End);
                        lay_s.set_height(-1);
                        lay_s.set_text(txt);
                        let (tw, th) = lay_s.pixel_size();
                        let twf = tw as f64;
                        let thf = th as f64;
                        cr.save()?;
                        cr.translate(mid_x, cursor_y - twf / 2.0);
                        cr.rotate(-std::f64::consts::FRAC_PI_2);
                        cr.move_to(-twf / 2.0, -thf / 2.0);
                        cr.set_source_rgba(col.0, col.1, col.2, 1.0);
                        pangocairo::functions::show_layout(&cr, &lay_s);
                        cr.restore()?;
                        cursor_y -= twf + item_gap;
                    }
                    cr.restore()?;
                }
            }

            draw_hud_resize_grip(&cr, hover, &pal, bw, bh)?;
        } else {
            // ── HORIZONTAL TOP BAR (symmetric 90° mirror of Vertical!) ──
            let grip_w = (20.0 * s).clamp(16.0, 26.0);
            let btn_h = (bh - pad_cross * 2.0).max(16.0);
            let btn_y = (bh - btn_h) / 2.0;

            if state.widgets.floating_tab_enabled {
                hitboxes.push(HitBox {
                    x: grip_w,
                    y: 0.0,
                    w: (bw - grip_w - 10.0).max(1.0),
                    h: bh,
                    action: UiAction::OpenFromFloatingTab(None),
                });
            }

            // Left 6-dot drag grip (2 cols × 3 rows, centered cleanly inside `bh`)
            let grip_hov = hover
                .is_some_and(|(mx, my)| (0.0..=grip_w).contains(&mx) && (0.0..=bh).contains(&my));
            let grip_c = if grip_hov { pal.accent_strong } else { pal.ink_4 };
            cr.set_source_rgba(grip_c.0, grip_c.1, grip_c.2, if grip_hov { 0.98 } else { 0.74 });
            let mid_y = bh / 2.0;
            for dx in [7.0f64, 11.5] {
                for dy in [-4.5f64, 0.0, 4.5] {
                    cr.new_sub_path();
                    cr.arc(dx, mid_y + dy, 1.1, 0.0, std::f64::consts::TAU);
                    cr.fill()?;
                }
            }

            // Right-side controls (strictly bounded right of `grip_w + 4.0`, leaving 12px clean resize rim!)
            let mut right_edge = (bw - 12.0).max(grip_w);
            let right_min = grip_w + 4.0;

            // 1) Slide-up Hide chevron (`▴`)
            if btns.show_hide_btn {
                let hide_w = (22.0 * s).clamp(18.0, 32.0);
                if right_edge - hide_w >= right_min {
                    right_edge -= hide_w;
                    draw_hud_chevron_button(
                        &cr,
                        &mut hitboxes,
                        hover,
                        &pal,
                        right_edge,
                        btn_y,
                        hide_w,
                        btn_h,
                        inner_r,
                        false,
                        UiAction::ToggleHideFloatingBar,
                    )?;
                    right_edge -= gap;
                }
            }

            // 2) Optional Update-Ready Refresh icon (`↻`)
            let mut hud_refresh_hovered = false;
            if matches!(state.update_status, UpdateCheckStatus::ReadyToRestart(_)) {
                let ref_w = (22.0 * s).clamp(18.0, 30.0);
                if right_edge - ref_w >= right_min {
                    right_edge -= ref_w;
                    hud_refresh_hovered = draw_refresh_icon_button(
                        &cr,
                        &mut hitboxes,
                        hover,
                        right_edge,
                        btn_y,
                        ref_w,
                        btn_h,
                        &pal,
                    )?;
                    right_edge -= gap;
                }
            }

            // 3) Optional `Menu` button
            if show_menu {
                let menu_w = (46.0 * s).clamp(36.0, 72.0);
                if right_edge - menu_w >= right_min {
                    right_edge -= menu_w;
                    draw_hud_bar_button(
                        &cr,
                        &mut hitboxes,
                        hover,
                        right_edge,
                        btn_y,
                        menu_w,
                        btn_h,
                        inner_r,
                        "Menu",
                        &btn_font,
                        ButtonTone::Neutral,
                        false,
                        UiAction::OpenFromFloatingTab(None),
                    );
                    right_edge -= gap;
                }
            }

            // 4) Expandable HUD collapse toggle ONLY when Notes/Rewards pinned
            if has_expandable {
                let hud_btn_w = (50.0 * s).clamp(42.0, 78.0);
                if right_edge - hud_btn_w >= right_min {
                    right_edge -= hud_btn_w;
                    let hud_lbl = if collapsed { "HUD ▾" } else { "HUD ▴" };
                    draw_hud_bar_button(
                        &cr,
                        &mut hitboxes,
                        hover,
                        right_edge,
                        btn_y,
                        hud_btn_w,
                        btn_h,
                        inner_r,
                        hud_lbl,
                        &btn_font,
                        if collapsed { ButtonTone::AccentSoft } else { ButtonTone::Neutral },
                        false,
                        UiAction::ToggleCollapsePinnedHud,
                    );
                    right_edge -= gap;
                }
            }

            // 5) Inline Horizontal Transparency Slider (`◐ ---●--`)
            if btns.show_opacity_slider {
                let slider_w = (64.0 * s).clamp(50.0, 96.0);
                if right_edge - slider_w >= grip_w + 18.0 {
                    right_edge -= slider_w;
                    draw_hud_opacity_slider(
                        &cr,
                        &mut hitboxes,
                        hover,
                        &pal,
                        right_edge,
                        0.0,
                        slider_w,
                        bh,
                        eff_opacity,
                        false,
                    )?;
                    right_edge -= gap + 2.0;
                }
            }

            // Left-to-right flow clipped cleanly before `right_edge`
            let mut lx = grip_w;
            if btns.show_brand {
                let ico_sz = (18.0 * s).clamp(14.0, btn_h.max(14.0));
                if lx + ico_sz <= right_edge {
                    draw_brand_mark(&cr, lx, (bh - ico_sz) / 2.0, ico_sz, &pal)?;
                    lx += ico_sz + 5.0 * s;
                }
            }

            if hud_refresh_hovered {
                let avail = right_edge - lx;
                if avail >= 24.0 {
                    draw_text_single_line(
                        &cr,
                        lx,
                        (bh - 13.0 * s) / 2.0,
                        avail,
                        "Restart to apply update",
                        &title_font,
                        pal.good,
                    );
                }
            } else {
                // Optional Divine rate pill
                if btns.show_league_rate && lx + 52.0 <= right_edge {
                    let rate_txt = div_rate_label.as_deref().unwrap_or("1D = --");
                    let rw = (80.0 * s).min(right_edge - lx).max(46.0);
                    rounded_rect(&cr, lx, btn_y, rw, btn_h, inner_r);
                    cr.set_source_rgba(pal.warn_soft.0, pal.warn_soft.1, pal.warn_soft.2, 0.94);
                    cr.fill_preserve()?;
                    cr.set_source_rgba(pal.warn_line.0, pal.warn_line.1, pal.warn_line.2, 0.78);
                    cr.set_line_width(0.85);
                    cr.stroke()?;
                    let lay_r = pangocairo::functions::create_layout(&cr);
                    lay_r.set_font_description(Some(&cached_font_desc(&hud_scaled_font(
                        "JetBrains Mono Bold",
                        7.4,
                        s,
                    ))));
                    lay_r.set_width(((rw - 8.0).max(20.0) * pango::SCALE as f64) as i32);
                    lay_r.set_ellipsize(pango::EllipsizeMode::End);
                    lay_r.set_height(-1);
                    lay_r.set_text(rate_txt);
                    let (tw, th) = lay_r.pixel_size();
                    cr.move_to(lx + (rw - tw as f64) / 2.0, btn_y + (btn_h - th as f64) / 2.0);
                    cr.set_source_rgba(pal.warn.0, pal.warn.1, pal.warn.2, 1.0);
                    pangocairo::functions::show_layout(&cr, &lay_r);
                    lx += rw + gap;
                }

                // Enabled Quick-Launch Buttons (`Price`, `Info`, `Market`, `Runs`, `Notes`, `Settings`)
                for (full_lbl, _, tab) in &quick_btns {
                    let qbw = ((full_lbl.len() as f64 * 6.8 + 16.0).max(42.0) * s).round();
                    if lx + qbw > right_edge {
                        break;
                    }
                    draw_hud_bar_button(
                        &cr,
                        &mut hitboxes,
                        hover,
                        lx,
                        btn_y,
                        qbw,
                        btn_h,
                        inner_r,
                        full_lbl,
                        &btn_font,
                        ButtonTone::Neutral,
                        false,
                        UiAction::OpenFromFloatingTab(Some(*tab)),
                    );
                    lx += qbw + gap;
                }

                // Compact title OR Live XP / Runs stats (true single-line ellipsized, NEVER wrapping!)
                if parts.is_empty() && quick_btns.is_empty() && !btns.show_league_rate {
                    if right_edge - lx >= 36.0 {
                        draw_text_single_line(
                            &cr,
                            lx + 2.0,
                            (bh - 14.0 * s) / 2.0,
                            (right_edge - lx - 2.0).max(36.0),
                            "Exalted-UI",
                            &title_font,
                            pal.ink,
                        );
                    }
                } else if !parts.is_empty() && right_edge - lx >= 36.0 {
                    let dot_gap = 11.0 * s.min(1.25);
                    let sep_gap = 10.0 * s;
                    let item_gap = 6.0 * s;
                    let total_avail = (right_edge - lx).max(20.0);
                    let full_need = measure_hud_telemetry_span(
                        &cr,
                        &parts,
                        &mono_font,
                        sep_gap,
                        dot_gap,
                        item_gap,
                    );
                    let active_parts = if full_need <= total_avail {
                        &parts
                    } else {
                        &compact_parts
                    };

                    cr.save()?;
                    cr.rectangle(lx, 0.0, total_avail, bh);
                    cr.clip();

                    let dot_col = if xp_ok { pal.good } else { pal.bad };
                    let dot_halo = if xp_ok { pal.good_soft } else { pal.bad_soft };
                    draw_status_dot(&cr, lx + 4.0, bh / 2.0, 2.8 * s.min(1.25), dot_col, Some(dot_halo))?;
                    let mut tx = lx + dot_gap;
                    for (i, (txt, col)) in active_parts.iter().enumerate() {
                        if i > 0 {
                            if right_edge - tx < sep_gap + 18.0 {
                                break;
                            }
                            let sep = pangocairo::functions::create_layout(&cr);
                            sep.set_font_description(Some(&cached_font_desc(&title_font)));
                            sep.set_text("·");
                            let (_, sth) = sep.pixel_size();
                            cr.move_to(tx, ((bh - sth as f64) / 2.0).max(1.0));
                            cr.set_source_rgba(pal.ink_4.0, pal.ink_4.1, pal.ink_4.2, 1.0);
                            pangocairo::functions::show_layout(&cr, &sep);
                            tx += sep_gap;
                        }
                        let rem = right_edge - tx;
                        if rem < 18.0 {
                            break;
                        }
                        let lay_s = pangocairo::functions::create_layout(&cr);
                        lay_s.set_font_description(Some(&cached_font_desc(&mono_font)));
                        lay_s.set_width((rem * pango::SCALE as f64) as i32);
                        lay_s.set_ellipsize(pango::EllipsizeMode::End);
                        lay_s.set_height(-1);
                        lay_s.set_text(txt);
                        let (tw, th) = lay_s.pixel_size();
                        cr.move_to(tx, ((bh - th as f64) / 2.0).max(1.0));
                        cr.set_source_rgba(col.0, col.1, col.2, 1.0);
                        pangocairo::functions::show_layout(&cr, &lay_s);
                        tx += tw as f64 + item_gap;
                    }
                    cr.restore()?;
                }
            }

            draw_hud_resize_grip(&cr, hover, &pal, bw, bh)?;
        }

        cr.restore()?;
    }

    if preview_bar_only {
        return Ok(hitboxes);
    }

    // ── PINNED NOTES & CAMPAIGN REWARDS CARDS (below in Horizontal, to the right in Vertical!) ──
    let panel_x = if vertical && lay.bar_w > 0 {
        lay.bar_w as f64 + 6.0
    } else {
        0.0
    };
    let panel_avail_w = (width as f64 - panel_x).max(160.0);
    let mut y = if vertical {
        0.0
    } else if lay.bar_h > 0 {
        lay.bar_h as f64 + 6.0
    } else {
        0.0
    };

    if show_notes {
        let a_n = (eff_opacity * 0.94).clamp(0.18, 0.96);
        let bd_n = (eff_opacity * 0.95).clamp(0.28, 0.95);
        let nw = if vertical {
            panel_avail_w.min(480.0)
        } else {
            panel_avail_w
        };
        rounded_rect(&cr, panel_x + 1.0, y + 1.0, nw - 2.0, notes_h as f64 - 2.0, 3.0);
        cr.set_source_rgba(pal.surface.0, pal.surface.1, pal.surface.2, a_n);
        cr.fill_preserve()?;
        cr.set_source_rgba(pal.line.0, pal.line.1, pal.line.2, bd_n);
        cr.set_line_width(1.0);
        cr.stroke()?;
        let mut ny = y + 7.0;
        for line in note_lines {
            draw_text_exact(
                &cr,
                panel_x + 12.0,
                ny,
                line,
                "Cantarell 9",
                pal.ink,
                (nw - 24.0) as i32,
            );
            ny += 17.0;
        }
        y += notes_h as f64 + 6.0;
    }

    // Pinned Cheat Sheet HUD Card (hidden when collapsed; 100% click-through when expanded!)
    let (sheet_w, sheet_h) = if collapsed {
        (0, 0)
    } else {
        measure_pinned_sheet_dims(state)
    };
    if sheet_h > 0 {
        let sx = if vertical {
            panel_x
        } else {
            panel_x + ((panel_avail_w - sheet_w as f64) / 2.0).max(0.0)
        };
        let sw = (sheet_w as f64).min(panel_avail_w);
        let sh = sheet_h as f64;
        let a_s = (eff_opacity * 0.95).clamp(0.18, 0.97);
        let bd_s = (eff_opacity * 0.95).clamp(0.28, 0.95);
        rounded_rect(&cr, sx + 1.0, y + 1.0, sw - 2.0, sh - 2.0, 3.0);
        cr.set_source_rgba(pal.bg.0, pal.bg.1, pal.bg.2, a_s);
        cr.fill_preserve()?;
        cr.set_source_rgba(pal.line_2.0, pal.line_2.1, pal.line_2.2, bd_s);
        cr.set_line_width(1.0);
        cr.stroke()?;
        draw_section_header(&cr, sx + 1.0, y + 1.0, sw - 2.0, 23.0, &pal)?;

        if let Some(sheet) = state.sheets.get(state.active_sheet_idx) {
            if let Some(ref path) = sheet.path {
                draw_text_exact(
                    &cr,
                    sx + 10.0,
                    y + 5.0,
                    &format!("▾ GUIDE: {}", sheet.name),
                    "Cantarell Bold 7.8",
                    if pal.is_dark() { pal.warn } else { pal.ink_2 },
                    (sw - 20.0) as i32,
                );
                if let Ok(mut f) = File::open(path) {
                    if let Ok(png) = ImageSurface::create_from_png(&mut f) {
                        let pw = png.width() as f64;
                        let ph = png.height() as f64;
                        if pw > 0.0 && ph > 0.0 {
                            let avail_w = sw - 16.0;
                            let avail_h = sh - 32.0;
                            let scale = (avail_w / pw).min(avail_h / ph).min(1.0);
                            let dx = sx + (sw - pw * scale) / 2.0;
                            let dy = y + 26.0 + (avail_h - ph * scale) / 2.0;
                            cr.save()?;
                            cr.translate(dx, dy);
                            cr.scale(scale, scale);
                            cr.set_source_surface(&png, 0.0, 0.0)?;
                            cr.source().set_filter(cairo::Filter::Best);
                            cr.paint()?;
                            cr.restore()?;
                        }
                    }
                }
            } else {
                // Built-in live-themed PoE2 Act Rewards compact HUD card!
                let act_filter = state.widgets.sheet_act_filter;
                if act_filter == 0 {
                    draw_text_exact(
                        &cr,
                        sx + 10.0,
                        y + 5.0,
                        "▾ POE2 CAMPAIGN REWARDS (+24 PASSIVES · +100 SPIRIT · /passives)",
                        "Cantarell Bold 7.8",
                        if pal.is_dark() { pal.warn } else { pal.ink_2 },
                        (sw - 20.0) as i32,
                    );
                    let mut ry = y + 29.0;
                    for sec in POE2_ACT_REWARDS {
                        draw_text_exact(
                            &cr,
                            sx + 10.0,
                            ry,
                            sec.short_tab,
                            "Cantarell Bold 8.2",
                            pal.warn,
                            72,
                        );
                        draw_text_exact(
                            &cr,
                            sx + 84.0,
                            ry,
                            sec.summary,
                            "Cantarell 8.2",
                            pal.ink,
                            (sw - 96.0) as i32,
                        );
                        ry += 22.0;
                    }
                } else if let Some(sec) = POE2_ACT_REWARDS.iter().find(|s| s.id == act_filter) {
                    draw_text_exact(
                        &cr,
                        sx + 10.0,
                        y + 5.0,
                        &format!("▾ {}", sec.title),
                        "Cantarell Bold 7.8",
                        if pal.is_dark() { pal.warn } else { pal.ink_2 },
                        (sw - 20.0) as i32,
                    );
                    draw_text_exact(
                        &cr,
                        sx + 10.0,
                        y + 27.0,
                        sec.summary,
                        "JetBrains Mono 7.4",
                        pal.ink_3,
                        (sw - 20.0) as i32,
                    );
                    let mut ry = y + 45.0;
                    for e in sec.entries {
                        draw_text_single_line(
                            &cr,
                            sx + 10.0,
                            ry,
                            136.0,
                            e.zone,
                            "Cantarell Bold 8.0",
                            pal.ink,
                        );
                        draw_text_single_line(
                            &cr,
                            sx + 150.0,
                            ry,
                            194.0,
                            e.objective,
                            "Cantarell 7.9",
                            pal.ink_2,
                        );
                        draw_text_single_line(
                            &cr,
                            sx + 348.0,
                            ry,
                            (sw - 358.0).max(160.0),
                            e.reward,
                            "Cantarell Bold 7.9",
                            if e.is_choice { pal.accent_strong } else { pal.good },
                        );
                        ry += 20.0;
                    }
                }
            }
        }
    }

    Ok(hitboxes)
}

/// Full interactive Exalted-UI native Rust Dashboard in clean modern Dark & Light theme.
#[cfg(test)]
fn render_interactive_dashboard(
    state: &DashboardState,
    opacity: f64,
) -> Result<(ImageSurface, Vec<HitBox>)> {
    let mut surface = ImageSurface::create(Format::ARgb32, 760, 560)?;
    let hbs = render_interactive_dashboard_into(&mut surface, state, opacity)?;
    Ok((surface, hbs))
}

fn render_interactive_dashboard_into(
    surface: &mut ImageSurface,
    state: &DashboardState,
    opacity: f64,
) -> Result<Vec<HitBox>> {
    let pal = ThemePalette::for_dark(state.widgets.dark_mode);
    ACTIVE_PALETTE.with(|p| p.set(pal));
    ACTIVE_ANIM_TICK.with(|t| t.set(state.loading_anim_tick));

    let width = surface.width();
    let height = surface.height();
    let cr = CairoCtx::new(&*surface)?;
    cr.set_operator(cairo::Operator::Clear);
    cr.paint()?;
    cr.set_operator(cairo::Operator::Over);

    let mut hitboxes: Vec<HitBox> = Vec::new();
    let alpha = opacity.clamp(0.84, 0.98);

    // Clean modern 12px rounded frame + crisp header bar band
    draw_window_frame(&cr, width, height, alpha, &pal, None, false)?;
    draw_header_band(&cr, width, 44.0, alpha, &pal)?;

    // Top-left Brand Emblem + Wordmark + League Status Pill
    draw_brand_mark(&cr, 13.0, 9.5, 25.0, &pal)?;
    draw_text_exact(&cr, 44.0, 13.0, "Exalted-UI", "Cantarell Bold 11.5", pal.ink, 120);

    let rate_text = match state.economy {
        Some(ref db) => format!(
            "{} · 1 Div = {:.0} ex / {:.0} c",
            db.league, db.divine_to_exalted, db.divine_to_chaos
        ),
        None => state.widgets.trade_league.clone(),
    };
    let staged_update_ver = match &state.update_status {
        UpdateCheckStatus::ReadyToRestart(s) => Some(s.tag_name.as_str()),
        _ => None,
    };
    let hide_w = 54.0;
    let hide_x = width as f64 - hide_w - 14.0;
    let tray_w = 46.0;
    let tray_x = hide_x - tray_w - 6.0;
    let refresh_w = 28.0;
    let refresh_x = tray_x - refresh_w - 6.0;
    let right_controls_x = if staged_update_ver.is_some() {
        refresh_x
    } else {
        tray_x
    };

    let pill_x = 136.0;
    let max_pill_w = (right_controls_x - pill_x - 12.0).max(160.0);
    let (rtw, _) = measure_text(&cr, &rate_text, "JetBrains Mono 8.0", max_pill_w as i32);
    let pill_w = (rtw as f64 + 36.0).clamp(120.0, max_pill_w);
    draw_card_surface(&cr, pill_x, 9.5, pill_w, 25.0, pal.bg, pal.line, 12.5)?;
    draw_status_dot(&cr, pill_x + 12.0, 22.0, 3.3, pal.good, Some(pal.good_soft))?;
    let rlay = pangocairo::functions::create_layout(&cr);
    rlay.set_font_description(Some(&cached_font_desc("JetBrains Mono 8.0")));
    rlay.set_width(((pill_w - 26.0).max(40.0) as i32) * pango::SCALE);
    rlay.set_ellipsize(pango::EllipsizeMode::End);
    rlay.set_text(&rate_text);
    cr.move_to(pill_x + 21.0, 15.5);
    cr.set_source_rgba(pal.ink_2.0, pal.ink_2.1, pal.ink_2.2, 1.0);
    pangocairo::functions::show_layout(&cr, &rlay);

    // Optional compact Refresh icon (`↻`) when a verified background update is ready to apply!
    let mut refresh_hovered = false;
    if staged_update_ver.is_some() {
        refresh_hovered = draw_refresh_icon_button(
            &cr,
            &mut hitboxes,
            state.hover_pos,
            refresh_x,
            8.5,
            refresh_w,
            27.0,
            &pal,
        )?;
    }

    // Compact `Tray` (minimize to system tray) + `Hide` buttons (`Exit` lives at bottom-right!)
    draw_toned_button(
        &cr,
        &mut hitboxes,
        state.hover_pos,
        tray_x,
        8.5,
        tray_w,
        27.0,
        "Tray",
        ButtonTone::Neutral,
        UiAction::MinimizeToTray,
    );
    draw_toned_button(
        &cr,
        &mut hitboxes,
        state.hover_pos,
        hide_x,
        8.5,
        hide_w,
        27.0,
        "Hide",
        ButtonTone::Neutral,
        UiAction::CloseInteractive,
    );

    // Modern Segmented Tab Navigation Track (exact segmented control design!)
    let track_x = 14.0;
    let track_y = 52.0;
    let track_w = width as f64 - 28.0;
    let track_h = 30.0;
    draw_segmented_track(&cr, track_x, track_y, track_w, track_h, 9.0, &pal)?;

    let inner_pad = 3.0;
    let tab_gap = 2.0;
    let avail_w = track_w - inner_pad * 2.0 - tab_gap * (DashboardTab::ALL.len() as f64 - 1.0);
    let natural_ws: Vec<f64> = DashboardTab::ALL
        .iter()
        .map(|&(_, label)| {
            let lay = pangocairo::functions::create_layout(&cr);
            lay.set_font_description(Some(&cached_font_desc("Cantarell Bold 8.8")));
            lay.set_text(label);
            lay.pixel_size().0 as f64
        })
        .collect();
    let natural_sum: f64 = natural_ws.iter().sum();
    let extra_per = ((avail_w - natural_sum) / DashboardTab::ALL.len() as f64).max(8.0);
    let mut tx = track_x + inner_pad;
    let ty = track_y + 2.5;
    let tab_h = track_h - 5.0;
    for (idx, &(tab, label)) in DashboardTab::ALL.iter().enumerate() {
        let tab_w = if idx + 1 == DashboardTab::ALL.len() {
            (track_x + track_w - inner_pad - tx).max(48.0)
        } else {
            (natural_ws[idx] + extra_per).floor()
        };
        let active = state.tab == tab;
        let is_hov = state
            .hover_pos
            .map(|(mx, my)| mx >= tx && mx <= tx + tab_w && my >= ty && my <= ty + tab_h)
            .unwrap_or(false);
        if active {
            draw_segmented_active(&cr, tx, ty, tab_w, tab_h, 7.0, &pal)?;
        } else if is_hov {
            rounded_rect(&cr, tx, ty, tab_w, tab_h, 7.0);
            cr.set_source_rgba(pal.hover.0, pal.hover.1, pal.hover.2, 0.72);
            cr.fill()?;
        }

        let lay = pangocairo::functions::create_layout(&cr);
        lay.set_font_description(Some(&cached_font_desc(if active {
            "Cantarell Bold 8.8"
        } else {
            "Cantarell 8.7"
        })));
        lay.set_text(label);
        let (tw, th) = lay.pixel_size();
        let col = if active || is_hov {
            pal.ink
        } else {
            pal.ink_2
        };
        let cx = tx + (tab_w - tw as f64) / 2.0;
        let cy = ty + (tab_h - th as f64) / 2.0;
        let tab_col = if active {
            if pal.is_dark() { pal.warn } else { pal.ink }
        } else {
            col
        };
        cr.move_to(cx, cy);
        cr.set_source_rgba(tab_col.0, tab_col.1, tab_col.2, 1.0);
        pangocairo::functions::show_layout(&cr, &lay);

        hitboxes.push(HitBox {
            x: tx,
            y: ty,
            w: tab_w,
            h: tab_h,
            action: UiAction::SelectTab(tab),
        });
        tx += tab_w + tab_gap;
    }

    let body_y = 90.0;
    let body_h = height as f64 - body_y - 30.0;
    let body_w = width as f64 - 28.0;

    match state.tab {
        DashboardTab::PriceCheck => {
            render_tab_price_check(&cr, &mut hitboxes, state, 14.0, body_y, body_w, body_h)?;
        }
        DashboardTab::ItemInfo => {
            render_tab_item_info(&cr, &mut hitboxes, state, 14.0, body_y, body_w, body_h)?;
        }
        DashboardTab::ItemSearch => {
            render_tab_item_search(&cr, &mut hitboxes, state, 14.0, body_y, body_w, body_h)?;
        }
        DashboardTab::StashHelper => {
            render_tab_stash_helper(&cr, &mut hitboxes, state, 14.0, body_y, body_w, body_h)?;
        }
        DashboardTab::XpAndTimer => {
            render_tab_xp_timer(&cr, &mut hitboxes, state, 14.0, body_y, body_w, body_h)?;
        }
        DashboardTab::CampaignNotes => {
            render_tab_campaign_notes(&cr, &mut hitboxes, state, 14.0, body_y, body_w, body_h)?;
        }
        DashboardTab::Settings => {
            render_tab_settings(&cr, &mut hitboxes, state, 14.0, body_y, body_w, body_h)?;
        }
    }

    // Clean minimal bottom status bar + bottom-right resize grip (Bug & Feature live in Settings!)
    let hovering_stash = state.hover_pos.is_some_and(|(mx, my)| {
        hitboxes.iter().rev().any(|h| {
            mx >= h.x
                && mx <= h.x + h.w
                && my >= h.y
                && my <= h.y + h.h
                && matches!(h.action, UiAction::StashSearch(_))
        })
    });
    let hovering_tray = state.hover_pos.is_some_and(|(mx, my)| {
        hitboxes.iter().rev().any(|h| {
            mx >= h.x
                && mx <= h.x + h.w
                && my >= h.y
                && my <= h.y + h.h
                && matches!(h.action, UiAction::MinimizeToTray)
        })
    });
    let default_foot = format!(
        "{} Price · {} Info · {} Market · T Theme · Drag corner to resize",
        state.widgets.hotkeys.price_check.display_label(),
        state.widgets.hotkeys.item_info.display_label(),
        state.widgets.hotkeys.market_search.display_label(),
    );
    let icons_slow_secs = if !state.icon_pending.is_empty() {
        state
            .icons_loading_started_at
            .map(|t| t.elapsed().as_secs())
            .filter(|&s| s >= 4)
    } else {
        None
    };
    let slow_icons_msg = icons_slow_secs.map(|s| {
        format!(
            "Loading item artwork is taking longer than usual ({s}s) — still fetching in background..."
        )
    });
    let foot = if refresh_hovered {
        "Restart to apply update"
    } else if hovering_tray {
        "Minimize Exalted-UI to the system tray (hides taskbar entry until restored)"
    } else if hovering_stash {
        "Requires Stash open in Path of Exile 2 — focuses Stash filter (Ctrl+F) and highlights matching items"
    } else if let Some(ref slow_msg) = slow_icons_msg {
        slow_msg.as_str()
    } else {
        state
            .status_banner
            .as_deref()
            .unwrap_or(&default_foot)
    };
    let exit_w = 46.0;
    let exit_x = width as f64 - exit_w - 24.0;
    let exit_y = height as f64 - 24.0;
    draw_text_single_line(
        &cr,
        16.0,
        height as f64 - 21.5,
        (exit_x - 26.0).max(160.0),
        foot,
        if refresh_hovered || hovering_stash || slow_icons_msg.is_some() {
            "Cantarell Bold 8.3"
        } else {
            "Cantarell 8.3"
        },
        if refresh_hovered {
            pal.good
        } else if hovering_stash || slow_icons_msg.is_some() {
            pal.warn
        } else {
            pal.ink_3
        },
    );
    draw_toned_button(
        &cr,
        &mut hitboxes,
        state.hover_pos,
        exit_x,
        exit_y,
        exit_w,
        20.0,
        "Exit",
        ButtonTone::BadSoft,
        UiAction::ExitApp,
    );

    // Crisp bottom-right diagonal resize grip (brightens on hover; double-click resets 760x560)
    let grip_hov = state
        .hover_pos
        .is_some_and(|(mx, my)| mx >= width as f64 - 22.0 && my >= height as f64 - 22.0);
    let grip_col = if grip_hov { pal.accent_strong } else { pal.line_hover };
    cr.set_source_rgba(grip_col.0, grip_col.1, grip_col.2, if grip_hov { 0.98 } else { 0.72 });
    cr.set_line_width(1.2);
    for step in [5.0f64, 9.5, 14.0] {
        cr.move_to(width as f64 - step, height as f64 - 3.0);
        cr.line_to(width as f64 - 3.0, height as f64 - step);
    }
    cr.stroke()?;

    // Floating hover tooltip right below the Refresh update icon (rendered last so it sits cleanly on top!)
    if refresh_hovered {
        if let Some(tag) = staged_update_ver {
            let tip_txt = format!("Restart to apply update ({tag})");
            let tlay = pangocairo::functions::create_layout(&cr);
            tlay.set_font_description(Some(&cached_font_desc("Cantarell Bold 8.2")));
            tlay.set_text(&tip_txt);
            let (tw, th) = tlay.pixel_size();
            let tip_w = (tw as f64 + 18.0).max(146.0);
            let tip_h = 24.0;
            let tip_x = (refresh_x + refresh_w - tip_w).clamp(14.0, width as f64 - tip_w - 14.0);
            let tip_y = 40.0;
            rounded_rect(&cr, tip_x + 1.5, tip_y + 2.0, tip_w, tip_h, 4.0);
            cr.set_source_rgba(0.0, 0.0, 0.0, if pal.is_dark() { 0.55 } else { 0.16 });
            cr.fill()?;
            let tip_bg = if pal.is_dark() { pal.surface_2 } else { pal.surface };
            draw_card_surface(&cr, tip_x, tip_y, tip_w, tip_h, tip_bg, pal.good, 4.0)?;
            cr.move_to(
                tip_x + (tip_w - tw as f64) / 2.0,
                tip_y + (tip_h - th as f64) / 2.0,
            );
            cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, 1.0);
            pangocairo::functions::show_layout(&cr, &tlay);
        }
    }

    // In-app Changelog popup modal (opened from Settings → About → Changelog)
    if state.changelog_open {
        render_changelog_popup(&cr, &mut hitboxes, state, width as f64, height as f64, &pal)?;
    }

    Ok(hitboxes)
}

/// Crisp vector circular refresh icon button (`↻`) for restarting to apply a background-staged update.
#[allow(clippy::too_many_arguments)]
fn draw_refresh_icon_button(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    hover_pos: Option<(f64, f64)>,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    pal: &ThemePalette,
) -> Result<bool> {
    let hov = hover_pos.is_some_and(|(mx, my)| mx >= x && mx <= x + w && my >= y && my <= y + h);
    let (bg, bd, fg) = if pal.is_dark() {
        (
            if hov {
                (0.11, 0.36, 0.24)
            } else {
                (0.075, 0.24, 0.165)
            },
            if hov { pal.good } else { pal.good_line },
            pal.good,
        )
    } else {
        (
            if hov {
                (0.075, 0.43, 0.27)
            } else {
                (0.086, 0.48, 0.31)
            },
            pal.good,
            pal.cta_ink,
        )
    };
    draw_card_surface(cr, x, y, w, h, bg, bd, 3.0)?;

    let cx = x + w / 2.0;
    let cy = y + h / 2.0;
    let r = (w.min(h) * 0.27).clamp(4.4, 6.0);
    let start_a = 0.72; // bottom-right (~41 deg)
    let end_a = start_a + std::f64::consts::TAU * 0.78; // clockwise sweep to top-right
    cr.save()?;
    cr.set_source_rgba(fg.0, fg.1, fg.2, 1.0);
    cr.set_line_width(if w >= 26.0 { 1.75 } else { 1.5 });
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    cr.new_sub_path();
    cr.arc(cx, cy, r, start_a, end_a);
    cr.stroke()?;

    // Exact tangential arrowhead at `end_a` pointing clockwise
    let ex = cx + r * end_a.cos();
    let ey = cy + r * end_a.sin();
    let tx = -end_a.sin();
    let ty = end_a.cos();
    let nx = -end_a.cos();
    let ny = -end_a.sin();
    let wing = if w >= 26.0 { 3.3 } else { 2.7 };
    cr.move_to(ex - wing * tx - 1.2 * nx, ey - wing * ty - 1.2 * ny);
    cr.line_to(ex, ey);
    cr.line_to(ex - 0.9 * tx + wing * nx, ey - 0.9 * ty + wing * ny);
    cr.stroke()?;
    cr.restore()?;

    hitboxes.push(HitBox {
        x,
        y,
        w,
        h,
        action: UiAction::RestartToApplyUpdate,
    });
    Ok(hov)
}

fn rarity_accent_color(item: &ParsedPoe2Item) -> (f64, f64, f64) {
    match item.rarity.to_lowercase().as_str() {
        "unique" => (0.94, 0.52, 0.24),
        "rare" => (0.98, 0.88, 0.46),
        "magic" => (0.48, 0.74, 1.0),
        _ => match item.category {
            ItemCategory::Currency | ItemCategory::SkillGem => (0.36, 0.90, 0.72),
            _ => (0.92, 0.90, 0.85),
        },
    }
}

/// Full-width calm shortcut guide row shown above Price Check and Info history views.
#[allow(clippy::too_many_arguments)]
fn draw_shortcut_banner_row(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    key_label: &str,
    prompt_text: &str,
    controller_hint: &str,
    pal: &ThemePalette,
) -> Result<()> {
    draw_card_surface(cr, x, y, w, h, pal.accent_soft, pal.accent_line, 3.0)?;

    // Left keycap badge showing the user's actual bound shortcut
    let klay = pangocairo::functions::create_layout(cr);
    klay.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 8.4")));
    klay.set_text(key_label);
    let (kw, kh) = klay.pixel_size();
    let badge_w = (kw as f64 + 18.0).clamp(58.0, 128.0);
    let badge_h = 22.0;
    let bx = x + 10.0;
    let by = y + (h - badge_h) / 2.0;
    let badge_bg = if pal.is_dark() { pal.bg } else { pal.surface };
    let badge_ink = if pal.is_dark() { pal.warn } else { pal.accent_strong };
    draw_card_surface(cr, bx, by, badge_w, badge_h, badge_bg, pal.accent_line, 3.0)?;
    cr.move_to(bx + (badge_w - kw as f64) / 2.0, by + (badge_h - kh as f64) / 2.0);
    cr.set_source_rgba(badge_ink.0, badge_ink.1, badge_ink.2, 1.0);
    pangocairo::functions::show_layout(cr, &klay);

    // Right subtle controller hint
    let clay = pangocairo::functions::create_layout(cr);
    clay.set_font_description(Some(&cached_font_desc("JetBrains Mono 7.6")));
    clay.set_text(controller_hint);
    let (cw_px, ch_px) = clay.pixel_size();
    let cx = x + w - 12.0 - cw_px as f64;
    cr.move_to(cx, y + (h - ch_px as f64) / 2.0);
    cr.set_source_rgba(pal.ink_3.0, pal.ink_3.1, pal.ink_3.2, 1.0);
    pangocairo::functions::show_layout(cr, &clay);

    // Clear instruction copy in the middle
    let tx = bx + badge_w + 12.0;
    let tw = (cx - tx - 12.0).max(120.0);
    draw_text_single_line(
        cr,
        tx,
        y + (h - 14.0) / 2.0,
        tw,
        prompt_text,
        "Cantarell Bold 8.8",
        pal.ink,
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn render_item_history_card(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    title: &str,
    empty_hint: &str,
    entries: &[ItemHistoryEntry],
    scroll: usize,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    is_price: bool,
) -> Result<()> {
    let pal = active_palette();
    let pad = 16.0;
    let cw = w - pad * 2.0;

    draw_card_surface(cr, x, y, w, h, pal.surface, pal.line, 3.0)?;
    draw_text_exact(cr, x + pad, y + 12.0, title, "Cantarell Bold 9.4", pal.ink, 300);

    if !entries.is_empty() {
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + w - pad - 58.0,
            y + 9.0,
            58.0,
            22.0,
            "Clear",
            ButtonTone::BadSoft,
            if is_price {
                UiAction::ClearPriceHistory
            } else {
                UiAction::ClearInfoHistory
            },
        );
    }

    let list_top = if empty_hint.trim().is_empty() {
        draw_divider(cr, x + pad, x + w - pad, y + 38.0, &pal)?;
        y + 46.0
    } else {
        draw_text_single_line(
            cr,
            x + pad,
            y + 33.0,
            cw,
            empty_hint,
            "Cantarell 8.2",
            pal.ink_3,
        );
        draw_divider(cr, x + pad, x + w - pad, y + 52.0, &pal)?;
        y + 60.0
    };

    if entries.is_empty() {
        draw_text_single_line(
            cr,
            x + pad,
            list_top + 10.0,
            cw,
            "No recent history yet — your checked items will appear here automatically.",
            "Cantarell 8.8",
            pal.ink_3,
        );
        return Ok(());
    }

    let mut ry = list_top;
    let row_h = 44.0;
    let skip_n = scroll.min(entries.len().saturating_sub(1));
    for (idx, entry) in entries.iter().enumerate().skip(skip_n) {
        if ry + row_h > y + h - 10.0 {
            break;
        }
        let del_w = 24.0;
        let click_w = cw - del_w - 6.0;
        let is_hov = state.hover_pos.is_some_and(|(mx, my)| {
            mx >= x + pad && mx <= x + pad + click_w && my >= ry && my <= ry + row_h - 4.0
        });
        let (_, _, rar_accent, rar_title) = pal.rarity_palette(&entry.rarity);
        let accent = if !is_price && entry.summary.contains("DEADLY") {
            pal.bad
        } else if !is_price && entry.summary.contains("CAUTION") {
            pal.warn
        } else if !is_price && entry.summary.contains("SAFE") {
            pal.good
        } else {
            rar_accent
        };
        let row_bg = if is_hov {
            pal.hover
        } else if pal.is_dark() {
            pal.bg
        } else {
            pal.surface_subtle
        };
        let row_bd = if is_hov { pal.line_hover } else { pal.line };
        draw_card_surface(cr, x + pad, ry, click_w, row_h - 4.0, row_bg, row_bd, 2.5)?;

        // Left rarity / danger accent bar
        cr.rectangle(x + pad + 1.0, ry + 1.5, 3.0, row_h - 7.0);
        cr.set_source_rgba(accent.0, accent.1, accent.2, 0.96);
        cr.fill()?;

        // Right timestamp + summary badge
        let tlay = pangocairo::functions::create_layout(cr);
        tlay.set_font_description(Some(&cached_font_desc("JetBrains Mono 7.6")));
        tlay.set_text(&entry.timestamp);
        let (ttw, _) = tlay.pixel_size();
        let ts_x = x + pad + click_w - 10.0 - ttw as f64;
        cr.move_to(ts_x, ry + 5.5);
        cr.set_source_rgba(pal.ink_3.0, pal.ink_3.1, pal.ink_3.2, 1.0);
        pangocairo::functions::show_layout(cr, &tlay);

        let sum_col = if entry.summary.contains("DEADLY") {
            pal.bad
        } else if entry.summary.contains("CAUTION") {
            pal.warn
        } else if entry.summary.contains("SAFE") || entry.summary.starts_with("Est ") {
            pal.good
        } else {
            pal.ink_2
        };
        let slay = pangocairo::functions::create_layout(cr);
        slay.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 7.8")));
        slay.set_text(&entry.summary);
        let (stw, _) = slay.pixel_size();
        cr.move_to(x + pad + click_w - 10.0 - stw as f64, ry + 21.5);
        cr.set_source_rgba(sum_col.0, sum_col.1, sum_col.2, 1.0);
        pangocairo::functions::show_layout(cr, &slay);

        let title_w = (ts_x - (x + pad + 12.0) - 10.0).max(120.0);
        draw_text_single_line(
            cr,
            x + pad + 12.0,
            ry + 4.5,
            title_w,
            &entry.title,
            "Cantarell Bold 8.9",
            rar_title,
        );
        let sub_w = ((x + pad + click_w - 16.0 - stw as f64) - (x + pad + 12.0)).max(90.0);
        draw_text_single_line(
            cr,
            x + pad + 12.0,
            ry + 21.5,
            sub_w,
            &format!("{} · {}", entry.rarity, entry.slot),
            "Cantarell 8.0",
            pal.ink_3,
        );

        hitboxes.push(HitBox {
            x: x + pad,
            y: ry,
            w: click_w,
            h: row_h - 4.0,
            action: if is_price {
                UiAction::OpenPriceHistoryItem(idx)
            } else {
                UiAction::OpenInfoHistoryItem(idx)
            },
        });
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + pad + click_w + 6.0,
            ry + 7.0,
            del_w,
            24.0,
            "×",
            ButtonTone::BadSoft,
            if is_price {
                UiAction::DeletePriceHistoryItem(idx)
            } else {
                UiAction::DeleteInfoHistoryItem(idx)
            },
        );
        ry += row_h;
    }

    Ok(())
}

fn render_tab_price_check(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let Some(ref pc) = state.price_check else {
        let pal = active_palette();
        let binding = &state.widgets.hotkeys.price_check;
        let key_lbl = binding.display_label();
        let prompt = if binding.is_unbound() {
            "Set a Price Check shortcut in Settings → General to check hovered items in Path of Exile 2"
                .to_string()
        } else {
            format!("To check an item's price, hover it in Path of Exile 2 and press {key_lbl}")
        };
        let banner_h = 38.0;
        draw_shortcut_banner_row(cr, x, y, w, banner_h, &key_lbl, &prompt, "LB + ↑", &pal)?;
        return render_item_history_card(
            cr,
            hitboxes,
            state,
            "Recent Price Checks",
            "",
            &state.widgets.price_history,
            state.price_history_scroll,
            x,
            y + banner_h + 8.0,
            w,
            (h - banner_h - 8.0).max(120.0),
            true,
        );
    };

    let rarity_col = rarity_accent_color(&pc.item);

    // Responsive Left column (filters + Rune/Q20 editor) & Right column (Sparkline + Estimate + Live Trade2)
    let left_w = (w * 0.47).clamp(335.0, 440.0);
    let right_x = x + left_w + 12.0;
    let right_w = w - left_w - 12.0;

    let pal = active_palette();
    // Clean modern Item Header Banner across top
    let banner_title_col = draw_item_banner(cr, x, y, w, 46.0, &pc.item.rarity, &pal)?;
    let _ = rarity_col;

    let t_lay = pangocairo::functions::create_layout(cr);
    t_lay.set_font_description(Some(&cached_font_desc("Cantarell Bold 11.2")));
    t_lay.set_width(((w - 286.0) as i32) * pango::SCALE);
    t_lay.set_ellipsize(pango::EllipsizeMode::End);
    t_lay.set_text(&pc.item.display_title());
    cr.move_to(x + 14.0, y + 5.0);
    cr.set_source_rgba(banner_title_col.0, banner_title_col.1, banner_title_col.2, 1.0);
    pangocairo::functions::show_layout(cr, &t_lay);

    let mut sub_parts = vec![format!(
        "{} · iLvl {} · Q{}%",
        pc.item.slot,
        pc.item.item_level.map(|v| v.to_string()).unwrap_or_else(|| "?".into()),
        pc.item.quality.unwrap_or(0)
    )];
    let eff_life = pc.item.effective_life();
    if eff_life > 0.0 {
        sub_parts.push(format!("Eff.Life {:.0}", eff_life));
    }
    let ele_res = pc.item.total_ele_res();
    if ele_res > 0.0 {
        sub_parts.push(format!("EleRes {:.0}%", ele_res));
    }
    if let Some(craft) = pc.item.craftable_badge() {
        sub_parts.push(craft);
    }
    let sub = sub_parts.join(" · ");
    draw_text(
        cr,
        x + 14.0,
        y + 26.0,
        &sub,
        "Cantarell 8.8",
        (0.72, 0.78, 0.86),
        (w - 284.0) as i32,
    );

    // Quick external links + optional `+ Drop` run logger + History return button on top right of header
    let has_hist = !state.widgets.price_history.is_empty();
    let has_active_run = state.runs.active.is_some();
    let link_w = 52.0;
    let link_gap = 4.0;
    let hist_w = if has_hist { 56.0 } else { 0.0 };
    let drop_w = if has_active_run { 56.0 } else { 0.0 };
    let total_links_w = 4.0 * link_w
        + 3.0 * link_gap
        + if has_hist { hist_w + link_gap } else { 0.0 }
        + if has_active_run { drop_w + link_gap } else { 0.0 };
    let mut lx = x + w - total_links_w - 10.0;
    if has_active_run {
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            lx,
            y + 11.0,
            drop_w,
            24.0,
            "+ Drop",
            ButtonTone::GoodSoft,
            UiAction::LogActivePriceCheckToRun,
        );
        lx += drop_w + link_gap;
    }
    if has_hist {
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            lx,
            y + 11.0,
            hist_w,
            24.0,
            "History",
            ButtonTone::AccentSoft,
            UiAction::ClearActivePriceCheck,
        );
        lx += hist_w + link_gap;
    }
    for (lbl, url) in [
        ("Wiki", poe2_wiki_url(&pc.item.name)),
        ("PoE2DB", poe2db_url(&pc.item)),
        ("CoE", craft_of_exile_url(&pc.raw_text)),
        ("Filter", filterblade_url(&pc.raw_text)),
    ] {
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            lx,
            y + 11.0,
            link_w,
            24.0,
            lbl,
            ButtonTone::Neutral,
            UiAction::OpenUrl(url),
        );
        lx += link_w + link_gap;
    }

    let cy = y + 56.0;
    let ch = h - 56.0;

    // ---- LEFT COLUMN: RUNE / Q20% SIMULATOR (WITH ITEM IMAGE + ON-DEMAND SLOTS) + STAT FILTERS ----
    let sim = pc.editor.simulate();
    let has_bonus_line = !sim.bonus_notes.is_empty();
    let editor_h = if pc.editor.is_weapon || pc.editor.is_armour {
        if pc.editor.slots_visible && pc.editor.sockets.len() > 2 {
            if has_bonus_line { 156.0 } else { 142.0 }
        } else if pc.editor.slots_visible {
            if has_bonus_line { 130.0 } else { 118.0 }
        } else {
            116.0
        }
    } else {
        0.0
    };
    let mut ly = cy;
    let mut sim_dropdown_anchor_y: Option<f64> = None;
    if editor_h > 0.0 {
        draw_panel(cr, x, ly, left_w, editor_h, (0.085, 0.11, 0.15), (0.34, 0.68, 0.88));
        draw_section_header(cr, x, ly, left_w, 26.0, &pal)?;
        draw_text_exact(
            cr,
            x + 10.0,
            ly + 6.5,
            "▾ AUGMENT & QUALITY SIMULATOR",
            "Cantarell Bold 8.2",
            if pal.is_dark() { pal.warn } else { pal.ink_2 },
            245,
        );
        draw_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + left_w - 76.0,
            ly + 3.0,
            66.0,
            20.0,
            if pc.editor.simulate_q20 { "✓ Q20%" } else { "Q20%" },
            if pc.editor.simulate_q20 { (0.14, 0.30, 0.20) } else { (0.13, 0.16, 0.22) },
            if pc.editor.simulate_q20 { (0.32, 0.94, 0.58) } else { (0.45, 0.52, 0.64) },
            UiAction::ToggleQ20,
        );

        // Right-side Item Image Showcase Box (aspect-ratio preserved, centered, NEVER cropped!)
        let img_w = 76.0;
        let img_h = (editor_h - 38.0).clamp(74.0, 114.0);
        let img_x = x + left_w - img_w - 10.0;
        let img_y = ly + 26.0 + ((editor_h - 26.0 - img_h) / 2.0).max(5.0);
        let icon_key = icon_cache_key(&pc.item);
        draw_simulator_item_image_box(
            cr,
            img_x,
            img_y,
            img_w,
            img_h,
            &pc.item,
            state.icon_surfaces.get(&icon_key),
            &pal,
        )?;

        // Left content area beside the item image box
        let sim_left_w = (img_x - (x + 10.0) - 8.0).max(160.0);
        let proj_str = if pc.editor.is_weapon {
            format!(
                "Q{}%: {:.1} DPS (P {:.0} · E {:.0})",
                sim.quality, sim.total_dps, sim.phys_dps, sim.ele_dps
            )
        } else {
            format!(
                "Q{}%: AR {:.0} · EV {:.0} · ES {:.0}",
                sim.quality, sim.armour, sim.evasion, sim.energy_shield
            )
        };
        draw_text_exact(
            cr,
            x + 10.0,
            ly + 32.0,
            &proj_str,
            "Cantarell Bold 9.2",
            pal.ink,
            sim_left_w as i32,
        );

        let mut slot_y = ly + 52.0;
        if has_bonus_line {
            let bonus_txt = sim.bonus_notes.join(" · ");
            draw_text_exact(
                cr,
                x + 10.0,
                ly + 49.0,
                &bonus_txt,
                "Cantarell 7.8",
                pal.warn,
                sim_left_w as i32,
            );
            slot_y = ly + 66.0;
        }

        if pc.editor.picking_slot_count {
            // Player clicked `+ Add Slots` -> choose 1, 2, or 3 slots cleanly!
            draw_text_exact(
                cr,
                x + 10.0,
                slot_y,
                "Choose rune slots:",
                "Cantarell Bold 8.0",
                pal.ink_2,
                sim_left_w as i32,
            );
            let py = slot_y + 18.0;
            let mut px = x + 10.0;
            for count in [1usize, 2, 3] {
                let lbl = if count == 1 {
                    "1 Slot".to_string()
                } else {
                    format!("{count} Slots")
                };
                draw_toned_button(
                    cr,
                    hitboxes,
                    state.hover_pos,
                    px,
                    py,
                    62.0,
                    24.0,
                    &lbl,
                    ButtonTone::AccentSoft,
                    UiAction::SetSlotCount(count),
                );
                px += 66.0;
            }
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                px,
                py,
                26.0,
                24.0,
                "×",
                ButtonTone::Neutral,
                UiAction::CancelSlotPicker,
            );
        } else if pc.editor.slots_visible {
            // Compact slot-count bar (`Slots: [1] [2] [3] [Hide]`) + clickable Rune/Core slots
            draw_text_exact(
                cr,
                x + 10.0,
                slot_y + 2.0,
                "Slots:",
                "Cantarell Bold 7.8",
                pal.ink_3,
                40,
            );
            let mut cx = x + 48.0;
            for count in [1usize, 2, 3] {
                let is_cur = pc.editor.sockets.len() == count;
                draw_toned_button(
                    cr,
                    hitboxes,
                    state.hover_pos,
                    cx,
                    slot_y,
                    24.0,
                    19.0,
                    &count.to_string(),
                    if is_cur { ButtonTone::Primary } else { ButtonTone::Neutral },
                    UiAction::SetSlotCount(count),
                );
                cx += 28.0;
            }
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                (x + 10.0 + sim_left_w - 44.0).max(cx + 4.0),
                slot_y,
                44.0,
                19.0,
                "Hide",
                ButtonTone::Neutral,
                UiAction::SetSlotCount(0),
            );

            let slot_bw = ((sim_left_w - 6.0) / 2.0).floor().max(96.0);
            let mut row_sy = slot_y + 24.0;
            for (i, aug) in pc.editor.sockets.iter().enumerate() {
                let col_idx = i % 2;
                if i > 0 && col_idx == 0 {
                    row_sy += 27.0;
                }
                let sx = x + 10.0 + col_idx as f64 * (slot_bw + 6.0);
                let is_open = state.slot_picker_idx == Some(i);
                let lbl = format!(
                    "S{}: {} {}",
                    i + 1,
                    aug.short_label(),
                    if is_open { "▴" } else { "▾" }
                );
                let tone = if is_open {
                    ButtonTone::Primary
                } else if *aug != AugmentKind::Empty {
                    ButtonTone::AccentSoft
                } else {
                    ButtonTone::Neutral
                };
                draw_toned_button(
                    cr,
                    hitboxes,
                    state.hover_pos,
                    sx,
                    row_sy,
                    slot_bw,
                    23.0,
                    &lbl,
                    tone,
                    UiAction::OpenSlotAugmentPicker(i),
                );
            }
        } else {
            // Default: slots hidden cleanly until the player opts to add them!
            draw_text_exact(
                cr,
                x + 10.0,
                slot_y + 1.0,
                "Rune slots hidden (optional)",
                "Cantarell 7.8",
                pal.ink_3,
                sim_left_w as i32,
            );
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                x + 10.0,
                slot_y + 19.0,
                118.0,
                24.0,
                "+ Add Slots",
                ButtonTone::AccentSoft,
                UiAction::OpenSlotPicker,
            );
        }

        sim_dropdown_anchor_y = Some(ly + editor_h + 4.0);
        ly += editor_h + 8.0;
    }

    // Stat Filters Box + `+ Add` Custom Stat Option + 1-Click Filter Presets (Smart / Strict / Base / Clear)
    let filt_h = (cy + ch - ly).max(160.0);
    draw_panel(cr, x, ly, left_w, filt_h, (0.08, 0.098, 0.135), (0.42, 0.48, 0.60));
    draw_section_header(cr, x, ly, left_w, 26.0, &pal)?;
    draw_text_exact(
        cr,
        x + 10.0,
        ly + 6.5,
        "▾ STAT FILTERS",
        "Cantarell Bold 8.0",
        if pal.is_dark() { pal.warn } else { pal.ink_2 },
        104,
    );

    // `+ Add` Custom Option button + 1-Click Preset pills on top-right of filter box!
    let mut px = x + left_w - 232.0;
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        px,
        ly + 4.0,
        48.0,
        19.0,
        if state.price_stat_picker_open { "× Add" } else { "+ Add" },
        if state.price_stat_picker_open {
            ButtonTone::Primary
        } else {
            ButtonTone::AccentSoft
        },
        UiAction::TogglePriceStatPicker,
    );
    px += 51.0;
    for (lbl, pw, preset) in [
        ("Smart", 44.0, FilterPreset::Smart),
        ("Strict", 42.0, FilterPreset::Strict),
        ("Base", 40.0, FilterPreset::BaseOnly),
        ("Clear", 40.0, FilterPreset::Clear),
    ] {
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            px,
            ly + 4.0,
            pw,
            19.0,
            lbl,
            ButtonTone::Neutral,
            UiAction::ApplyFilterPreset(preset),
        );
        px += pw + 3.0;
    }

    // Compact chip toggles row (iLvl, DPS/Sock, Corrupted, Instant Buyout)
    let mut bx = x + 10.0;
    let by = ly + 28.0;
    let has_mid = pc.min_dps.is_some() || pc.min_sockets.is_some();
    if let Some(ilvl) = pc.min_ilvl {
        let iw = if has_mid { 48.0 } else { 54.0 };
        draw_button(
            cr,
            hitboxes,
            state.hover_pos,
            bx,
            by,
            iw,
            21.0,
            &format!("{}i{ilvl}+", if pc.filter_ilvl { "✓" } else { "" }),
            if pc.filter_ilvl { (0.12, 0.26, 0.18) } else { (0.12, 0.14, 0.20) },
            if pc.filter_ilvl { (0.30, 0.90, 0.56) } else { (0.42, 0.48, 0.58) },
            UiAction::ToggleFilterIlvl,
        );
        bx += iw + 4.0;
    }
    if let Some(dps) = pc.min_dps {
        let dw = 66.0;
        draw_button(
            cr,
            hitboxes,
            state.hover_pos,
            bx,
            by,
            dw,
            21.0,
            &format!("{}DPS{dps:.0}+", if pc.filter_dps { "✓" } else { "" }),
            if pc.filter_dps { (0.12, 0.26, 0.18) } else { (0.12, 0.14, 0.20) },
            if pc.filter_dps { (0.30, 0.90, 0.56) } else { (0.42, 0.48, 0.58) },
            UiAction::ToggleFilterDps,
        );
        bx += dw + 4.0;
    } else if let Some(sk) = pc.min_sockets {
        let sw = 62.0;
        draw_button(
            cr,
            hitboxes,
            state.hover_pos,
            bx,
            by,
            sw,
            21.0,
            &format!("{}Sock {sk}+", if pc.filter_sockets { "✓" } else { "" }),
            if pc.filter_sockets { (0.12, 0.26, 0.18) } else { (0.12, 0.14, 0.20) },
            if pc.filter_sockets { (0.30, 0.90, 0.56) } else { (0.42, 0.48, 0.58) },
            UiAction::ToggleFilterSockets,
        );
        bx += sw + 4.0;
    }
    let corr_w = if has_mid { 62.0 } else { 68.0 };
    draw_button(
        cr,
        hitboxes,
        state.hover_pos,
        bx,
        by,
        corr_w,
        21.0,
        pc.corrupted_filter.label(),
        if pc.corrupted_filter != crate::trade::CorruptedFilter::Any {
            (0.24, 0.10, 0.10)
        } else {
            (0.12, 0.14, 0.20)
        },
        if pc.corrupted_filter != crate::trade::CorruptedFilter::Any {
            (0.86, 0.34, 0.30)
        } else {
            (0.42, 0.48, 0.58)
        },
        UiAction::CycleCorruptedFilter,
    );
    bx += corr_w + 4.0;
    let cur_active = !pc.price_currency.is_empty() && pc.price_currency != "any";
    let cur_w = if has_mid { 48.0 } else { 56.0 };
    let cur_lbl = if cur_active {
        format!("{} ▾", pc.short_price_currency())
    } else {
        "Any ▾".to_string()
    };
    draw_button(
        cr,
        hitboxes,
        state.hover_pos,
        bx,
        by,
        cur_w,
        21.0,
        &cur_lbl,
        if cur_active { (0.21, 0.16, 0.08) } else { (0.12, 0.14, 0.20) },
        if cur_active { (0.86, 0.71, 0.39) } else { (0.42, 0.48, 0.58) },
        UiAction::CyclePriceCurrency,
    );
    bx += cur_w + 4.0;
    let buy_w = (x + left_w - 10.0 - bx).max(58.0);
    let buy_lbl = if buy_w < 84.0 {
        if pc.instant_buyout_only { "✓ Buyout" } else { "Buyout+" }
    } else if pc.instant_buyout_only {
        "✓ Buyout Only"
    } else {
        "Buyout + All"
    };
    draw_button(
        cr,
        hitboxes,
        state.hover_pos,
        bx,
        by,
        buy_w,
        21.0,
        buy_lbl,
        if pc.instant_buyout_only { (0.21, 0.16, 0.08) } else { (0.12, 0.14, 0.20) },
        if pc.instant_buyout_only { (0.86, 0.71, 0.39) } else { (0.42, 0.48, 0.58) },
        UiAction::ToggleInstantBuyout,
    );

    let btn_y = ly + filt_h - 33.0;
    let mut fy = ly + 55.0;

    // Inline Custom Stat Option Search Picker (when player clicks `+ Add` in Price Check Stat Filters!)
    if state.price_stat_picker_open {
        let search_focused = state.text_focus == TextFocus::PriceStatSearch;
        let inp_w = (left_w - 46.0).max(140.0);
        draw_input_box(cr, x + 10.0, fy, inp_w, 23.0, search_focused, &pal)?;
        draw_reactive_input_text(
            cr,
            x + 17.0,
            fy,
            inp_w - 14.0,
            23.0,
            &state.price_stat_query,
            "Search 4,053 PoE2 stats to add...",
            "Cantarell 8.2",
            search_focused,
            state.text_selected_all,
            state.cursor_visible,
            pal.ink,
            &pal,
        )?;
        hitboxes.push(HitBox {
            x: x + 10.0,
            y: fy,
            w: inp_w,
            h: 23.0,
            action: UiAction::FocusPriceStatSearch,
        });
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + left_w - 32.0,
            fy,
            22.0,
            23.0,
            "×",
            ButtonTone::BadSoft,
            UiAction::TogglePriceStatPicker,
        );
        fy += 27.0;

        if !state.price_stat_query.trim().is_empty() {
            let matches = search_stat_index(&state.stat_index, &state.price_stat_query, 4);
            if matches.is_empty() {
                draw_text_single_line(
                    cr,
                    x + 12.0,
                    fy + 2.0,
                    left_w - 24.0,
                    "No matching PoE2 stats — try shorter keywords (e.g. fire, life, stun)",
                    "Cantarell 7.8",
                    pal.ink_3,
                );
                fy += 20.0;
            } else {
                for (id, grp, lbl) in matches {
                    if fy + 22.0 > btn_y - 24.0 {
                        break;
                    }
                    let btn_lbl = format!("+ [{grp}] {lbl}");
                    let tone = if grp == "PSEUDO" {
                        ButtonTone::AccentSoft
                    } else {
                        ButtonTone::Neutral
                    };
                    draw_toned_button(
                        cr,
                        hitboxes,
                        state.hover_pos,
                        x + 10.0,
                        fy,
                        left_w - 20.0,
                        21.0,
                        &btn_lbl,
                        tone,
                        UiAction::AddCustomPriceStat {
                            id,
                            group: grp,
                            label: lbl,
                        },
                    );
                    fy += 23.0;
                }
                fy += 3.0;
            }
        } else {
            // Quick-add popular options when search box is empty (1-click convenience!)
            let q_gap = 4.0;
            let q_w = (left_w - 20.0 - q_gap * 3.0) / 4.0;
            for (i, &(qlbl, needle)) in [
                ("+Life", "total maximum life"),
                ("+Fire", "total to fire resistance"),
                ("+Speed", "increased movement speed"),
                ("+Spirit", "to spirit"),
            ]
            .iter()
            .enumerate()
            {
                draw_toned_button(
                    cr,
                    hitboxes,
                    state.hover_pos,
                    x + 10.0 + i as f64 * (q_w + q_gap),
                    fy,
                    q_w,
                    20.0,
                    qlbl,
                    ButtonTone::Neutral,
                    UiAction::QuickAddPriceStat(needle),
                );
            }
            fy += 25.0;
        }
    }

    let max_rows = (((btn_y - fy) / 26.0).floor().max(1.0)) as usize;
    let skip_n = state.price_scroll.min(pc.stat_filters.len().saturating_sub(1));
    for (idx, f) in pc.stat_filters.iter().enumerate().skip(skip_n).take(max_rows) {
        let min_badge = match f.min_value {
            Some(m) => format!("≥{m:.0}"),
            None if f.is_custom => "any".to_string(),
            None => String::new(),
        };

        // Left-side dedicated square checkbox stuck flush to the left (mirroring − / + on the right!)
        let cb_x = x + 10.0;
        let cb_w = 23.0;
        let cb_h = 23.0;
        let cb_hov = state
            .hover_pos
            .map(|(mx, my)| mx >= cb_x && mx <= cb_x + cb_w && my >= fy && my <= fy + cb_h)
            .unwrap_or(false);
        let (cb_fill, cb_bd, cb_txt) = if f.enabled {
            (
                if cb_hov { pal.good_line } else { pal.good_soft },
                pal.good,
                pal.good,
            )
        } else {
            (
                if cb_hov { pal.hover } else { pal.bg },
                if cb_hov { pal.line_hover } else { pal.line_2 },
                pal.ink_3,
            )
        };
        rounded_rect(cr, cb_x, fy, cb_w, cb_h, 2.5);
        cr.set_source_rgba(cb_fill.0, cb_fill.1, cb_fill.2, 0.99);
        cr.fill_preserve()?;
        cr.set_source_rgba(cb_bd.0, cb_bd.1, cb_bd.2, 0.98);
        cr.set_line_width(if f.enabled || cb_hov { 1.2 } else { 0.95 });
        cr.stroke()?;
        if f.enabled {
            let ck_lay = pangocairo::functions::create_layout(cr);
            ck_lay.set_font_description(Some(&cached_font_desc("Cantarell Bold 9.6")));
            ck_lay.set_text("✓");
            let (ctw, cth) = ck_lay.pixel_size();
            cr.move_to(
                cb_x + (cb_w - ctw as f64) / 2.0,
                fy + (cb_h - cth as f64) / 2.0 - 0.5,
            );
            cr.set_source_rgba(cb_txt.0, cb_txt.1, cb_txt.2, 1.0);
            pangocairo::functions::show_layout(cr, &ck_lay);
        }
        hitboxes.push(HitBox {
            x: cb_x,
            y: fy,
            w: cb_w,
            h: cb_h,
            action: UiAction::ToggleStatFilter(idx),
        });

        // Middle stat label bar (left-aligned text, clicking also toggles cleanly; custom rows leave room for `×`)
        let right_ctrl_w = if f.is_custom { 82.0 } else { 58.0 };
        let row_x = cb_x + cb_w + 4.0;
        let row_w = (x + left_w - right_ctrl_w - 4.0 - row_x).max(70.0);
        let row_hov = state
            .hover_pos
            .map(|(mx, my)| mx >= row_x && mx <= row_x + row_w && my >= fy && my <= fy + cb_h)
            .unwrap_or(false);
        let (rf, rbd, rtxt) = if f.enabled {
            (
                if row_hov { pal.good_line } else { pal.good_soft },
                pal.good_line,
                pal.good,
            )
        } else {
            (
                if row_hov { pal.hover } else { pal.surface },
                if row_hov { pal.line_hover } else { pal.line },
                pal.ink_2,
            )
        };
        rounded_rect(cr, row_x, fy, row_w, cb_h, 2.5);
        cr.set_source_rgba(rf.0, rf.1, rf.2, 0.99);
        cr.fill_preserve()?;
        cr.set_source_rgba(rbd.0, rbd.1, rbd.2, 0.96);
        cr.set_line_width(if row_hov { 1.15 } else { 0.95 });
        cr.stroke()?;

        // Pin the minimum value badge (e.g. `≥30`) on the right so long mod names NEVER hide it!
        let badge_reserve = if !min_badge.is_empty() {
            let blay = pangocairo::functions::create_layout(cr);
            blay.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 8.0")));
            blay.set_text(&min_badge);
            let (btw, bth) = blay.pixel_size();
            let bx_badge = row_x + row_w - btw as f64 - 7.0;
            cr.move_to(bx_badge, fy + ((cb_h - bth as f64) / 2.0).max(1.0));
            let bcol = if f.enabled { pal.ink } else { pal.ink_3 };
            cr.set_source_rgba(bcol.0, bcol.1, bcol.2, 0.98);
            pangocairo::functions::show_layout(cr, &blay);
            btw as f64 + 14.0
        } else {
            6.0
        };

        let rlay = pangocairo::functions::create_layout(cr);
        rlay.set_font_description(Some(&cached_font_desc(if f.enabled {
            "Cantarell Bold 8.3"
        } else {
            "Cantarell 8.3"
        })));
        rlay.set_width(((row_w - 8.0 - badge_reserve).max(20.0) * pango::SCALE as f64) as i32);
        rlay.set_ellipsize(pango::EllipsizeMode::End);
        rlay.set_height(-1);
        rlay.set_text(&f.label);
        let (_, rth) = rlay.pixel_size();
        cr.move_to(row_x + 8.0, fy + ((cb_h - rth as f64) / 2.0).max(1.0));
        cr.set_source_rgba(rtxt.0, rtxt.1, rtxt.2, 1.0);
        pangocairo::functions::show_layout(cr, &rlay);
        hitboxes.push(HitBox {
            x: row_x,
            y: fy,
            w: row_w,
            h: cb_h,
            action: UiAction::ToggleStatFilter(idx),
        });

        // Right-side − and + min-value controls (step by 1 on small-range rolls like 20-30% or Charm Slots!)
        let step = if f.rolled_value.abs() <= 40.0 && f.min_value.unwrap_or(0.0).abs() <= 40.0 {
            1.0
        } else {
            5.0
        };
        let minus_x = x + left_w - right_ctrl_w;
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            minus_x,
            fy,
            22.0,
            23.0,
            "−",
            ButtonTone::Neutral,
            UiAction::AdjustStatMin(idx, -step),
        );
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            minus_x + 25.0,
            fy,
            22.0,
            23.0,
            "+",
            ButtonTone::Neutral,
            UiAction::AdjustStatMin(idx, step),
        );
        if f.is_custom {
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                minus_x + 50.0,
                fy,
                22.0,
                23.0,
                "×",
                ButtonTone::BadSoft,
                UiAction::RemovePriceStatFilter(idx),
            );
        }
        fy += 26.0;
    }

    // Bottom Search, Shop Market & Stash buttons (stretch cleanly with resizable left column!)
    let avail_w = left_w - 20.0;
    let btn_gap = 6.0;
    let search_bw = ((avail_w - btn_gap * 2.0) * 0.39).floor().max(110.0);
    let market_bw = ((avail_w - btn_gap * 2.0) * 0.39).floor().max(110.0);
    let stash_bw = (avail_w - btn_gap * 2.0 - search_bw - market_bw).max(62.0);
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + 10.0,
        btn_y,
        search_bw,
        26.0,
        if pc.is_searching { "Searching..." } else { "Search Trade2" },
        ButtonTone::Primary,
        UiAction::ExecuteTradeSearch,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + 10.0 + search_bw + btn_gap,
        btn_y,
        market_bw,
        26.0,
        "Shop Market →",
        ButtonTone::AccentSoft,
        UiAction::ShopPriceCheckInMarket,
    );
    let base_name = pc
        .item
        .base_type
        .as_deref()
        .unwrap_or(&pc.item.name)
        .to_string();
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + 10.0 + search_bw + btn_gap + market_bw + btn_gap,
        btn_y,
        stash_bw,
        26.0,
        "Stash",
        ButtonTone::Neutral,
        UiAction::StashSearch(format!("\"{base_name}\"")),
    );

    // ---- RIGHT COLUMN: INSPECTOR VIEW (when a listing is clicked!) OR SPARKLINE + LISTINGS ----
    let inspected_listing = state
        .price_selected_listing
        .and_then(|sel_idx| {
            pc.trade_result
                .as_ref()
                .and_then(|res| res.listings.get(sel_idx).map(|l| (sel_idx, res, l)))
        });
    if let Some((sel_idx, res, listing)) = inspected_listing {
        render_listing_inspector(
            cr,
            hitboxes,
            state,
            listing,
            &res.trade_url,
            right_x,
            cy,
            right_w,
            ch,
            Some((sel_idx, res.listings.len())),
        )?;
    } else {

    let mut ry = cy;
    if let Some(ref eco) = pc.economy_match {
        let eco_h = 104.0;
        draw_panel(cr, right_x, ry, right_w, eco_h, (0.09, 0.12, 0.16), (0.86, 0.70, 0.36));
        let price_str = state
            .economy
            .as_ref()
            .map(|db| db.format_price(eco.primary_value_div, &pc.core_currency))
            .unwrap_or_else(|| format!("{:.2} div", eco.primary_value_div));
        let live_higher = pc
            .trade_result
            .as_ref()
            .and_then(|r| r.estimate.as_ref())
            .filter(|est| est.median_div > eco.primary_value_div * 1.8 && est.median_div > 0.0);
        let headline = if live_higher.is_some() {
            format!("BASE FLOOR (ALL ROLLS): {price_str}")
        } else {
            format!("BASE VALUE ({}): {price_str}", pc.league)
        };
        draw_text_single_line(
            cr,
            right_x + 12.0,
            ry + 7.0,
            right_w - 24.0,
            &headline,
            "Cantarell Bold 10.6",
            (0.98, 0.86, 0.46),
        );
        let ch_col = if eco.sparkline_change >= 0.0 {
            (0.36, 0.96, 0.62)
        } else {
            (1.0, 0.46, 0.42)
        };
        let sub_line = if let Some(est) = live_higher {
            format!(
                "Your roll/filters value higher (~{})  ·  7d {:+.1}%",
                est.median_label, eco.sparkline_change
            )
        } else {
            format!(
                "7d Trend: {:+.1}%  ·  Vol: {:.0} div",
                eco.sparkline_change, eco.volume_div
            )
        };
        draw_text_single_line(
            cr,
            right_x + 12.0,
            ry + 28.0,
            right_w - 24.0,
            &sub_line,
            "Cantarell Bold 8.8",
            ch_col,
        );
        draw_sparkline(
            cr,
            right_x + 12.0,
            ry + 48.0,
            right_w - 24.0,
            46.0,
            &eco.sparkline,
            ch_col,
        )?;
        ry += eco_h + 8.0;
    }

    let list_h = (cy + ch - ry).max(160.0);
    draw_panel(cr, right_x, ry, right_w, list_h, (0.08, 0.098, 0.135), (0.45, 0.52, 0.64));
    draw_section_header(cr, right_x, ry, right_w, 27.0, &pal)?;

    let hdr_status = if pc.is_searching {
        "▾ LIVE TRADE2  ·  ● Searching...".to_string()
    } else if let Some(ref res) = pc.trade_result {
        let speed = if res.cached {
            "⚡ cached".to_string()
        } else {
            format!("{}ms", res.elapsed_ms)
        };
        format!("▾ LIVE TRADE2 ({} hits · {speed})", res.total_matches)
    } else {
        format!("▾ LIVE TRADE2 LISTINGS ({})", pc.league)
    };
    let hdr_max_w = if pc.trade_result.is_some() {
        (right_w - 202.0).max(80.0)
    } else {
        (right_w - 20.0).max(120.0)
    };
    draw_text_single_line(
        cr,
        right_x + 10.0,
        ry + 6.5,
        hdr_max_w,
        &hdr_status,
        "Cantarell Bold 8.2",
        if pc.is_searching {
            pal.accent_strong
        } else if pal.is_dark() {
            pal.warn
        } else {
            pal.ink_2
        },
    );

    if let Some(ref res) = pc.trade_result {
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            right_x + right_w - 186.0,
            ry + 4.0,
            84.0,
            21.0,
            if pc.online_only { "● Online Only" } else { "Online Only" },
            if pc.online_only { ButtonTone::GoodSoft } else { ButtonTone::Neutral },
            UiAction::TogglePriceOnlineOnly,
        );
        draw_button(
            cr,
            hitboxes,
            state.hover_pos,
            right_x + right_w - 98.0,
            ry + 4.0,
            88.0,
            21.0,
            "Open Trade",
            (0.22, 0.18, 0.10),
            (0.94, 0.76, 0.36),
            UiAction::OpenTradeUrl(res.trade_url.clone()),
        );
    }

    if let Some(ref err) = pc.error_message {
        draw_error_retry_card(
            cr,
            hitboxes,
            state.hover_pos,
            right_x + 10.0,
            ry + 32.0,
            right_w - 20.0,
            "Could not load PoE2 Trade2 listings",
            err,
            UiAction::ExecuteTradeSearch,
            &pal,
        )?;
    } else if let Some(ref res) = pc.trade_result {
        let mut row_y = ry + 30.0;
        if pc.is_searching || state.price_loading_more {
            if let Some(secs) = state
                .price_search_started_at
                .map(|t| t.elapsed().as_secs())
                .filter(|&s| s >= 4)
            {
                let bh = draw_slow_loading_notice(
                    cr,
                    right_x + 10.0,
                    row_y,
                    right_w - 20.0,
                    secs,
                    "PoE2 Trade servers",
                    &pal,
                )?;
                row_y += bh + 6.0;
            }
        }

        // Anti-Price-Fixer Trimmed Median Estimate + Last 7 Days Price Trend Line Graph!
        if let Some(ref est) = res.estimate {
            draw_price_estimate_box(
                cr,
                right_x + 10.0,
                row_y,
                right_w - 20.0,
                50.0,
                est,
                pc.economy_match.as_ref(),
            )?;
            row_y += 57.0;
        }

        let visible_listings: Vec<(usize, &TradeListing)> = res
            .listings
            .iter()
            .enumerate()
            .filter(|(_, l)| !pc.online_only || l.online)
            .collect();

        if res.listings.is_empty() {
            draw_text(
                cr,
                right_x + 12.0,
                row_y + 4.0,
                res.status_note
                    .as_deref()
                    .unwrap_or("No active listings found"),
                "Cantarell 9.5",
                (0.74, 0.80, 0.88),
                (right_w - 24.0) as i32,
            );
        } else if visible_listings.is_empty() {
            draw_text(
                cr,
                right_x + 12.0,
                row_y + 6.0,
                "No online sellers in this batch — click Load More or turn off Online Only.",
                "Cantarell 9.0",
                pal.ink_3,
                (right_w - 24.0) as i32,
            );
            let show_load_more = res.has_more() || state.price_loading_more;
            if show_load_more {
                let lm_y = (row_y + 38.0).min(ry + list_h - 29.0);
                let remaining = res.all_result_ids.len().saturating_sub(res.fetched_count);
                let next_batch = remaining.min(10);
                let lm_lbl = if state.price_loading_more {
                    "Loading more sellers...".to_string()
                } else {
                    format!(
                        "Load More (+{next_batch})  ·  0 online of {} loaded",
                        res.listings.len()
                    )
                };
                draw_toned_button(
                    cr,
                    hitboxes,
                    state.hover_pos,
                    right_x + 8.0,
                    lm_y,
                    right_w - 16.0,
                    24.0,
                    &lm_lbl,
                    ButtonTone::AccentSoft,
                    UiAction::LoadMorePrice,
                );
            }
        } else {
            let show_load_more = res.has_more() || state.price_loading_more;
            let footer_h = if show_load_more { 30.0 } else { 4.0 };
            let list_top = row_y;
            let list_bottom = ry + list_h - footer_h - 4.0;
            let row_step = 26.0;
            let vis_cap = (((list_bottom - list_top) / row_step).floor().max(1.0)) as usize;
            let max_skip = visible_listings.len().saturating_sub(vis_cap);
            let skip_l = state.price_listing_scroll.min(max_skip);
            let needs_sb = visible_listings.len() > vis_cap;
            let row_right_pad = if needs_sb { 13.0 } else { 6.0 };

            for (row_idx, &(orig_i, l)) in visible_listings
                .iter()
                .enumerate()
                .skip(skip_l)
                .take(vis_cap)
            {
                if row_y + 24.0 > list_bottom {
                    break;
                }
                if row_idx % 2 == 1 {
                    rounded_rect(
                        cr,
                        right_x + 6.0,
                        row_y - 2.0,
                        right_w - 6.0 - row_right_pad,
                        24.0,
                        2.5,
                    );
                    cr.set_source_rgba(pal.surface_2.0, pal.surface_2.1, pal.surface_2.2, 0.72);
                    cr.fill()?;
                }
                let price = l.price_label();
                let is_row_hover = state
                    .hover_pos
                    .map(|(mx, my)| {
                        mx >= right_x + 6.0
                            && mx <= right_x + right_w - row_right_pad
                            && my >= row_y - 2.0
                            && my <= row_y + 22.0
                    })
                    .unwrap_or(false);
                if is_row_hover {
                    rounded_rect(
                        cr,
                        right_x + 6.0,
                        row_y - 2.0,
                        right_w - 6.0 - row_right_pad,
                        24.0,
                        2.5,
                    );
                    cr.set_source_rgba(pal.accent_soft.0, pal.accent_soft.1, pal.accent_soft.2, 0.92);
                    cr.fill()?;
                }
                // Crisp mini item thumbnail right on each Price Check listing row (strictly its OWN icon!)
                let thumb_key = listing_icon_cache_key(l);
                let thumb_surf = state.icon_surfaces.get(&thumb_key);
                draw_listing_item_thumb(
                    cr,
                    right_x + 9.0,
                    row_y,
                    20.0,
                    20.0,
                    l,
                    thumb_surf,
                    &pal,
                )?;
                // Generous single-line price column (never wraps or overflows even on `12.5 div` / `250 ex`!)
                draw_text_single_line(
                    cr,
                    right_x + 34.0,
                    row_y + 2.5,
                    86.0,
                    &price,
                    "JetBrains Mono Bold 8.4",
                    pal.warn,
                );
                let dot = "●";
                let dot_col = if l.online { pal.good } else { pal.ink_3 };
                draw_text_exact(cr, right_x + 123.0, row_y + 2.0, dot, "Cantarell Bold 8.4", dot_col, 12);
                // Compact player name column cleanly truncated so prices and age metadata NEVER collide!
                let meta_w = 78.0;
                let meta_x = right_x + right_w - row_right_pad - meta_w;
                let name_x = right_x + 135.0;
                let name_w = (meta_x - name_x - 6.0).max(52.0);
                draw_text_single_line(
                    cr,
                    name_x,
                    row_y + 2.0,
                    name_w,
                    &l.seller_ign,
                    "Cantarell 8.5",
                    pal.ink,
                );
                let meta_txt = format!("i{} · {} ▸", l.item_level, l.indexed_ago);
                let mlay = pangocairo::functions::create_layout(cr);
                mlay.set_font_description(Some(&cached_font_desc("JetBrains Mono 7.6")));
                mlay.set_text(&meta_txt);
                let (mtw, _) = mlay.pixel_size();
                let mcol = if is_row_hover { pal.accent_strong } else { pal.ink_3 };
                cr.move_to(
                    (right_x + right_w - row_right_pad - mtw as f64 - 4.0).max(meta_x),
                    row_y + 3.0,
                );
                cr.set_source_rgba(mcol.0, mcol.1, mcol.2, 1.0);
                pangocairo::functions::show_layout(cr, &mlay);
                // Clicking any listing row opens the full PoE2 Item & Seller Inspector right inside the overlay!
                hitboxes.push(HitBox {
                    x: right_x + 6.0,
                    y: row_y - 2.0,
                    w: right_w - 6.0 - row_right_pad,
                    h: 24.0,
                    action: UiAction::InspectPriceListing(Some(orig_i)),
                });
                row_y += row_step;
            }

            // Sleek vertical scrollbar when more sellers are loaded than fit on screen
            if needs_sb && max_skip > 0 {
                let sb_x = right_x + right_w - 8.5;
                let sb_y = list_top;
                let sb_h = (list_bottom - list_top).max(24.0);
                rounded_rect(cr, sb_x, sb_y, 3.5, sb_h, 1.8);
                cr.set_source_rgba(pal.line.0, pal.line.1, pal.line.2, 0.55);
                cr.fill()?;
                let ratio = (vis_cap as f64 / visible_listings.len() as f64).clamp(0.16, 0.90);
                let th = (sb_h * ratio).max(16.0);
                let frac = skip_l as f64 / max_skip as f64;
                let ty = sb_y + (sb_h - th) * frac;
                rounded_rect(cr, sb_x, ty, 3.5, th, 1.8);
                let tc = if pal.is_dark() { pal.line_hover } else { pal.ink_3 };
                cr.set_source_rgba(tc.0, tc.1, tc.2, 0.92);
                cr.fill()?;
            }

            // Lazy-loading `Load More` button at the bottom of the seller names list!
            if show_load_more {
                let lm_y = (row_y + 4.0).min(ry + list_h - 29.0);
                let remaining = res.all_result_ids.len().saturating_sub(res.fetched_count);
                let next_batch = remaining.min(10);
                let lm_lbl = if state.price_loading_more {
                    "Loading more sellers...".to_string()
                } else {
                    format!(
                        "Load More (+{next_batch})  ·  Showing {} of {}",
                        res.listings.len(),
                        res.total_matches.max(res.all_result_ids.len() as u64)
                    )
                };
                draw_toned_button(
                    cr,
                    hitboxes,
                    state.hover_pos,
                    right_x + 10.0,
                    lm_y,
                    right_w - 20.0,
                    23.0,
                    &lm_lbl,
                    if state.price_loading_more {
                        ButtonTone::Neutral
                    } else {
                        ButtonTone::AccentSoft
                    },
                    UiAction::LoadMorePrice,
                );
            }
        }
    } else if pc.is_searching {
        let mut sy = ry + 32.0;
        let slow_secs = state
            .price_search_started_at
            .map(|t| t.elapsed().as_secs())
            .filter(|&s| s >= 4);
        if let Some(secs) = slow_secs {
            let bh = draw_slow_loading_notice(
                cr,
                right_x + 10.0,
                sy,
                right_w - 20.0,
                secs,
                "PoE2 Trade servers",
                &pal,
            )?;
            sy += bh + 8.0;
        } else {
            draw_text_single_line(
                cr,
                right_x + 12.0,
                sy,
                right_w - 24.0,
                "Fetching live Path of Exile 2 Trade2 listings in background...",
                "Cantarell 8.6",
                pal.ink_2,
            );
            sy += 22.0;
        }
        draw_skeleton_list_rows(
            cr,
            right_x + 10.0,
            sy,
            right_w - 20.0,
            ry + list_h - 8.0,
            26.0,
            &pal,
        )?;
    } else {
        draw_text(
            cr,
            right_x + 12.0,
            ry + 36.0,
            "Click 'Search PoE2 Trade2' (or press R) to query live listings.",
            "Cantarell 9.5",
            (0.74, 0.80, 0.88),
            (right_w - 24.0) as i32,
        );
    }
    } // end right-column listings branch

    // Floating searchable Rune / Soul Core Dropdown Overlay (rendered LAST so it sits cleanly on top!)
    if let (Some(slot_idx), Some(anchor_y)) = (state.slot_picker_idx, sim_dropdown_anchor_y) {
        if slot_idx < pc.editor.sockets.len() {
            render_slot_augment_dropdown(
                cr,
                hitboxes,
                state,
                pc,
                slot_idx,
                x,
                anchor_y,
                left_w,
                cy + ch - 4.0,
            )?;
        }
    }

    Ok(())
}

/// Floating searchable Rune & Soul Core Autocomplete Dropdown for Augment Simulator slots.
#[allow(clippy::too_many_arguments)]
fn render_slot_augment_dropdown(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    pc: &PriceCheckState,
    slot_idx: usize,
    x: f64,
    y: f64,
    w: f64,
    max_bottom_y: f64,
) -> Result<()> {
    let pal = active_palette();
    let matches = search_augments(&state.slot_picker_query, pc.editor.is_weapon);
    let current_aug = pc
        .editor
        .sockets
        .get(slot_idx)
        .copied()
        .unwrap_or(AugmentKind::Empty);

    let avail_h = (max_bottom_y - y).max(120.0);
    let hdr_h = 25.0;
    let search_h = 28.0;
    let chrome_h = hdr_h + search_h + 10.0;
    let row_h = 23.0;
    let max_fit_rows = (((avail_h - chrome_h - 6.0) / row_h).floor().max(1.0)) as usize;
    let visible_rows = matches.len().clamp(1, 7).min(max_fit_rows);
    let drop_h = (chrome_h + visible_rows as f64 * row_h + 6.0).min(avail_h);

    // Subtle elevation shadow so the dropdown cleanly floats over Stat Filters
    rounded_rect(cr, x + 2.0, y + 3.0, w, drop_h, 4.0);
    cr.set_source_rgba(0.0, 0.0, 0.0, if pal.is_dark() { 0.50 } else { 0.16 });
    cr.fill()?;

    draw_card_surface(cr, x, y, w, drop_h, pal.surface, pal.accent_line, 4.0)?;
    // Shield clicks inside the dropdown from leaking through to underlying Stat Filters!
    hitboxes.push(HitBox {
        x,
        y,
        w,
        h: drop_h,
        action: UiAction::FocusSlotAugmentSearch,
    });

    draw_section_header(cr, x, y, w, hdr_h, &pal)?;
    draw_text_exact(
        cr,
        x + 10.0,
        y + 5.5,
        &format!("▾ SELECT SLOT S{} AUGMENT", slot_idx + 1),
        "Cantarell Bold 8.0",
        if pal.is_dark() { pal.warn } else { pal.ink_2 },
        (w - 52.0) as i32,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - 28.0,
        y + 3.0,
        22.0,
        19.0,
        "×",
        ButtonTone::BadSoft,
        UiAction::CloseSlotAugmentPicker,
    );

    let inp_y = y + hdr_h + 5.0;
    let inp_w = (w - 16.0).max(120.0);
    let focused = state.text_focus == TextFocus::SlotAugmentSearch;
    draw_input_box(cr, x + 8.0, inp_y, inp_w, 24.0, focused, &pal)?;
    draw_reactive_input_text(
        cr,
        x + 15.0,
        inp_y,
        inp_w - 14.0,
        24.0,
        &state.slot_picker_query,
        "Filter rune, soul core, or stat (fire, life, stun)...",
        "Cantarell 8.2",
        focused,
        state.text_selected_all,
        state.cursor_visible,
        pal.ink,
        &pal,
    )?;
    hitboxes.push(HitBox {
        x: x + 8.0,
        y: inp_y,
        w: inp_w,
        h: 24.0,
        action: UiAction::FocusSlotAugmentSearch,
    });

    let list_top = inp_y + 29.0;
    let list_bottom = y + drop_h - 5.0;
    let vis_cap = (((list_bottom - list_top) / row_h).floor().max(1.0)) as usize;

    if matches.is_empty() {
        draw_text_single_line(
            cr,
            x + 12.0,
            list_top + 4.0,
            w - 24.0,
            "No matching rune or soul core — try fire, cold, life, spirit, stun, or empty",
            "Cantarell 8.0",
            pal.ink_3,
        );
        return Ok(());
    }

    let max_skip = matches.len().saturating_sub(vis_cap);
    let skip_n = state.slot_picker_scroll.min(max_skip);
    let needs_sb = matches.len() > vis_cap;
    let row_w = w - 16.0 - if needs_sb { 7.0 } else { 0.0 };

    let mut ry = list_top;
    for &aug in matches.iter().skip(skip_n).take(vis_cap) {
        if ry + row_h - 1.0 > list_bottom + 1.0 {
            break;
        }
        let is_cur = aug == current_aug;
        let is_hov = state.hover_pos.is_some_and(|(mx, my)| {
            mx >= x + 8.0 && mx <= x + 8.0 + row_w && my >= ry && my <= ry + row_h - 2.0
        });
        let (bg, bd) = if is_cur {
            (pal.accent_soft, pal.accent_line)
        } else if is_hov {
            (pal.hover, pal.line_hover)
        } else {
            (
                if pal.is_dark() { pal.bg } else { pal.surface_subtle },
                pal.line,
            )
        };
        rounded_rect(cr, x + 8.0, ry, row_w, row_h - 2.0, 2.5);
        cr.set_source_rgba(bg.0, bg.1, bg.2, 0.99);
        cr.fill_preserve()?;
        cr.set_source_rgba(bd.0, bd.1, bd.2, 0.95);
        cr.set_line_width(if is_cur || is_hov { 1.1 } else { 0.85 });
        cr.stroke()?;

        let eff = aug.effect_summary(pc.editor.is_weapon);
        let elay = pangocairo::functions::create_layout(cr);
        elay.set_font_description(Some(&cached_font_desc("Cantarell 7.8")));
        elay.set_text(eff);
        let (etw, eth) = elay.pixel_size();
        let eff_max_w = (row_w * 0.56).min(etw as f64 + 2.0);
        let eff_x = x + 8.0 + row_w - 8.0 - eff_max_w;
        let eff_col = if aug == AugmentKind::Empty {
            pal.ink_3
        } else if is_cur {
            pal.good
        } else {
            pal.ink_2
        };
        draw_text_single_line(
            cr,
            eff_x,
            ry + ((row_h - 2.0 - eth as f64) / 2.0).max(2.0),
            eff_max_w,
            eff,
            "Cantarell 7.8",
            eff_col,
        );

        let name_lbl = if is_cur {
            format!("✓ {}", aug.short_label())
        } else {
            aug.short_label().to_string()
        };
        let name_col = if aug == AugmentKind::Empty {
            pal.ink_3
        } else if is_cur {
            if pal.is_dark() { pal.warn } else { pal.accent_strong }
        } else {
            pal.ink
        };
        let name_w = (eff_x - (x + 15.0) - 6.0).max(70.0);
        draw_text_single_line(
            cr,
            x + 15.0,
            ry + 3.0,
            name_w,
            &name_lbl,
            if is_cur { "Cantarell Bold 8.3" } else { "Cantarell Bold 8.1" },
            name_col,
        );

        hitboxes.push(HitBox {
            x: x + 8.0,
            y: ry,
            w: row_w,
            h: row_h - 2.0,
            action: UiAction::SelectSlotAugment { slot_idx, aug },
        });
        ry += row_h;
    }

    if needs_sb && max_skip > 0 {
        let sb_x = x + w - 9.0;
        let sb_h = (list_bottom - list_top).max(20.0);
        rounded_rect(cr, sb_x, list_top, 3.5, sb_h, 1.8);
        cr.set_source_rgba(pal.line.0, pal.line.1, pal.line.2, 0.55);
        cr.fill()?;
        let ratio = (vis_cap as f64 / matches.len() as f64).clamp(0.18, 0.90);
        let th = (sb_h * ratio).max(16.0);
        let frac = skip_n as f64 / max_skip as f64;
        rounded_rect(cr, sb_x, list_top + (sb_h - th) * frac, 3.5, th, 1.8);
        let tc = if pal.is_dark() { pal.line_hover } else { pal.ink_3 };
        cr.set_source_rgba(tc.0, tc.1, tc.2, 0.92);
        cr.fill()?;
    }

    Ok(())
}

/// Crisp uncropped item thumbnail box for listing rows and the Listing Inspector!
#[allow(clippy::too_many_arguments)]
fn draw_listing_item_thumb(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    listing: &TradeListing,
    icon_surface: Option<&ImageSurface>,
    pal: &ThemePalette,
) -> Result<()> {
    let (_, _, rar_accent, _) = pal.rarity_palette(&listing.rarity);
    let box_bg = if pal.is_dark() { pal.bg } else { pal.surface_subtle };
    draw_card_surface(cr, x, y, w, h, box_bg, rar_accent, 2.5)?;

    if w >= 28.0 {
        rounded_rect(cr, x + 1.5, y + 1.5, w - 3.0, h - 3.0, 2.0);
        cr.set_source_rgba(
            rar_accent.0,
            rar_accent.1,
            rar_accent.2,
            if pal.is_dark() { 0.11 } else { 0.08 },
        );
        cr.fill()?;
    }

    if let Some(surf) = icon_surface {
        let iw = surf.width() as f64;
        let ih = surf.height() as f64;
        if iw > 0.0 && ih > 0.0 {
            let pad = if w >= 40.0 { 4.0 } else { 2.0 };
            let avail_w = (w - pad * 2.0).max(6.0);
            let avail_h = (h - pad * 2.0).max(6.0);
            let scale = (avail_w / iw).min(avail_h / ih);
            let dw = iw * scale;
            let dh = ih * scale;
            let dx = x + (w - dw) / 2.0;
            let dy = y + (h - dh) / 2.0;
            cr.save()?;
            cr.translate(dx, dy);
            cr.scale(scale, scale);
            cr.set_source_surface(surf, 0.0, 0.0)?;
            cr.source().set_filter(cairo::Filter::Best);
            cr.paint()?;
            cr.restore()?;
            return Ok(());
        }
    }

    // Sleek animated skeleton artwork placeholder (replaces legacy hollow diamond/wireframes!)
    let _ = listing;
    draw_skeleton_artwork(cr, x + 2.0, y + 2.0, w - 4.0, h - 4.0, pal)?;
    Ok(())
}

/// Modern neutral skeleton artwork block with soft animated shimmer wave while PNG icons load.
fn draw_skeleton_artwork(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    pal: &ThemePalette,
) -> Result<()> {
    if w <= 4.0 || h <= 4.0 {
        return Ok(());
    }
    let tick = active_anim_tick();
    let phase = ((tick % 16) as f64) / 15.0;
    let base = if pal.is_dark() {
        (0.145, 0.160, 0.195)
    } else {
        (0.865, 0.885, 0.915)
    };
    let hi = if pal.is_dark() {
        (0.225, 0.250, 0.305)
    } else {
        (0.945, 0.960, 0.985)
    };
    let bar = if pal.is_dark() {
        (0.195, 0.215, 0.260)
    } else {
        (0.805, 0.835, 0.875)
    };

    cr.save()?;
    rounded_rect(cr, x, y, w, h, 3.0);
    cr.clip();

    // Base skeleton fill
    cr.set_source_rgba(base.0, base.1, base.2, 0.95);
    cr.rectangle(x, y, w, h);
    cr.fill()?;

    // Subtle internal skeleton item silhouette blocks (proportional to tile size)
    if w >= 28.0 && h >= 28.0 {
        let pad_x = (w * 0.20).clamp(4.0, 14.0);
        let pad_y = (h * 0.18).clamp(4.0, 16.0);
        let bw = (w - pad_x * 2.0).max(8.0);
        let bh = (h - pad_y * 2.0).max(8.0);
        if h >= 68.0 {
            let main_h = (bh * 0.72).max(20.0);
            rounded_rect(cr, x + pad_x, y + pad_y, bw, main_h, 4.0);
            cr.set_source_rgba(bar.0, bar.1, bar.2, 0.85);
            cr.fill()?;
            let sub_w = (bw * 0.68).max(12.0);
            rounded_rect(
                cr,
                x + (w - sub_w) / 2.0,
                y + pad_y + main_h + 6.0,
                sub_w,
                (bh - main_h - 8.0).clamp(5.0, 9.0),
                3.0,
            );
            cr.set_source_rgba(bar.0, bar.1, bar.2, 0.72);
            cr.fill()?;
        } else {
            rounded_rect(cr, x + pad_x, y + pad_y, bw, bh, 3.0);
            cr.set_source_rgba(bar.0, bar.1, bar.2, 0.80);
            cr.fill()?;
        }
    }

    // Soft gliding diagonal shimmer highlight band
    let span = w + h;
    let band_pos = -h * 0.5 + phase * (span + h * 0.6);
    let grad = cairo::LinearGradient::new(
        x + band_pos - w * 0.45,
        y,
        x + band_pos + w * 0.45,
        y + h * 0.65,
    );
    grad.add_color_stop_rgba(0.0, hi.0, hi.1, hi.2, 0.0);
    grad.add_color_stop_rgba(0.5, hi.0, hi.1, hi.2, if pal.is_dark() { 0.42 } else { 0.68 });
    grad.add_color_stop_rgba(1.0, hi.0, hi.1, hi.2, 0.0);
    let _ = cr.set_source(&grad);
    cr.rectangle(x, y, w, h);
    cr.fill()?;

    cr.restore()?;
    Ok(())
}

/// Draw modern shimmering skeleton list rows while a fresh Price / Market / Info search loads.
fn draw_skeleton_list_rows(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    max_y: f64,
    row_h: f64,
    pal: &ThemePalette,
) -> Result<()> {
    let mut ry = y;
    let mut idx = 0usize;
    while ry + row_h <= max_y && idx < 8 {
        let card_h = (row_h - 4.0).max(18.0);
        draw_card_surface(cr, x, ry, w, card_h, pal.bg, pal.line, 2.5)?;
        let thumb_s = (card_h - 6.0).clamp(14.0, 32.0);
        draw_skeleton_artwork(cr, x + 6.0, ry + (card_h - thumb_s) / 2.0, thumb_s, thumb_s, pal)?;
        let tx = x + thumb_s + 14.0;
        let tw = (w - thumb_s - 28.0).max(40.0);
        let top_w = tw * if idx.is_multiple_of(2) { 0.58 } else { 0.46 };
        let bar_h = if card_h >= 34.0 { 8.0 } else { 7.0 };
        draw_skeleton_artwork(
            cr,
            tx,
            ry + if card_h >= 34.0 { 7.0 } else { (card_h - bar_h) / 2.0 },
            top_w,
            bar_h,
            pal,
        )?;
        if card_h >= 34.0 {
            draw_skeleton_artwork(cr, tx, ry + 21.0, tw * 0.74, 6.5, pal)?;
        }
        let price_w = (w * 0.16).clamp(36.0, 62.0);
        draw_skeleton_artwork(cr, x + w - price_w - 8.0, ry + (card_h - 9.0) / 2.0, price_w, 9.0, pal)?;
        ry += row_h;
        idx += 1;
    }
    Ok(())
}

/// Reassuring slow-loading banner shown automatically when a background request takes >= 4 seconds.
fn draw_slow_loading_notice(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    elapsed_secs: u64,
    source_name: &str,
    pal: &ThemePalette,
) -> Result<f64> {
    let h = 40.0;
    draw_card_surface(cr, x, y, w, h, pal.warn_soft, pal.warn_line, 3.0)?;
    cr.rectangle(x + 1.0, y + 1.5, 3.0, h - 3.0);
    cr.set_source_rgba(pal.warn.0, pal.warn.1, pal.warn.2, 0.96);
    cr.fill()?;
    draw_text_single_line(
        cr,
        x + 12.0,
        y + 5.0,
        (w - 20.0).max(80.0),
        &format!("Taking longer than usual ({elapsed_secs}s)…"),
        "Cantarell Bold 8.4",
        pal.warn,
    );
    draw_text_single_line(
        cr,
        x + 12.0,
        y + 21.0,
        (w - 20.0).max(80.0),
        &format!("{source_name} are slow — still loading in background."),
        "Cantarell 7.8",
        pal.ink_2,
    );
    Ok(h)
}

/// Clean human-friendly error card with a 1-click Retry button (replaces ugly raw HTTP/Winsock text).
#[allow(clippy::too_many_arguments)]
fn draw_error_retry_card(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    hover_pos: Option<(f64, f64)>,
    x: f64,
    y: f64,
    w: f64,
    heading: &str,
    message: &str,
    retry_action: UiAction,
    pal: &ThemePalette,
) -> Result<()> {
    let inner_w = (w - 24.0).max(120.0) as i32;
    let (_, mh) = measure_text(cr, message, "Cantarell 8.4", inner_w);
    let card_h = (68.0 + (mh as f64).min(90.0)).clamp(92.0, 168.0);
    draw_card_surface(cr, x, y, w, card_h, pal.bad_soft, pal.bad_line, 3.0)?;
    cr.rectangle(x + 1.0, y + 1.5, 3.0, card_h - 3.0);
    cr.set_source_rgba(pal.bad.0, pal.bad.1, pal.bad.2, 0.96);
    cr.fill()?;
    draw_text_single_line(
        cr,
        x + 12.0,
        y + 9.0,
        w - 24.0,
        heading,
        "Cantarell Bold 8.8",
        pal.bad,
    );
    draw_text_exact(
        cr,
        x + 12.0,
        y + 27.0,
        message,
        "Cantarell 8.4",
        pal.ink,
        inner_w,
    );
    draw_toned_button(
        cr,
        hitboxes,
        hover_pos,
        x + 12.0,
        y + card_h - 33.0,
        96.0,
        24.0,
        "↻ Retry",
        ButtonTone::Primary,
        retry_action,
    );
    Ok(())
}

/// In-app scrollable Changelog popup modal opened from Settings → About → Changelog.
fn render_changelog_popup(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    win_w: f64,
    win_h: f64,
    pal: &ThemePalette,
) -> Result<()> {
    // Modal captures all clicks cleanly so nothing behind the popup is accidentally clicked!
    hitboxes.clear();

    cr.rectangle(0.0, 0.0, win_w, win_h);
    cr.set_source_rgba(0.0, 0.0, 0.0, if pal.is_dark() { 0.64 } else { 0.34 });
    cr.fill()?;
    hitboxes.push(HitBox {
        x: 0.0,
        y: 0.0,
        w: win_w,
        h: win_h,
        action: UiAction::CloseChangelog,
    });

    let mw = (win_w - 72.0).clamp(520.0, 740.0);
    let mh = (win_h - 68.0).clamp(380.0, 560.0);
    let mx = ((win_w - mw) / 2.0).floor();
    let my = ((win_h - mh) / 2.0).floor();

    rounded_rect(cr, mx + 3.0, my + 4.0, mw, mh, 8.0);
    cr.set_source_rgba(0.0, 0.0, 0.0, if pal.is_dark() { 0.52 } else { 0.18 });
    cr.fill()?;
    draw_card_surface(cr, mx, my, mw, mh, pal.surface, pal.accent_line, 8.0)?;
    hitboxes.push(HitBox {
        x: mx,
        y: my,
        w: mw,
        h: mh,
        action: UiAction::OpenChangelog,
    });

    draw_section_header(cr, mx, my, mw, 42.0, pal)?;
    draw_text_exact(
        cr,
        mx + 16.0,
        my + 11.5,
        "Exalted-UI Changelog",
        "Cantarell Bold 11.2",
        pal.ink,
        220,
    );
    draw_card_surface(cr, mx + 188.0, my + 11.0, 56.0, 20.0, pal.accent_soft, pal.accent_line, 3.0)?;
    let vlay = pangocairo::functions::create_layout(cr);
    vlay.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 7.8")));
    vlay.set_text(&format!("v{APP_VERSION}"));
    let (vw, vh) = vlay.pixel_size();
    let vcol = if pal.is_dark() { pal.warn } else { pal.accent_strong };
    cr.move_to(mx + 188.0 + (56.0 - vw as f64) / 2.0, my + 11.0 + (20.0 - vh as f64) / 2.0);
    cr.set_source_rgba(vcol.0, vcol.1, vcol.2, 1.0);
    pangocairo::functions::show_layout(cr, &vlay);

    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        mx + mw - 72.0,
        my + 8.0,
        58.0,
        26.0,
        "✕ Close",
        ButtonTone::Neutral,
        UiAction::CloseChangelog,
    );

    let body_x = mx + 16.0;
    let body_y = my + 50.0;
    let body_w = mw - 38.0;
    let footer_h = 44.0;
    let body_bottom = my + mh - footer_h - 6.0;

    enum ClLine {
        Version(String),
        Section(String, Rgb),
        Bullet(String),
        Note(String),
    }
    let mut parsed: Vec<ClLine> = Vec::new();
    for raw in EMBEDDED_CHANGELOG.lines() {
        let line = raw.trim();
        if line.is_empty()
            || line.starts_with("# ")
            || line.starts_with("All notable")
            || line.starts_with("The format is")
        {
            continue;
        }
        if let Some(rest) = line.strip_prefix("## ") {
            let clean = rest.replace('[', "v").replace(']', "");
            parsed.push(ClLine::Version(clean));
        } else if let Some(rest) = line.strip_prefix("### ") {
            let col = match rest.to_ascii_lowercase().as_str() {
                "added" | "new" => pal.good,
                "fixed" => pal.warn,
                _ => pal.accent_strong,
            };
            parsed.push(ClLine::Section(rest.to_uppercase(), col));
        } else if let Some(rest) = line.strip_prefix("- ") {
            parsed.push(ClLine::Bullet(rest.replace(['*', '`'], "")));
        } else {
            parsed.push(ClLine::Note(line.replace(['*', '`'], "")));
        }
    }

    let max_skip = parsed.len().saturating_sub(6);
    let skip_n = state.changelog_scroll.min(max_skip);
    cr.save()?;
    cr.rectangle(body_x, body_y, body_w, (body_bottom - body_y).max(20.0));
    cr.clip();
    let mut cy = body_y;
    for item in parsed.iter().skip(skip_n) {
        if cy + 16.0 > body_bottom {
            break;
        }
        match item {
            ClLine::Version(v) => {
                if cy > body_y + 2.0 {
                    cy += 6.0;
                    if cy + 22.0 > body_bottom {
                        break;
                    }
                }
                draw_card_surface(cr, body_x, cy, body_w, 22.0, pal.surface_subtle, pal.line, 3.0)?;
                draw_text_single_line(
                    cr,
                    body_x + 9.0,
                    cy + 3.5,
                    body_w - 18.0,
                    v,
                    "Cantarell Bold 9.0",
                    if pal.is_dark() { pal.warn } else { pal.ink },
                );
                cy += 27.0;
            }
            ClLine::Section(sec, col) => {
                draw_text_exact(cr, body_x + 4.0, cy, sec, "JetBrains Mono Bold 7.6", *col, body_w as i32);
                cy += 16.0;
            }
            ClLine::Bullet(txt) => {
                let (_, mh) = measure_text(cr, &format!("• {txt}"), "Cantarell 8.2", (body_w - 14.0) as i32);
                if cy + mh as f64 > body_bottom {
                    break;
                }
                let (_, lh) = draw_text_exact(
                    cr,
                    body_x + 10.0,
                    cy,
                    &format!("• {txt}"),
                    "Cantarell 8.2",
                    pal.ink_2,
                    (body_w - 14.0) as i32,
                );
                cy += lh as f64 + 4.0;
            }
            ClLine::Note(txt) => {
                let (_, mh) = measure_text(cr, txt, "Cantarell 8.1", (body_w - 10.0) as i32);
                if cy + mh as f64 > body_bottom {
                    break;
                }
                let (_, lh) = draw_text_exact(
                    cr,
                    body_x + 6.0,
                    cy,
                    txt,
                    "Cantarell 8.1",
                    pal.ink_3,
                    (body_w - 10.0) as i32,
                );
                cy += lh as f64 + 4.0;
            }
        }
    }
    cr.restore()?;

    if max_skip > 0 {
        let sb_x = mx + mw - 12.0;
        let sb_h = (body_bottom - body_y).max(30.0);
        rounded_rect(cr, sb_x, body_y, 4.0, sb_h, 2.0);
        cr.set_source_rgba(pal.line.0, pal.line.1, pal.line.2, 0.55);
        cr.fill()?;
        let th = (sb_h * 0.24).max(24.0);
        let frac = skip_n as f64 / max_skip as f64;
        rounded_rect(cr, sb_x, body_y + (sb_h - th) * frac, 4.0, th, 2.0);
        cr.set_source_rgba(pal.accent_strong.0, pal.accent_strong.1, pal.accent_strong.2, 0.90);
        cr.fill()?;
    }

    let fy = my + mh - footer_h;
    draw_divider(cr, mx + 14.0, mx + mw - 14.0, fy, pal)?;
    draw_text_single_line(
        cr,
        mx + 16.0,
        fy + 14.0,
        mw - 240.0,
        "Scroll with mouse wheel · Press Esc to close",
        "Cantarell 8.0",
        pal.ink_3,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        mx + mw - 208.0,
        fy + 9.0,
        122.0,
        26.0,
        "GitHub Releases",
        ButtonTone::AccentSoft,
        UiAction::OpenUrl(GITHUB_RELEASES_URL.to_string()),
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        mx + mw - 78.0,
        fy + 9.0,
        64.0,
        26.0,
        "Close",
        ButtonTone::Primary,
        UiAction::CloseChangelog,
    );

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_simulator_item_image_box(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    item: &ParsedPoe2Item,
    icon_surface: Option<&ImageSurface>,
    pal: &ThemePalette,
) -> Result<()> {
    let (_, _, rar_accent, _) = pal.rarity_palette(&item.rarity);
    let box_bg = if pal.is_dark() { pal.bg } else { pal.surface_subtle };
    draw_card_surface(cr, x, y, w, h, box_bg, rar_accent, 2.5)?;

    // Subtle rarity inner glow frame
    rounded_rect(cr, x + 2.0, y + 2.0, w - 4.0, h - 4.0, 2.0);
    cr.set_source_rgba(rar_accent.0, rar_accent.1, rar_accent.2, if pal.is_dark() { 0.10 } else { 0.08 });
    cr.fill()?;

    if let Some(surf) = icon_surface {
        let iw = surf.width() as f64;
        let ih = surf.height() as f64;
        if iw > 0.0 && ih > 0.0 {
            let pad = 5.0;
            let avail_w = (w - pad * 2.0).max(8.0);
            let avail_h = (h - pad * 2.0).max(8.0);
            // Strictly preserve aspect ratio so the item art fits nicely and is NEVER cropped!
            let scale = (avail_w / iw).min(avail_h / ih);
            let dw = iw * scale;
            let dh = ih * scale;
            let dx = x + (w - dw) / 2.0;
            let dy = y + (h - dh) / 2.0;
            cr.save()?;
            cr.translate(dx, dy);
            cr.scale(scale, scale);
            cr.set_source_surface(surf, 0.0, 0.0)?;
            cr.source().set_filter(cairo::Filter::Best);
            cr.paint()?;
            cr.restore()?;
            return Ok(());
        }
    }

    // Modern shimmer skeleton placeholder while official PoE2 PNG loads or offline
    let _ = item;
    draw_skeleton_artwork(cr, x + 3.0, y + 3.0, w - 6.0, h - 6.0, pal)?;
    Ok(())
}

fn draw_price_estimate_box(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    est: &PriceEstimate,
    eco: Option<&crate::trade::EconomyItem>,
) -> Result<()> {
    let pal = active_palette();
    let (bg, bd) = if est.price_fixer_suspected {
        (pal.warn_soft, pal.warn_line)
    } else {
        (pal.good_soft, pal.good_line)
    };
    draw_card_surface(cr, x, y, w, h, bg, bd, 3.0)?;

    let chart_w = 136.0;
    let text_max = (w - chart_w - 22.0).max(120.0);
    let est_line = format!("Est: {}  [{}]", est.median_label, est.confidence);
    draw_text_single_line(
        cr,
        x + 10.0,
        y + 6.0,
        text_max,
        &est_line,
        "JetBrains Mono Bold 9.4",
        if est.price_fixer_suspected { pal.warn } else { pal.good },
    );
    let sub = if est.price_fixer_suspected {
        format!("⚠ Outlier trimmed · Fair: {}", est.range_label)
    } else {
        format!("Fair ({} listed): {}", est.sample_count, est.range_label)
    };
    draw_text_single_line(
        cr,
        x + 10.0,
        y + 27.0,
        text_max,
        &sub,
        "Cantarell 8.2",
        if est.price_fixer_suspected { pal.warn } else { pal.ink_2 },
    );

    // ── Last 7 Days Price Trend Line Graph (replaces vertical bars so direction is instantly obvious!) ──
    let (points, pct_opt) = match eco {
        Some(e) if e.sparkline.len() >= 2 => (e.sparkline.as_slice(), Some(e.sparkline_change)),
        _ => (est.trend_points.as_slice(), est.trend_pct),
    };
    let gx = x + w - chart_w - 7.0;
    let gy = y + 5.0;
    let gh = h - 10.0;
    draw_card_surface(
        cr,
        gx,
        gy,
        chart_w,
        gh,
        if pal.is_dark() { pal.bg } else { pal.surface },
        pal.line,
        2.5,
    )?;

    let trend_dir = pct_opt.unwrap_or_else(|| {
        if points.len() >= 2 {
            points[points.len() - 1] - points[0]
        } else {
            0.0
        }
    });
    let (line_col, trend_badge) = if trend_dir > 1.5 {
        let b = pct_opt
            .map(|p| format!("7d ▲ +{:.0}%", p.abs()))
            .unwrap_or_else(|| "7d ▲ High".to_string());
        (pal.good, b)
    } else if trend_dir < -1.5 {
        let b = pct_opt
            .map(|p| format!("7d ▼ -{:.0}%", p.abs()))
            .unwrap_or_else(|| "7d ▼ Low".to_string());
        (pal.bad, b)
    } else {
        (pal.warn, "7d ● Flat".to_string())
    };

    // Subtle horizontal dashed mid-line reference
    let pad_x = 6.0;
    let plot_top = gy + 14.0;
    let plot_bot = gy + gh - 5.0;
    let plot_h = (plot_bot - plot_top).max(12.0);
    let plot_w = (chart_w - pad_x * 2.0).max(20.0);
    let mid_y = plot_top + plot_h * 0.5;
    cr.save()?;
    cr.set_dash(&[2.5, 2.5], 0.0);
    cr.set_source_rgba(pal.line_2.0, pal.line_2.1, pal.line_2.2, 0.70);
    cr.set_line_width(0.8);
    cr.move_to(gx + pad_x, mid_y);
    cr.line_to(gx + chart_w - pad_x, mid_y);
    cr.stroke()?;
    cr.restore()?;

    // Compact `7d ▲/▼` badge right at top-left of line graph box
    draw_text_single_line(
        cr,
        gx + 5.0,
        gy + 1.5,
        chart_w - 10.0,
        &trend_badge,
        "JetBrains Mono Bold 6.9",
        line_col,
    );

    if points.len() >= 2 {
        let min_v = points.iter().copied().fold(f64::INFINITY, f64::min);
        let max_v = points.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let span = (max_v - min_v).max(1e-6);
        let is_flat = (max_v - min_v) < 1e-6;

        let pt_xy = |idx: usize, v: f64| -> (f64, f64) {
            let px = gx + pad_x + (idx as f64 / (points.len() - 1) as f64) * plot_w;
            let norm = if is_flat { 0.5 } else { (v - min_v) / span };
            let py = plot_bot - norm * plot_h;
            (px, py)
        };

        // Soft gradient area fill beneath the 7-day trend line
        let grad = cairo::LinearGradient::new(gx, plot_top, gx, plot_bot);
        grad.add_color_stop_rgba(0.0, line_col.0, line_col.1, line_col.2, 0.26);
        grad.add_color_stop_rgba(1.0, line_col.0, line_col.1, line_col.2, 0.02);
        for (i, &v) in points.iter().enumerate() {
            let (px, py) = pt_xy(i, v);
            if i == 0 {
                cr.move_to(px, plot_bot);
                cr.line_to(px, py);
            } else {
                cr.line_to(px, py);
            }
        }
        cr.line_to(gx + pad_x + plot_w, plot_bot);
        cr.close_path();
        cr.set_source(&grad)?;
        cr.fill()?;

        // Crisp 7-day trend line stroke + start/end data dots
        cr.set_source_rgba(line_col.0, line_col.1, line_col.2, 0.98);
        cr.set_line_width(1.85);
        let mut last_pt = (gx + pad_x, mid_y);
        for (i, &v) in points.iter().enumerate() {
            let (px, py) = pt_xy(i, v);
            if i == 0 {
                cr.move_to(px, py);
            } else {
                cr.line_to(px, py);
            }
            last_pt = (px, py);
        }
        cr.stroke()?;
        cr.arc(last_pt.0, last_pt.1, 2.5, 0.0, std::f64::consts::TAU);
        cr.fill()?;
    } else {
        draw_text_single_line(
            cr,
            gx + 6.0,
            plot_top + 4.0,
            chart_w - 12.0,
            "Collecting 7d data...",
            "Cantarell 7.2",
            pal.ink_3,
        );
    }

    Ok(())
}

fn render_tab_item_info(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();
    let has_inspect = state.waystone_report.is_some() || state.item_info_parsed.is_some();

    // ── Top Bar mirroring Market: Segmented Switcher (`Search | Results | History | [Inspect]`) + Search Box ──
    let res_lbl = match &state.info_db_result {
        Some(r) => format!("Results ({})", r.entries.len()),
        None => "Results".to_string(),
    };
    let hist_total = state.widgets.info_db_history.len() + state.widgets.info_history.len();
    let hist_lbl = if hist_total > 0 {
        format!("History ({hist_total})")
    } else {
        "History".to_string()
    };
    let seg_track_w = if has_inspect { 268.0 } else { 212.0 };
    draw_segmented_track(cr, x, y, seg_track_w, 28.0, 8.0, &pal)?;
    let mut sub_tabs: Vec<(&str, f64, InfoSubTab)> = vec![
        ("Search", 52.0, InfoSubTab::Search),
        (&res_lbl, 76.0, InfoSubTab::Results),
        (&hist_lbl, 76.0, InfoSubTab::History),
    ];
    if has_inspect {
        sub_tabs.push(("Inspect", 56.0, InfoSubTab::Inspect));
    }
    let mut sx = x + 3.0;
    for (lbl, sw, sub) in sub_tabs {
        let on = state.info_subtab == sub;
        if on {
            draw_segmented_active(cr, sx, y + 2.5, sw, 23.0, 6.0, &pal)?;
        }
        let lay = pangocairo::functions::create_layout(cr);
        lay.set_font_description(Some(&cached_font_desc(if on {
            "Cantarell Bold 8.2"
        } else {
            "Cantarell 8.2"
        })));
        lay.set_text(lbl);
        let (tw, th) = lay.pixel_size();
        let col = if on {
            if pal.is_dark() { pal.warn } else { pal.ink }
        } else {
            pal.ink_2
        };
        cr.move_to(sx + (sw - tw as f64) / 2.0, y + (28.0 - th as f64) / 2.0);
        cr.set_source_rgba(col.0, col.1, col.2, 1.0);
        pangocairo::functions::show_layout(cr, &lay);
        hitboxes.push(HitBox {
            x: sx,
            y,
            w: sw,
            h: 28.0,
            action: UiAction::SetInfoSubTab(sub),
        });
        sx += sw + 1.0;
    }

    let inp_x = x + seg_track_w + 8.0;
    let right_w = 136.0;
    let inp_w = (w - seg_track_w - 8.0 - right_w - 6.0).max(160.0);
    let focused = state.text_focus == TextFocus::InfoDbSearch;
    draw_input_box(cr, inp_x, y, inp_w, 28.0, focused, &pal)?;
    hitboxes.push(HitBox {
        x: inp_x,
        y,
        w: inp_w,
        h: 28.0,
        action: UiAction::FocusInfoDbSearch,
    });
    draw_reactive_input_text(
        cr,
        inp_x + 9.0,
        y,
        inp_w - 18.0,
        28.0,
        &state.info_db_query,
        "Search anything: fire, spirit, ms, stun, rings, skills, bosses...",
        "Cantarell 9.0",
        focused,
        state.text_selected_all,
        state.cursor_visible,
        pal.ink,
        &pal,
    )?;

    let bx = inp_x + inp_w + 6.0;
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        bx,
        y,
        78.0,
        28.0,
        if state.info_db_is_searching { "Searching..." } else { "Search" },
        ButtonTone::Primary,
        UiAction::ExecuteInfoDbSearch,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        bx + 82.0,
        y,
        54.0,
        28.0,
        "Clear",
        ButtonTone::Neutral,
        UiAction::ClearInfoDbSearch,
    );

    let body_y = y + 35.0;
    let body_h = (h - 35.0).max(160.0);

    match state.info_subtab {
        InfoSubTab::Search => {
            render_info_db_search_home(cr, hitboxes, state, x, body_y, w, body_h)
        }
        InfoSubTab::Results => {
            render_info_db_results_view(cr, hitboxes, state, x, body_y, w, body_h)
        }
        InfoSubTab::History => {
            render_info_db_history_view(cr, hitboxes, state, x, body_y, w, body_h)
        }
        InfoSubTab::Inspect => {
            if let Some(ref rep) = state.waystone_report {
                render_waystone_checker(cr, hitboxes, state, rep, x, body_y, w, body_h)
            } else if let (Some(ref item), Some(ref raw)) =
                (&state.item_info_parsed, &state.item_info_raw)
            {
                render_in_game_item_inspect(cr, hitboxes, state, item, raw, x, body_y, w, body_h)
            } else {
                render_info_db_search_home(cr, hitboxes, state, x, body_y, w, body_h)
            }
        }
    }
}

fn source_category_style(cat: SourceCategory, pal: &ThemePalette) -> (Rgb, Rgb, Rgb, &'static str) {
    match cat {
        SourceCategory::Quest => (pal.warn_soft, pal.warn_line, pal.warn, "QUEST REWARD / SOURCE"),
        SourceCategory::MobOrBoss => (pal.bad_soft, pal.bad_line, pal.bad, "BOSS / MOB DROP"),
        SourceCategory::Mechanic => (pal.accent_soft, pal.accent_line, pal.accent_strong, "ACTIVITY REWARD"),
        SourceCategory::GlobalDrop => (pal.good_soft, pal.good_line, pal.good, "WORLD DROP"),
        SourceCategory::Gemcutting => (pal.accent_soft, pal.accent_line, pal.accent_strong, "GEMCUTTING · UNCUT GEM"),
        SourceCategory::GrantedSkill => (pal.warn_soft, pal.warn_line, pal.warn, "GRANTED SKILL SOURCE"),
        SourceCategory::VendorOrSpecial => (pal.surface_2, pal.line_2, pal.ink_2, "SPECIAL SOURCE"),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_wiki_entry_icon(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    entry: &WikiDbEntry,
    icon_surface: Option<&ImageSurface>,
    pal: &ThemePalette,
) -> Result<()> {
    let (_, _, rar_accent, _) = pal.rarity_palette(&entry.rarity);
    let box_bg = if pal.is_dark() { pal.bg } else { pal.surface_subtle };
    draw_card_surface(cr, x, y, w, h, box_bg, rar_accent, 2.5)?;
    rounded_rect(cr, x + 1.5, y + 1.5, w - 3.0, h - 3.0, 2.0);
    cr.set_source_rgba(
        rar_accent.0,
        rar_accent.1,
        rar_accent.2,
        if pal.is_dark() { 0.11 } else { 0.08 },
    );
    cr.fill()?;

    if let Some(surf) = icon_surface {
        let iw = surf.width() as f64;
        let ih = surf.height() as f64;
        if iw > 0.0 && ih > 0.0 {
            let pad = 3.0;
            let scale = ((w - pad * 2.0) / iw).min((h - pad * 2.0) / ih);
            let dw = iw * scale;
            let dh = ih * scale;
            cr.save()?;
            cr.translate(x + (w - dw) / 2.0, y + (h - dh) / 2.0);
            cr.scale(scale, scale);
            cr.set_source_surface(surf, 0.0, 0.0)?;
            cr.source().set_filter(cairo::Filter::Best);
            cr.paint()?;
            cr.restore()?;
            return Ok(());
        }
    }

    // Sleek animated skeleton artwork placeholder while PNG caches
    draw_skeleton_artwork(cr, x + 2.0, y + 2.0, w - 4.0, h - 4.0, pal)?;
    Ok(())
}

/// Default Info view when no search is active: full-width shortcut banner, sleek filter strip & history!
fn render_info_db_search_home(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();

    // Full-width shortcut prompt row using the user's configured Info shortcut (default Ctrl+W)
    let info_binding = &state.widgets.hotkeys.item_info;
    let info_key = info_binding.display_label();
    let info_prompt = if info_binding.is_unbound() {
        "Set an Item Info shortcut in Settings → General to inspect hovered items & Waystones"
            .to_string()
    } else {
        format!("To inspect an item or Waystone, hover it in Path of Exile 2 and press {info_key}")
    };
    let banner_h = 36.0;
    draw_shortcut_banner_row(
        cr,
        x,
        y,
        w,
        banner_h,
        &info_key,
        &info_prompt,
        "LB + →",
        &pal,
    )?;

    // Sleek single-row filter pills (minimalist, zero wasted vertical space!)
    let pill_y = y + banner_h + 7.0;
    let pill_h = 24.0;
    let gap = 6.0;
    let pills = InfoDbFilter::ALL;
    let pw = ((w - gap * (pills.len() as f64 - 1.0)) / pills.len() as f64).floor();
    for (i, &f) in pills.iter().enumerate() {
        let on = state.info_db_filter == f;
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + i as f64 * (pw + gap),
            pill_y,
            pw,
            pill_h,
            f.label(),
            if on { ButtonTone::Primary } else { ButtonTone::Neutral },
            UiAction::SetInfoDbFilter(f),
        );
    }

    // History Card below filters (shows recent DB searches + recent inspected items!)
    let hy = pill_y + pill_h + 8.0;
    let hh = (h - (hy - y)).max(120.0);
    render_info_history_card(cr, hitboxes, state, x, hy, w, hh, true)
}

/// Dedicated full-height `Info → History` view (mirrors `Market → History` so search & inspect
/// history is ALWAYS 1 click away from Results, Inspect, or Search!).
fn render_info_db_history_view(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    render_info_history_card(cr, hitboxes, state, x, y, w, h, false)
}

#[allow(clippy::too_many_arguments)]
fn render_info_history_card(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    hy: f64,
    w: f64,
    hh: f64,
    show_examples_when_empty: bool,
) -> Result<()> {
    let pal = active_palette();
    let pad = 14.0;
    let cw = w - pad * 2.0;
    draw_card_surface(cr, x, hy, w, hh, pal.surface, pal.line, 3.0)?;
    draw_section_header(cr, x, hy, w, 26.0, &pal)?;
    let total_count = state.widgets.info_db_history.len() + state.widgets.info_history.len();
    let hdr_lbl = if total_count > 0 {
        format!("▾ RECENT SEARCHES & CHECKS ({total_count})")
    } else {
        "▾ RECENT SEARCHES & CHECKS".to_string()
    };
    draw_text_exact(
        cr,
        x + pad,
        hy + 6.5,
        &hdr_lbl,
        "Cantarell Bold 8.0",
        if pal.is_dark() { pal.warn } else { pal.ink_2 },
        280,
    );
    let has_any_hist = total_count > 0;
    if has_any_hist {
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + w - pad - 56.0,
            hy + 3.5,
            56.0,
            19.0,
            "Clear",
            ButtonTone::BadSoft,
            UiAction::ClearInfoDbHistory,
        );
    }

    if !has_any_hist {
        if !show_examples_when_empty {
            draw_text_exact(
                cr,
                x + pad,
                hy + 42.0,
                "No Info searches or item checks recorded yet. Search any keyword above (e.g. Candlemaker, Herald, spirit, ms, ring) or hover an item in-game and press Ctrl + W — every search is saved here automatically.",
                "Cantarell 8.8",
                pal.ink_2,
                cw as i32,
            );
            return Ok(());
        }
        draw_text_single_line(
            cr,
            x + pad,
            hy + 38.0,
            cw,
            "Type any single keyword — stat, item type, skill, boss, or quest — then click Shop Market on any match:",
            "Cantarell 8.6",
            pal.ink_2,
        );
        let examples: [(&str, &str, InfoDbFilter); 8] = [
            ("Spirit", "Gear & Gems", InfoDbFilter::All),
            ("Movement Speed", "Speed Gear", InfoDbFilter::All),
            ("Fire", "Skills & Items", InfoDbFilter::All),
            ("Ignite", "Ailment Build", InfoDbFilter::All),
            ("Stun", "Melee & Mods", InfoDbFilter::All),
            ("Minion", "Summon Gear", InfoDbFilter::All),
            ("Ingenuity", "Boss Drop", InfoDbFilter::Unique),
            ("Book of Specialisation", "Quests", InfoDbFilter::Quest),
        ];
        let eg = 8.0;
        let ew = ((cw - eg * 3.0) / 4.0).floor();
        for (i, (q, hint, filt)) in examples.iter().enumerate() {
            let col = i % 4;
            let row = i / 4;
            let ex = x + pad + col as f64 * (ew + eg);
            let ey = hy + 64.0 + row as f64 * 48.0;
            let lbl = format!("{q}\n{hint}");
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                ex,
                ey,
                ew,
                40.0,
                &lbl,
                ButtonTone::AccentSoft,
                UiAction::QuickInfoDbSearch {
                    query: (*q).to_string(),
                    filter: *filt,
                },
            );
        }
        draw_text_single_line(
            cr,
            x + pad,
            hy + 170.0,
            cw,
            "Shortcuts supported: ms, es, hp, crit, mf, armor, thorns, fire ring, breach — or hover an item + Ctrl + W.",
            "Cantarell 8.1",
            pal.ink_3,
        );
        return Ok(());
    }

    // Build unified scrollable history rows (Database Searches first, then Ctrl+W Inspected Items)
    enum HistRow<'a> {
        Db(usize, &'a InfoDbHistoryEntry),
        Inspect(usize, &'a ItemHistoryEntry),
    }
    let mut rows: Vec<HistRow> = Vec::new();
    for (idx, e) in state.widgets.info_db_history.iter().enumerate() {
        rows.push(HistRow::Db(idx, e));
    }
    for (idx, e) in state.widgets.info_history.iter().enumerate() {
        rows.push(HistRow::Inspect(idx, e));
    }

    let mut ry = hy + 34.0;
    let row_h = 43.0;
    let skip_n = state
        .info_history_scroll
        .min(rows.len().saturating_sub(1));
    for item in rows.iter().skip(skip_n) {
        if ry + row_h > hy + hh - 8.0 {
            break;
        }
        let del_w = 24.0;
        let click_w = cw - del_w - 6.0;
        let is_hov = state.hover_pos.is_some_and(|(mx, my)| {
            mx >= x + pad && mx <= x + pad + click_w && my >= ry && my <= ry + row_h - 4.0
        });
        let row_bg = if is_hov {
            pal.hover
        } else if pal.is_dark() {
            pal.bg
        } else {
            pal.surface_subtle
        };
        let row_bd = if is_hov { pal.line_hover } else { pal.line };
        draw_card_surface(cr, x + pad, ry, click_w, row_h - 4.0, row_bg, row_bd, 2.5)?;

        match item {
            HistRow::Db(idx, e) => {
                let f = InfoDbFilter::from_id(&e.filter_id);
                let accent = match f {
                    InfoDbFilter::Quest => pal.warn,
                    InfoDbFilter::BossOrMob => pal.bad,
                    InfoDbFilter::Unique => pal.rarity_palette("Unique").2,
                    _ => pal.accent_strong,
                };
                cr.rectangle(x + pad + 1.0, ry + 1.5, 3.0, row_h - 7.0);
                cr.set_source_rgba(accent.0, accent.1, accent.2, 0.96);
                cr.fill()?;

                let tlay = pangocairo::functions::create_layout(cr);
                tlay.set_font_description(Some(&cached_font_desc("JetBrains Mono 7.6")));
                tlay.set_text(&e.timestamp);
                let (ttw, _) = tlay.pixel_size();
                let ts_x = x + pad + click_w - 10.0 - ttw as f64;
                cr.move_to(ts_x, ry + 5.0);
                cr.set_source_rgba(pal.ink_3.0, pal.ink_3.1, pal.ink_3.2, 1.0);
                pangocairo::functions::show_layout(cr, &tlay);

                draw_text_single_line(
                    cr,
                    x + pad + 12.0,
                    ry + 4.0,
                    (ts_x - (x + pad + 20.0)).max(120.0),
                    &e.label,
                    "Cantarell Bold 8.9",
                    pal.ink,
                );
                draw_text_single_line(
                    cr,
                    x + pad + 12.0,
                    ry + 21.0,
                    click_w - 24.0,
                    &format!("DB Search · {} · {}", f.label(), e.summary),
                    "Cantarell 8.0",
                    pal.ink_2,
                );

                hitboxes.push(HitBox {
                    x: x + pad,
                    y: ry,
                    w: click_w,
                    h: row_h - 4.0,
                    action: UiAction::RunInfoDbHistoryItem(*idx),
                });
                draw_toned_button(
                    cr,
                    hitboxes,
                    state.hover_pos,
                    x + pad + click_w + 6.0,
                    ry + 7.0,
                    del_w,
                    24.0,
                    "×",
                    ButtonTone::BadSoft,
                    UiAction::DeleteInfoDbHistoryItem(*idx),
                );
            }
            HistRow::Inspect(idx, e) => {
                let (_, _, rar_accent, rar_title) = pal.rarity_palette(&e.rarity);
                let accent = if e.summary.contains("DEADLY") {
                    pal.bad
                } else if e.summary.contains("CAUTION") {
                    pal.warn
                } else if e.summary.contains("SAFE") {
                    pal.good
                } else {
                    rar_accent
                };
                cr.rectangle(x + pad + 1.0, ry + 1.5, 3.0, row_h - 7.0);
                cr.set_source_rgba(accent.0, accent.1, accent.2, 0.96);
                cr.fill()?;

                let tlay = pangocairo::functions::create_layout(cr);
                tlay.set_font_description(Some(&cached_font_desc("JetBrains Mono 7.6")));
                tlay.set_text(&e.timestamp);
                let (ttw, _) = tlay.pixel_size();
                let ts_x = x + pad + click_w - 10.0 - ttw as f64;
                cr.move_to(ts_x, ry + 5.0);
                cr.set_source_rgba(pal.ink_3.0, pal.ink_3.1, pal.ink_3.2, 1.0);
                pangocairo::functions::show_layout(cr, &tlay);

                draw_text_single_line(
                    cr,
                    x + pad + 12.0,
                    ry + 4.0,
                    (ts_x - (x + pad + 20.0)).max(120.0),
                    &e.title,
                    "Cantarell Bold 8.9",
                    rar_title,
                );
                draw_text_single_line(
                    cr,
                    x + pad + 12.0,
                    ry + 21.0,
                    click_w - 24.0,
                    &format!("In-Game Inspect · {} · {}", e.slot, e.summary),
                    "Cantarell 8.0",
                    pal.ink_3,
                );

                hitboxes.push(HitBox {
                    x: x + pad,
                    y: ry,
                    w: click_w,
                    h: row_h - 4.0,
                    action: UiAction::OpenInfoHistoryItem(*idx),
                });
                draw_toned_button(
                    cr,
                    hitboxes,
                    state.hover_pos,
                    x + pad + click_w + 6.0,
                    ry + 7.0,
                    del_w,
                    24.0,
                    "×",
                    ButtonTone::BadSoft,
                    UiAction::DeleteInfoHistoryItem(*idx),
                );
            }
        }
        ry += row_h;
    }

    Ok(())
}

/// 2-Column PoE2 Database Results + Exact Acquisition / Drop Source Inspector (mirrors Market Results!).
fn render_info_db_results_view(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();

    // Slim top strip: `◀ History` + compact quick filter toggles
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x,
        y,
        82.0,
        22.0,
        "◀ History",
        ButtonTone::Neutral,
        UiAction::SetInfoSubTab(InfoSubTab::History),
    );
    let mut fx = x + 88.0;
    for &f in InfoDbFilter::ALL {
        let fw = match f {
            InfoDbFilter::All => 34.0,
            InfoDbFilter::Unique => 52.0,
            InfoDbFilter::Quest => 48.0,
            InfoDbFilter::BossOrMob => 72.0,
            InfoDbFilter::Gems => 84.0,
            InfoDbFilter::Currency => 62.0,
        };
        if fx + fw > x + w - 2.0 {
            break;
        }
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            fx,
            y,
            fw,
            22.0,
            f.label(),
            if state.info_db_filter == f {
                ButtonTone::Primary
            } else {
                ButtonTone::Neutral
            },
            UiAction::SetInfoDbFilter(f),
        );
        fx += fw + 4.0;
    }

    let split_y = y + 28.0;
    let split_h = (h - 28.0).max(160.0);
    let left_w = (w * 0.43).clamp(290.0, 410.0);
    let right_x = x + left_w + 10.0;
    let right_w = w - left_w - 10.0;

    // ── LEFT PANEL: DATABASE MATCHES ──
    draw_card_surface(cr, x, split_y, left_w, split_h, pal.surface, pal.line, 2.5)?;
    draw_section_header(cr, x, split_y, left_w, 23.0, &pal)?;
    let list_hdr = if state.info_db_is_searching {
        "▾ POE2 DATABASE  ·  ● Searching...".to_string()
    } else if let Some(ref res) = state.info_db_result {
        let spd = if res.from_cache {
            "⚡ cached".to_string()
        } else {
            format!("{}ms", res.elapsed_ms)
        };
        format!("▾ MATCHES ({} · {spd})", res.entries.len())
    } else {
        "▾ NO SEARCH YET".to_string()
    };
    draw_text_exact(
        cr,
        x + 10.0,
        split_y + 5.0,
        &list_hdr,
        "Cantarell Bold 8.0",
        if state.info_db_is_searching {
            pal.accent_strong
        } else if pal.is_dark() {
            pal.warn
        } else {
            pal.ink_2
        },
        (left_w - 20.0) as i32,
    );

    if let Some(ref err) = state.info_db_error {
        draw_error_retry_card(
            cr,
            hitboxes,
            state.hover_pos,
            x + 8.0,
            split_y + 32.0,
            left_w - 16.0,
            "Could not reach PoE2 Wiki database",
            err,
            UiAction::ExecuteInfoDbSearch,
            &pal,
        )?;
    } else if state.info_db_is_searching && state.info_db_result.is_none() {
        let mut sy = split_y + 30.0;
        if let Some(secs) = state
            .info_db_search_started_at
            .map(|t| t.elapsed().as_secs())
            .filter(|&s| s >= 4)
        {
            let bh = draw_slow_loading_notice(
                cr,
                x + 8.0,
                sy,
                left_w - 16.0,
                secs,
                "PoE2 Wiki servers",
                &pal,
            )?;
            sy += bh + 8.0;
        } else {
            draw_text_single_line(
                cr,
                x + 10.0,
                sy,
                left_w - 20.0,
                "Searching live PoE2 database for drops, skills & quests...",
                "Cantarell 8.3",
                pal.ink_2,
            );
            sy += 20.0;
        }
        draw_skeleton_list_rows(
            cr,
            x + 6.0,
            sy,
            left_w - 12.0,
            split_y + split_h - 6.0,
            46.0,
            &pal,
        )?;
    } else if let Some(ref res) = state.info_db_result {
        let mut list_top_override = split_y + 28.0;
        if state.info_db_is_searching {
            if let Some(secs) = state
                .info_db_search_started_at
                .map(|t| t.elapsed().as_secs())
                .filter(|&s| s >= 4)
            {
                let bh = draw_slow_loading_notice(
                    cr,
                    x + 6.0,
                    list_top_override,
                    left_w - 12.0,
                    secs,
                    "PoE2 Wiki servers",
                    &pal,
                )?;
                list_top_override += bh + 6.0;
            }
        }
        if res.entries.is_empty() {
            draw_text_exact(
                cr,
                x + 10.0,
                list_top_override + 8.0,
                "No matches found. Try a single keyword like fire, spirit, ms, crit, stun, ring, or switch filter to All.",
                "Cantarell 8.8",
                pal.ink_3,
                (left_w - 20.0) as i32,
            );
        } else {
            let list_top = list_top_override;
            let list_bottom = split_y + split_h - 6.0;
            let row_h = 46.0;
            let vis_cap = (((list_bottom - list_top) / row_h).floor().max(1.0)) as usize;
            let max_skip = res.entries.len().saturating_sub(vis_cap);
            let skip_n = state.info_db_scroll.min(max_skip);
            let needs_sb = res.entries.len() > vis_cap;
            let row_w = left_w - 12.0 - if needs_sb { 6.0 } else { 0.0 };

            let mut ry = list_top;
            for (idx, e) in res.entries.iter().enumerate().skip(skip_n).take(vis_cap) {
                if ry + row_h > list_bottom + 2.0 {
                    break;
                }
                let is_sel = state.info_db_selected_idx == Some(idx);
                let is_hov = state.hover_pos.is_some_and(|(mx, my)| {
                    mx >= x + 6.0 && mx <= x + 6.0 + row_w && my >= ry && my <= ry + row_h - 3.0
                });
                let (_, _, rar_accent, rar_title) = pal.rarity_palette(&e.rarity);
                let (badge_bg, badge_bd, badge_fg, _) =
                    source_category_style(e.source_category, &pal);

                let (row_bg, row_bd) = if is_sel {
                    (pal.accent_soft, pal.accent_line)
                } else if is_hov {
                    (pal.hover, pal.line_hover)
                } else {
                    (pal.bg, pal.line)
                };
                rounded_rect(cr, x + 6.0, ry, row_w, row_h - 3.0, 2.5);
                cr.set_source_rgba(row_bg.0, row_bg.1, row_bg.2, 0.99);
                cr.fill_preserve()?;
                cr.set_source_rgba(
                    row_bd.0,
                    row_bd.1,
                    row_bd.2,
                    if is_sel { 0.98 } else { 0.90 },
                );
                cr.set_line_width(if is_sel { 1.25 } else { 0.95 });
                cr.stroke()?;

                cr.rectangle(x + 7.0, ry + 1.0, 3.0, row_h - 5.0);
                cr.set_source_rgba(rar_accent.0, rar_accent.1, rar_accent.2, 0.98);
                cr.fill()?;

                let icon_surf = e
                    .icon_cache_key
                    .as_deref()
                    .and_then(|k| state.icon_surfaces.get(k));
                draw_wiki_entry_icon(cr, x + 13.0, ry + 5.0, 33.0, 33.0, e, icon_surf, &pal)?;

                // Source badge pill on top-right
                let b_txt = e.source_category.badge();
                let blay = pangocairo::functions::create_layout(cr);
                blay.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 6.8")));
                blay.set_text(b_txt);
                let (btw, bth) = blay.pixel_size();
                let bw = btw as f64 + 8.0;
                let bx = x + 6.0 + row_w - 6.0 - bw;
                rounded_rect(cr, bx, ry + 4.5, bw, 14.5, 2.5);
                cr.set_source_rgba(badge_bg.0, badge_bg.1, badge_bg.2, 0.98);
                cr.fill_preserve()?;
                cr.set_source_rgba(badge_bd.0, badge_bd.1, badge_bd.2, 0.90);
                cr.set_line_width(0.8);
                cr.stroke()?;
                cr.move_to(bx + 4.0, ry + 4.5 + (14.5 - bth as f64) / 2.0);
                cr.set_source_rgba(badge_fg.0, badge_fg.1, badge_fg.2, 1.0);
                pangocairo::functions::show_layout(cr, &blay);

                let text_x = x + 52.0;
                let title_w = (bx - text_x - 6.0).max(60.0);
                draw_text_single_line(
                    cr,
                    text_x,
                    ry + 4.0,
                    title_w,
                    &e.name,
                    "Cantarell Bold 8.7",
                    rar_title,
                );
                let (sub_txt, sub_col) = if let Some(ref reason) = e.match_reason {
                    (
                        format!("✦ {reason}"),
                        if pal.is_dark() { pal.accent_strong } else { pal.accent },
                    )
                } else {
                    (e.source_short.clone(), pal.ink_2)
                };
                draw_text_single_line(
                    cr,
                    text_x,
                    ry + 22.0,
                    (x + 6.0 + row_w - 8.0 - text_x).max(80.0),
                    &sub_txt,
                    "Cantarell 7.8",
                    sub_col,
                );

                hitboxes.push(HitBox {
                    x: x + 6.0,
                    y: ry,
                    w: row_w,
                    h: row_h - 3.0,
                    action: UiAction::SelectInfoDbEntry(idx),
                });
                ry += row_h;
            }

            if needs_sb && max_skip > 0 {
                let sb_x = x + left_w - 7.5;
                let sb_h = (list_bottom - list_top).max(24.0);
                rounded_rect(cr, sb_x, list_top, 3.5, sb_h, 1.8);
                cr.set_source_rgba(pal.line.0, pal.line.1, pal.line.2, 0.55);
                cr.fill()?;
                let ratio = (vis_cap as f64 / res.entries.len() as f64).clamp(0.16, 0.90);
                let th = (sb_h * ratio).max(16.0);
                let frac = skip_n as f64 / max_skip as f64;
                rounded_rect(cr, sb_x, list_top + (sb_h - th) * frac, 3.5, th, 1.8);
                let tc = if pal.is_dark() { pal.line_hover } else { pal.ink_3 };
                cr.set_source_rgba(tc.0, tc.1, tc.2, 0.92);
                cr.fill()?;
            }
        }
    } else if state.info_db_is_searching {
        draw_text_exact(
            cr,
            x + 10.0,
            split_y + 36.0,
            "Searching live PoE2 database for exact quests, bosses, mobs & drops...",
            "Cantarell 8.8",
            pal.ink_2,
            (left_w - 20.0) as i32,
        );
    } else {
        draw_text_exact(
            cr,
            x + 10.0,
            split_y + 36.0,
            "Type an item, quest, boss, or monster above and click Search.",
            "Cantarell 8.8",
            pal.ink_3,
            (left_w - 20.0) as i32,
        );
    }

    // ── RIGHT PANEL: ITEM & EXACT DROP / QUEST / MOB INSPECTOR ──
    let selected_entry = state.info_db_selected_idx.and_then(|idx| {
        state
            .info_db_result
            .as_ref()
            .and_then(|r| r.entries.get(idx))
    });
    if let Some(entry) = selected_entry {
        render_info_db_entry_inspector(cr, hitboxes, state, entry, right_x, split_y, right_w, split_h)?;
    } else {
        let box_fill = if pal.is_dark() { pal.bg } else { pal.surface };
        draw_card_surface(cr, right_x, split_y, right_w, split_h, box_fill, pal.line, 2.5)?;
        draw_text_exact(
            cr,
            right_x + 16.0,
            split_y + 18.0,
            "Select any item on the left to see exactly where to find it — quests, NPCs, bosses, monsters, zones, and drop area levels.",
            "Cantarell 9.0",
            pal.ink_3,
            (right_w - 32.0) as i32,
        );
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn render_info_db_entry_inspector(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    entry: &WikiDbEntry,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();
    let box_fill = if pal.is_dark() { pal.bg } else { pal.surface };
    draw_card_surface(cr, x, y, w, h, box_fill, pal.line_2, 2.5)?;

    let pad = 12.0;
    let cw = w - pad * 2.0;
    let mut cur_y = y + 10.0;

    // ── Official PoE2 Trade-Style Header Banner (Rarity-Tinted Full Width) ──
    let (rar_bg, rar_bd, rar_accent, rar_title) = pal.rarity_palette(&entry.rarity);
    let (badge_bg, badge_bd, badge_fg, source_heading) =
        source_category_style(entry.source_category, &pal);
    let banner_h = 42.0;
    draw_card_surface(cr, x + pad, cur_y, cw, banner_h, rar_bg, rar_bd, 2.5)?;
    cr.rectangle(x + pad + 1.0, cur_y + 1.0, 3.0, banner_h - 2.0);
    cr.set_source_rgba(rar_accent.0, rar_accent.1, rar_accent.2, 0.98);
    cr.fill()?;

    let b_txt = entry.source_category.badge();
    let blay = pangocairo::functions::create_layout(cr);
    blay.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 7.2")));
    blay.set_text(b_txt);
    let (btw, bth) = blay.pixel_size();
    let bw = btw as f64 + 12.0;
    let bx = x + pad + cw - 8.0 - bw;
    rounded_rect(cr, bx, cur_y + 5.0, bw, 17.0, 3.0);
    cr.set_source_rgba(badge_bg.0, badge_bg.1, badge_bg.2, 0.98);
    cr.fill_preserve()?;
    cr.set_source_rgba(badge_bd.0, badge_bd.1, badge_bd.2, 0.95);
    cr.set_line_width(0.95);
    cr.stroke()?;
    cr.move_to(bx + 6.0, cur_y + 5.0 + (17.0 - bth as f64) / 2.0);
    cr.set_source_rgba(badge_fg.0, badge_fg.1, badge_fg.2, 1.0);
    pangocairo::functions::show_layout(cr, &blay);

    let title_x = x + pad + 10.0;
    let title_w = (bx - title_x - 8.0).max(90.0);
    draw_text_single_line(
        cr,
        title_x,
        cur_y + 4.0,
        title_w,
        &entry.name,
        "Cantarell Bold 11.0",
        rar_title,
    );
    let mut meta_parts = if let Some(ref sd) = entry.skill_details {
        let mut p = vec![sd.kind_label.clone()];
        if let Some(ref attr) = sd.primary_attribute {
            p.push(attr.clone());
        }
        if let Some(lv) = sd.min_char_level.or(entry.required_level) {
            p.push(format!("Req Lv {lv}"));
        }
        if let Some(sp) = sd.spirit_reservation {
            p.push(format!("{sp} Spirit"));
        } else if let Some(cm) = sd.cost_multiplier {
            p.push(format!("Cost {cm}%"));
        }
        p
    } else {
        let mut p = vec![entry.item_class.clone()];
        if let Some(ref base) = entry.base_item {
            p.push(base.clone());
        }
        if let Some(rl) = entry.required_level {
            p.push(format!("Req Lv {rl}"));
        }
        if let Some(dl) = entry.drop_level.filter(|&v| v > 1) {
            p.push(format!("Drop Lv {dl}+"));
        }
        p
    };
    if meta_parts.is_empty() {
        meta_parts.push(entry.item_class.clone());
    }
    draw_text_single_line(
        cr,
        title_x,
        cur_y + 23.0,
        cw - 18.0,
        &meta_parts.join("  ·  "),
        "Cantarell 8.1",
        pal.ink_2,
    );
    cur_y += banner_h + 8.0;

    // Bottom pinned action buttons reserve
    let footer_y = y + h - 36.0;
    let max_content_y = footer_y - 8.0;

    // Pre-measure `WHERE TO FIND` card so it ALWAYS fits cleanly at the bottom below the big art + stats!
    let inner_w = (cw - 20.0).max(120.0) as i32;
    let mut measured_where_h = 24.0;
    for line in &entry.where_to_find {
        let (_, lh) = measure_text(cr, &format!("• {line}"), "Cantarell Bold 8.3", inner_w);
        measured_where_h += lh as f64 + 3.0;
    }
    let extra_note_opt = entry.extra_notes.as_deref().filter(|notes| {
        let low_notes = notes.to_ascii_lowercase();
        !entry
            .where_to_find
            .iter()
            .any(|w| !w.is_empty() && low_notes.contains(&w.to_ascii_lowercase()))
    });
    let show_extra_in_where = extra_note_opt.filter(|_| entry.skill_details.is_none());
    if let Some(notes) = show_extra_in_where {
        let (_, nh) = measure_text(cr, notes, "Cantarell 7.9", inner_w);
        measured_where_h += (nh as f64).min(54.0) + 8.0;
    }

    let avail_total = (max_content_y - cur_y).max(110.0);
    let reserved_where_h = (measured_where_h + 8.0).clamp(52.0, (avail_total * 0.36).max(62.0));
    let upper_max_y = (max_content_y - reserved_where_h - 8.0).max(cur_y + 88.0);

    // ── Official PoE2 Trade Two-Column Body: BIG Tall Item Artwork (Left) + Skills & Stats (Right)! ──
    let body_y = cur_y;
    let avail_upper_h = (upper_max_y - body_y).max(84.0);
    let art_w = (cw * 0.24).clamp(76.0, 96.0);
    let art_h = avail_upper_h.clamp(84.0, 148.0).min(avail_upper_h);
    let art_x = x + pad;
    let icon_surf = entry
        .icon_cache_key
        .as_deref()
        .and_then(|k| state.icon_surfaces.get(k))
        .or_else(|| {
            entry
                .base_item
                .as_deref()
                .and_then(|b| state.icon_surfaces.get(&base_icon_cache_key(b)))
        });
    draw_wiki_entry_icon(cr, art_x, body_y, art_w, art_h, entry, icon_surf, &pal)?;

    let stats_x = art_x + art_w + 10.0;
    let stats_w = (cw - art_w - 10.0).max(160.0);
    let mut stats_y = body_y;

    // 1) Equipment Base Properties Strip (Armour / Evasion / ES / DPS / APS / Crit / Spirit / Req)
    if !entry.equipment_props.is_empty() && stats_y + 18.0 <= upper_max_y {
        let joined = entry.equipment_props.join("  ·  ");
        draw_text_single_line(
            cr,
            stats_x + 2.0,
            stats_y,
            stats_w - 4.0,
            &joined,
            "JetBrains Mono Bold 7.8",
            pal.ink,
        );
        draw_divider(cr, stats_x + 2.0, stats_x + stats_w - 2.0, stats_y + 16.0, &pal)?;
        stats_y += 20.0;
    }

    // 2) Structured Gem / Skill Summary Box (Cut Gem Level, Char Level, Spirit/Cost, Weapon, Tags)
    if let Some(ref sd) = entry.skill_details {
        let mut spec_rows: Vec<(String, String, Rgb)> = Vec::new();
        if let Some(ref uncut) = sd.uncut_gem_requirement {
            spec_rows.push(("Cut Gem".to_string(), uncut.clone(), pal.accent_strong));
        } else if !sd.granted_by.is_empty() {
            let src_kind = if sd
                .granted_by
                .iter()
                .any(|s| s.to_ascii_lowercase().contains("jewel"))
            {
                "Jewel / Item / Passive"
            } else if sd.granted_by.iter().any(|s| s.starts_with("Ascendancy")) {
                "Ascendancy Skill (No Gem)"
            } else {
                "Item / Weapon Skill (No Gem)"
            };
            spec_rows.push(("Source".to_string(), src_kind.to_string(), pal.warn));
        } else if entry.source_category == SourceCategory::GrantedSkill {
            spec_rows.push((
                "Source".to_string(),
                "Granted Skill (Item / Jewel / Ascendancy)".to_string(),
                pal.warn,
            ));
        }

        let mut lv_bits: Vec<String> = Vec::new();
        if let Some(t) = sd.gem_tier {
            if sd.kind_label.contains("Support") {
                lv_bits.push(format!("Support Tier {t}"));
            } else {
                lv_bits.push(format!("Min Gem Lv {t}"));
            }
        }
        if let Some(clv) = sd.min_char_level {
            lv_bits.push(format!("Char Lv {clv}+"));
        }
        if let Some(mlv) = sd.max_level {
            lv_bits.push(format!("Max Lv {mlv}"));
        }
        if !lv_bits.is_empty() {
            spec_rows.push(("Level".to_string(), lv_bits.join(" · "), pal.ink));
        }

        let mut mech_bits: Vec<String> = Vec::new();
        if let Some(sp) = sd.spirit_reservation {
            mech_bits.push(format!("{sp} Spirit"));
        }
        if let Some(cm) = sd.cost_multiplier {
            mech_bits.push(format!("Cost {cm}%"));
        }
        if let Some(ref ct) = sd.cast_time {
            mech_bits.push(format!("Cast {ct}"));
        }
        if let Some(ref attr) = sd.primary_attribute {
            mech_bits.push(attr.clone());
        }
        if !mech_bits.is_empty() {
            spec_rows.push(("Mechanics".to_string(), mech_bits.join(" · "), pal.ink_2));
        }

        if let Some(ref weap) = sd.weapon_restriction {
            let short_w = if weap.len() > 38 {
                format!("{}…", weap.chars().take(36).collect::<String>())
            } else {
                weap.clone()
            };
            spec_rows.push(("Requires".to_string(), short_w, pal.ink_2));
        }
        if !sd.tags.is_empty() {
            spec_rows.push(("Tags".to_string(), sd.tags.join(" · "), pal.ink_3));
        }

        if !spec_rows.is_empty() {
            let row_h = 15.5;
            let spec_h = 8.0 + spec_rows.len() as f64 * row_h;
            if stats_y + spec_h <= upper_max_y + 12.0 {
                let spec_bg = if pal.is_dark() { pal.surface } else { pal.surface_subtle };
                draw_card_surface(cr, stats_x, stats_y, stats_w, spec_h, spec_bg, pal.line, 2.5)?;
                let lbl_w = 62.0;
                let mut sy = stats_y + 4.5;
                for (k, v, val_col) in &spec_rows {
                    draw_text_single_line(
                        cr,
                        stats_x + 7.0,
                        sy,
                        lbl_w - 4.0,
                        k,
                        "Cantarell Bold 7.5",
                        pal.ink_3,
                    );
                    draw_text_single_line(
                        cr,
                        stats_x + 7.0 + lbl_w,
                        sy,
                        (stats_w - lbl_w - 14.0).max(80.0),
                        v,
                        "JetBrains Mono Bold 7.5",
                        *val_col,
                    );
                    sy += row_h;
                }
                stats_y += spec_h + 6.0;
            }
        }
    }

    // 3) `GRANTS SKILL` Section (Armours / Gloves / Boots / Weapons / Amulets / Sceptres granting skills!)
    if !entry.granted_skills.is_empty() && stats_y + 24.0 <= upper_max_y {
        let mut gs_box_h = 18.0;
        let gs_inner_w = (stats_w - 16.0).max(110.0) as i32;
        let show_desc = entry.granted_skills.len() == 1;
        for gs in &entry.granted_skills {
            let (_, hh) = measure_text(cr, &format!("★ {}", gs.header), "Cantarell Bold 8.1", gs_inner_w);
            gs_box_h += hh as f64 + 2.5;
            if show_desc {
                if let Some(ref desc) = gs.description {
                    let short_d = if desc.len() > 118 {
                        format!("{}…", desc.chars().take(115).collect::<String>())
                    } else {
                        desc.clone()
                    };
                    let (_, dh) = measure_text(cr, &short_d, "Cantarell 7.7", gs_inner_w);
                    gs_box_h += (dh as f64).min(30.0) + 2.0;
                }
            }
        }
        gs_box_h = (gs_box_h + 5.0).min((upper_max_y - stats_y).max(28.0));
        draw_card_surface(cr, stats_x, stats_y, stats_w, gs_box_h, pal.warn_soft, pal.warn_line, 2.5)?;
        draw_text_exact(
            cr,
            stats_x + 8.0,
            stats_y + 4.5,
            "GRANTS SKILL",
            "Cantarell Bold 7.2",
            pal.warn,
            gs_inner_w,
        );
        let mut gy = stats_y + 18.0;
        let gs_limit = stats_y + gs_box_h - 4.0;
        for gs in &entry.granted_skills {
            if gy + 12.0 > gs_limit {
                break;
            }
            let (_, hh) = draw_text_exact(
                cr,
                stats_x + 8.0,
                gy,
                &format!("★ {}", gs.header),
                "Cantarell Bold 8.1",
                pal.ink,
                gs_inner_w,
            );
            gy += hh as f64 + 2.0;
            if show_desc {
                if let Some(ref desc) = gs.description {
                    if gy + 12.0 <= gs_limit {
                        let short_d = if desc.len() > 118 {
                            format!("{}…", desc.chars().take(115).collect::<String>())
                        } else {
                            desc.clone()
                        };
                        let (_, dh) = draw_text_exact(
                            cr,
                            stats_x + 8.0,
                            gy,
                            &short_d,
                            "Cantarell 7.7",
                            pal.ink_2,
                            gs_inner_w,
                        );
                        gy += dh as f64 + 2.0;
                    }
                }
            }
        }
        stats_y += gs_box_h + 6.0;
    }

    // 4) Skill Description + `STATS & EFFECTS` + Usage / Help Text beside (and below if taller than) the big art!
    let art_bottom = body_y + art_h;
    let skill_desc_opt = entry
        .skill_details
        .as_ref()
        .and_then(|d| d.description.as_deref());
    if let Some(desc) = skill_desc_opt {
        if stats_y + 16.0 <= upper_max_y {
            let use_full = stats_y >= art_bottom + 4.0;
            let (tx, tw) = if use_full {
                (x + pad + 2.0, cw - 4.0)
            } else {
                (stats_x + 2.0, stats_w - 4.0)
            };
            let short_desc = if desc.len() > 175 {
                format!("{}…", desc.chars().take(170).collect::<String>())
            } else {
                desc.to_string()
            };
            let (_, dh) = draw_text_exact(
                cr,
                tx,
                stats_y,
                &short_desc,
                "Cantarell 8.0",
                pal.ink_2,
                tw as i32,
            );
            stats_y += (dh as f64).min((upper_max_y - stats_y).max(16.0)) + 5.0;
        }
    }
    if !entry.stat_lines.is_empty() && stats_y + 20.0 <= upper_max_y {
        let use_full_hdr = stats_y >= art_bottom + 4.0;
        let (hx, hw) = if use_full_hdr {
            (x + pad + 2.0, cw - 4.0)
        } else {
            (stats_x + 2.0, stats_w - 4.0)
        };
        draw_text_exact(
            cr,
            hx,
            stats_y,
            "STATS & EFFECTS",
            "Cantarell Bold 7.4",
            pal.ink_3,
            hw as i32,
        );
        stats_y += 14.5;
        for line in &entry.stat_lines {
            if stats_y + 13.5 > upper_max_y {
                break;
            }
            let use_full = stats_y >= art_bottom + 4.0;
            let (lx, lw) = if use_full {
                (x + pad + 6.0, cw - 12.0)
            } else {
                (stats_x + 5.0, stats_w - 10.0)
            };
            let is_kw_hit = !state.info_db_query.trim().is_empty()
                && crate::wiki_db::text_matches_search_query(line, &state.info_db_query);
            let (stat_font, stat_col) = if is_kw_hit {
                (
                    "Cantarell Bold 8.1",
                    if pal.is_dark() { pal.warn } else { pal.accent },
                )
            } else {
                ("Cantarell 8.0", pal.accent_strong)
            };
            let (_, lh) = draw_text_exact(
                cr,
                lx,
                stats_y,
                &format!("• {line}"),
                stat_font,
                stat_col,
                lw as i32,
            );
            stats_y += lh as f64 + 1.8;
        }
        stats_y += 4.0;
    }
    if let Some(ref help) = entry.help_text {
        if stats_y + 18.0 <= upper_max_y {
            let use_full = stats_y >= art_bottom + 4.0;
            let (hx, hw) = if use_full {
                (x + pad + 2.0, cw - 4.0)
            } else {
                (stats_x + 2.0, stats_w - 4.0)
            };
            let (_, hh) = draw_text_exact(
                cr,
                hx,
                stats_y,
                help,
                "Cantarell 8.0",
                pal.warn,
                hw as i32,
            );
            stats_y += hh as f64 + 4.0;
        }
    }

    // Advance below BOTH the big left-side artwork AND the right-side stats before `WHERE TO FIND`!
    cur_y = stats_y.max(art_bottom + 6.0);

    // ── Bottom Section: `WHERE TO FIND` Card cleanly below Big Art + Stats / Effects ──
    let where_card_h = (measured_where_h + 8.0).min((max_content_y - cur_y).max(50.0));
    if cur_y + 42.0 <= max_content_y {
        draw_card_surface(cr, x + pad, cur_y, cw, where_card_h, badge_bg, badge_bd, 3.0)?;
        draw_text_exact(
            cr,
            x + pad + 10.0,
            cur_y + 6.5,
            &format!("WHERE TO FIND  ·  {source_heading}"),
            "Cantarell Bold 7.6",
            badge_fg,
            inner_w,
        );
        let mut wy = cur_y + 21.5;
        let where_limit = cur_y + where_card_h - 5.0;
        for line in &entry.where_to_find {
            if wy + 12.5 > where_limit {
                break;
            }
            let (_, lh) = draw_text_exact(
                cr,
                x + pad + 10.0,
                wy,
                &format!("• {line}"),
                "Cantarell Bold 8.3",
                pal.ink,
                inner_w,
            );
            wy += lh as f64 + 3.0;
        }
        if let Some(notes) = show_extra_in_where {
            if wy + 16.0 <= where_limit {
                wy += 2.0;
                for nl in notes.lines().take(3) {
                    if wy + 12.5 > where_limit {
                        break;
                    }
                    let (_, lh) = draw_text_exact(
                        cr,
                        x + pad + 10.0,
                        wy,
                        nl,
                        "Cantarell 7.9",
                        pal.ink_2,
                        inner_w,
                    );
                    wy += lh as f64 + 2.5;
                }
            }
        }
    }

    // ── Bottom Action Bar (`Shop Market →` + `PoE2 Wiki` + `PoE2DB` + `Stash`) ──
    draw_divider(cr, x + pad, x + w - pad, footer_y - 4.0, &pal)?;
    let granted_shop_item: Option<String> = if entry.item_class.eq_ignore_ascii_case("Granted Skill") {
        entry.skill_details.as_ref().and_then(|sd| {
            sd.granted_by
                .iter()
                .find(|s| s.starts_with("Unique ") || s.starts_with("Jewel: "))
                .or_else(|| sd.granted_by.iter().find(|s| s.starts_with("Base ")))
                .and_then(|s| s.split_once(": "))
                .map(|(_, nm)| nm.trim().to_string())
                .filter(|nm| !nm.is_empty())
        })
    } else {
        None
    };
    let is_non_tradeable = entry.item_class.eq_ignore_ascii_case("Quest Item")
        || (entry.item_class.eq_ignore_ascii_case("Granted Skill") && granted_shop_item.is_none());
    let gap = 6.0;
    if is_non_tradeable {
        let bw = ((cw - gap) / 2.0).floor();
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + pad,
            footer_y + 2.0,
            bw,
            26.0,
            "PoE2 Wiki",
            ButtonTone::Primary,
            UiAction::OpenUrl(entry.wiki_url.clone()),
        );
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + pad + bw + gap,
            footer_y + 2.0,
            bw,
            26.0,
            "PoE2DB",
            ButtonTone::Neutral,
            UiAction::OpenUrl(entry.poe2db_url.clone()),
        );
    } else {
        let shop_target = granted_shop_item.unwrap_or_else(|| entry.name.clone());
        let bw = ((cw - gap * 3.0) / 4.0).floor();
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + pad,
            footer_y + 2.0,
            bw,
            26.0,
            "Shop Market →",
            ButtonTone::Primary,
            UiAction::ShopCatalogItemLive(shop_target.clone()),
        );
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + pad + (bw + gap),
            footer_y + 2.0,
            bw,
            26.0,
            "PoE2 Wiki",
            ButtonTone::Neutral,
            UiAction::OpenUrl(entry.wiki_url.clone()),
        );
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + pad + (bw + gap) * 2.0,
            footer_y + 2.0,
            bw,
            26.0,
            "PoE2DB",
            ButtonTone::Neutral,
            UiAction::OpenUrl(entry.poe2db_url.clone()),
        );
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + pad + (bw + gap) * 3.0,
            footer_y + 2.0,
            bw,
            26.0,
            "Stash",
            ButtonTone::AccentSoft,
            UiAction::StashSearch(format!("\"{shop_target}\"")),
        );
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn render_in_game_item_inspect(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    item: &ParsedPoe2Item,
    raw: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();
    draw_card_surface(cr, x, y, w, h, pal.surface, pal.line_2, 3.0)?;
    draw_text_single_line(
        cr,
        x + 14.0,
        y + 12.0,
        w - 190.0,
        &item.display_title(),
        "Cantarell Bold 12.5",
        if pal.is_dark() { pal.warn } else { pal.ink },
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - 170.0,
        y + 10.0,
        82.0,
        24.0,
        "Where to Find",
        ButtonTone::Primary,
        UiAction::QuickInfoDbSearch {
            query: item.name.clone(),
            filter: InfoDbFilter::All,
        },
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - 82.0,
        y + 10.0,
        68.0,
        24.0,
        "Search DB",
        ButtonTone::AccentSoft,
        UiAction::ClearActiveItemInfo,
    );
    let meta = format!(
        "Category: {}  ·  Slot: {}  ·  Item Level: {}  ·  Quality: {}%  ·  Sockets: {}",
        item.category.as_str(),
        item.slot,
        item.item_level.map(|v| v.to_string()).unwrap_or_else(|| "?".into()),
        item.quality.unwrap_or(0),
        item.sockets.unwrap_or(0)
    );
    draw_text(cr, x + 14.0, y + 36.0, &meta, "Cantarell 9.5", (0.72, 0.80, 0.90), (w - 28.0) as i32);

    // Action Link Buttons
    let mut bx = x + 14.0;
    let by = y + 62.0;
    let btns = [
        ("PoE2 Wiki", UiAction::OpenUrl(poe2_wiki_url(&item.name))),
        ("PoE2DB", UiAction::OpenUrl(poe2db_url(item))),
        ("Craft of Exile", UiAction::OpenUrl(craft_of_exile_url(raw))),
        ("FilterBlade", UiAction::OpenUrl(filterblade_url(raw))),
        (
            "Find in Stash",
            UiAction::StashSearch(format!(
                "\"{}\"",
                item.base_type.as_deref().unwrap_or(&item.name)
            )),
        ),
        ("Price Check", UiAction::SwitchToPriceCheckFromItem),
    ];
    for (lbl, act) in btns {
        let bw = (measure_text(cr, lbl, "Cantarell Bold 9.5", 160).0 as f64 + 22.0).max(88.0);
        draw_button(
            cr,
            hitboxes,
            state.hover_pos,
            bx,
            by,
            bw,
            28.0,
            lbl,
            (0.14, 0.18, 0.25),
            (0.76, 0.62, 0.36),
            act,
        );
        bx += bw + 8.0;
    }

    // Calculated stats & Q20 projection
    let mut sy = y + 106.0;
    if let Some(&dps) = item.stats.get(&StatId::TotalDps) {
        let mut ed = crate::item_editor::ItemEditorState::from_item(item);
        ed.toggle_q20();
        let q20 = ed.simulate();
        draw_text(
            cr,
            x + 14.0,
            sy,
            &format!(
                "Weapon DPS: {:.1} Total  (at Q20%: {:.1} DPS)",
                dps, q20.total_dps
            ),
            "Cantarell Bold 10.5",
            (0.36, 0.96, 0.62),
            (w - 28.0) as i32,
        );
        sy += 24.0;
    }
    for line in &item.display_lines {
        draw_text(
            cr,
            x + 18.0,
            sy,
            &format!("• {line}"),
            "Cantarell 10",
            (0.88, 0.92, 0.98),
            (w - 36.0) as i32,
        );
        sy += 20.0;
        if sy > y + h - 30.0 {
            break;
        }
    }
    for line in &item.extra_mod_lines {
        if sy > y + h - 30.0 {
            break;
        }
        draw_text(
            cr,
            x + 18.0,
            sy,
            &format!("• {line}"),
            "Cantarell 9.5",
            (0.76, 0.84, 0.94),
            (w - 36.0) as i32,
        );
        sy += 20.0;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn render_waystone_checker(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    rep: &WaystoneReport,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let (banner_col, banner_bg, banner_txt) = match rep.overall {
        crate::map_check::ModSeverity::Deadly => (
            (1.0, 0.44, 0.40),
            (0.28, 0.09, 0.10),
            format!("DEADLY FOR HARDCORE — {} RED-FLAG MOD(S)!", rep.deadly_count),
        ),
        crate::map_check::ModSeverity::Caution => (
            (1.0, 0.72, 0.30),
            (0.25, 0.17, 0.08),
            format!("CAUTION — {} MOD(S) TO WATCH", rep.caution_count),
        ),
        _ => (
            (0.32, 0.94, 0.58),
            (0.09, 0.22, 0.14),
            "SAFE TO RUN — NO RED-FLAG MODS".to_string(),
        ),
    };

    draw_panel(cr, x, y, w, 54.0, banner_bg, banner_col);
    draw_text(
        cr,
        x + 14.0,
        y + 7.0,
        &format!("{}  —  {banner_txt}", rep.title),
        "Cantarell Bold 11.5",
        banner_col,
        (w - 135.0) as i32,
    );
    draw_text(
        cr,
        x + w - 116.0,
        y + 9.0,
        &format!("[{}]", rep.juice_label()),
        "Cantarell Bold 9",
        (0.98, 0.86, 0.46),
        106,
    );
    let stats_line = format!(
        "Tier: {}  ·  Monster Lv: {}  ·  Revives: {}  ·  Waystone Drop: +{}%  ·  Pack Size: +{}%  ·  Item Rarity: +{}%",
        rep.tier.map(|v| v.to_string()).unwrap_or_else(|| "?".into()),
        rep.monster_level.map(|v| v.to_string()).unwrap_or_else(|| "?".into()),
        rep.revives.map(|v| v.to_string()).unwrap_or_else(|| "?".into()),
        rep.waystone_drop_pct.unwrap_or(0),
        rep.pack_size_pct.unwrap_or(0),
        rep.item_rarity_pct.unwrap_or(0),
    );
    draw_text(
        cr,
        x + 14.0,
        y + 30.0,
        &stats_line,
        "Cantarell 9",
        (0.88, 0.92, 0.98),
        (w - 28.0) as i32,
    );

    draw_text(
        cr,
        x + 4.0,
        y + 64.0,
        "Click any mod to cycle danger tag (auto-saved):",
        "Cantarell 9",
        (0.70, 0.76, 0.85),
        290,
    );
    if !state.widgets.info_history.is_empty() {
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + w - 348.0,
            y + 60.0,
            64.0,
            24.0,
            "History",
            ButtonTone::AccentSoft,
            UiAction::ClearActiveItemInfo,
        );
    }
    draw_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - 278.0,
        y + 60.0,
        146.0,
        24.0,
        "Safe Maps in Stash",
        (0.10, 0.24, 0.16),
        (0.34, 0.94, 0.58),
        UiAction::ApplySafeWaystoneRegexStash,
    );
    draw_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - 124.0,
        y + 60.0,
        124.0,
        24.0,
        "Copy Safe Regex",
        (0.14, 0.18, 0.26),
        (0.76, 0.62, 0.36),
        UiAction::CopySafeWaystoneRegex,
    );

    let mut my = y + 90.0;
    let skip_n = state.waystone_scroll.min(rep.mods.len().saturating_sub(1));
    for m in rep.mods.iter().skip(skip_n).take(10) {
        let tone = match m.severity {
            crate::map_check::ModSeverity::Deadly => ButtonTone::BadSoft,
            crate::map_check::ModSeverity::Caution => ButtonTone::WarnSoft,
            crate::map_check::ModSeverity::Good => ButtonTone::GoodSoft,
            crate::map_check::ModSeverity::Ignore => ButtonTone::Neutral,
        };
        let label = format!("[{}]  {}", m.severity.tag(), m.line);
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x,
            my,
            w,
            30.0,
            &label,
            tone,
            UiAction::CycleWaystoneMod(m.rule_key.clone()),
        );
        my += 35.0;
        if my > y + h - 34.0 {
            break;
        }
    }
    Ok(())
}

/// Clean modern Item & Seller Inspector card — shared by BOTH Price Check
/// (when clicking any listing) and the Browser-Free Live Market Search!
#[allow(clippy::too_many_arguments)]
fn render_listing_inspector(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    listing: &TradeListing,
    trade_url: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    price_nav: Option<(usize, usize)>,
) -> Result<()> {
    let pal = active_palette();
    let box_fill = if pal.is_dark() { pal.bg } else { pal.surface };
    draw_card_surface(cr, x, y, w, h, box_fill, pal.line_2, 2.5)?;

    let pad = 10.0;
    let cw = w - pad * 2.0;
    let mut cur_y = y + 8.0;

    // Optional Price Check navigation strip (`← Listings`, `◀`, `2/10`, `▶`)
    if let Some((idx, total)) = price_nav {
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + pad,
            cur_y,
            82.0,
            22.0,
            "← Listings",
            ButtonTone::Neutral,
            UiAction::InspectPriceListing(None),
        );
        draw_text_exact(
            cr,
            x + pad + 90.0,
            cur_y + 4.0,
            &format!("Listing {} of {}", idx + 1, total),
            "JetBrains Mono 8.0",
            pal.ink_3,
            130,
        );
        let prev_i = idx.saturating_sub(1);
        let next_i = (idx + 1).min(total.saturating_sub(1));
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + w - pad - 56.0,
            cur_y,
            26.0,
            22.0,
            "◀",
            ButtonTone::Neutral,
            UiAction::InspectPriceListing(Some(prev_i)),
        );
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + w - pad - 26.0,
            cur_y,
            26.0,
            22.0,
            "▶",
            ButtonTone::Neutral,
            UiAction::InspectPriceListing(Some(next_i)),
        );
        cur_y += 27.0;
    }

    // ── Full-Width Top Rarity Title Banner (official PoE2 Trade style) ──
    let banner_h = 38.0;
    let title_rgb = draw_item_banner(cr, x + pad, cur_y, cw, banner_h, &listing.rarity, &pal)?;
    let title = if !listing.item_name.is_empty() {
        listing.item_name.as_str()
    } else {
        listing.base_type.as_str()
    };
    let lay = pangocairo::functions::create_layout(cr);
    lay.set_font_description(Some(&cached_font_desc("Cantarell Bold 10.2")));
    lay.set_width(((cw - 20.0) as i32) * pango::SCALE);
    lay.set_ellipsize(pango::EllipsizeMode::End);
    lay.set_text(title);
    cr.move_to(x + pad + 10.0, cur_y + 3.5);
    cr.set_source_rgba(title_rgb.0, title_rgb.1, title_rgb.2, 1.0);
    pangocairo::functions::show_layout(cr, &lay);

    let mut sub_bits: Vec<String> = Vec::new();
    if !listing.base_type.is_empty() && !listing.base_type.eq_ignore_ascii_case(title) {
        sub_bits.push(listing.base_type.clone());
    }
    if listing.item_level > 0 {
        sub_bits.push(format!("iLvl {}", listing.item_level));
    }
    if let Some(rl) = listing.req_level {
        sub_bits.push(format!("Req Lv {rl}"));
    }
    if let Some(q) = listing.quality.filter(|&q| q > 0) {
        sub_bits.push(format!("Q+{q}%"));
    }
    if let Some(s) = listing.sockets.filter(|&s| s > 0) {
        sub_bits.push(format!("{s} Soc"));
    }
    let sub_str = sub_bits.join(" · ");
    draw_text_single_line(
        cr,
        x + pad + 10.0,
        cur_y + 21.0,
        cw - 18.0,
        &sub_str,
        "Cantarell 8.0",
        pal.ink_2,
    );
    cur_y += banner_h + 7.0;

    // Build clear `+` Gains vs `−` Losses comparison vs currently equipped gear (anchored at the BOTTOM!)
    let parsed_item = listing.to_parsed_item();
    let cmp_preview: Option<(String, Vec<String>, Vec<String>)> = if parsed_item.category
        == ItemCategory::Equipment
        && parsed_item.identified
    {
        let char_key = state.live_char_name.as_deref().unwrap_or("default");
        let norm_slot = normalize_slot_name(&parsed_item.slot);
        let saved = state
            .equipped_store
            .characters
            .get(char_key)
            .or_else(|| state.equipped_store.characters.get("default"))
            .and_then(|slots| slots.get(&norm_slot).or_else(|| slots.get(&parsed_item.slot)));
        saved.and_then(|s| {
            let eq = crate::parser::parse_poe2_item(&s.raw_text, None);
            let cmp = build_deterministic_comparison(Some(&eq), None, &parsed_item);
            let fmt_signed = |delta: &str, stat: &str, positive: bool| {
                let clean_stat = stat.split(" (").next().unwrap_or(stat);
                let raw_d = delta.trim();
                let stripped = raw_d
                    .trim_start_matches('+')
                    .trim_start_matches('-')
                    .trim_start_matches('−')
                    .trim();
                let prefix = if positive { "+" } else { "−" };
                let clean_val = if stripped.ends_with(" Life") && clean_stat.contains("Life") {
                    stripped.trim_end_matches(" Life")
                } else {
                    stripped
                };
                format!("{prefix}{clean_val} {clean_stat}")
            };
            let gains: Vec<String> = cmp
                .diffs
                .iter()
                .filter(|d| d.direction == "better")
                .take(4)
                .map(|d| fmt_signed(&d.delta, &d.stat, true))
                .collect();
            let losses: Vec<String> = cmp
                .diffs
                .iter()
                .filter(|d| d.direction == "worse")
                .take(4)
                .map(|d| fmt_signed(&d.delta, &d.stat, false))
                .collect();
            if gains.is_empty() && losses.is_empty() {
                None
            } else {
                Some((norm_slot, gains, losses))
            }
        })
    } else {
        None
    };

    let seller_box_h = 40.0;
    let footer_actions_h = 28.0;
    let cmp_rows = cmp_preview
        .as_ref()
        .map(|(_, g, l)| g.len().max(l.len()).clamp(1, 4))
        .unwrap_or(0);
    let cmp_box_h = if cmp_rows > 0 {
        36.0 + (cmp_rows as f64) * 15.0
    } else {
        0.0
    };
    let bottom_reserved =
        seller_box_h + 5.0 + footer_actions_h + if cmp_box_h > 0.0 { cmp_box_h + 12.0 } else { 10.0 };
    let mods_limit_y = y + h - bottom_reserved;

    // ── Official PoE2 Trade Two-Column Body: Tall Item Art (Left) + Properties & Modifiers (Right) ──
    let body_y = cur_y;
    let avail_body_h = (mods_limit_y - body_y).max(60.0);
    let art_w = (cw * 0.22).clamp(68.0, 92.0);
    let art_h = avail_body_h.clamp(68.0, 148.0).min(avail_body_h);
    let art_x = x + pad;
    let icon_key = listing_icon_cache_key(listing);
    let icon_surf = state.icon_surfaces.get(&icon_key);
    draw_listing_item_thumb(cr, art_x, body_y, art_w, art_h, listing, icon_surf, &pal)?;

    let stats_x = art_x + art_w + 10.0;
    let stats_w = (cw - art_w - 10.0).max(160.0);
    let mut stats_y = body_y;

    // Properties Strip centered at top of the Stats column beside the item image
    let mut prop_chunks: Vec<(String, Rgb)> = Vec::new();
    if let Some(dps) = listing.dps.filter(|&d| d >= 5.0) {
        let mut s = format!("DPS {dps:.1}");
        match (listing.pdps.filter(|&v| v > 1.0), listing.edps.filter(|&v| v > 1.0)) {
            (Some(p), Some(e)) => s.push_str(&format!(" (Phys {p:.0} · Ele {e:.0})")),
            (Some(p), None) => s.push_str(&format!(" (Phys {p:.0})")),
            (None, Some(e)) => s.push_str(&format!(" (Ele {e:.0})")),
            _ => {}
        }
        prop_chunks.push((s, pal.warn));
    }
    if let Some(ar) = listing.armour.filter(|&v| v > 0) {
        prop_chunks.push((format!("Armour {ar}"), pal.ink));
    }
    if let Some(ev) = listing.evasion.filter(|&v| v > 0) {
        prop_chunks.push((format!("Evasion {ev}"), pal.ink));
    }
    if let Some(es) = listing.energy_shield.filter(|&v| v > 0) {
        prop_chunks.push((format!("ES {es}"), pal.teal));
    }
    if prop_chunks.is_empty() {
        for p in listing.properties.iter().filter(|p| !p.value.is_empty()).take(3) {
            let col = match p.value_kind {
                1 => pal.mod_blue,
                4 => pal.orange,
                5 => pal.teal,
                6 => pal.warn,
                7 => pal.violet,
                _ => pal.ink,
            };
            prop_chunks.push((format!("{}: {}", p.label, p.value), col));
        }
    }
    if !prop_chunks.is_empty() && stats_y + 18.0 <= mods_limit_y {
        let joined: String = prop_chunks
            .iter()
            .map(|(s, _)| s.as_str())
            .collect::<Vec<_>>()
            .join("  ·  ");
        let col = prop_chunks[0].1;
        let play = pangocairo::functions::create_layout(cr);
        play.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 8.0")));
        play.set_width(((stats_w - 6.0).max(40.0) as i32) * pango::SCALE);
        play.set_ellipsize(pango::EllipsizeMode::End);
        play.set_text(&joined);
        let (ptw, _) = play.pixel_size();
        let px = stats_x + ((stats_w - ptw as f64) / 2.0).max(2.0);
        cr.move_to(px, stats_y);
        cr.set_source_rgba(col.0, col.1, col.2, 1.0);
        pangocairo::functions::show_layout(cr, &play);
        draw_divider(cr, stats_x + 4.0, stats_x + stats_w - 4.0, stats_y + 17.0, &pal)?;
        stats_y += 22.0;
    }

    // ── Official PoE2 Trade Centered Colored Modifier List beside the Item Art ──
    let draw_mod_row = |m_text: &str, tier: Option<&str>, col: Rgb, my: &mut f64| {
        if *my + 15.0 > mods_limit_y {
            return;
        }
        let max_text_w = if tier.is_some() { stats_w - 34.0 } else { stats_w - 6.0 };
        let mlay = pangocairo::functions::create_layout(cr);
        mlay.set_font_description(Some(&cached_font_desc("Cantarell 8.5")));
        mlay.set_width((max_text_w.max(40.0) as i32) * pango::SCALE);
        mlay.set_ellipsize(pango::EllipsizeMode::End);
        mlay.set_text(m_text);
        let (mtw, _) = mlay.pixel_size();
        let center_x = stats_x + ((stats_w - mtw as f64) / 2.0).max(2.0);
        let draw_x = if tier.is_some() {
            center_x
                .min(stats_x + stats_w - 30.0 - mtw as f64)
                .max(stats_x + 2.0)
        } else {
            center_x
        };
        cr.move_to(draw_x, *my);
        cr.set_source_rgba(col.0, col.1, col.2, 1.0);
        pangocairo::functions::show_layout(cr, &mlay);

        if let Some(t) = tier {
            let tlay = pangocairo::functions::create_layout(cr);
            tlay.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 7.4")));
            tlay.set_text(t);
            let (ttw, _) = tlay.pixel_size();
            cr.move_to(stats_x + stats_w - ttw as f64 - 2.0, *my + 1.5);
            cr.set_source_rgba(pal.mod_tier.0, pal.mod_tier.1, pal.mod_tier.2, 0.95);
            pangocairo::functions::show_layout(cr, &tlay);
        }
        *my += 15.5;
    };

    for m in &listing.enchant_mods {
        draw_mod_row(&m.text, m.tier.as_deref(), pal.mod_enchant, &mut stats_y);
    }
    for m in &listing.rune_mods {
        draw_mod_row(&m.text, m.tier.as_deref(), pal.mod_enchant, &mut stats_y);
    }
    for m in &listing.implicit_mods {
        draw_mod_row(&m.text, m.tier.as_deref(), pal.mod_blue, &mut stats_y);
    }
    if (!listing.enchant_mods.is_empty()
        || !listing.rune_mods.is_empty()
        || !listing.implicit_mods.is_empty())
        && (!listing.fractured_mods.is_empty() || !listing.explicit_mods.is_empty())
        && stats_y + 20.0 < mods_limit_y
    {
        draw_divider(
            cr,
            stats_x + 10.0,
            stats_x + stats_w - 10.0,
            stats_y + 2.0,
            &pal,
        )?;
        stats_y += 6.0;
    }
    for m in &listing.fractured_mods {
        draw_mod_row(&m.text, m.tier.as_deref(), pal.mod_fractured, &mut stats_y);
    }
    for m in &listing.explicit_mods {
        draw_mod_row(&m.text, m.tier.as_deref(), pal.mod_blue, &mut stats_y);
    }
    if listing.corrupted && stats_y + 15.0 <= mods_limit_y {
        draw_mod_row("Corrupted", None, pal.mod_corrupted, &mut stats_y);
    }
    if listing.enchant_mods.is_empty()
        && listing.rune_mods.is_empty()
        && listing.implicit_mods.is_empty()
        && listing.fractured_mods.is_empty()
        && listing.explicit_mods.is_empty()
    {
        draw_text_exact(
            cr,
            stats_x + 4.0,
            stats_y + 4.0,
            if listing.identified {
                "No additional explicit modifiers on this item."
            } else {
                "Unidentified item — modifiers are hidden."
            },
            "Cantarell 8.6",
            pal.ink_3,
            (stats_w - 8.0) as i32,
        );
    }

    // ── SWAPPED BOTTOM LAYOUT: 1) Compare vs Equipped ABOVE  2) Seller Strip + Whisper Buttons at VERY BOTTOM! ──
    let mut bot_y = y + h - bottom_reserved + 4.0;
    if let Some((slot_name, gains, losses)) = cmp_preview {
        draw_card_surface(cr, x + pad, bot_y, cw, cmp_box_h, pal.surface, pal.line, 2.5)?;
        draw_section_header(cr, x + pad, bot_y, cw, 19.0, &pal)?;
        draw_text_single_line(
            cr,
            x + pad + 8.0,
            bot_y + 3.0,
            cw - 16.0,
            &format!("▾ COMPARE VS EQUIPPED {}", slot_name.to_uppercase()),
            "Cantarell Bold 7.4",
            if pal.is_dark() { pal.warn } else { pal.ink_2 },
        );

        let col_gap = 6.0;
        let col_w = (cw - 12.0 - col_gap) / 2.0;
        let col_y = bot_y + 22.0;
        let col_h = (cmp_box_h - 26.0).max(24.0);
        let gain_x = x + pad + 6.0;
        let loss_x = gain_x + col_w + col_gap;

        // Left sub-box: `+ GAINS` (green)
        draw_card_surface(cr, gain_x, col_y, col_w, col_h, pal.good_soft, pal.good_line, 2.5)?;
        let mut gy = col_y + 4.0;
        if gains.is_empty() {
            draw_text_single_line(
                cr,
                gain_x + 7.0,
                gy,
                col_w - 14.0,
                "+ No stat gains",
                "Cantarell 7.8",
                pal.ink_3,
            );
        } else {
            for g in &gains {
                if gy + 13.0 > col_y + col_h {
                    break;
                }
                draw_text_single_line(
                    cr,
                    gain_x + 7.0,
                    gy,
                    col_w - 14.0,
                    g,
                    "Cantarell Bold 8.0",
                    pal.good,
                );
                gy += 14.5;
            }
        }

        // Right sub-box: `− LOSSES` (red)
        draw_card_surface(cr, loss_x, col_y, col_w, col_h, pal.bad_soft, pal.bad_line, 2.5)?;
        let mut ly = col_y + 4.0;
        if losses.is_empty() {
            draw_text_single_line(
                cr,
                loss_x + 7.0,
                ly,
                col_w - 14.0,
                "− No stat losses",
                "Cantarell 7.8",
                pal.good,
            );
        } else {
            for l in &losses {
                if ly + 13.0 > col_y + col_h {
                    break;
                }
                draw_text_single_line(
                    cr,
                    loss_x + 7.0,
                    ly,
                    col_w - 14.0,
                    l,
                    "Cantarell Bold 8.0",
                    pal.bad,
                );
                ly += 14.5;
            }
        }
        bot_y += cmp_box_h + 6.0;
    }

    // ── Seller & Price Detail Strip + 1-Click Whisper Action Bar Anchored at VERY BOTTOM! ──
    draw_card_surface(cr, x + pad, bot_y, cw, seller_box_h, pal.surface_2, pal.line, 2.5)?;
    let status_col = if listing.online { pal.good } else { pal.ink_3 };
    let p_lbl = listing.price_label();
    let play = pangocairo::functions::create_layout(cr);
    play.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 9.2")));
    play.set_text(&p_lbl);
    let (ptw, pth) = play.pixel_size();
    let pw = (ptw as f64 + 22.0).clamp(84.0, 134.0);
    let seller_max_w = (cw - pw - 22.0).max(100.0);
    let seller_line = format!("Seller: {}", listing.seller_ign);
    draw_text_single_line(
        cr,
        x + pad + 10.0,
        bot_y + 4.0,
        seller_max_w,
        &seller_line,
        "Cantarell Bold 9.0",
        pal.ink,
    );
    let sub_seller = format!(
        "● {}  ·  Listed {} ago",
        listing.seller_status_label(),
        listing.indexed_ago
    );
    draw_text_single_line(
        cr,
        x + pad + 10.0,
        bot_y + 21.0,
        seller_max_w,
        &sub_seller,
        "Cantarell 8.0",
        status_col,
    );

    draw_card_surface(
        cr,
        x + w - pad - pw - 6.0,
        bot_y + 6.0,
        pw,
        28.0,
        pal.warn_soft,
        pal.warn_line,
        3.0,
    )?;
    cr.move_to(
        x + w - pad - pw - 6.0 + ((pw - ptw as f64) / 2.0).max(4.0),
        bot_y + 6.0 + ((28.0 - pth as f64) / 2.0).max(2.0),
    );
    cr.set_source_rgba(pal.warn.0, pal.warn.1, pal.warn.2, 1.0);
    pangocairo::functions::show_layout(cr, &play);

    // 1-Click Legal In-Game Buy Action Bar right at the very bottom!
    let act_y = bot_y + seller_box_h + 5.0;
    let whisper_text = listing
        .whisper
        .as_deref()
        .map(crate::clipboard::sanitize_chat_line)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            let body = format!(
                "Hi, I would like to buy your {} listed for {} in {}",
                listing.display_title(),
                listing.price_label(),
                state.widgets.trade_league
            );
            crate::clipboard::format_whisper_message(&listing.seller_ign, &body)
        });
    let copy_w = 76.0;
    let site_w = 54.0;
    let gap = 6.0;
    let whisper_w = (cw - copy_w - site_w - gap * 2.0).max(120.0);
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + pad,
        act_y,
        whisper_w,
        footer_actions_h,
        "Whisper Seller (In-Game)",
        ButtonTone::GoodSolid,
        UiAction::WhisperSeller {
            whisper: whisper_text.clone(),
            seller: listing.seller_ign.clone(),
            item_name: listing.display_title(),
            price: listing.price_label(),
            online: listing.online,
            afk: listing.afk,
        },
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + pad + whisper_w + gap,
        act_y,
        copy_w,
        footer_actions_h,
        "Copy PM",
        ButtonTone::Neutral,
        UiAction::CopyListingWhisper(whisper_text),
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + pad + whisper_w + gap + copy_w + gap,
        act_y,
        site_w,
        footer_actions_h,
        "Site",
        ButtonTone::Neutral,
        UiAction::OpenTradeUrl(trade_url.to_string()),
    );

    Ok(())
}

fn render_tab_item_search(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();

    // ── Top Bar: Clean Segmented Switcher (`Search | Results | History | Catalog`) ──
    let seg_track_w = 266.0;
    draw_segmented_track(cr, x, y, seg_track_w, 28.0, 8.0, &pal)?;
    let res_lbl = match &state.market_result {
        Some(r) => format!("Results ({})", r.listings.len()),
        None => "Results".to_string(),
    };
    let sub_tabs: [(&str, f64, SearchSubTab); 4] = [
        ("Search", 56.0, SearchSubTab::Filters),
        (&res_lbl, 82.0, SearchSubTab::Results),
        ("History", 60.0, SearchSubTab::History),
        ("Catalog", 59.0, SearchSubTab::Catalog),
    ];
    let mut sx = x + 3.0;
    for (lbl, sw, sub) in sub_tabs {
        let on = state.search_subtab == sub;
        if on {
            draw_segmented_active(cr, sx, y + 2.5, sw, 23.0, 6.0, &pal)?;
        }
        let lay = pangocairo::functions::create_layout(cr);
        lay.set_font_description(Some(&cached_font_desc(if on {
            "Cantarell Bold 8.2"
        } else {
            "Cantarell 8.2"
        })));
        lay.set_text(lbl);
        let (tw, th) = lay.pixel_size();
        let col = if on {
            if pal.is_dark() { pal.warn } else { pal.ink }
        } else {
            pal.ink_2
        };
        cr.move_to(sx + (sw - tw as f64) / 2.0, y + (28.0 - th as f64) / 2.0);
        cr.set_source_rgba(col.0, col.1, col.2, 1.0);
        pangocairo::functions::show_layout(cr, &lay);
        hitboxes.push(HitBox {
            x: sx,
            y,
            w: sw,
            h: 28.0,
            action: UiAction::SetSearchSubTab(sub),
        });
        sx += sw + 1.0;
    }

    let show_top_search = matches!(state.search_subtab, SearchSubTab::Results | SearchSubTab::Catalog)
        || (state.search_subtab == SearchSubTab::Filters && state.market_advanced_open);
    let focused = state.text_focus == TextFocus::ItemSearch;
    let mut ac_anchor: Option<(f64, f64, f64)> = None;

    if show_top_search {
        let inp_x = x + seg_track_w + 8.0;
        let right_w = if state.search_subtab == SearchSubTab::Catalog { 62.0 } else { 134.0 };
        let inp_w = (w - seg_track_w - 8.0 - right_w - 6.0).max(160.0);
        draw_input_box(cr, inp_x, y, inp_w, 28.0, focused, &pal)?;
        hitboxes.push(HitBox {
            x: inp_x,
            y,
            w: inp_w,
            h: 28.0,
            action: UiAction::FocusSearchInput,
        });
        let placeholder = if state.search_subtab == SearchSubTab::Catalog {
            "Search Unique, Currency, Gem, Rune, Tablet..."
        } else {
            "Search item name or unique (e.g. Pragmatism)..."
        };
        draw_reactive_input_text(
            cr,
            inp_x + 9.0,
            y,
            inp_w - 18.0,
            28.0,
            &state.search_query,
            placeholder,
            "Cantarell 9.0",
            focused,
            state.text_selected_all,
            state.cursor_visible,
            pal.ink,
            &pal,
        )?;
        ac_anchor = Some((inp_x, y + 31.0, inp_w + 60.0));

        if state.search_subtab == SearchSubTab::Catalog {
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                inp_x + inp_w + 6.0,
                y,
                62.0,
                28.0,
                "Clear",
                ButtonTone::Neutral,
                UiAction::ClearSearchInput,
            );
            return render_market_catalog_view(cr, hitboxes, state, x, y + 36.0, w, h - 36.0);
        }

        let bx = inp_x + inp_w + 6.0;
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            bx,
            y,
            78.0,
            28.0,
            if state.market_is_searching { "Searching..." } else { "Search" },
            ButtonTone::Primary,
            UiAction::ExecuteMarketSearch,
        );
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            bx + 82.0,
            y,
            52.0,
            28.0,
            "Reset",
            ButtonTone::Neutral,
            UiAction::ResetMarketFilters,
        );
    }

    match state.search_subtab {
        SearchSubTab::Filters => {
            if let Some(hero_ac) =
                render_market_filters_builder(cr, hitboxes, state, x, y + 35.0, w, h - 35.0)?
            {
                ac_anchor = Some(hero_ac);
            }
        }
        SearchSubTab::Results => {
            render_market_results_view(cr, hitboxes, state, x, y + 35.0, w, h - 35.0)?;
        }
        SearchSubTab::History => {
            render_market_history_view(cr, hitboxes, state, x, y + 35.0, w, h - 35.0)?;
        }
        SearchSubTab::Catalog => {}
    }

    // Floating live item-name autocomplete dropdown anchored right below the active search box!
    if focused && state.search_query.trim().len() >= 2 {
        if let (Some((ax, ay_top, aw)), Some(ref db)) = (ac_anchor, &state.economy) {
            let ac = db.fuzzy_search(&state.search_query, 5);
            if !ac.is_empty() {
                let drop_h = 8.0 + ac.len() as f64 * 23.0;
                draw_card_surface(cr, ax, ay_top, aw, drop_h, pal.surface, pal.accent_line, 6.0)?;
                let mut ay = ay_top + 4.0;
                for it in ac {
                    let price_s = db.format_price(it.primary_value_div, &state.widgets.core_currency);
                    let lbl = format!("{}  —  {price_s}", it.name);
                    draw_toned_button(
                        cr,
                        hitboxes,
                        state.hover_pos,
                        ax + 4.0,
                        ay,
                        aw - 8.0,
                        21.0,
                        &lbl,
                        ButtonTone::Neutral,
                        UiAction::PickItemAutocomplete(it.name.clone()),
                    );
                    ay += 23.0;
                }
            }
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_numeric_box(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    placeholder: &str,
    current_val: Option<String>,
    focus_kind: TextFocus,
    action: UiAction,
) {
    let pal = active_palette();
    let is_focused = state.text_focus == focus_kind;
    let _ = draw_input_box(cr, x, y, w, h, is_focused, &pal);
    if is_focused {
        // Clear placeholder completely when editing & draw real blinking caret!
        let lay = pangocairo::functions::create_layout(cr);
        lay.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 8.0")));
        lay.set_width(((w - 10.0).max(12.0) as i32) * pango::SCALE);
        lay.set_ellipsize(pango::EllipsizeMode::Start);
        lay.set_height(-1);
        lay.set_text(&state.num_edit_buf);
        let (tw, th) = lay.pixel_size();
        let tx = x + ((w - tw as f64) / 2.0).max(5.0);
        if !state.num_edit_buf.is_empty() {
            if state.text_selected_all {
                let sw = (tw as f64 + 4.0).min(w - 6.0);
                rounded_rect(cr, (tx - 2.0).max(x + 3.0), y + 3.5, sw, (h - 7.0).max(10.0), 2.0);
                cr.set_source_rgba(pal.accent.0, pal.accent.1, pal.accent.2, if pal.is_dark() { 0.45 } else { 0.26 });
                let _ = cr.fill();
            }
            cr.move_to(tx, y + ((h - th as f64) / 2.0).max(1.0));
            cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, 1.0);
            pangocairo::functions::show_layout(cr, &lay);
        }
        if state.cursor_visible && !state.text_selected_all {
            let cx = if state.num_edit_buf.is_empty() {
                x + w / 2.0
            } else {
                (tx + tw as f64 + 1.5).min(x + w - 4.0)
            };
            cr.set_source_rgba(pal.accent_strong.0, pal.accent_strong.1, pal.accent_strong.2, 1.0);
            cr.set_line_width(1.4);
            cr.move_to(cx, y + 4.5);
            cr.line_to(cx, y + h - 4.5);
            let _ = cr.stroke();
        }
    } else {
        let (txt, col) = match current_val {
            Some(v) if !v.is_empty() => (v, pal.ink),
            _ => (placeholder.to_string(), pal.ink_3),
        };
        let lay = pangocairo::functions::create_layout(cr);
        lay.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 8.0")));
        lay.set_width(((w - 8.0).max(16.0) as i32) * pango::SCALE);
        lay.set_ellipsize(pango::EllipsizeMode::End);
        lay.set_text(&txt);
        let (tw, th) = lay.pixel_size();
        cr.move_to(
            x + ((w - tw as f64) / 2.0).max(4.0),
            y + ((h - th as f64) / 2.0).max(1.0),
        );
        cr.set_source_rgba(col.0, col.1, col.2, 1.0);
        pangocairo::functions::show_layout(cr, &lay);
    }
    hitboxes.push(HitBox { x, y, w, h, action });
}

/// Ultra-clean minimalist Market search: centered search bar + a few core options +
/// one-click `Advanced Filters` toggle (zero Saved/Recent clutter here — those live in `History`!).
/// Returns optional `(x, y, w)` autocomplete dropdown anchor when rendering the centered hero bar.
fn render_market_filters_builder(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<Option<(f64, f64, f64)>> {
    let pal = active_palette();
    let mq = &state.market_query;
    let adv_count = mq.advanced_filter_count();

    if !state.market_advanced_open {
        // ── MINIMAL HERO SEARCH MODE (default): Search Bar + Few Options + Advanced Filters Button ──
        if state.category_picker_open {
            draw_card_surface(cr, x, y, w, h, pal.surface, pal.line, 3.0)?;
            draw_section_header(cr, x, y, w, 28.0, &pal)?;
            draw_text_exact(
                cr,
                x + 14.0,
                y + 7.0,
                "Select Item Category",
                "Cantarell Bold 8.6",
                if pal.is_dark() { pal.warn } else { pal.ink },
                240,
            );
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                x + w - 70.0,
                y + 4.0,
                58.0,
                20.0,
                "Done",
                ButtonTone::Neutral,
                UiAction::ToggleCategoryPicker,
            );
            let cols = 5usize;
            let gap = 6.0;
            let pad = 14.0;
            let bw = ((w - pad * 2.0 - gap * (cols as f64 - 1.0)) / cols as f64).floor();
            let bh = 28.0;
            let start_y = y + 38.0;
            for (i, &cat) in MarketCategory::ALL.iter().enumerate() {
                let col = i % cols;
                let row = i / cols;
                let bx = x + pad + col as f64 * (bw + gap);
                let by = start_y + row as f64 * (bh + 6.0);
                if by + bh > y + h - 8.0 {
                    break;
                }
                let active = mq.category == cat;
                draw_toned_button(
                    cr,
                    hitboxes,
                    state.hover_pos,
                    bx,
                    by,
                    bw,
                    bh,
                    cat.label(),
                    if active { ButtonTone::Primary } else { ButtonTone::Neutral },
                    UiAction::PickMarketCategory(cat),
                );
            }
            return Ok(None);
        }

        // Calm, spacious full surface with centered Search Hero (no clutter, no History box here!)
        draw_card_surface(cr, x, y, w, h, pal.surface, pal.line, 3.0)?;
        let hero_w = (w - 64.0).clamp(460.0, 568.0);
        let hx = x + ((w - hero_w) / 2.0).floor();
        let hy = y + (((h - 204.0) * 0.36).clamp(28.0, 88.0)).floor();

        // Centered clean heading + subtle league subtitle
        let tlay = pangocairo::functions::create_layout(cr);
        tlay.set_font_description(Some(&cached_font_desc("Cantarell Bold 13.5")));
        tlay.set_text("Path of Exile 2 Market");
        let (ttw, _) = tlay.pixel_size();
        cr.move_to(hx + (hero_w - ttw as f64) / 2.0, hy);
        cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, 1.0);
        pangocairo::functions::show_layout(cr, &tlay);

        let sub_txt = format!("{}  ·  Live Trade2 Search", state.widgets.trade_league);
        let slay = pangocairo::functions::create_layout(cr);
        slay.set_font_description(Some(&cached_font_desc("Cantarell 8.4")));
        slay.set_text(&sub_txt);
        let (stw, _) = slay.pixel_size();
        cr.move_to(hx + (hero_w - stw as f64) / 2.0, hy + 25.0);
        cr.set_source_rgba(pal.ink_3.0, pal.ink_3.1, pal.ink_3.2, 1.0);
        pangocairo::functions::show_layout(cr, &slay);

        // Prominent spacious Search Bar + Primary `Search` button
        let search_y = hy + 54.0;
        let search_h = 38.0;
        let btn_w = 92.0;
        let search_w = hero_w - btn_w - 8.0;
        let focused = state.text_focus == TextFocus::ItemSearch;
        draw_input_box(cr, hx, search_y, search_w, search_h, focused, &pal)?;
        hitboxes.push(HitBox {
            x: hx,
            y: search_y,
            w: search_w,
            h: search_h,
            action: UiAction::FocusSearchInput,
        });
        draw_reactive_input_text(
            cr,
            hx + 12.0,
            search_y,
            search_w - 24.0,
            search_h,
            &state.search_query,
            "Search any item or unique (e.g. Pragmatism)...",
            "Cantarell 9.6",
            focused,
            state.text_selected_all,
            state.cursor_visible,
            pal.ink,
            &pal,
        )?;
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            hx + search_w + 8.0,
            search_y,
            btn_w,
            search_h,
            if state.market_is_searching { "Searching..." } else { "Search" },
            ButtonTone::Primary,
            UiAction::ExecuteMarketSearch,
        );

        // Clean single row of 4 essential options: Category · Rarity · Max Price · Sale Type
        let opt_y = search_y + search_h + 14.0;
        let opt_h = 28.0;
        let gap = 8.0;
        let cat_w = (hero_w * 0.285).floor();
        let rar_w = (hero_w * 0.195).floor();
        let max_grp_w = 136.0;
        let status_w = (hero_w - cat_w - rar_w - max_grp_w - gap * 3.0).max(112.0);

        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            hx,
            opt_y,
            cat_w,
            opt_h,
            &format!("{}  ▾", if mq.category == MarketCategory::Any { "All Categories" } else { mq.category.label() }),
            if mq.category != MarketCategory::Any {
                ButtonTone::AccentSoft
            } else {
                ButtonTone::Neutral
            },
            UiAction::ToggleCategoryPicker,
        );

        let rar_x = hx + cat_w + gap;
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            rar_x,
            opt_y,
            rar_w,
            opt_h,
            &format!("Rarity: {} ▾", mq.rarity.label()),
            if mq.rarity != MarketRarityFilter::Any {
                ButtonTone::AccentSoft
            } else {
                ButtonTone::Neutral
            },
            UiAction::CycleMarketRarity,
        );

        let max_x = rar_x + rar_w + gap;
        let max_lbl_w = 40.0;
        let max_num_w = 56.0;
        let max_cur_w = max_grp_w - max_lbl_w - max_num_w - 2.0;
        draw_filter_label_cell(cr, max_x, opt_y, max_lbl_w, opt_h, &pal)?;
        draw_text_exact(cr, max_x + 7.0, opt_y + 6.5, "Max", "Cantarell 8.2", pal.ink_2, 32);
        draw_numeric_box(
            cr,
            hitboxes,
            state,
            max_x + max_lbl_w + 1.0,
            opt_y,
            max_num_w,
            opt_h,
            "any",
            mq.max_price.as_ref().map(|(a, _)| format!("{a:.0}")),
            TextFocus::MarketNumeric(MarketNumericField::MaxPrice),
            UiAction::FocusMarketNumeric(MarketNumericField::MaxPrice),
        );
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            max_x + max_lbl_w + max_num_w + 2.0,
            opt_y,
            max_cur_w,
            opt_h,
            mq.short_budget_currency(),
            if mq.max_price.is_some()
                || (!mq.max_price_currency.is_empty() && mq.max_price_currency != "any")
            {
                ButtonTone::WarnSoft
            } else {
                ButtonTone::Neutral
            },
            UiAction::CycleMarketBudgetCurrency,
        );

        let st_x = max_x + max_grp_w + gap;
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            st_x,
            opt_y,
            status_w,
            opt_h,
            mq.status.label(),
            if mq.status == MarketStatusFilter::InstantBuyout {
                ButtonTone::AccentSoft
            } else {
                ButtonTone::GoodSoft
            },
            UiAction::CycleMarketStatus,
        );

        // Centered `▸ Advanced Filters` button (+ subtle `Reset` only when anything is set!)
        let adv_y = opt_y + opt_h + 18.0;
        let adv_h = 28.0;
        let adv_lbl = if adv_count > 0 {
            format!("▸ Advanced Filters ({adv_count} active)")
        } else {
            "▸ Advanced Filters".to_string()
        };
        let adv_w: f64 = if adv_count > 0 { 206.0 } else { 156.0 };
        let has_any = !state.search_query.trim().is_empty()
            || mq.category != MarketCategory::Any
            || mq.rarity != MarketRarityFilter::Any
            || mq.max_price.is_some()
            || (!mq.max_price_currency.is_empty() && mq.max_price_currency != "any")
            || adv_count > 0;
        let reset_w = 60.0;
        let total_row_w = if has_any { adv_w + 8.0 + reset_w } else { adv_w };
        let row_x = hx + ((hero_w - total_row_w) / 2.0).floor();
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            row_x,
            adv_y,
            adv_w,
            adv_h,
            &adv_lbl,
            if adv_count > 0 { ButtonTone::AccentSoft } else { ButtonTone::Neutral },
            UiAction::ToggleMarketAdvanced,
        );
        if has_any {
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                row_x + adv_w + 8.0,
                adv_y,
                reset_w,
                adv_h,
                "Reset",
                ButtonTone::Neutral,
                UiAction::ResetMarketFilters,
            );
        }

        return Ok(Some((hx, search_y + search_h + 4.0, search_w)));
    }

    // ── ADVANCED MODE (1-click expanded): Full Equipment, Requirements, Trade & 4,053+ Stat Filters ──
    let adv_bar_h = 26.0;
    let hide_lbl = if adv_count > 0 {
        format!("▾ Hide Advanced Filters ({adv_count} active)")
    } else {
        "▾ Hide Advanced Filters".to_string()
    };
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x,
        y,
        220.0,
        22.0,
        &hide_lbl,
        ButtonTone::AccentSoft,
        UiAction::ToggleMarketAdvanced,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - 92.0,
        y,
        92.0,
        22.0,
        "Save Search",
        ButtonTone::Neutral,
        UiAction::SaveMarketSearch,
    );

    let y = y + adv_bar_h;
    let h = (h - adv_bar_h).max(200.0);

    let left_w = 342.0;
    let right_x = x + left_w + 10.0;
    let right_w = w - left_w - 10.0;

    // ══════════ LEFT COLUMN: ITEM TYPE, EQUIPMENT, REQUIREMENTS & TRADE FILTERS ══════════
    draw_card_surface(cr, x, y, left_w, h, pal.surface, pal.line, 10.0)?;

    if state.category_picker_open {
        draw_section_header(cr, x, y, left_w, 28.0, &pal)?;
        draw_text_exact(
            cr,
            x + 10.0,
            y + 7.5,
            "▾ SELECT ITEM CATEGORY",
            "Cantarell Bold 8.3",
            if pal.is_dark() { pal.warn } else { pal.ink_2 },
            245,
        );
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + left_w - 60.0,
            y + 4.0,
            52.0,
            20.0,
            "Close",
            ButtonTone::BadSoft,
            UiAction::ToggleCategoryPicker,
        );

        let cols = 3usize;
        let gap = 5.0;
        let bw = (left_w - 20.0 - gap * (cols as f64 - 1.0)) / cols as f64;
        let bh = 25.0;
        let start_y = y + 36.0;
        for (i, &cat) in MarketCategory::ALL.iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let bx = x + 10.0 + col as f64 * (bw + gap);
            let by = start_y + row as f64 * (bh + 5.0);
            if by + bh > y + h - 8.0 {
                break;
            }
            let active = mq.category == cat;
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                bx,
                by,
                bw,
                bh,
                cat.label(),
                if active { ButtonTone::AccentSoft } else { ButtonTone::Neutral },
                UiAction::PickMarketCategory(cat),
            );
        }
    } else {
        let pad = 10.0;
        let cw = left_w - pad * 2.0;
        let hdr_col = if pal.is_dark() { pal.warn } else { pal.ink_2 };

        // Section 1: Type & Rarity Filters (real PoE2 Trade `.filter-group-header`!)
        draw_section_header(cr, x, y, left_w, 23.0, &pal)?;
        draw_text_exact(cr, x + pad, y + 5.0, "▾ TYPE FILTERS", "Cantarell Bold 8.0", hdr_col, 200);
        let mut cy = y + 29.0;

        let cat_lbl = format!("Item Category:  {}  ▾", mq.category.label());
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + pad,
            cy,
            cw,
            24.0,
            &cat_lbl,
            if mq.category != MarketCategory::Any { ButtonTone::AccentSoft } else { ButtonTone::Neutral },
            UiAction::ToggleCategoryPicker,
        );
        cy += 29.0;

        let rars = [
            MarketRarityFilter::Any,
            MarketRarityFilter::Rare,
            MarketRarityFilter::Unique,
            MarketRarityFilter::Magic,
        ];
        let r_gap = 4.0;
        let rw = (cw - r_gap * 3.0) / 4.0;
        for (i, &rf) in rars.iter().enumerate() {
            let active = mq.rarity == rf;
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                x + pad + i as f64 * (rw + r_gap),
                cy,
                rw,
                21.0,
                rf.label(),
                if active { ButtonTone::AccentSoft } else { ButtonTone::Neutral },
                UiAction::SetMarketRarity(rf),
            );
        }
        cy += 27.0;

        // Section 2: Equipment & Requirements (PoE2 Trade joined `.filter-property` rows!)
        draw_divider(cr, x + 1.0, x + left_w - 1.0, cy, &pal)?;
        draw_section_header(cr, x, cy, left_w, 22.0, &pal)?;
        draw_text_exact(
            cr,
            x + pad,
            cy + 4.5,
            "▾ EQUIPMENT & REQUIREMENTS",
            "Cantarell Bold 8.0",
            hdr_col,
            260,
        );
        cy += 28.0;

        let col2_x = x + pad + 165.0;
        let lbl_w = 82.0;
        let box_w = 74.0;

        let draw_lbl = |lx: f64, ly: f64, text: &str, h_row: f64| -> Result<()> {
            draw_filter_label_cell(cr, lx, ly, lbl_w, h_row, &pal)?;
            draw_text_exact(cr, lx + 6.0, ly + 3.5, text, "Cantarell 8.2", pal.ink_2, (lbl_w - 8.0) as i32);
            Ok(())
        };

        // Row A: Min DPS | Min iLvl
        draw_lbl(x + pad, cy, "Min DPS", 22.0)?;
        draw_numeric_box(
            cr,
            hitboxes,
            state,
            x + pad + lbl_w + 1.0,
            cy,
            box_w,
            22.0,
            "min",
            mq.min_dps.map(|v| format!("{v:.0}")),
            TextFocus::MarketNumeric(MarketNumericField::MinDps),
            UiAction::FocusMarketNumeric(MarketNumericField::MinDps),
        );
        draw_lbl(col2_x, cy, "Min iLvl", 22.0)?;
        draw_numeric_box(
            cr,
            hitboxes,
            state,
            col2_x + lbl_w + 1.0,
            cy,
            box_w,
            22.0,
            "min",
            mq.min_ilvl.map(|v| v.to_string()),
            TextFocus::MarketNumeric(MarketNumericField::MinIlvl),
            UiAction::FocusMarketNumeric(MarketNumericField::MinIlvl),
        );
        cy += 26.0;

        // Row B: Min Armour | Min Evasion
        draw_lbl(x + pad, cy, "Armour", 22.0)?;
        draw_numeric_box(
            cr,
            hitboxes,
            state,
            x + pad + lbl_w + 1.0,
            cy,
            box_w,
            22.0,
            "min",
            mq.min_armour.map(|v| v.to_string()),
            TextFocus::MarketNumeric(MarketNumericField::MinArmour),
            UiAction::FocusMarketNumeric(MarketNumericField::MinArmour),
        );
        draw_lbl(col2_x, cy, "Evasion", 22.0)?;
        draw_numeric_box(
            cr,
            hitboxes,
            state,
            col2_x + lbl_w + 1.0,
            cy,
            box_w,
            22.0,
            "min",
            mq.min_evasion.map(|v| v.to_string()),
            TextFocus::MarketNumeric(MarketNumericField::MinEvasion),
            UiAction::FocusMarketNumeric(MarketNumericField::MinEvasion),
        );
        cy += 26.0;

        // Row C: Min ES | Rune Sockets
        draw_lbl(x + pad, cy, "Energy Sh", 22.0)?;
        draw_numeric_box(
            cr,
            hitboxes,
            state,
            x + pad + lbl_w + 1.0,
            cy,
            box_w,
            22.0,
            "min",
            mq.min_es.map(|v| v.to_string()),
            TextFocus::MarketNumeric(MarketNumericField::MinEs),
            UiAction::FocusMarketNumeric(MarketNumericField::MinEs),
        );
        draw_lbl(col2_x, cy, "Sockets", 22.0)?;
        let sock_lbl = mq
            .min_sockets
            .map(|s| format!("{s}+"))
            .unwrap_or_else(|| "Any".to_string());
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            col2_x + lbl_w + 1.0,
            cy,
            box_w,
            22.0,
            &sock_lbl,
            if mq.min_sockets.is_some() { ButtonTone::AccentSoft } else { ButtonTone::Neutral },
            UiAction::CycleMarketSockets,
        );
        cy += 26.0;

        // Row D: Max Req Level + 1-click `My Lv` toggle!
        draw_lbl(x + pad, cy, "Req Level", 22.0)?;
        draw_numeric_box(
            cr,
            hitboxes,
            state,
            x + pad + lbl_w + 1.0,
            cy,
            box_w,
            22.0,
            "max",
            mq.effective_max_req_level().map(|v| v.to_string()),
            TextFocus::MarketNumeric(MarketNumericField::MaxReqLevel),
            UiAction::FocusMarketNumeric(MarketNumericField::MaxReqLevel),
        );
        let my_lv = state.effective_level();
        let my_lv_lbl = if mq.use_my_level {
            format!("✓ My Lv ({my_lv})")
        } else {
            format!("Use My Lv ({my_lv})")
        };
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            col2_x,
            cy,
            lbl_w + box_w + 1.0,
            22.0,
            &my_lv_lbl,
            if mq.use_my_level { ButtonTone::GoodSoft } else { ButtonTone::Neutral },
            UiAction::ToggleMarketMyLevel,
        );
        cy += 28.0;

        // Section 3: Trade & Buyout Filters + Sort
        draw_divider(cr, x + 1.0, x + left_w - 1.0, cy, &pal)?;
        draw_section_header(cr, x, cy, left_w, 22.0, &pal)?;
        draw_text_exact(cr, x + pad, cy + 4.5, "▾ TRADE FILTERS & SORT", "Cantarell Bold 8.0", hdr_col, 240);
        cy += 28.0;

        draw_lbl(x + pad, cy, "Max Price", 23.0)?;
        draw_numeric_box(
            cr,
            hitboxes,
            state,
            x + pad + lbl_w + 1.0,
            cy,
            box_w,
            23.0,
            "max",
            mq.max_price.as_ref().map(|(a, _)| format!("{a:.0}")),
            TextFocus::MarketNumeric(MarketNumericField::MaxPrice),
            UiAction::FocusMarketNumeric(MarketNumericField::MaxPrice),
        );
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            col2_x,
            cy,
            70.0,
            23.0,
            mq.short_budget_currency(),
            if mq.max_price.is_some()
                || (!mq.max_price_currency.is_empty() && mq.max_price_currency != "any")
            {
                ButtonTone::WarnSoft
            } else {
                ButtonTone::Neutral
            },
            UiAction::CycleMarketBudgetCurrency,
        );
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            col2_x + 74.0,
            cy,
            83.0,
            23.0,
            mq.corrupted.label(),
            if mq.corrupted != CorruptedFilter::Any { ButtonTone::BadSoft } else { ButtonTone::Neutral },
            UiAction::CycleMarketCorrupted,
        );
        cy += 28.0;

        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + pad,
            cy,
            157.0,
            24.0,
            mq.status.label(),
            if mq.status == MarketStatusFilter::InstantBuyout {
                ButtonTone::AccentSoft
            } else {
                ButtonTone::GoodSoft
            },
            UiAction::CycleMarketStatus,
        );
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            col2_x,
            cy,
            157.0,
            24.0,
            mq.sort.label(),
            ButtonTone::Neutral,
            UiAction::CycleMarketSort,
        );
    }

    // ══════════ RIGHT COLUMN: `+ ADD STAT FILTER` (ALL 4,053 OFFICIAL POE2 MODS!) ══════════
    draw_card_surface(cr, right_x, y, right_w, h, pal.surface, pal.line, 2.5)?;
    draw_section_header(cr, right_x, y, right_w, 23.0, &pal)?;
    let pad = 10.0;
    let cw = right_w - pad * 2.0;

    let stat_hdr = format!(
        "▾ STAT FILTERS ({} official PoE2 mods)",
        state.stat_index.len().max(4053)
    );
    draw_text_exact(
        cr,
        right_x + pad,
        y + 5.0,
        &stat_hdr,
        "Cantarell Bold 8.0",
        if pal.is_dark() { pal.warn } else { pal.ink_2 },
        280,
    );
    if !mq.custom_stats.is_empty() {
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            right_x + right_w - pad - 52.0,
            y + 2.5,
            52.0,
            18.0,
            "Clear",
            ButtonTone::BadSoft,
            UiAction::ClearCustomMarketStats,
        );
    }
    let mut ry = y + 29.0;

    // `+ Add Stat Filter` fuzzy search input box!
    let stat_focused = state.text_focus == TextFocus::StatFilterSearch;
    draw_input_box(cr, right_x + pad, ry, cw, 26.0, stat_focused, &pal)?;
    hitboxes.push(HitBox {
        x: right_x + pad,
        y: ry,
        w: cw,
        h: 26.0,
        action: UiAction::FocusStatFilterSearch,
    });
    draw_reactive_input_text(
        cr,
        right_x + pad + 9.0,
        ry,
        cw - 18.0,
        26.0,
        &state.stat_search_query,
        "+ Add Stat Filter  (type any PoE2 modifier...)",
        "Cantarell 8.8",
        stat_focused,
        state.text_selected_all,
        state.cursor_visible,
        pal.accent_strong,
        &pal,
    )?;
    ry += 31.0;

    // Live 4,053-stat autocomplete results while typing in `+ Add Stat Filter`!
    let stat_matches = if !state.stat_search_query.trim().is_empty() {
        search_stat_index(&state.stat_index, &state.stat_search_query, 6)
    } else {
        Vec::new()
    };
    let has_stat_matches = !stat_matches.is_empty();

    if !stat_matches.is_empty() {
        let drop_h = 8.0 + stat_matches.len() as f64 * 25.0;
        draw_card_surface(cr, right_x + pad, ry, cw, drop_h, pal.surface_subtle, pal.accent_line, 8.0)?;
        let mut ay = ry + 4.0;
        for (id, grp, lbl) in stat_matches {
            let short_g = match grp.as_str() {
                "PSEUDO" => "[PSEUDO]",
                "IMPLICIT" => "[IMP]",
                _ => "[EXP]",
            };
            let btn_lbl = format!("{short_g}  {lbl}");
            let tone = if grp == "PSEUDO" {
                ButtonTone::AccentSoft
            } else {
                ButtonTone::Neutral
            };
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                right_x + pad + 4.0,
                ay,
                cw - 8.0,
                22.0,
                &btn_lbl,
                tone,
                UiAction::AddCustomMarketStat { id, group: grp, label: lbl },
            );
            ay += 25.0;
        }
        ry += drop_h + 6.0;
    }

    // Active Stat Filters (each with `☑`, label, editable `Min` box, editable `Max` box, `×`!)
    if !mq.custom_stats.is_empty() {
        for (idx, st) in mq.custom_stats.iter().enumerate() {
            if ry + 26.0 > y + h - 86.0 {
                break;
            }
            let row_w = cw;
            let del_w = 22.0;
            let num_w = 46.0;
            let lbl_w = (row_w - del_w - num_w * 2.0 - 12.0).max(120.0);
            let mark = if st.enabled { "☑" } else { "☐" };
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                right_x + pad,
                ry,
                lbl_w,
                23.0,
                &format!("{mark} {}", st.label),
                if st.enabled { ButtonTone::GoodSoft } else { ButtonTone::Neutral },
                UiAction::ToggleCustomMarketStat(idx),
            );
            draw_numeric_box(
                cr,
                hitboxes,
                state,
                right_x + pad + lbl_w + 4.0,
                ry,
                num_w,
                23.0,
                "min",
                st.min_value.map(|v| format!("{v:.0}")),
                TextFocus::CustomStatMin(idx),
                UiAction::FocusCustomStatMin(idx),
            );
            draw_numeric_box(
                cr,
                hitboxes,
                state,
                right_x + pad + lbl_w + num_w + 8.0,
                ry,
                num_w,
                23.0,
                "max",
                st.max_value.map(|v| format!("{v:.0}")),
                TextFocus::CustomStatMax(idx),
                UiAction::FocusCustomStatMax(idx),
            );
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                right_x + pad + row_w - del_w,
                ry,
                del_w,
                23.0,
                "×",
                ButtonTone::BadSoft,
                UiAction::RemoveCustomMarketStat(idx),
            );
            ry += 26.0;
        }
        ry += 4.0;
    }

    // Bottom of Right Column (when space remains): Quick-Add Popular Mod Chips + Saved Searches!
    let quick_area_y = (y + h - 114.0).max(ry + 4.0);
    if quick_area_y + 52.0 <= y + h - 6.0 && !has_stat_matches {
        draw_divider(cr, right_x + pad, right_x + right_w - pad, quick_area_y, &pal)?;
        draw_text_exact(
            cr,
            right_x + pad,
            quick_area_y + 6.0,
            "QUICK-ADD POPULAR MODS",
            "Cantarell Bold 7.8",
            pal.ink_3,
            240,
        );
        let pops: [(&str, &'static str); 8] = [
            ("+Life", "total maximum life"),
            ("+Fire Res", "total to fire resistance"),
            ("+Cold Res", "total to cold resistance"),
            ("+Light Res", "total to lightning resistance"),
            ("+Move Spd", "increased movement speed"),
            ("+Spirit", "to spirit"),
            ("+Stun Thr", "to stun threshold"),
            ("+Melee Lv", "level of all melee skills"),
        ];
        let p_gap = 4.0;
        let pw = (cw - p_gap * 3.0) / 4.0;
        for (i, &(lbl, needle)) in pops.iter().enumerate() {
            let col = i % 4;
            let row = i / 4;
            let px = right_x + pad + col as f64 * (pw + p_gap);
            let py = quick_area_y + 22.0 + row as f64 * 24.0;
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                px,
                py,
                pw,
                20.0,
                lbl,
                ButtonTone::Neutral,
                UiAction::QuickAddPopularStat(needle),
            );
        }
    }

    Ok(None)
}

/// Full-height Market Results + Clean Item & Seller Inspector!
fn render_market_results_view(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();

    // Top Active Filter Summary Strip (`◀ Edit Filters` + active summary + Sort + Load +10)
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x,
        y,
        96.0,
        22.0,
        "◀ Edit Filters",
        ButtonTone::Neutral,
        UiAction::SetSearchSubTab(SearchSubTab::Filters),
    );
    let summary = state.market_query.summary_title();
    draw_text_exact(
        cr,
        x + 104.0,
        y + 3.0,
        &summary,
        "Cantarell Bold 8.6",
        pal.ink,
        (w - 392.0).max(80.0) as i32,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - 278.0,
        y,
        90.0,
        22.0,
        if state.market_online_only { "● Online Only" } else { "Online Only" },
        if state.market_online_only { ButtonTone::GoodSoft } else { ButtonTone::Neutral },
        UiAction::ToggleMarketOnlineOnly,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - 182.0,
        y,
        106.0,
        22.0,
        state.market_query.sort.label(),
        ButtonTone::Neutral,
        UiAction::CycleMarketSort,
    );
    if let Some(ref res) = state.market_result {
        if res.has_more() {
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                x + w - 70.0,
                y,
                70.0,
                22.0,
                "Load +10",
                ButtonTone::AccentSoft,
                UiAction::LoadMoreMarket,
            );
        }
    }

    let split_y = y + 28.0;
    let split_h = (h - 28.0).max(160.0);
    let left_w = (w * 0.43).clamp(300.0, 420.0);
    let right_x = x + left_w + 10.0;
    let right_w = w - left_w - 10.0;

    // ── LEFT PANEL: SCROLLABLE LIVE SELLER LISTINGS ──
    draw_card_surface(cr, x, split_y, left_w, split_h, pal.surface, pal.line, 2.5)?;
    draw_section_header(cr, x, split_y, left_w, 23.0, &pal)?;
    let list_hdr = if state.market_is_searching {
        "▾ MARKET RESULTS  ·  ● Searching...".to_string()
    } else if let Some(ref res) = state.market_result {
        let spd = if res.cached {
            "⚡ cached".to_string()
        } else {
            format!("{}ms", res.elapsed_ms)
        };
        format!("▾ RESULTS ({} matches · {spd})", res.total_matches)
    } else {
        "▾ NO SEARCH RUN YET".to_string()
    };
    draw_text_exact(
        cr,
        x + 10.0,
        split_y + 5.0,
        &list_hdr,
        "Cantarell Bold 8.0",
        if state.market_is_searching {
            pal.accent_strong
        } else if pal.is_dark() {
            pal.warn
        } else {
            pal.ink_2
        },
        (left_w - 20.0) as i32,
    );

    if let Some(ref err) = state.market_error {
        draw_error_retry_card(
            cr,
            hitboxes,
            state.hover_pos,
            x + 8.0,
            split_y + 32.0,
            left_w - 16.0,
            "Could not load Market listings",
            err,
            UiAction::ExecuteMarketSearch,
            &pal,
        )?;
    } else if state.market_is_searching && state.market_result.is_none() {
        let mut sy = split_y + 30.0;
        if let Some(secs) = state
            .market_search_started_at
            .map(|t| t.elapsed().as_secs())
            .filter(|&s| s >= 4)
        {
            let bh = draw_slow_loading_notice(
                cr,
                x + 8.0,
                sy,
                left_w - 16.0,
                secs,
                "PoE2 Trade servers",
                &pal,
            )?;
            sy += bh + 8.0;
        } else {
            draw_text_single_line(
                cr,
                x + 10.0,
                sy,
                left_w - 20.0,
                "Searching live PoE2 Trade2 market listings...",
                "Cantarell 8.3",
                pal.ink_2,
            );
            sy += 20.0;
        }
        draw_skeleton_list_rows(
            cr,
            x + 6.0,
            sy,
            left_w - 12.0,
            split_y + split_h - 6.0,
            44.0,
            &pal,
        )?;
    } else if let Some(ref res) = state.market_result {
        let mut ry = split_y + 28.0;
        if state.market_is_searching {
            if let Some(secs) = state
                .market_search_started_at
                .map(|t| t.elapsed().as_secs())
                .filter(|&s| s >= 4)
            {
                let bh = draw_slow_loading_notice(
                    cr,
                    x + 6.0,
                    ry,
                    left_w - 12.0,
                    secs,
                    "PoE2 Trade servers",
                    &pal,
                )?;
                ry += bh + 6.0;
            }
        }
        let visible_mkt: Vec<(usize, &TradeListing)> = res
            .listings
            .iter()
            .enumerate()
            .filter(|(_, l)| !state.market_online_only || l.online)
            .collect();
        if res.listings.is_empty() {
            draw_text_exact(
                cr,
                x + 10.0,
                ry + 8.0,
                res.status_note
                    .as_deref()
                    .unwrap_or("No matching items found — click Edit Filters to loosen criteria."),
                "Cantarell 9.0",
                pal.ink_3,
                (left_w - 20.0) as i32,
            );
        } else if visible_mkt.is_empty() {
            draw_text_exact(
                cr,
                x + 10.0,
                ry + 8.0,
                "No online sellers in this batch — click Load +10 or turn off Online Only.",
                "Cantarell 9.0",
                pal.ink_3,
                (left_w - 20.0) as i32,
            );
        } else {
            let row_h = 44.0;
            let show_mkt_more = res.has_more() || state.market_is_searching;
            let mkt_bottom = split_y + split_h - if show_mkt_more { 31.0 } else { 6.0 };
            let skip_n = state.market_scroll.min(visible_mkt.len().saturating_sub(1));
            for &(idx, l) in visible_mkt.iter().skip(skip_n) {
                if ry + row_h > mkt_bottom {
                    break;
                }
                let is_sel = state.market_selected_idx == Some(idx);
                let is_hov = state
                    .hover_pos
                    .map(|(mx, my)| {
                        mx >= x + 6.0 && mx <= x + left_w - 6.0 && my >= ry && my <= ry + row_h - 2.0
                    })
                    .unwrap_or(false);
                let (_, _, rar_accent, rar_title) = pal.rarity_palette(&l.rarity);

                let (row_bg, row_bd) = if is_sel {
                    (pal.accent_soft, pal.accent_line)
                } else if is_hov {
                    (pal.hover, pal.line_hover)
                } else {
                    (pal.bg, pal.line)
                };
                rounded_rect(cr, x + 6.0, ry, left_w - 12.0, row_h - 3.0, 2.5);
                cr.set_source_rgba(row_bg.0, row_bg.1, row_bg.2, 0.99);
                cr.fill_preserve()?;
                cr.set_source_rgba(row_bd.0, row_bd.1, row_bd.2, if is_sel { 0.98 } else { 0.92 });
                cr.set_line_width(if is_sel { 1.25 } else { 0.95 });
                cr.stroke()?;

                cr.rectangle(x + 7.0, ry + 1.0, 3.0, row_h - 5.0);
                cr.set_source_rgba(rar_accent.0, rar_accent.1, rar_accent.2, 0.98);
                cr.fill()?;

                // Crisp 33x33 item art thumbnail right on every Market Results listing row!
                let thumb_key = listing_icon_cache_key(l);
                draw_listing_item_thumb(
                    cr,
                    x + 13.0,
                    ry + 4.0,
                    33.0,
                    33.0,
                    l,
                    state.icon_surfaces.get(&thumb_key),
                    &pal,
                )?;
                let text_x = x + 52.0;

                let pl = l.price_label();
                let play = pangocairo::functions::create_layout(cr);
                play.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 8.4")));
                play.set_text(&pl);
                let (ptw, _) = play.pixel_size();
                cr.move_to(x + left_w - 12.0 - ptw as f64, ry + 5.0);
                cr.set_source_rgba(pal.warn.0, pal.warn.1, pal.warn.2, 1.0);
                pangocairo::functions::show_layout(cr, &play);

                let title_w = (x + left_w - 18.0 - ptw as f64 - text_x).max(60.0);
                let title_lay = pangocairo::functions::create_layout(cr);
                title_lay.set_font_description(Some(&cached_font_desc("Cantarell Bold 8.8")));
                title_lay.set_width((title_w as i32) * pango::SCALE);
                title_lay.set_ellipsize(pango::EllipsizeMode::End);
                title_lay.set_text(&l.display_title());
                cr.move_to(text_x, ry + 4.0);
                cr.set_source_rgba(rar_title.0, rar_title.1, rar_title.2, 1.0);
                pangocairo::functions::show_layout(cr, &title_lay);

                let seller_short: String = l.seller_ign.chars().take(9).collect();
                let stxt = format!("{seller_short} · {}", l.indexed_ago);
                let slay = pangocairo::functions::create_layout(cr);
                slay.set_font_description(Some(&cached_font_desc("Cantarell 7.7")));
                slay.set_text(&stxt);
                let (stw, _) = slay.pixel_size();
                let dot_col = if l.online { pal.good } else { pal.ink_3 };
                let stext_x = x + left_w - 12.0 - stw as f64;
                let dot_x = stext_x - 10.0;
                draw_text_exact(cr, dot_x, ry + 22.0, "●", "Cantarell Bold 7.8", dot_col, 12);
                cr.move_to(stext_x, ry + 22.0);
                cr.set_source_rgba(pal.ink_2.0, pal.ink_2.1, pal.ink_2.2, 0.96);
                pangocairo::functions::show_layout(cr, &slay);

                let h_w = (dot_x - 6.0 - text_x).max(48.0);
                let hlay = pangocairo::functions::create_layout(cr);
                hlay.set_font_description(Some(&cached_font_desc("Cantarell 7.9")));
                hlay.set_width((h_w as i32) * pango::SCALE);
                hlay.set_ellipsize(pango::EllipsizeMode::End);
                hlay.set_text(&l.highlight_summary());
                cr.move_to(text_x, ry + 22.0);
                cr.set_source_rgba(pal.ink_2.0, pal.ink_2.1, pal.ink_2.2, 1.0);
                pangocairo::functions::show_layout(cr, &hlay);

                hitboxes.push(HitBox {
                    x: x + 6.0,
                    y: ry,
                    w: left_w - 12.0,
                    h: row_h - 3.0,
                    action: UiAction::SelectMarketListing(idx),
                });
                ry += row_h;
            }
            if show_mkt_more {
                let lm_y = (ry + 2.0).min(split_y + split_h - 28.0);
                let remaining = res.all_result_ids.len().saturating_sub(res.fetched_count);
                let next_batch = remaining.min(10);
                let lm_lbl = if state.market_is_searching {
                    "Loading more sellers...".to_string()
                } else {
                    format!(
                        "Load More (+{next_batch}) · {}/{}",
                        res.listings.len(),
                        res.total_matches.max(res.all_result_ids.len() as u64)
                    )
                };
                draw_toned_button(
                    cr,
                    hitboxes,
                    state.hover_pos,
                    x + 6.0,
                    lm_y,
                    left_w - 12.0,
                    23.0,
                    &lm_lbl,
                    if state.market_is_searching {
                        ButtonTone::Neutral
                    } else {
                        ButtonTone::AccentSoft
                    },
                    UiAction::LoadMoreMarket,
                );
            }
        }
    } else {
        draw_text_exact(
            cr,
            x + 12.0,
            split_y + 34.0,
            "Click '◀ Edit Filters' or 'Search' above to query live Path of Exile 2 listings.",
            "Cantarell 9.0",
            pal.ink_3,
            (left_w - 24.0) as i32,
        );
    }

    // ── RIGHT PANEL: FULL ITEM & SELLER INSPECTOR ──
    if let (Some(sel), Some(ref res)) = (state.market_selected_idx, &state.market_result) {
        if let Some(listing) = res.listings.get(sel) {
            return render_listing_inspector(
                cr,
                hitboxes,
                state,
                listing,
                &res.trade_url,
                right_x,
                split_y,
                right_w,
                split_h,
                None,
            );
        }
    }

    draw_card_surface(cr, right_x, split_y, right_w, split_h, pal.surface, pal.line, 10.0)?;
    draw_text_exact(
        cr,
        right_x + 14.0,
        split_y + 16.0,
        "Click any listing on the left to inspect every modifier, tier, worn-gear comparison, and whisper the seller in-game.",
        "Cantarell 9.2",
        pal.ink_3,
        (right_w - 28.0) as i32,
    );
    Ok(())
}

/// Market Search History & Saved Searches view (1-click re-run, bookmark, remove, or clear).
fn render_market_history_view(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();
    let pad = 14.0;
    let left_w = (w * 0.62).floor();

    // ── LEFT CARD: Recent Market Searches ──
    draw_card_surface(cr, x, y, left_w, h, pal.surface, pal.line, 3.0)?;
    draw_text_exact(
        cr,
        x + pad,
        y + 12.0,
        "Recent Market Searches",
        "Cantarell Bold 9.4",
        pal.ink,
        260,
    );
    if !state.widgets.market_history.is_empty() {
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + left_w - pad - 56.0,
            y + 9.0,
            56.0,
            22.0,
            "Clear",
            ButtonTone::BadSoft,
            UiAction::ClearMarketHistory,
        );
    }
    draw_divider(cr, x + pad, x + left_w - pad, y + 38.0, &pal)?;

    let inner_w = left_w - pad * 2.0;
    if state.widgets.market_history.is_empty() {
        draw_text_single_line(
            cr,
            x + pad,
            y + 54.0,
            inner_w,
            "No recent searches yet — run any Market search to save it here automatically.",
            "Cantarell 8.6",
            pal.ink_3,
        );
    } else {
        let mut ry = y + 48.0;
        let row_h = 44.0;
        let skip_n = state
            .market_history_scroll
            .min(state.widgets.market_history.len().saturating_sub(1));
        for (idx, h_entry) in state.widgets.market_history.iter().enumerate().skip(skip_n) {
            if ry + row_h > y + h - 8.0 {
                break;
            }
            let del_w = 22.0;
            let save_w = 46.0;
            let click_w = (inner_w - save_w - del_w - 10.0).max(160.0);
            let is_hov = state.hover_pos.is_some_and(|(mx, my)| {
                mx >= x + pad && mx <= x + pad + click_w && my >= ry && my <= ry + row_h - 4.0
            });
            let row_bg = if is_hov {
                pal.hover
            } else if pal.is_dark() {
                pal.bg
            } else {
                pal.surface_subtle
            };
            draw_card_surface(
                cr,
                x + pad,
                ry,
                click_w,
                row_h - 4.0,
                row_bg,
                if is_hov { pal.line_hover } else { pal.line },
                2.5,
            )?;

            let mut meta_bits: Vec<String> = Vec::new();
            if !h_entry.rarity.is_empty() && h_entry.rarity != "any" {
                meta_bits.push(h_entry.rarity.clone());
            }
            if let Some(mp) = h_entry.max_price {
                let cur = if h_entry.max_price_currency.is_empty()
                    || h_entry.max_price_currency == "any"
                {
                    ""
                } else {
                    &h_entry.max_price_currency
                };
                if cur.is_empty() {
                    meta_bits.push(format!("≤ {mp:.0}"));
                } else {
                    meta_bits.push(format!("≤ {mp:.0} {cur}"));
                }
            }
            if !h_entry.custom_stats.is_empty() {
                meta_bits.push(format!("{} stat(s)", h_entry.custom_stats.len()));
            }
            if !h_entry.timestamp.is_empty() {
                meta_bits.push(h_entry.timestamp.clone());
            }
            let meta_str = if meta_bits.is_empty() {
                "Click to re-run live search".to_string()
            } else {
                meta_bits.join(" · ")
            };

            draw_text_single_line(
                cr,
                x + pad + 10.0,
                ry + 4.5,
                click_w - 18.0,
                &h_entry.label,
                "Cantarell Bold 8.8",
                pal.ink,
            );
            draw_text_single_line(
                cr,
                x + pad + 10.0,
                ry + 21.5,
                click_w - 18.0,
                &meta_str,
                "Cantarell 7.9",
                pal.ink_3,
            );

            hitboxes.push(HitBox {
                x: x + pad,
                y: ry,
                w: click_w,
                h: row_h - 4.0,
                action: UiAction::RunMarketHistoryItem(idx),
            });
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                x + pad + click_w + 5.0,
                ry + 7.0,
                save_w,
                24.0,
                "Save",
                ButtonTone::AccentSoft,
                UiAction::SaveMarketHistoryItem(idx),
            );
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                x + pad + click_w + 5.0 + save_w + 5.0,
                ry + 7.0,
                del_w,
                24.0,
                "×",
                ButtonTone::BadSoft,
                UiAction::DeleteMarketHistoryItem(idx),
            );
            ry += row_h;
        }
    }

    // ── RIGHT CARD: Saved Searches (lives cleanly here in History, never cluttering Search!) ──
    let rx = x + left_w + 10.0;
    let rw = w - left_w - 10.0;
    draw_card_surface(cr, rx, y, rw, h, pal.surface, pal.line, 3.0)?;
    draw_text_exact(
        cr,
        rx + pad,
        y + 12.0,
        "Saved Searches",
        "Cantarell Bold 9.4",
        pal.ink,
        200,
    );
    draw_divider(cr, rx + pad, rx + rw - pad, y + 38.0, &pal)?;
    let sw = rw - pad * 2.0;
    if state.widgets.saved_market_searches.is_empty() {
        draw_text_exact(
            cr,
            rx + pad,
            y + 52.0,
            "No saved searches yet.\nClick Save on any recent search or inside Advanced Filters to bookmark it here.",
            "Cantarell 8.2",
            pal.ink_3,
            sw as i32,
        );
    } else {
        let mut sy = y + 48.0;
        for (i, sv) in state.widgets.saved_market_searches.iter().enumerate() {
            if sy + 34.0 > y + h - 8.0 {
                break;
            }
            let del_w = 22.0;
            let bw = (sw - del_w - 5.0).max(80.0);
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                rx + pad,
                sy,
                bw,
                28.0,
                &sv.label,
                ButtonTone::AccentSoft,
                UiAction::RunSavedMarketSearch(i),
            );
            draw_toned_button(
                cr,
                hitboxes,
                state.hover_pos,
                rx + pad + bw + 5.0,
                sy,
                del_w,
                28.0,
                "×",
                ButtonTone::BadSoft,
                UiAction::DeleteSavedMarketSearch(i),
            );
            sy += 34.0;
        }
    }

    Ok(())
}

/// Offline Economy Price Catalog view with 1-click `Shop Live` handoff into Market Results!
fn render_market_catalog_view(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();
    let box_fill = if pal.is_dark() { pal.bg } else { pal.surface };
    draw_card_surface(cr, x, y, w, h, box_fill, pal.line_2, 2.5)?;
    let Some(ref db) = state.economy else {
        draw_text_exact(cr, x + 14.0, y + 18.0, "Loading live PoE2 item catalog...", "Cantarell 10", pal.ink_2, 400);
        return Ok(());
    };
    let hits = db.fuzzy_search(&state.search_query, 40);
    let skip_n = state.search_scroll.min(hits.len().saturating_sub(1));
    let mut ry = y + 10.0;
    for (i, item) in hits.iter().skip(skip_n).take(10).enumerate() {
        if i % 2 == 1 {
            rounded_rect(cr, x + 6.0, ry - 2.0, w - 12.0, 34.0, 6.0);
            cr.set_source_rgba(pal.surface_2.0, pal.surface_2.1, pal.surface_2.2, 0.72);
            cr.fill()?;
        }
        draw_text_exact(cr, x + 14.0, ry + 2.0, &item.name, "Cantarell Bold 9.8", pal.ink, 236);
        draw_text_exact(cr, x + 14.0, ry + 18.0, &item.category, "Cantarell 8", pal.ink_3, 200);
        let pstr = db.format_price(item.primary_value_div, &state.widgets.core_currency);
        draw_text_exact(cr, x + 258.0, ry + 7.0, &pstr, "JetBrains Mono Bold 9.2", pal.warn, 96);
        let tcol = if item.sparkline_change >= 0.0 { pal.good } else { pal.bad };
        draw_text_exact(cr, x + 360.0, ry + 7.0, &format!("{:+.1}%", item.sparkline_change), "JetBrains Mono Bold 8.6", tcol, 66);

        let mut bx = x + w - 284.0;
        draw_toned_button(cr, hitboxes, state.hover_pos, bx, ry + 4.0, 78.0, 24.0, "Shop Live", ButtonTone::Primary, UiAction::ShopCatalogItemLive(item.name.clone()));
        bx += 83.0;
        draw_toned_button(cr, hitboxes, state.hover_pos, bx, ry + 4.0, 56.0, 24.0, "Wiki", ButtonTone::Neutral, UiAction::OpenUrl(poe2_wiki_url(&item.name)));
        bx += 61.0;
        draw_toned_button(cr, hitboxes, state.hover_pos, bx, ry + 4.0, 64.0, 24.0, "PoE2DB", ButtonTone::Neutral, UiAction::OpenUrl(poe2db_item_url(&item.name)));
        bx += 69.0;
        draw_toned_button(cr, hitboxes, state.hover_pos, bx, ry + 4.0, 60.0, 24.0, "Stash", ButtonTone::AccentSoft, UiAction::StashSearch(format!("\"{}\"", item.name)));

        ry += 38.0;
        if ry > y + h - 34.0 {
            break;
        }
    }
    Ok(())
}

fn render_tab_stash_helper(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();
    let hdr_col = if pal.is_dark() { pal.warn } else { pal.ink_2 };

    // ── TOP CARD: One-Click Stash Search Presets ──
    let top_h = 206.0;
    draw_card_surface(cr, x, y, w, top_h, pal.surface, pal.line, 2.5)?;
    draw_section_header(cr, x, y, w, 26.0, &pal)?;
    draw_text_exact(
        cr,
        x + 12.0,
        y + 6.5,
        "▾ ONE-CLICK STASH SEARCH (OPEN STASH IN POE2 FIRST)",
        "Cantarell Bold 8.4",
        hdr_col,
        (w - 24.0) as i32,
    );

    let cols = 3usize;
    let pad = 12.0;
    let gap = 8.0;
    let inner_w = w - pad * 2.0;
    let bw = (inner_w - gap * (cols as f64 - 1.0)) / cols as f64;
    for (i, preset) in state.widgets.stash_presets.iter().enumerate() {
        let col = i % cols;
        let row = i / cols;
        let bx = x + pad + col as f64 * (bw + gap);
        let by = y + 36.0 + row as f64 * 38.0;
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            bx,
            by,
            bw,
            30.0,
            &format!("{}  ·  \"{}\"", preset.name, preset.query),
            ButtonTone::Neutral,
            UiAction::StashSearch(preset.query.clone()),
        );
    }

    // Clear "Open Stash first" hint strip
    let tip_y = y + 156.0;
    draw_card_surface(
        cr,
        x + pad,
        tip_y,
        inner_w,
        38.0,
        if pal.is_dark() { pal.bg } else { pal.surface_subtle },
        pal.line,
        2.5,
    )?;
    draw_text_exact(
        cr,
        x + pad + 10.0,
        tip_y + 11.0,
        "Tip: Open your Stash in Path of Exile 2 first — clicking focuses the Stash search box (Ctrl+F) and highlights matches.",
        "Cantarell Bold 8.2",
        if pal.is_dark() { pal.warn } else { pal.ink_2 },
        (inner_w - 20.0) as i32,
    );

    // ── BOTTOM CARD: Stash Navigation & Safe Waystone Stash Filter ──
    let bot_y = y + top_h + 10.0;
    let bot_h = (y + h - bot_y - 2.0).max(190.0);
    draw_card_surface(cr, x, bot_y, w, bot_h, pal.surface, pal.line, 2.5)?;
    draw_section_header(cr, x, bot_y, w, 26.0, &pal)?;
    draw_text_exact(
        cr,
        x + 12.0,
        bot_y + 6.5,
        "▾ STASH NAVIGATION & SAFE WAYSTONE FILTER",
        "Cantarell Bold 8.4",
        hdr_col,
        (w - 24.0) as i32,
    );

    let w1 = (inner_w * 0.42).floor();
    let w2 = (inner_w * 0.34).floor();
    let w3 = (inner_w - w1 - w2 - gap * 2.0).max(120.0);
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + pad,
        bot_y + 38.0,
        w1,
        30.0,
        if state.widgets.stash_scroll_enabled {
            "✓ Ctrl + Mouse Wheel Stash Tab Scroll: ON"
        } else {
            "☐ Ctrl + Mouse Wheel Stash Tab Scroll: OFF"
        },
        if state.widgets.stash_scroll_enabled {
            ButtonTone::GoodSoft
        } else {
            ButtonTone::Neutral
        },
        UiAction::ToggleStashScroll,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + pad + w1 + gap,
        bot_y + 38.0,
        w2,
        30.0,
        "Filter Safe Waystones (Auto-Regex)",
        ButtonTone::Primary,
        UiAction::ApplySafeWaystoneRegexStash,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + pad + w1 + gap + w2 + gap,
        bot_y + 38.0,
        w3,
        30.0,
        "Copy Waystone Regex",
        ButtonTone::AccentSoft,
        UiAction::CopySafeWaystoneRegex,
    );

    let tips = [
        "• Ctrl + Mouse Wheel flips your Stash tabs left and right quickly while your Stash is open.",
        "• Filter Safe Waystones builds a Stash regex that excludes every Deadly mod you marked in Info.",
        "• Price Check -> Find in Stash highlights matching item bases right inside your open Stash tab.",
        "• This window stays open until you click Hide — collapse anytime to the draggable floating bar.",
    ];
    let mut ty = bot_y + 82.0;
    for line in tips {
        if ty + 16.0 > bot_y + bot_h - 6.0 {
            break;
        }
        draw_text_exact(
            cr,
            x + pad + 4.0,
            ty,
            line,
            "Cantarell 8.6",
            pal.ink_2,
            (inner_w - 8.0) as i32,
        );
        ty += 22.0;
    }

    Ok(())
}

fn render_tab_xp_timer(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();

    // ── Top Bar: Segmented Sub-Tab Switcher (`Live Run | Rankings | History (N)`) + Controls ──
    let hist_lbl = if state.runs.store.completed.is_empty() {
        "History".to_string()
    } else {
        format!("History ({})", state.runs.store.completed.len())
    };
    let seg_w = 248.0;
    draw_segmented_track(cr, x, y, seg_w, 28.0, 8.0, &pal)?;
    let sub_tabs: [(&str, f64, RunsSubTab); 3] = [
        ("Live Run", 74.0, RunsSubTab::Live),
        ("Rankings", 76.0, RunsSubTab::Rankings),
        (&hist_lbl, 90.0, RunsSubTab::History),
    ];
    let mut sx = x + 3.0;
    for (lbl, sw, sub) in sub_tabs {
        let on = state.runs_subtab == sub;
        if on {
            draw_segmented_active(cr, sx, y + 2.5, sw, 23.0, 6.0, &pal)?;
        }
        let lay = pangocairo::functions::create_layout(cr);
        lay.set_font_description(Some(&cached_font_desc(if on {
            "Cantarell Bold 8.2"
        } else {
            "Cantarell 8.2"
        })));
        lay.set_text(lbl);
        let (tw, th) = lay.pixel_size();
        let col = if on {
            if pal.is_dark() { pal.warn } else { pal.ink }
        } else {
            pal.ink_2
        };
        cr.move_to(sx + (sw - tw as f64) / 2.0, y + (28.0 - th as f64) / 2.0);
        cr.set_source_rgba(col.0, col.1, col.2, 1.0);
        pangocairo::functions::show_layout(cr, &lay);
        hitboxes.push(HitBox {
            x: sx,
            y,
            w: sw,
            h: 28.0,
            action: UiAction::SetRunsSubTab(sub),
        });
        sx += sw + 1.0;
    }

    // Right-side clean toggles: Auto-Detect · Pin XP · Pin Run
    let pin_run_w = 82.0;
    let pin_xp_w = 74.0;
    let auto_w = 114.0;
    let rx_pin_run = x + w - pin_run_w;
    let rx_pin_xp = rx_pin_run - 6.0 - pin_xp_w;
    let rx_auto = rx_pin_xp - 6.0 - auto_w;

    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        rx_auto,
        y + 1.0,
        auto_w,
        26.0,
        if state.runs.store.auto_detect { "● Auto-Detect" } else { "Auto-Detect: Off" },
        if state.runs.store.auto_detect { ButtonTone::GoodSoft } else { ButtonTone::Neutral },
        UiAction::ToggleRunsAutoDetect,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        rx_pin_xp,
        y + 1.0,
        pin_xp_w,
        26.0,
        if state.widgets.xp_pinned { "✓ Pin XP" } else { "Pin XP" },
        if state.widgets.xp_pinned { ButtonTone::AccentSoft } else { ButtonTone::Neutral },
        UiAction::TogglePinXp,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        rx_pin_run,
        y + 1.0,
        pin_run_w,
        26.0,
        if state.widgets.stopwatch_pinned { "✓ Pin Run" } else { "Pin Run" },
        if state.widgets.stopwatch_pinned { ButtonTone::AccentSoft } else { ButtonTone::Neutral },
        UiAction::TogglePinStopwatch,
    );

    let body_y = y + 35.0;
    let body_h = (h - 35.0).max(180.0);

    match state.runs_subtab {
        RunsSubTab::Live => render_runs_live_view(cr, hitboxes, state, x, body_y, w, body_h),
        RunsSubTab::Rankings => render_runs_rankings_view(cr, hitboxes, state, x, body_y, w, body_h),
        RunsSubTab::History => render_runs_history_view(cr, hitboxes, state, x, body_y, w, body_h),
    }
}

fn dungeon_category_style(cat: DungeonCategory, pal: &ThemePalette) -> (Rgb, Rgb, Rgb) {
    match cat {
        DungeonCategory::EndgameMap => (pal.accent_soft, pal.accent_line, pal.accent_strong),
        DungeonCategory::PinnacleBoss => (pal.bad_soft, pal.bad_line, pal.bad),
        DungeonCategory::Trial => (pal.warn_soft, pal.warn_line, pal.warn),
        DungeonCategory::Campaign => (pal.good_soft, pal.good_line, pal.good),
    }
}

fn drop_kind_style(kind: DropKind, pal: &ThemePalette) -> (Rgb, Rgb, Rgb) {
    match kind {
        DropKind::Currency => (pal.warn_soft, pal.warn_line, pal.warn),
        DropKind::Unique => {
            let (bg, bd, _, fg) = pal.rarity_palette("Unique");
            (bg, bd, fg)
        }
        DropKind::Waystone => (pal.accent_soft, pal.accent_line, pal.accent_strong),
        DropKind::RareGear => {
            let (bg, bd, _, fg) = pal.rarity_palette("Rare");
            (bg, bd, fg)
        }
        DropKind::Other => (pal.surface_2, pal.line_2, pal.ink_2),
    }
}

fn draw_badge_pill(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    text: &str,
    bg: Rgb,
    bd: Rgb,
    fg: Rgb,
) -> Result<f64> {
    let lay = pangocairo::functions::create_layout(cr);
    lay.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 7.0")));
    lay.set_text(text);
    let (tw, th) = lay.pixel_size();
    let pw = tw as f64 + 10.0;
    let ph = 16.0;
    rounded_rect(cr, x, y, pw, ph, 2.5);
    cr.set_source_rgba(bg.0, bg.1, bg.2, 0.98);
    cr.fill_preserve()?;
    cr.set_source_rgba(bd.0, bd.1, bd.2, 0.92);
    cr.set_line_width(0.85);
    cr.stroke()?;
    cr.move_to(x + 5.0, y + (ph - th as f64) / 2.0);
    cr.set_source_rgba(fg.0, fg.1, fg.2, 1.0);
    pangocairo::functions::show_layout(cr, &lay);
    Ok(pw)
}

/// Live Dungeon Monitor: Auto-Start/Pause Timer + XP Efficiency + 1-Click Loot Logger + Live Drop List!
fn render_runs_live_view(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();
    let div_ex = state
        .economy
        .as_ref()
        .map(|d| d.divine_to_exalted)
        .unwrap_or(120.0);
    let active = state.runs.active.as_ref();
    let area_lv = active
        .map(|r| r.area_level)
        .unwrap_or(state.live_area_level);
    let xp = calc_xp_penalty(state.effective_level(), area_lv);
    let xp_ok = (xp.exp_multiplier_pct - 100.0).abs() < 0.05 && xp.over_ideal >= 0;

    // ══════════ TOP BANNER: ACTIVE DUNGEON TIMER, STATUS, CONTROLS & XP EFFICIENCY ══════════
    let banner_h = 104.0;
    let banner_bd = match active.map(|r| r.status) {
        Some(RunStatus::Running) => pal.good_line,
        Some(RunStatus::PausedTown | RunStatus::PausedAfk) => pal.warn_line,
        _ => pal.line_2,
    };
    draw_card_surface(cr, x, y, w, banner_h, pal.surface, banner_bd, 3.0)?;

    // Top-left status pill + Dungeon Name + Category pill
    let mut hx = x + 12.0;
    let hy = y + 10.0;
    let (st_lbl, st_bg, st_bd, st_fg) = match active.map(|r| r.status) {
        Some(RunStatus::Running) => ("● RUNNING", pal.good_soft, pal.good_line, pal.good),
        Some(RunStatus::PausedTown) => ("⏸ PAUSED · TOWN", pal.warn_soft, pal.warn_line, pal.warn),
        Some(RunStatus::PausedAfk) => ("⏸ PAUSED · AFK", pal.warn_soft, pal.warn_line, pal.warn),
        Some(RunStatus::PausedManual) => ("⏸ PAUSED", pal.surface_2, pal.line_2, pal.ink_2),
        None => ("○ READY", pal.surface_2, pal.line_2, pal.ink_3),
    };
    let st_w = draw_badge_pill(cr, hx, hy + 2.0, st_lbl, st_bg, st_bd, st_fg)?;
    hx += st_w + 6.0;

    if let Some(run) = active {
        let (cbg, cbd, cfg) = dungeon_category_style(run.category, &pal);
        let cw = draw_badge_pill(cr, hx, hy + 2.0, run.category.label(), cbg, cbd, cfg)?;
        hx += cw + 8.0;
    }

    let zone_title = active
        .map(|r| r.zone_name.as_str())
        .unwrap_or(if state.live_zone != "Unknown" {
            state.live_zone.as_str()
        } else {
            "Enter any Dungeon or Map (or click Start)"
        });
    let timer_col_w = 188.0;
    let title_max_w = (x + w - timer_col_w - hx - 8.0).max(120.0);
    draw_text_single_line(
        cr,
        hx,
        hy - 1.0,
        title_max_w,
        zone_title,
        "Cantarell Bold 11.4",
        if active.is_some() {
            if pal.is_dark() { pal.warn } else { pal.ink }
        } else {
            pal.ink_2
        },
    );

    // Second row left: Area Lv + XP Gain % + Linked Waystone info
    let xp_col = if xp_ok { pal.good } else { pal.bad };
    let mut sub_bits = vec![format!("Area Lv {area_lv}")];
    sub_bits.push(format!(
        "XP {:.1}%{} (Safe ±{}, Over {:+})",
        xp.exp_multiplier_pct,
        if xp.has_high_level_caveat { "*" } else { "" },
        xp.safe_zone,
        xp.over_ideal
    ));
    if let Some(ws) = active.and_then(|r| r.waystone.as_ref()) {
        sub_bits.push(format!("Waystone: {}", ws.short_label()));
    }
    draw_text_single_line(
        cr,
        x + 12.0,
        y + 34.0,
        w - timer_col_w - 22.0,
        &sub_bits.join("  ·  "),
        "Cantarell Bold 8.3",
        xp_col,
    );

    // Top-right: Big Monospace Run Timer + compact pit-stop / death / level-up stats
    let timer_str = active
        .map(|r| format_duration_live(r.active_duration()))
        .unwrap_or_else(|| "00:00.0".to_string());
    let tlay = pangocairo::functions::create_layout(cr);
    tlay.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 19.0")));
    tlay.set_text(&timer_str);
    let (ttw, _) = tlay.pixel_size();
    let timer_col = match active.map(|r| r.status) {
        Some(RunStatus::Running) => {
            if pal.is_dark() { pal.warn } else { pal.accent_strong }
        }
        Some(RunStatus::PausedTown | RunStatus::PausedAfk) => pal.warn,
        _ => pal.ink_2,
    };
    cr.move_to(x + w - 14.0 - ttw as f64, y + 6.0);
    cr.set_source_rgba(timer_col.0, timer_col.1, timer_col.2, 1.0);
    pangocairo::functions::show_layout(cr, &tlay);

    let sub_meta = if let Some(run) = active {
        format!(
            "Town {} · Portals {} · Lv+ {} · Deaths {}",
            format_duration_mmss(run.town_secs()),
            run.portals_used,
            run.level_ups,
            run.deaths
        )
    } else {
        "Auto-starts on dungeon entry · Pauses in town".to_string()
    };
    let mlay = pangocairo::functions::create_layout(cr);
    mlay.set_font_description(Some(&cached_font_desc("Cantarell 7.8")));
    mlay.set_text(&sub_meta);
    let (mtw, _) = mlay.pixel_size();
    cr.move_to(x + w - 14.0 - mtw as f64, y + 40.0);
    cr.set_source_rgba(pal.ink_3.0, pal.ink_3.1, pal.ink_3.2, 1.0);
    pangocairo::functions::show_layout(cr, &mlay);

    // Bottom Control Strip inside Banner: Run Controls (Left) + Compact XP Level Controls (Right)
    draw_divider(cr, x + 10.0, x + w - 10.0, y + 62.0, &pal)?;
    let ctrl_y = y + 70.0;
    let is_running = active.is_some_and(|r| r.status == RunStatus::Running);
    let primary_lbl = if is_running {
        "Pause (F7)"
    } else if active.is_some() {
        "Resume (F7)"
    } else {
        "Start Run (F7)"
    };
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + 12.0,
        ctrl_y,
        106.0,
        24.0,
        primary_lbl,
        if is_running { ButtonTone::WarnSoft } else { ButtonTone::GoodSoft },
        UiAction::RunStartOrPause,
    );
    if active.is_some() {
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + 124.0,
            ctrl_y,
            106.0,
            24.0,
            "End & Save (F8)",
            ButtonTone::Primary,
            UiAction::RunEndAndSave,
        );
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + 236.0,
            ctrl_y,
            66.0,
            24.0,
            "Discard",
            ButtonTone::BadSoft,
            UiAction::RunDiscard,
        );
    }

    // Compact Character Level XP Controls on Right of Banner
    let auto_lv_w = 62.0;
    let plus_w = 26.0;
    let lv_lbl_w = 56.0;
    let minus_w = 26.0;
    let right_end = x + w - 12.0;
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        right_end - auto_lv_w,
        ctrl_y,
        auto_lv_w,
        24.0,
        if state.widgets.xp_manual_level.is_some() { "Auto Lv" } else { "✓ Auto" },
        if state.widgets.xp_manual_level.is_some() { ButtonTone::AccentSoft } else { ButtonTone::Neutral },
        UiAction::XpLevelAuto,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        right_end - auto_lv_w - 4.0 - plus_w,
        ctrl_y,
        plus_w,
        24.0,
        "+",
        ButtonTone::Neutral,
        UiAction::XpLevelDelta(1),
    );
    let lv_x = right_end - auto_lv_w - 4.0 - plus_w - 4.0 - lv_lbl_w;
    draw_text_single_line(
        cr,
        lv_x,
        ctrl_y + 4.5,
        lv_lbl_w,
        &format!("Lv {}", xp.player_level),
        "JetBrains Mono Bold 8.5",
        pal.ink,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        lv_x - 4.0 - minus_w,
        ctrl_y,
        minus_w,
        24.0,
        "−",
        ButtonTone::Neutral,
        UiAction::XpLevelDelta(-1),
    );

    // ══════════ LOWER 2-COLUMN BODY: QUICK CURRENCY & LOOT LOGGER | LIVE RUN DROPS ══════════
    let split_y = y + banner_h + 8.0;
    let split_h = (h - banner_h - 8.0).max(160.0);
    let left_w = (w * 0.46).clamp(310.0, 440.0);
    let right_x = x + left_w + 10.0;
    let right_w = w - left_w - 10.0;

    // ── LEFT PANEL: RUN VALUE KPIs + 1-CLICK CURRENCY / DROP LOGGER ──
    draw_card_surface(cr, x, split_y, left_w, split_h, pal.surface, pal.line, 2.5)?;
    draw_section_header(cr, x, split_y, left_w, 24.0, &pal)?;
    draw_text_exact(
        cr,
        x + 10.0,
        split_y + 5.0,
        "▾ QUICK LOOT & CURRENCY LOG",
        "Cantarell Bold 8.0",
        if pal.is_dark() { pal.warn } else { pal.ink_2 },
        (left_w - 20.0) as i32,
    );

    // 3 Crisp KPI Mini-Cards: Run Loot | Value / hr | Drops
    let kpi_y = split_y + 31.0;
    let kpi_gap = 6.0;
    let kpi_w = ((left_w - 20.0 - kpi_gap * 2.0) / 3.0).floor();
    let kpi_h = 44.0;
    let total_ex = active.map(ActiveDungeonRun::total_value_ex).unwrap_or(0.0);
    let ex_hr = active.map(ActiveDungeonRun::ex_per_hour).unwrap_or(0.0);
    let drop_cnt = active.map(ActiveDungeonRun::total_drop_count).unwrap_or(0);
    let kpis = [
        ("RUN VALUE", format_ex_value(total_ex, div_ex), pal.warn),
        ("RATE / HR", format_ex_value(ex_hr, div_ex), pal.good),
        ("DROPS", drop_cnt.to_string(), pal.accent_strong),
    ];
    for (i, (lbl, val, col)) in kpis.iter().enumerate() {
        let kx = x + 10.0 + i as f64 * (kpi_w + kpi_gap);
        draw_card_surface(
            cr,
            kx,
            kpi_y,
            kpi_w,
            kpi_h,
            if pal.is_dark() { pal.bg } else { pal.surface_subtle },
            pal.line,
            2.5,
        )?;
        draw_text_single_line(
            cr,
            kx + 8.0,
            kpi_y + 5.0,
            kpi_w - 16.0,
            lbl,
            "Cantarell Bold 7.0",
            pal.ink_3,
        );
        draw_text_single_line(
            cr,
            kx + 8.0,
            kpi_y + 20.0,
            kpi_w - 16.0,
            val,
            "JetBrains Mono Bold 9.4",
            *col,
        );
    }

    // 2×5 1-Click Currency & Drop Grid (live market Exalted prices automatically attached!)
    let grid_y = kpi_y + kpi_h + 10.0;
    let cols = 2usize;
    let g_gap = 6.0;
    let bw = ((left_w - 20.0 - g_gap) / cols as f64).floor();
    let bh = 25.0;
    for (i, preset) in QUICK_DROP_PRESETS.iter().enumerate() {
        let col = i % cols;
        let row = i / cols;
        let bx = x + 10.0 + col as f64 * (bw + g_gap);
        let by = grid_y + row as f64 * (bh + 5.0);
        if by + bh > split_y + split_h - 32.0 {
            break;
        }
        let unit_ex = lookup_preset_ex_value(preset, state.economy.as_ref());
        let lbl = format!("+ {}  ({:.1} ex)", preset.short_label, unit_ex);
        let tone = match preset.kind {
            DropKind::Currency if i == 0 => ButtonTone::WarnSoft,
            DropKind::Unique => ButtonTone::AccentSoft,
            _ => ButtonTone::Neutral,
        };
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            bx,
            by,
            bw,
            bh,
            &lbl,
            tone,
            UiAction::RunLogQuickDrop(i),
        );
    }

    // Bottom Auto-Log Price Checks toggle
    let foot_y = split_y + split_h - 28.0;
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + 10.0,
        foot_y,
        left_w - 20.0,
        22.0,
        if state.runs.store.auto_log_price_checks {
            "✓ Auto-log price-checked drops (Ctrl+D)"
        } else {
            "Auto-log price-checked drops (Ctrl+D): Off"
        },
        if state.runs.store.auto_log_price_checks {
            ButtonTone::GoodSoft
        } else {
            ButtonTone::Neutral
        },
        UiAction::ToggleRunsAutoLogDrops,
    );

    // ── RIGHT PANEL: LIVE LOGGED LOOT LIST FOR THIS DUNGEON RUN ──
    draw_card_surface(cr, right_x, split_y, right_w, split_h, pal.surface, pal.line, 2.5)?;
    draw_section_header(cr, right_x, split_y, right_w, 24.0, &pal)?;
    let loot_hdr = match active {
        Some(r) => format!("▾ LOOT IN THIS RUN ({} items)", r.total_drop_count()),
        None => "▾ LOOT IN THIS RUN".to_string(),
    };
    draw_text_exact(
        cr,
        right_x + 10.0,
        split_y + 5.0,
        &loot_hdr,
        "Cantarell Bold 8.0",
        if pal.is_dark() { pal.warn } else { pal.ink_2 },
        (right_w - 20.0) as i32,
    );

    let loot_slice: &[crate::runs::RunLootEntry] = active.map(|r| r.loot.as_slice()).unwrap_or(&[]);
    if loot_slice.is_empty() {
        draw_text_exact(
            cr,
            right_x + 14.0,
            split_y + 38.0,
            "No drops logged in this run yet.\n\n• Click any currency or drop button on the left to log it in 1 click.\n• Price-check any Unique, Currency, Waystone, or Rare drop with Ctrl + D — it logs & values automatically!",
            "Cantarell 8.6",
            pal.ink_3,
            (right_w - 28.0) as i32,
        );
        return Ok(());
    }

    let list_top = split_y + 30.0;
    let list_bottom = split_y + split_h - 6.0;
    let row_h = 31.0;
    let vis_cap = (((list_bottom - list_top) / row_h).floor().max(1.0)) as usize;
    let max_skip = loot_slice.len().saturating_sub(vis_cap);
    let skip_n = state.runs_loot_scroll.min(max_skip);
    let needs_sb = loot_slice.len() > vis_cap;
    let row_w = right_w - 14.0 - if needs_sb { 6.0 } else { 0.0 };

    let mut ry = list_top;
    for (idx, item) in loot_slice.iter().enumerate().skip(skip_n).take(vis_cap) {
        if ry + row_h > list_bottom + 2.0 {
            break;
        }
        draw_card_surface(
            cr,
            right_x + 7.0,
            ry,
            row_w,
            row_h - 3.0,
            if pal.is_dark() { pal.bg } else { pal.surface_subtle },
            pal.line,
            2.5,
        )?;
        let (kbg, kbd, kfg) = drop_kind_style(item.kind, &pal);
        let kw = draw_badge_pill(cr, right_x + 12.0, ry + 6.0, item.kind.label(), kbg, kbd, kfg)?;

        // Right controls: `−` `×N` `+` `×` + Value
        let ctrl_end = right_x + 7.0 + row_w - 5.0;
        let del_x = ctrl_end - 20.0;
        let plus_x = del_x - 23.0;
        let minus_x = plus_x - 23.0;
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            minus_x,
            ry + 4.0,
            20.0,
            20.0,
            "−",
            ButtonTone::Neutral,
            UiAction::RunAdjustLootQty(idx, -1),
        );
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            plus_x,
            ry + 4.0,
            20.0,
            20.0,
            "+",
            ButtonTone::Neutral,
            UiAction::RunAdjustLootQty(idx, 1),
        );
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            del_x,
            ry + 4.0,
            20.0,
            20.0,
            "×",
            ButtonTone::BadSoft,
            UiAction::RunRemoveLoot(idx),
        );

        let val_str = format_ex_value(item.total_value_ex(), div_ex);
        let vlay = pangocairo::functions::create_layout(cr);
        vlay.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 8.0")));
        vlay.set_text(&val_str);
        let (vtw, _) = vlay.pixel_size();
        let val_x = minus_x - 8.0 - vtw as f64;
        cr.move_to(val_x, ry + 7.0);
        cr.set_source_rgba(pal.warn.0, pal.warn.1, pal.warn.2, 1.0);
        pangocairo::functions::show_layout(cr, &vlay);

        let name_x = right_x + 12.0 + kw + 7.0;
        let name_w = (val_x - name_x - 6.0).max(60.0);
        let name_lbl = if item.quantity > 1 {
            format!("{}× {}", item.quantity, item.name)
        } else {
            item.name.clone()
        };
        draw_text_single_line(
            cr,
            name_x,
            ry + 6.5,
            name_w,
            &name_lbl,
            "Cantarell Bold 8.4",
            pal.ink,
        );
        ry += row_h;
    }

    if needs_sb && max_skip > 0 {
        let sb_x = right_x + right_w - 7.5;
        let sb_h = (list_bottom - list_top).max(20.0);
        rounded_rect(cr, sb_x, list_top, 3.5, sb_h, 1.8);
        cr.set_source_rgba(pal.line.0, pal.line.1, pal.line.2, 0.55);
        cr.fill()?;
        let ratio = (vis_cap as f64 / loot_slice.len() as f64).clamp(0.18, 0.90);
        let th = (sb_h * ratio).max(16.0);
        let frac = skip_n as f64 / max_skip as f64;
        rounded_rect(cr, sb_x, list_top + (sb_h - th) * frac, 3.5, th, 1.8);
        let tc = if pal.is_dark() { pal.line_hover } else { pal.ink_3 };
        cr.set_source_rgba(tc.0, tc.1, tc.2, 0.92);
        cr.fill()?;
    }

    Ok(())
}

/// Dungeon Comparison Leaderboard: instantly shows which dungeon is best for Farming, Speed, or XP!
fn render_runs_rankings_view(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();
    let div_ex = state
        .economy
        .as_ref()
        .map(|d| d.divine_to_exalted)
        .unwrap_or(120.0);
    let (rows, winners) = state.runs.compute_rankings(state.runs_ranking_sort);

    if rows.is_empty() {
        draw_card_surface(cr, x, y, w, h, pal.surface, pal.line, 3.0)?;
        draw_text_exact(
            cr,
            x + 18.0,
            y + 24.0,
            "No completed dungeon runs yet!",
            "Cantarell Bold 11.5",
            if pal.is_dark() { pal.warn } else { pal.ink },
            (w - 36.0) as i32,
        );
        draw_text_exact(
            cr,
            x + 18.0,
            y + 54.0,
            "As you run dungeons and maps, Exalted-UI automatically times every zone, pauses in town/hideout, tracks your loot & XP efficiency, and ranks every dungeon side-by-side so you can see:\n\n• Best Dungeon for Farming (highest value per hour)\n• Fastest Dungeon Clear (best for boss rushing & speed-farming)\n• Best Dungeon for XP (100% XP efficiency & fastest leveling)",
            "Cantarell 9.0",
            pal.ink_2,
            (w - 36.0) as i32,
        );
        return Ok(());
    }

    // ── TOP 3 WINNER CALLOUT CARDS ──
    let card_h = 70.0;
    let gap = 8.0;
    let cw = ((w - gap * 2.0) / 3.0).floor();
    struct WinnerCard<'a> {
        heading: &'a str,
        info: Option<(&'a str, String)>,
        bg: Rgb,
        bd: Rgb,
        fg: Rgb,
    }
    let winner_cards = [
        WinnerCard {
            heading: "BEST FOR FARMING",
            info: winners.best_farming.as_ref().map(|r| {
                (
                    r.zone_name.as_str(),
                    format!(
                        "{}/hr · {}/run",
                        format_ex_value(r.ex_per_hour, div_ex),
                        format_ex_value(r.avg_value_ex, div_ex)
                    ),
                )
            }),
            bg: pal.warn_soft,
            bd: pal.warn_line,
            fg: pal.warn,
        },
        WinnerCard {
            heading: "FASTEST CLEAR",
            info: winners.fastest_clear.as_ref().map(|r| {
                (
                    r.zone_name.as_str(),
                    format!(
                        "{} avg · {} best",
                        format_duration_mmss(r.avg_active_secs),
                        format_duration_mmss(r.best_active_secs)
                    ),
                )
            }),
            bg: pal.accent_soft,
            bd: pal.accent_line,
            fg: pal.accent_strong,
        },
        WinnerCard {
            heading: "BEST FOR XP",
            info: winners.best_xp.as_ref().map(|r| {
                (
                    r.zone_name.as_str(),
                    format!(
                        "{:.0}% XP · Area Lv {} · +{} Lv",
                        r.avg_xp_mult_pct, r.last_area_level, r.total_level_ups
                    ),
                )
            }),
            bg: pal.good_soft,
            bd: pal.good_line,
            fg: pal.good,
        },
    ];

    for (i, card) in winner_cards.into_iter().enumerate() {
        let cx = x + i as f64 * (cw + gap);
        draw_card_surface(cr, cx, y, cw, card_h, card.bg, card.bd, 3.0)?;
        draw_text_single_line(
            cr,
            cx + 10.0,
            y + 7.0,
            cw - 20.0,
            card.heading,
            "Cantarell Bold 7.4",
            card.fg,
        );
        if let Some((zname, stat)) = card.info {
            draw_text_single_line(
                cr,
                cx + 10.0,
                y + 24.0,
                cw - 20.0,
                zname,
                "Cantarell Bold 10.0",
                pal.ink,
            );
            draw_text_single_line(
                cr,
                cx + 10.0,
                y + 45.0,
                cw - 20.0,
                &stat,
                "JetBrains Mono Bold 8.0",
                card.fg,
            );
        } else {
            draw_text_single_line(
                cr,
                cx + 10.0,
                y + 28.0,
                cw - 20.0,
                "Log drops to rank",
                "Cantarell 8.4",
                pal.ink_3,
            );
        }
    }

    // ── SORT PILLS STRIP ──
    let sort_y = y + card_h + 8.0;
    draw_text_exact(
        cr,
        x + 2.0,
        sort_y + 4.0,
        "Sort by:",
        "Cantarell Bold 8.2",
        pal.ink_2,
        54,
    );
    let mut spx = x + 56.0;
    for &s in RankingSort::ALL {
        let sw = 76.0;
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            spx,
            sort_y,
            sw,
            22.0,
            s.label(),
            if state.runs_ranking_sort == s {
                ButtonTone::Primary
            } else {
                ButtonTone::Neutral
            },
            UiAction::SetRankingSort(s),
        );
        spx += sw + 5.0;
    }

    // ── DUNGEON COMPARISON LEADERBOARD TABLE ──
    let tbl_y = sort_y + 28.0;
    let tbl_h = (h - card_h - 36.0).max(130.0);
    draw_card_surface(cr, x, tbl_y, w, tbl_h, pal.surface, pal.line, 2.5)?;
    draw_section_header(cr, x, tbl_y, w, 24.0, &pal)?;

    // Fixed clean column layout (generous spacing so even `19.35 div` never clips!)
    let col_runs = x + w - 362.0;
    let col_avg = x + w - 314.0;
    let col_xp = x + w - 252.0;
    let col_val = x + w - 196.0;
    let col_rate = x + w - 118.0;
    let col_dth = x + w - 38.0;
    let name_col_w = (col_runs - (x + 12.0) - 10.0).max(140.0);

    let hdr_col = if pal.is_dark() { pal.warn } else { pal.ink_2 };
    draw_text_exact(cr, x + 12.0, tbl_y + 5.0, "DUNGEON / MAP", "Cantarell Bold 7.6", hdr_col, 140);
    draw_text_exact(cr, col_runs, tbl_y + 5.0, "RUNS", "Cantarell Bold 7.6", hdr_col, 44);
    draw_text_exact(cr, col_avg, tbl_y + 5.0, "AVG TIME", "Cantarell Bold 7.6", hdr_col, 58);
    draw_text_exact(cr, col_xp, tbl_y + 5.0, "XP %", "Cantarell Bold 7.6", hdr_col, 52);
    draw_text_exact(cr, col_val, tbl_y + 5.0, "LOOT/RUN", "Cantarell Bold 7.6", hdr_col, 72);
    draw_text_exact(cr, col_rate, tbl_y + 5.0, "VALUE/HR", "Cantarell Bold 7.6", hdr_col, 74);
    draw_text_exact(cr, col_dth, tbl_y + 5.0, "DTH", "Cantarell Bold 7.6", hdr_col, 32);

    let list_top = tbl_y + 28.0;
    let list_bottom = tbl_y + tbl_h - 6.0;
    let row_h = 34.0;
    let vis_cap = (((list_bottom - list_top) / row_h).floor().max(1.0)) as usize;
    let max_skip = rows.len().saturating_sub(vis_cap);
    let skip_n = state.runs_rankings_scroll.min(max_skip);
    let mut ry = list_top;

    for (rank_idx, r) in rows.iter().enumerate().skip(skip_n).take(vis_cap) {
        if ry + row_h > list_bottom + 2.0 {
            break;
        }
        if rank_idx % 2 == 1 {
            rounded_rect(cr, x + 6.0, ry, w - 12.0, row_h - 3.0, 2.0);
            cr.set_source_rgba(pal.surface_2.0, pal.surface_2.1, pal.surface_2.2, 0.72);
            cr.fill()?;
        }
        let (cbg, cbd, cfg) = dungeon_category_style(r.category, &pal);
        let cw_b = draw_badge_pill(cr, x + 10.0, ry + 7.5, r.category.label(), cbg, cbd, cfg)?;
        let z_x = x + 10.0 + cw_b + 7.0;
        let z_w = (x + 12.0 + name_col_w - z_x).max(90.0);
        draw_text_single_line(
            cr,
            z_x,
            ry + 3.0,
            z_w,
            &format!("#{} {}", rank_idx + 1, r.zone_name),
            "Cantarell Bold 8.6",
            pal.ink,
        );
        draw_text_single_line(
            cr,
            z_x,
            ry + 17.5,
            z_w,
            &format!("Area Lv {} · {} drops", r.last_area_level, r.total_drops),
            "Cantarell 7.4",
            pal.ink_3,
        );

        draw_text_single_line(cr, col_runs, ry + 8.5, 42.0, &r.runs_count.to_string(), "JetBrains Mono Bold 8.2", pal.ink);
        draw_text_single_line(cr, col_avg, ry + 8.5, 58.0, &format_duration_mmss(r.avg_active_secs), "JetBrains Mono 8.2", pal.ink);
        let xp_c = if r.avg_xp_mult_pct >= 99.5 { pal.good } else { pal.bad };
        draw_text_single_line(cr, col_xp, ry + 8.5, 52.0, &format!("{:.0}%", r.avg_xp_mult_pct), "JetBrains Mono Bold 8.2", xp_c);
        draw_text_single_line(cr, col_val, ry + 8.5, 74.0, &format_ex_value(r.avg_value_ex, div_ex), "JetBrains Mono 8.2", pal.warn);
        draw_text_single_line(cr, col_rate, ry + 8.5, 76.0, &format_ex_value(r.ex_per_hour, div_ex), "JetBrains Mono Bold 8.2", pal.good);
        let d_c = if r.total_deaths == 0 { pal.good } else { pal.bad };
        draw_text_single_line(cr, col_dth, ry + 8.5, 32.0, &r.total_deaths.to_string(), "JetBrains Mono Bold 8.2", d_c);

        ry += row_h;
    }

    Ok(())
}

/// Completed Dungeon Runs History: 2-Column split (Runs List | Selected Run Loot & Stats Inspector)!
fn render_runs_history_view(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();
    let div_ex = state
        .economy
        .as_ref()
        .map(|d| d.divine_to_exalted)
        .unwrap_or(120.0);
    let completed = &state.runs.store.completed;

    if completed.is_empty() {
        draw_card_surface(cr, x, y, w, h, pal.surface, pal.line, 3.0)?;
        draw_text_exact(
            cr,
            x + 18.0,
            y + 24.0,
            "No saved runs yet — enter a dungeon or press F8 to end & save your current run.",
            "Cantarell 9.0",
            pal.ink_3,
            (w - 36.0) as i32,
        );
        return Ok(());
    }

    let left_w = (w * 0.48).clamp(320.0, 440.0);
    let right_x = x + left_w + 10.0;
    let right_w = w - left_w - 10.0;

    // ── LEFT PANEL: COMPLETED RUNS LIST ──
    draw_card_surface(cr, x, y, left_w, h, pal.surface, pal.line, 2.5)?;
    draw_section_header(cr, x, y, left_w, 25.0, &pal)?;
    draw_text_exact(
        cr,
        x + 10.0,
        y + 5.5,
        &format!("▾ COMPLETED RUNS ({})", completed.len()),
        "Cantarell Bold 8.0",
        if pal.is_dark() { pal.warn } else { pal.ink_2 },
        220,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + left_w - 60.0,
        y + 3.0,
        52.0,
        19.0,
        "Clear",
        ButtonTone::BadSoft,
        UiAction::ClearCompletedRuns,
    );

    let list_top = y + 30.0;
    let list_bottom = y + h - 6.0;
    let row_h = 46.0;
    let vis_cap = (((list_bottom - list_top) / row_h).floor().max(1.0)) as usize;
    let max_skip = completed.len().saturating_sub(vis_cap);
    let skip_n = state.runs_history_scroll.min(max_skip);
    let del_w = 22.0;
    let click_w = left_w - 12.0 - del_w - 5.0;

    let mut ry = list_top;
    for (idx, run) in completed.iter().enumerate().skip(skip_n).take(vis_cap) {
        if ry + row_h > list_bottom + 2.0 {
            break;
        }
        let is_sel = state.runs_selected_history.unwrap_or(0) == idx;
        let is_hov = state.hover_pos.is_some_and(|(mx, my)| {
            mx >= x + 6.0 && mx <= x + 6.0 + click_w && my >= ry && my <= ry + row_h - 3.0
        });
        let (_, _, cat_col) = dungeon_category_style(run.category, &pal);
        let (bg, bd) = if is_sel {
            (pal.accent_soft, pal.accent_line)
        } else if is_hov {
            (pal.hover, pal.line_hover)
        } else {
            (pal.bg, pal.line)
        };
        draw_card_surface(cr, x + 6.0, ry, click_w, row_h - 3.0, bg, bd, 2.5)?;
        cr.rectangle(x + 7.0, ry + 1.5, 3.0, row_h - 6.0);
        cr.set_source_rgba(cat_col.0, cat_col.1, cat_col.2, 0.96);
        cr.fill()?;

        let val_s = format_ex_value(run.total_value_ex, div_ex);
        let vlay = pangocairo::functions::create_layout(cr);
        vlay.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 8.2")));
        vlay.set_text(&val_s);
        let (vtw, _) = vlay.pixel_size();
        let vx = x + 6.0 + click_w - 8.0 - vtw as f64;
        cr.move_to(vx, ry + 5.0);
        cr.set_source_rgba(pal.warn.0, pal.warn.1, pal.warn.2, 1.0);
        pangocairo::functions::show_layout(cr, &vlay);

        draw_text_single_line(
            cr,
            x + 16.0,
            ry + 4.5,
            (vx - (x + 22.0)).max(80.0),
            &run.zone_name,
            "Cantarell Bold 8.6",
            pal.ink,
        );
        draw_text_single_line(
            cr,
            x + 16.0,
            ry + 22.5,
            click_w - 18.0,
            &format!(
                "Lv {} · {} · {:.0}% XP · {}",
                run.area_level,
                format_duration_mmss(run.active_secs),
                run.xp_mult_pct,
                run.ended_at
            ),
            "Cantarell 7.7",
            pal.ink_3,
        );

        hitboxes.push(HitBox {
            x: x + 6.0,
            y: ry,
            w: click_w,
            h: row_h - 3.0,
            action: UiAction::SelectCompletedRun(idx),
        });
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + 6.0 + click_w + 5.0,
            ry + 10.0,
            del_w,
            22.0,
            "×",
            ButtonTone::BadSoft,
            UiAction::DeleteCompletedRun(idx),
        );
        ry += row_h;
    }

    // ── RIGHT PANEL: SELECTED COMPLETED RUN DETAILS & LOOT BREAKDOWN ──
    let sel_idx = state
        .runs_selected_history
        .unwrap_or(0)
        .min(completed.len().saturating_sub(1));
    if let Some(run) = completed.get(sel_idx) {
        render_completed_run_detail(cr, run, div_ex, right_x, y, right_w, h)?;
    }
    Ok(())
}

fn render_completed_run_detail(
    cr: &CairoCtx,
    run: &CompletedDungeonRun,
    div_ex: f64,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();
    let pad = 12.0;
    let cw = w - pad * 2.0;
    draw_card_surface(
        cr,
        x,
        y,
        w,
        h,
        if pal.is_dark() { pal.bg } else { pal.surface },
        pal.line_2,
        2.5,
    )?;

    let (cbg, cbd, cfg) = dungeon_category_style(run.category, &pal);
    let bw = draw_badge_pill(cr, x + pad, y + 12.0, run.category.label(), cbg, cbd, cfg)?;
    draw_text_single_line(
        cr,
        x + pad + bw + 8.0,
        y + 10.0,
        (cw - bw - 8.0).max(100.0),
        &run.zone_name,
        "Cantarell Bold 11.0",
        if pal.is_dark() { pal.warn } else { pal.ink },
    );

    let mut meta = format!(
        "Area Lv {} · Char Lv {} · {} → {}",
        run.area_level, run.player_level, run.started_at, run.ended_at
    );
    if let Some(ref ws) = run.waystone {
        meta.push_str(&format!(" · {}", ws.short_label()));
    }
    draw_text_single_line(cr, x + pad, y + 34.0, cw, &meta, "Cantarell 8.0", pal.ink_2);

    // 4-metric summary strip
    let my = y + 54.0;
    let mgap = 6.0;
    let mw = ((cw - mgap * 3.0) / 4.0).floor();
    let mh = 42.0;
    let stats = [
        ("CLEAR TIME", format_duration_mmss(run.active_secs), pal.ink),
        ("LOOT VALUE", format_ex_value(run.total_value_ex, div_ex), pal.warn),
        ("VALUE / HR", format_ex_value(run.ex_per_hour, div_ex), pal.good),
        (
            "XP EFF.",
            format!("{:.0}%", run.xp_mult_pct),
            if run.xp_mult_pct >= 99.5 { pal.good } else { pal.bad },
        ),
    ];
    for (i, (lbl, val, col)) in stats.iter().enumerate() {
        let sx = x + pad + i as f64 * (mw + mgap);
        draw_card_surface(cr, sx, my, mw, mh, pal.surface, pal.line, 2.5)?;
        draw_text_single_line(cr, sx + 6.0, my + 5.0, mw - 12.0, lbl, "Cantarell Bold 6.8", pal.ink_3);
        draw_text_single_line(cr, sx + 6.0, my + 20.0, mw - 12.0, val, "JetBrains Mono Bold 8.6", *col);
    }

    draw_text_single_line(
        cr,
        x + pad,
        my + mh + 8.0,
        cw,
        &format!(
            "Town Time: {}  ·  Portals: {}  ·  Level-Ups: {}  ·  Deaths: {}",
            format_duration_mmss(run.town_secs),
            run.portals_used,
            run.level_ups,
            run.deaths
        ),
        "Cantarell 8.0",
        pal.ink_2,
    );

    let ly_hdr = my + mh + 30.0;
    draw_divider(cr, x + pad, x + w - pad, ly_hdr - 5.0, &pal)?;
    draw_text_exact(
        cr,
        x + pad,
        ly_hdr,
        &format!("LOOT & CURRENCY FOUND ({})", run.total_drops()),
        "Cantarell Bold 7.8",
        pal.ink_3,
        (cw) as i32,
    );

    let mut dy = ly_hdr + 20.0;
    if run.loot.is_empty() {
        draw_text_single_line(
            cr,
            x + pad,
            dy + 4.0,
            cw,
            &run.loot_summary_line(),
            "Cantarell 8.4",
            pal.ink_3,
        );
        return Ok(());
    }
    for item in &run.loot {
        if dy + 22.0 > y + h - 8.0 {
            break;
        }
        let (kbg, kbd, kfg) = drop_kind_style(item.kind, &pal);
        let kw = draw_badge_pill(cr, x + pad, dy + 2.0, item.kind.label(), kbg, kbd, kfg)?;
        let val_s = format_ex_value(item.total_value_ex(), div_ex);
        let vlay = pangocairo::functions::create_layout(cr);
        vlay.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 8.0")));
        vlay.set_text(&val_s);
        let (vtw, _) = vlay.pixel_size();
        let vx = x + w - pad - vtw as f64;
        cr.move_to(vx, dy + 3.0);
        cr.set_source_rgba(pal.warn.0, pal.warn.1, pal.warn.2, 1.0);
        pangocairo::functions::show_layout(cr, &vlay);

        let nm = if item.quantity > 1 {
            format!("{}× {}", item.quantity, item.name)
        } else {
            item.name.clone()
        };
        draw_text_single_line(
            cr,
            x + pad + kw + 7.0,
            dy + 2.5,
            (vx - (x + pad + kw + 14.0)).max(60.0),
            &nm,
            "Cantarell Bold 8.3",
            pal.ink,
        );
        dy += 23.0;
    }

    Ok(())
}

fn render_tab_campaign_notes(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();

    // Unified Sub-Tab Bar: `Campaign Rewards` | `My Notes` + optional custom PNG pills + Pin/Reload
    let seg_w = 276.0;
    let seg_h = 26.0;
    draw_segmented_track(cr, x, y, seg_w, seg_h, 3.0, &pal)?;
    let half_w = (seg_w - 6.0) / 2.0;
    let r_x = x + 3.0;
    let n_x = x + 3.0 + half_w;
    let is_rewards = state.guide_subtab == GuideSubTab::CampaignRewards;
    if is_rewards {
        draw_segmented_active(cr, r_x, y + 2.5, half_w, seg_h - 5.0, 2.5, &pal)?;
    } else {
        draw_segmented_active(cr, n_x, y + 2.5, half_w, seg_h - 5.0, 2.5, &pal)?;
    }
    let draw_sub = |sx: f64, label: &str, active: bool| {
        let hov = state
            .hover_pos
            .is_some_and(|(mx, my)| mx >= sx && mx <= sx + half_w && my >= y && my <= y + seg_h);
        let lay = pangocairo::functions::create_layout(cr);
        lay.set_font_description(Some(&cached_font_desc(if active {
            "Cantarell Bold 8.5"
        } else {
            "Cantarell 8.4"
        })));
        lay.set_text(label);
        let (tw, th) = lay.pixel_size();
        let col = if active {
            if pal.is_dark() { pal.warn } else { pal.ink }
        } else if hov {
            pal.ink
        } else {
            pal.ink_3
        };
        cr.move_to(sx + (half_w - tw as f64) / 2.0, y + (seg_h - th as f64) / 2.0);
        cr.set_source_rgba(col.0, col.1, col.2, 1.0);
        pangocairo::functions::show_layout(cr, &lay);
    };
    draw_sub(r_x, "Campaign Rewards", is_rewards);
    draw_sub(n_x, "My Notes", !is_rewards);
    hitboxes.push(HitBox {
        x: r_x,
        y,
        w: half_w,
        h: seg_h,
        action: UiAction::SetGuideSubTab(GuideSubTab::CampaignRewards),
    });
    hitboxes.push(HitBox {
        x: n_x,
        y,
        w: half_w,
        h: seg_h,
        action: UiAction::SetGuideSubTab(GuideSubTab::MyNotes),
    });

    if is_rewards {
        // Show extra custom PNG reference buttons if the user dropped custom PNGs into images/
        if state.sheets.len() > 1 {
            let mut sx = x + seg_w + 8.0;
            for (idx, sh) in state.sheets.iter().enumerate() {
                let active = idx == state.active_sheet_idx;
                let lbl = sh.name.chars().take(18).collect::<String>();
                let bw = (measure_text(cr, &lbl, "Cantarell Bold 8.0", 150).0 as f64 + 14.0).max(70.0);
                if sx + bw > x + w - 186.0 {
                    break;
                }
                draw_toned_button(
                    cr,
                    hitboxes,
                    state.hover_pos,
                    sx,
                    y,
                    bw,
                    seg_h,
                    &lbl,
                    if active { ButtonTone::AccentSoft } else { ButtonTone::Neutral },
                    UiAction::SelectSheet(idx),
                );
                sx += bw + 5.0;
            }
        }
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + w - 180.0,
            y,
            96.0,
            seg_h,
            if state.widgets.image_strip_pinned { "✓ Pinned" } else { "Pin HUD" },
            if state.widgets.image_strip_pinned { ButtonTone::GoodSoft } else { ButtonTone::AccentSoft },
            UiAction::TogglePinSheets,
        );
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + w - 78.0,
            y,
            78.0,
            seg_h,
            "Reload",
            ButtonTone::Neutral,
            UiAction::ReloadSheets,
        );
        render_campaign_rewards_body(cr, hitboxes, state, x, y + 32.0, w, (h - 32.0).max(160.0))
    } else {
        render_tab_notepad(cr, hitboxes, state, x, y + 32.0, w, (h - 32.0).max(160.0))
    }
}

fn render_tab_notepad(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();
    let hdr_col = if pal.is_dark() { pal.warn } else { pal.ink_2 };
    let editing = state.text_focus == TextFocus::Notepad;

    // Main Notes Card with crisp PoE2 Trade section header & explicit Edit / Save & Done toggle!
    let footer_bar_h = 30.0;
    let card_h = (h - footer_bar_h - 6.0).max(180.0);
    draw_card_surface(
        cr,
        x,
        y,
        w,
        card_h,
        if pal.is_dark() { pal.bg } else { pal.surface },
        if editing { pal.warn } else { pal.line },
        2.5,
    )?;
    draw_section_header(cr, x, y, w, 30.0, &pal)?;

    draw_text_exact(
        cr,
        x + 12.0,
        y + 8.0,
        if editing {
            "▾ OVERLAY NOTES  ·  ● EDITING (Esc or Done to finish)"
        } else {
            "▾ OVERLAY NOTES  ·  READ ONLY"
        },
        "Cantarell Bold 8.4",
        if editing { pal.good } else { hdr_col },
        (w - 372.0).max(120.0) as i32,
    );

    // Explicit Edit / Save & Done toggle button (never steals focus until player clicks Edit!)
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - 356.0,
        y + 4.0,
        104.0,
        22.0,
        if editing { "✓ Save & Done" } else { "✎ Edit Notes" },
        if editing { ButtonTone::GoodSolid } else { ButtonTone::Primary },
        UiAction::ToggleEditNotepad,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - 246.0,
        y + 4.0,
        26.0,
        22.0,
        "S",
        if state.widgets.notepad_font_size == 0 { ButtonTone::AccentSoft } else { ButtonTone::Neutral },
        UiAction::NotepadFontSize(0),
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - 217.0,
        y + 4.0,
        26.0,
        22.0,
        "M",
        if state.widgets.notepad_font_size == 1 { ButtonTone::AccentSoft } else { ButtonTone::Neutral },
        UiAction::NotepadFontSize(1),
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - 188.0,
        y + 4.0,
        26.0,
        22.0,
        "L",
        if state.widgets.notepad_font_size == 2 { ButtonTone::AccentSoft } else { ButtonTone::Neutral },
        UiAction::NotepadFontSize(2),
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - 156.0,
        y + 4.0,
        54.0,
        22.0,
        "Clear",
        ButtonTone::BadSoft,
        UiAction::ClearNotepad,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - 96.0,
        y + 4.0,
        86.0,
        22.0,
        if state.widgets.notepad_pinned { "✓ Pinned" } else { "Pin HUD" },
        if state.widgets.notepad_pinned { ButtonTone::GoodSoft } else { ButtonTone::Neutral },
        UiAction::TogglePinNotepad,
    );

    // Scrollable Notes Body (clipped cleanly inside card, NEVER steals focus on passive click!)
    let rect = notes_layout_rect_from_card(x, y, w, h);
    let font = notes_font_desc_str(state.widgets.notepad_font_size);

    cr.save()?;
    cr.rectangle(rect.body_x, rect.body_y, rect.body_w, rect.body_h);
    cr.clip();

    let text = &state.widgets.notepad_text;
    let slice_start = notes_slice_start_byte(text, state.notes_scroll);
    let visible_slice = &text[slice_start..];
    let is_placeholder = !editing && text.trim().is_empty();
    let display_text = if is_placeholder {
        "No notes yet — click '✎ Edit Notes' above to start typing, or edit the file directly on your drive."
    } else {
        visible_slice
    };

    let lay = pangocairo::functions::create_layout(cr);
    lay.set_font_description(Some(&cached_font_desc(font)));
    lay.set_width((rect.text_w as i32) * pango::SCALE);
    lay.set_wrap(pango::WrapMode::WordChar);
    lay.set_text(display_text);

    // Pixel-accurate per-line selection highlight when editing!
    if editing {
        if let Some((sel_s, sel_e)) = state.note_editor.selection_range(text) {
            if sel_e > slice_start {
                let local_s = sel_s.saturating_sub(slice_start) as i32;
                let local_e = (sel_e - slice_start).min(visible_slice.len()) as i32;
                let hl_alpha = if pal.is_dark() { 0.44 } else { 0.26 };
                cr.set_source_rgba(pal.accent.0, pal.accent.1, pal.accent.2, hl_alpha);
                let mut iter = lay.iter();
                loop {
                    if let Some(line) = iter.line_readonly() {
                        let ls = line.start_index();
                        let le = ls + line.length();
                        let includes_nl = local_e > le
                            && local_s <= le
                            && visible_slice.as_bytes().get(le as usize) == Some(&b'\n');
                        let seg_s = local_s.max(ls);
                        let seg_e = local_e.min(le);
                        if seg_s < seg_e || includes_nl {
                            let x1 = line.index_to_x(seg_s, false) as f64 / pango::SCALE as f64;
                            let mut x2 =
                                line.index_to_x(seg_e, false) as f64 / pango::SCALE as f64;
                            if includes_nl {
                                x2 = x2.max(x1) + 7.0;
                            }
                            let (_, log_rect) = iter.line_extents();
                            let ly = log_rect.y() as f64 / pango::SCALE as f64;
                            let lh = (log_rect.height() as f64 / pango::SCALE as f64).max(14.0);
                            rounded_rect(
                                cr,
                                rect.text_x + x1.min(x2),
                                rect.text_y + ly,
                                (x2 - x1).abs().max(2.0),
                                lh,
                                2.0,
                            );
                            cr.fill()?;
                        }
                    }
                    if !iter.next_line() {
                        break;
                    }
                }
            }
        }
    }

    let text_col = if is_placeholder { pal.ink_3 } else { pal.ink };
    cr.move_to(rect.text_x, rect.text_y);
    cr.set_source_rgba(text_col.0, text_col.1, text_col.2, 1.0);
    pangocairo::functions::show_layout(cr, &lay);

    // True in-place blinking vertical caret at the exact Pango byte offset!
    if editing && state.cursor_visible {
        let cur = NoteEditorState::snap_boundary(text, state.note_editor.cursor);
        if cur >= slice_start {
            let local_cur = (cur - slice_start).min(visible_slice.len()) as i32;
            let pos = lay.index_to_pos(local_cur);
            let cx = rect.text_x + pos.x() as f64 / pango::SCALE as f64;
            let cy = rect.text_y + pos.y() as f64 / pango::SCALE as f64;
            let ch = (pos.height() as f64 / pango::SCALE as f64).max(15.0);
            let caret_col = if pal.is_dark() { pal.warn } else { pal.accent };
            cr.set_source_rgba(caret_col.0, caret_col.1, caret_col.2, 0.96);
            cr.rectangle(cx, cy, 1.8, ch);
            cr.fill()?;
        }
    }
    cr.restore()?;

    // Drive File & Editor Status Bar right below the Notes box (saved directly on the user's drive!)
    let bar_y = y + card_h + 6.0;
    draw_card_surface(cr, x, bar_y, w, footer_bar_h, pal.surface, pal.line, 2.5)?;
    let footer_lbl = if editing {
        let cur = NoteEditorState::snap_boundary(text, state.note_editor.cursor);
        let (ln, col) = NoteEditorState::line_and_col(text, cur);
        if let Some((s, e)) = state.note_editor.selection_range(text) {
            let sel_chars = text[s..e].chars().count();
            format!(
                "Ln {}, Col {} · {} sel  ·  Ctrl+A/C/X/V/Z · Esc Done",
                ln + 1,
                col + 1,
                sel_chars
            )
        } else {
            format!(
                "Ln {}, Col {}  ·  Arrows · Shift+Arrows · Ctrl+A/C/X/V/Z · Esc Done",
                ln + 1,
                col + 1
            )
        }
    } else {
        format!("Saved on drive: {}", notes_display_path())
    };
    draw_text_exact(
        cr,
        x + 12.0,
        bar_y + 7.5,
        &footer_lbl,
        "JetBrains Mono 8.0",
        if editing { pal.ink } else { pal.ink_2 },
        (w - 186.0).max(120.0) as i32,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - 166.0,
        bar_y + 4.0,
        82.0,
        22.0,
        "Open File",
        ButtonTone::AccentSoft,
        UiAction::OpenNotesFile,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - 78.0,
        bar_y + 4.0,
        70.0,
        22.0,
        "Reload",
        ButtonTone::Neutral,
        UiAction::ReloadNotesFromDrive,
    );
    Ok(())
}

fn render_campaign_rewards_body(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();
    let hdr_col = if pal.is_dark() { pal.warn } else { pal.ink_2 };

    let card_y = y;
    let card_h = (h - 2.0).max(160.0);
    draw_card_surface(
        cr,
        x,
        card_y,
        w,
        card_h,
        if pal.is_dark() { pal.bg } else { pal.surface },
        pal.line,
        2.5,
    )?;

    let Some(sheet) = state.sheets.get(state.active_sheet_idx) else {
        return Ok(());
    };

    // Custom user `.png` sheet dropped into `~/.config/exalted-ui/images/`
    if let Some(ref path) = sheet.path {
        if let Ok(mut f) = File::open(path) {
            if let Ok(png) = ImageSurface::create_from_png(&mut f) {
                let pw = png.width() as f64;
                let ph = png.height() as f64;
                if pw > 0.0 && ph > 0.0 {
                    let max_w = w - 16.0;
                    let max_h = card_h - 16.0;
                    let scale = (max_w / pw).min(max_h / ph).min(1.0);
                    let dx = x + (w - pw * scale) / 2.0;
                    let dy = card_y + (card_h - ph * scale) / 2.0;
                    cr.save()?;
                    cr.translate(dx, dy);
                    cr.scale(scale, scale);
                    cr.set_source_surface(&png, 0.0, 0.0)?;
                    cr.source().set_filter(cairo::Filter::Best);
                    cr.paint()?;
                    cr.restore()?;
                }
            }
        }
        return Ok(());
    }

    // ── Built-in Live-Themed Path of Exile 2 Campaign Act Rewards Cheat Sheet ──
    draw_section_header(cr, x, card_y, w, 28.0, &pal)?;
    draw_text_exact(
        cr,
        x + 12.0,
        card_y + 7.0,
        "▾ POE2 PERMANENT CAMPAIGN REWARDS (ACT 1–4 & INTERLUDES)",
        "Cantarell Bold 8.3",
        hdr_col,
        (w - 320.0).max(140.0) as i32,
    );

    // Interactive Act filter pills right inside the section header (also filters the Pinned HUD!)
    let act_tabs: [(u8, &str, f64); 6] = [
        (0, "All", 32.0),
        (1, "A1", 32.0),
        (2, "A2", 32.0),
        (3, "A3", 32.0),
        (4, "A4", 32.0),
        (5, "Interludes", 72.0),
    ];
    let total_pill_w: f64 = act_tabs.iter().map(|t| t.2).sum::<f64>() + 4.0 * 5.0;
    let mut px = x + w - total_pill_w - 8.0;
    for (id, lbl, pw) in act_tabs {
        let on = state.widgets.sheet_act_filter == id;
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            px,
            card_y + 4.0,
            pw,
            20.0,
            lbl,
            if on { ButtonTone::Primary } else { ButtonTone::Neutral },
            UiAction::SetSheetActFilter(id),
        );
        px += pw + 4.0;
    }

    // Campaign Totals summary bar
    let tot_y = card_y + 34.0;
    draw_card_surface(
        cr,
        x + 10.0,
        tot_y,
        w - 20.0,
        24.0,
        if pal.is_dark() { pal.surface } else { pal.surface_subtle },
        pal.line,
        2.5,
    )?;
    draw_text_exact(
        cr,
        x + 18.0,
        tot_y + 5.5,
        "Totals: +24 Passives · +100 Spirit · +10% All Res · +20 & +5% Life · +5% Mana · +1 Charm · Type /passives to verify",
        "JetBrains Mono 7.6",
        pal.warn,
        (w - 36.0) as i32,
    );

    // Build flattened display rows so scrolling works smoothly across all Acts!
    enum SheetRow<'a> {
        Header(&'a crate::widgets::ActRewardSection),
        Item(&'a crate::widgets::ActRewardEntry, usize),
    }
    let mut rows: Vec<SheetRow> = Vec::new();
    for sec in POE2_ACT_REWARDS {
        if state.widgets.sheet_act_filter != 0 && sec.id != state.widgets.sheet_act_filter {
            continue;
        }
        rows.push(SheetRow::Header(sec));
        for (i, e) in sec.entries.iter().enumerate() {
            rows.push(SheetRow::Item(e, i));
        }
    }

    let list_y = tot_y + 30.0;
    let list_bottom = card_y + card_h - 8.0;
    let row_h = 22.0;
    let vis_cap = (((list_bottom - list_y) / row_h).floor().max(1.0)) as usize;
    let max_skip = rows.len().saturating_sub(vis_cap);
    let skip = state.sheet_scroll.min(max_skip);
    let needs_sb = rows.len() > vis_cap;
    let right_pad = if needs_sb { 18.0 } else { 10.0 };

    let zone_w = ((w - 20.0) * 0.22).clamp(138.0, 200.0);
    let obj_w = ((w - 20.0) * 0.31).clamp(185.0, 280.0);
    let rew_x = x + 16.0 + zone_w + obj_w;
    let rew_w = (x + w - right_pad - rew_x - 6.0).max(190.0);

    let mut ry = list_y;
    for row in rows.iter().skip(skip).take(vis_cap) {
        if ry + row_h > list_bottom + 2.0 {
            break;
        }
        match row {
            SheetRow::Header(sec) => {
                rounded_rect(cr, x + 10.0, ry, w - 10.0 - right_pad, row_h - 2.0, 2.5);
                cr.set_source_rgba(pal.surface_2.0, pal.surface_2.1, pal.surface_2.2, 0.96);
                cr.fill()?;
                draw_text_single_line(
                    cr,
                    x + 16.0,
                    ry + 3.5,
                    (w - 20.0) * 0.50,
                    sec.title,
                    "Cantarell Bold 8.0",
                    if pal.is_dark() { pal.warn } else { pal.ink },
                );
                let slay = pangocairo::functions::create_layout(cr);
                slay.set_font_description(Some(&cached_font_desc("JetBrains Mono 7.3")));
                slay.set_text(sec.summary);
                let (stw, _) = slay.pixel_size();
                cr.move_to(x + w - right_pad - stw as f64 - 8.0, ry + 4.5);
                cr.set_source_rgba(pal.ink_3.0, pal.ink_3.1, pal.ink_3.2, 1.0);
                pangocairo::functions::show_layout(cr, &slay);
            }
            SheetRow::Item(e, idx) => {
                if idx % 2 == 1 {
                    rounded_rect(cr, x + 10.0, ry, w - 10.0 - right_pad, row_h - 2.0, 2.0);
                    cr.set_source_rgba(pal.surface.0, pal.surface.1, pal.surface.2, 0.72);
                    cr.fill()?;
                }
                draw_text_single_line(
                    cr,
                    x + 16.0,
                    ry + 3.0,
                    zone_w - 8.0,
                    e.zone,
                    "Cantarell Bold 8.2",
                    pal.ink,
                );
                draw_text_single_line(
                    cr,
                    x + 16.0 + zone_w,
                    ry + 3.0,
                    obj_w - 8.0,
                    e.objective,
                    "Cantarell 8.1",
                    pal.ink_2,
                );
                draw_text_single_line(
                    cr,
                    rew_x,
                    ry + 3.0,
                    rew_w,
                    e.reward,
                    "Cantarell Bold 8.1",
                    if e.is_choice { pal.accent_strong } else { pal.good },
                );
            }
        }
        ry += row_h;
    }

    if needs_sb && max_skip > 0 {
        let sb_x = x + w - 11.5;
        let sb_y = list_y;
        let sb_h = (list_bottom - list_y).max(24.0);
        rounded_rect(cr, sb_x, sb_y, 3.5, sb_h, 1.8);
        cr.set_source_rgba(pal.line.0, pal.line.1, pal.line.2, 0.55);
        cr.fill()?;
        let ratio = (vis_cap as f64 / rows.len() as f64).clamp(0.16, 0.90);
        let th = (sb_h * ratio).max(18.0);
        let frac = skip as f64 / max_skip as f64;
        let ty = sb_y + (sb_h - th) * frac;
        rounded_rect(cr, sb_x, ty, 3.5, th, 1.8);
        let tc = if pal.is_dark() { pal.line_hover } else { pal.ink_3 };
        cr.set_source_rgba(tc.0, tc.1, tc.2, 0.92);
        cr.fill()?;
    }

    Ok(())
}

fn render_tab_settings(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();

    // Minimalist 3-pill switcher: `General` | `Top Bar & Tray` | `About`
    let seg_w = 324.0;
    let seg_h = 26.0;
    draw_segmented_track(cr, x, y, seg_w, seg_h, 3.0, &pal)?;
    let tab_w = (seg_w - 6.0) / 3.0;
    let g_x = x + 3.0;
    let t_x = g_x + tab_w;
    let a_x = t_x + tab_w;
    let is_general = state.settings_subtab == SettingsSubTab::General;
    let is_topbar = state.settings_subtab == SettingsSubTab::TopBar;
    let is_about = state.settings_subtab == SettingsSubTab::About;
    let has_update = matches!(
        state.update_status,
        UpdateCheckStatus::UpdateAvailable(_) | UpdateCheckStatus::ReadyToRestart(_)
    );
    let active_x = if is_general {
        g_x
    } else if is_topbar {
        t_x
    } else {
        a_x
    };
    draw_segmented_active(cr, active_x, y + 2.5, tab_w, seg_h - 5.0, 2.5, &pal)?;
    let draw_sub = |sx: f64, label: &str, active: bool| {
        let hov = state
            .hover_pos
            .is_some_and(|(mx, my)| mx >= sx && mx <= sx + tab_w && my >= y && my <= y + seg_h);
        let lay = pangocairo::functions::create_layout(cr);
        lay.set_font_description(Some(&cached_font_desc(if active {
            "Cantarell Bold 8.4"
        } else {
            "Cantarell 8.3"
        })));
        lay.set_text(label);
        let (tw, th) = lay.pixel_size();
        let col = if active {
            if pal.is_dark() { pal.warn } else { pal.ink }
        } else if hov {
            pal.ink
        } else {
            pal.ink_3
        };
        cr.move_to(sx + (tab_w - tw as f64) / 2.0, y + (seg_h - th as f64) / 2.0);
        cr.set_source_rgba(col.0, col.1, col.2, 1.0);
        pangocairo::functions::show_layout(cr, &lay);
    };
    draw_sub(g_x, "General", is_general);
    draw_sub(t_x, "Top Bar & Tray", is_topbar);
    draw_sub(a_x, if has_update { "★ About" } else { "About" }, is_about);
    hitboxes.push(HitBox {
        x: g_x,
        y,
        w: tab_w,
        h: seg_h,
        action: UiAction::SetSettingsSubTab(SettingsSubTab::General),
    });
    hitboxes.push(HitBox {
        x: t_x,
        y,
        w: tab_w,
        h: seg_h,
        action: UiAction::SetSettingsSubTab(SettingsSubTab::TopBar),
    });
    hitboxes.push(HitBox {
        x: a_x,
        y,
        w: tab_w,
        h: seg_h,
        action: UiAction::SetSettingsSubTab(SettingsSubTab::About),
    });

    let body_y = y + 34.0;
    let body_h = (h - 34.0).max(200.0);
    if is_topbar {
        return render_settings_topbar_view(cr, hitboxes, state, x, body_y, w, body_h);
    }
    if is_about {
        return render_settings_about_view(cr, hitboxes, state, x, body_y, w, body_h);
    }

    let pad = 16.0;
    let gap = 10.0;
    let inner_w = w - pad * 2.0;
    let col_gap = 22.0;
    let col_w = (inner_w - col_gap) / 2.0;
    let lbl_w = 88.0;
    let ctrl_w = (col_w - lbl_w).max(110.0);

    // ── CARD 1: Preferences (Clean, calm 2-row preferences + single minimal HUD strip) ──
    let pref_h = 170.0;
    draw_card_surface(cr, x, body_y, w, pref_h, pal.surface, pal.line, 3.0)?;
    draw_text_exact(
        cr,
        x + pad,
        body_y + 10.0,
        "Preferences",
        "Cantarell Bold 9.4",
        pal.ink,
        200,
    );

    let r1_y = body_y + 34.0;
    let row_h = 26.0;
    let c1_x = x + pad;
    let c2_x = x + pad + col_w + col_gap;

    // Row 1 Left: League
    draw_text_exact(cr, c1_x, r1_y + 6.0, "League", "Cantarell 8.6", pal.ink_3, lbl_w as i32);
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        c1_x + lbl_w,
        r1_y,
        ctrl_w,
        row_h,
        &format!("{}  ▾", state.widgets.trade_league),
        ButtonTone::Neutral,
        UiAction::CycleLeague,
    );

    // Row 1 Right: Theme (☀ Light | ☾ Dark)
    draw_text_exact(cr, c2_x, r1_y + 6.0, "Theme", "Cantarell 8.6", pal.ink_3, lbl_w as i32);
    let theme_x = c2_x + lbl_w;
    draw_segmented_track(cr, theme_x, r1_y, ctrl_w, row_h, 3.0, &pal)?;
    let seg_tw = (ctrl_w - 6.0) / 2.0;
    let light_x = theme_x + 3.0;
    let dark_x = theme_x + 3.0 + seg_tw;
    let light_on = !state.widgets.dark_mode;
    if light_on {
        draw_segmented_active(cr, light_x, r1_y + 2.5, seg_tw, row_h - 5.0, 2.5, &pal)?;
    } else {
        draw_segmented_active(cr, dark_x, r1_y + 2.5, seg_tw, row_h - 5.0, 2.5, &pal)?;
    }
    let draw_seg_lbl = |sx: f64, label: &str, active: bool| {
        let hov = state.hover_pos.is_some_and(|(mx, my)| {
            mx >= sx && mx <= sx + seg_tw && my >= r1_y && my <= r1_y + row_h
        });
        let lay = pangocairo::functions::create_layout(cr);
        lay.set_font_description(Some(&cached_font_desc(if active {
            "Cantarell Bold 8.4"
        } else {
            "Cantarell 8.4"
        })));
        lay.set_text(label);
        let (tw, th) = lay.pixel_size();
        let col = if active || hov { pal.ink } else { pal.ink_3 };
        cr.move_to(sx + (seg_tw - tw as f64) / 2.0, r1_y + (row_h - th as f64) / 2.0);
        cr.set_source_rgba(col.0, col.1, col.2, 1.0);
        pangocairo::functions::show_layout(cr, &lay);
    };
    draw_seg_lbl(light_x, "☀ Light", light_on);
    draw_seg_lbl(dark_x, "☾ Dark", !light_on);
    hitboxes.push(HitBox {
        x: light_x,
        y: r1_y,
        w: seg_tw,
        h: row_h,
        action: UiAction::SetDarkMode(false),
    });
    hitboxes.push(HitBox {
        x: dark_x,
        y: r1_y,
        w: seg_tw,
        h: row_h,
        action: UiAction::SetDarkMode(true),
    });

    // Row 2 Left: Minimize Target (`Taskbar | System Tray`) + Row 2 Right: Stash Scroll
    let r2_y = r1_y + row_h + 8.0;
    draw_text_exact(cr, c1_x, r2_y + 5.0, "Minimize", "Cantarell 8.6", pal.ink_3, lbl_w as i32);
    let min_x = c1_x + lbl_w;
    draw_segmented_track(cr, min_x, r2_y, ctrl_w, row_h, 3.0, &pal)?;
    let tb_x = min_x + 3.0;
    let tr_x = min_x + 3.0 + seg_tw;
    let to_tray = state.widgets.minimize_to_tray;
    if !to_tray {
        draw_segmented_active(cr, tb_x, r2_y + 2.5, seg_tw, row_h - 5.0, 2.5, &pal)?;
    } else {
        draw_segmented_active(cr, tr_x, r2_y + 2.5, seg_tw, row_h - 5.0, 2.5, &pal)?;
    }
    let draw_min_lbl = |sx: f64, label: &str, active: bool| {
        let hov = state.hover_pos.is_some_and(|(mx, my)| {
            mx >= sx && mx <= sx + seg_tw && my >= r2_y && my <= r2_y + row_h
        });
        let lay = pangocairo::functions::create_layout(cr);
        lay.set_font_description(Some(&cached_font_desc(if active {
            "Cantarell Bold 8.4"
        } else {
            "Cantarell 8.4"
        })));
        lay.set_text(label);
        let (tw, th) = lay.pixel_size();
        let col = if active || hov { pal.ink } else { pal.ink_3 };
        cr.move_to(sx + (seg_tw - tw as f64) / 2.0, r2_y + (row_h - th as f64) / 2.0);
        cr.set_source_rgba(col.0, col.1, col.2, 1.0);
        pangocairo::functions::show_layout(cr, &lay);
    };
    draw_min_lbl(tb_x, "Taskbar", !to_tray);
    draw_min_lbl(tr_x, "System Tray", to_tray);
    hitboxes.push(HitBox {
        x: tb_x,
        y: r2_y,
        w: seg_tw,
        h: row_h,
        action: UiAction::SetMinimizeToTray(false),
    });
    hitboxes.push(HitBox {
        x: tr_x,
        y: r2_y,
        w: seg_tw,
        h: row_h,
        action: UiAction::SetMinimizeToTray(true),
    });

    // Row 2 Right: Stash Scroll
    draw_text_exact(cr, c2_x, r2_y + 6.0, "Stash Scroll", "Cantarell 8.6", pal.ink_3, lbl_w as i32);
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        c2_x + lbl_w,
        r2_y,
        ctrl_w,
        row_h,
        if state.widgets.stash_scroll_enabled {
            "● On (Ctrl + Wheel)"
        } else {
            "Off"
        },
        if state.widgets.stash_scroll_enabled {
            ButtonTone::GoodSoft
        } else {
            ButtonTone::Neutral
        },
        UiAction::ToggleStashScroll,
    );

    // Subtle divider + clean 6-pill HUD strip
    let div_y = r2_y + row_h + 10.0;
    draw_divider(cr, x + pad, x + w - pad, div_y, &pal)?;
    draw_text_exact(
        cr,
        x + pad,
        div_y + 7.0,
        "Pinned Overlay Widgets",
        "Cantarell 8.0",
        pal.ink_3,
        220,
    );

    let pin_y = div_y + 25.0;
    let pin_w = (inner_w - gap * 5.0) / 6.0;
    let pin_items: [(&str, bool, UiAction); 6] = [
        ("Floating Bar", state.widgets.floating_tab_enabled, UiAction::ToggleFloatingTab),
        ("XP", state.widgets.xp_pinned, UiAction::TogglePinXp),
        ("Runs", state.widgets.stopwatch_pinned, UiAction::TogglePinStopwatch),
        ("Notes", state.widgets.notepad_pinned, UiAction::TogglePinNotepad),
        ("Rewards", state.widgets.image_strip_pinned, UiAction::TogglePinSheets),
        ("Trade Chat", state.widgets.trade_whisper_enabled, UiAction::ToggleTradeWhispers),
    ];
    for (i, (name, on, act)) in pin_items.into_iter().enumerate() {
        let lbl = if on {
            format!("● {name}")
        } else {
            name.to_string()
        };
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + pad + i as f64 * (pin_w + gap),
            pin_y,
            pin_w,
            24.0,
            &lbl,
            if on { ButtonTone::GoodSoft } else { ButtonTone::Neutral },
            act,
        );
    }

    // ── CARD 2: Customizable Keyboard Shortcuts (click any keycap to rebind live!) ──
    let hy = body_y + pref_h + 8.0;
    let hh = (body_y + body_h - hy - 2.0).max(176.0);
    draw_card_surface(cr, x, hy, w, hh, pal.surface, pal.line, 3.0)?;
    draw_text_exact(
        cr,
        x + pad,
        hy + 10.0,
        "Keyboard Shortcuts",
        "Cantarell Bold 9.4",
        pal.ink,
        160,
    );
    draw_text_single_line(
        cr,
        x + pad + 148.0,
        hy + 11.5,
        (inner_w - 260.0).max(120.0),
        if state.recording_hotkey.is_some() {
            "Press new key combo (Esc cancel · Backspace unbind)"
        } else {
            "Click any key to rebind · Backspace to unbind"
        },
        "Cantarell 7.8",
        if state.recording_hotkey.is_some() {
            pal.accent_strong
        } else {
            pal.ink_3
        },
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - pad - 96.0,
        hy + 8.0,
        96.0,
        21.0,
        "Reset Defaults",
        ButtonTone::Neutral,
        UiAction::ResetHotkeys,
    );

    let keycap_w = 116.0;
    let keycap_h = 23.0;
    let keycap_bg = if pal.is_dark() { pal.bg } else { pal.surface_subtle };
    for (idx, action) in HotkeyAction::ALL.into_iter().enumerate() {
        let col = idx % 2;
        let row = idx / 2;
        let sx = if col == 0 { c1_x } else { c2_x };
        let sy = hy + 34.0 + row as f64 * 27.5;
        if sy + keycap_h > hy + hh - 20.0 {
            break;
        }
        let binding = state.widgets.hotkeys.get(action);
        let is_rec = state.recording_hotkey == Some(action);
        let is_hov = state.hover_pos.is_some_and(|(mx, my)| {
            mx >= sx && mx <= sx + keycap_w && my >= sy && my <= sy + keycap_h
        });
        let (bg, bd, kcol) = if is_rec {
            (pal.accent, pal.accent_line, pal.cta_ink)
        } else if is_hov {
            (pal.hover, pal.line_hover, pal.ink)
        } else if binding.is_unbound() {
            (keycap_bg, pal.line, pal.ink_3)
        } else {
            (
                keycap_bg,
                pal.line_2,
                if pal.is_dark() { pal.warn } else { pal.ink },
            )
        };
        draw_card_surface(cr, sx, sy, keycap_w, keycap_h, bg, bd, 3.0)?;
        let key_txt = if is_rec {
            "Press keys...".to_string()
        } else {
            binding.display_label()
        };
        let klay = pangocairo::functions::create_layout(cr);
        klay.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 7.6")));
        klay.set_width(((keycap_w - 8.0) as i32) * pango::SCALE);
        klay.set_ellipsize(pango::EllipsizeMode::End);
        klay.set_text(&key_txt);
        let (kw, kh) = klay.pixel_size();
        cr.move_to(
            sx + ((keycap_w - kw as f64) / 2.0).max(4.0),
            sy + (keycap_h - kh as f64) / 2.0,
        );
        cr.set_source_rgba(kcol.0, kcol.1, kcol.2, 1.0);
        pangocairo::functions::show_layout(cr, &klay);

        hitboxes.push(HitBox {
            x: sx,
            y: sy,
            w: keycap_w,
            h: keycap_h,
            action: UiAction::StartRecordHotkey(action),
        });

        draw_text_single_line(
            cr,
            sx + keycap_w + 10.0,
            sy + 4.5,
            (col_w - keycap_w - 12.0).max(80.0),
            action.label(),
            "Cantarell 8.4",
            if is_rec { pal.ink } else { pal.ink_2 },
        );
    }

    draw_text_single_line(
        cr,
        x + pad,
        hy + hh - 21.0,
        inner_w,
        "Controller: LB+D-Pad Price/Info/Market/Run · LB+Menu Dashboard · Hold L3 Compare · B Hide",
        "Cantarell 7.8",
        pal.ink_3,
    );

    Ok(())
}

/// Borderless tonal surface step (background shift replaces boxed card borders).
fn draw_tonal_surface(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    fill: Rgb,
    radius: f64,
) -> Result<()> {
    rounded_rect(cr, x, y, w, h, radius);
    cr.set_source_rgba(fill.0, fill.1, fill.2, 0.98);
    cr.fill()?;
    Ok(())
}

/// Vector checkbox (high-contrast unchecked border with crisp drawn checkmark).
#[allow(clippy::too_many_arguments)]
fn draw_vector_checkbox(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    hover_pos: Option<(f64, f64)>,
    pal: &ThemePalette,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    label: &str,
    checked: bool,
    action: UiAction,
) -> Result<()> {
    let is_hov = hover_pos
        .is_some_and(|(mx, my)| mx >= x && mx <= x + w && my >= y && my <= y + h);
    if is_hov {
        rounded_rect(cr, x, y, w, h, 4.0);
        cr.set_source_rgba(pal.hover.0, pal.hover.1, pal.hover.2, 0.72);
        cr.fill()?;
    }

    let box_sz = 14.0;
    let bx = x + 4.0;
    let by = y + (h - box_sz) / 2.0;
    rounded_rect(cr, bx, by, box_sz, box_sz, 3.0);
    if checked {
        let fill = if pal.is_dark() { pal.accent_strong } else { pal.accent };
        cr.set_source_rgba(fill.0, fill.1, fill.2, 1.0);
        cr.fill()?;
        cr.save()?;
        cr.set_source_rgba(pal.cta_ink.0, pal.cta_ink.1, pal.cta_ink.2, 1.0);
        cr.set_line_width(1.75);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_line_join(cairo::LineJoin::Round);
        cr.move_to(bx + 3.2, by + 7.2);
        cr.line_to(bx + 6.0, by + 10.2);
        cr.line_to(bx + 10.8, by + 4.2);
        cr.stroke()?;
        cr.restore()?;
    } else {
        let bg = if pal.is_dark() { pal.bg } else { pal.surface };
        // ≥ 3:1 non-text contrast border (`AS-B08`)
        let bd = if is_hov { pal.accent_strong } else { pal.ink_3 };
        cr.set_source_rgba(bg.0, bg.1, bg.2, 1.0);
        cr.fill_preserve()?;
        cr.set_source_rgba(bd.0, bd.1, bd.2, 0.92);
        cr.set_line_width(1.25);
        cr.stroke()?;
    }

    let lx = bx + box_sz + 8.0;
    let lay = pangocairo::functions::create_layout(cr);
    lay.set_font_description(Some(&cached_font_desc(if checked {
        "Cantarell Bold 8.5"
    } else {
        "Cantarell 8.5"
    })));
    lay.set_width(((w - (lx - x) - 4.0).max(20.0) * pango::SCALE as f64) as i32);
    lay.set_ellipsize(pango::EllipsizeMode::End);
    lay.set_text(label);
    let (_, th) = lay.pixel_size();
    let tc = if checked || is_hov { pal.ink } else { pal.ink_2 };
    cr.move_to(lx, y + (h - th as f64) / 2.0);
    cr.set_source_rgba(tc.0, tc.1, tc.2, 1.0);
    pangocairo::functions::show_layout(cr, &lay);

    hitboxes.push(HitBox { x, y, w, h, action });
    Ok(())
}

/// Toggle chip (borderless quiet recessed fill when off; semantic state border + dot when on).
#[allow(clippy::too_many_arguments)]
fn draw_toggle_chip(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    hover_pos: Option<(f64, f64)>,
    pal: &ThemePalette,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    label: &str,
    active: bool,
    action: UiAction,
) -> Result<()> {
    let is_hov = hover_pos
        .is_some_and(|(mx, my)| mx >= x && mx <= x + w && my >= y && my <= y + h);
    rounded_rect(cr, x, y, w, h, 4.0);
    if active {
        cr.set_source_rgba(pal.accent_soft.0, pal.accent_soft.1, pal.accent_soft.2, 0.98);
        cr.fill_preserve()?;
        let bd = if is_hov { pal.accent_strong } else { pal.accent_line };
        cr.set_source_rgba(bd.0, bd.1, bd.2, 0.95);
        cr.set_line_width(1.0);
        cr.stroke()?;
    } else {
        let fill = if is_hov { pal.hover } else { pal.bg };
        cr.set_source_rgba(fill.0, fill.1, fill.2, 0.95);
        if is_hov {
            cr.fill_preserve()?;
            cr.set_source_rgba(pal.line_2.0, pal.line_2.1, pal.line_2.2, 0.72);
            cr.set_line_width(1.0);
            cr.stroke()?;
        } else {
            cr.fill()?;
        }
    }

    let lay = pangocairo::functions::create_layout(cr);
    lay.set_font_description(Some(&cached_font_desc(if active {
        "Cantarell Bold 8.2"
    } else {
        "Cantarell 8.2"
    })));
    let dot_space = if active { 10.0 } else { 0.0 };
    lay.set_width(((w - 8.0 - dot_space).max(16.0) * pango::SCALE as f64) as i32);
    lay.set_ellipsize(pango::EllipsizeMode::End);
    lay.set_text(label);
    let (tw, th) = lay.pixel_size();
    let total_w = tw as f64 + dot_space;
    let start_x = x + ((w - total_w) / 2.0).max(4.0);
    if active {
        let dot_c = if pal.is_dark() { pal.accent_strong } else { pal.accent };
        cr.new_sub_path();
        cr.arc(start_x + 3.0, y + h / 2.0, 2.4, 0.0, std::f64::consts::TAU);
        cr.set_source_rgba(dot_c.0, dot_c.1, dot_c.2, 1.0);
        cr.fill()?;
    }
    let tc = if active || is_hov { pal.ink } else { pal.ink_2 };
    cr.move_to(start_x + dot_space, y + (h - th as f64) / 2.0);
    cr.set_source_rgba(tc.0, tc.1, tc.2, 1.0);
    pangocairo::functions::show_layout(cr, &lay);

    hitboxes.push(HitBox { x, y, w, h, action });
    Ok(())
}

/// Concentric 2-way segmented control (`r_outer = 4`, uniform `2px` inset -> `r_inner = 2`).
#[allow(clippy::too_many_arguments)]
fn draw_segmented_pair(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    hover_pos: Option<(f64, f64)>,
    pal: &ThemePalette,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    left_label: &str,
    right_label: &str,
    left_active: bool,
    left_action: UiAction,
    right_action: UiAction,
) -> Result<()> {
    let inset = 2.0_f64;
    let outer_r = 4.0_f64;
    let inner_r = (outer_r - inset).max(0.0);
    rounded_rect(cr, x, y, w, h, outer_r);
    cr.set_source_rgba(pal.bg.0, pal.bg.1, pal.bg.2, 0.96);
    cr.fill()?;

    let half_w = (w - inset * 2.0) / 2.0;
    let lx = x + inset;
    let rx = lx + half_w;
    let ax = if left_active { lx } else { rx };
    rounded_rect(cr, ax, y + inset, half_w, h - inset * 2.0, inner_r);
    cr.set_source_rgba(pal.surface_2.0, pal.surface_2.1, pal.surface_2.2, 1.0);
    cr.fill_preserve()?;
    cr.set_source_rgba(pal.accent_line.0, pal.accent_line.1, pal.accent_line.2, 0.85);
    cr.set_line_width(0.95);
    cr.stroke()?;

    for (sx, lbl, active, act) in [
        (lx, left_label, left_active, left_action),
        (rx, right_label, !left_active, right_action),
    ] {
        let hov = hover_pos
            .is_some_and(|(mx, my)| mx >= sx && mx <= sx + half_w && my >= y && my <= y + h);
        let lay = pangocairo::functions::create_layout(cr);
        lay.set_font_description(Some(&cached_font_desc(if active {
            "Cantarell Bold 8.3"
        } else {
            "Cantarell 8.2"
        })));
        lay.set_text(lbl);
        let (tw, th) = lay.pixel_size();
        let col = if active || hov { pal.ink } else { pal.ink_3 };
        cr.move_to(sx + (half_w - tw as f64) / 2.0, y + (h - th as f64) / 2.0);
        cr.set_source_rgba(col.0, col.1, col.2, 1.0);
        pangocairo::functions::show_layout(cr, &lay);
        hitboxes.push(HitBox {
            x: sx,
            y,
            w: half_w,
            h,
            action: act,
        });
    }
    Ok(())
}

/// Quiet action button (borderless recessed fill at rest, interactive state border on hover/active).
#[allow(clippy::too_many_arguments)]
fn draw_quiet_button(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    hover_pos: Option<(f64, f64)>,
    pal: &ThemePalette,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    label: &str,
    active: bool,
    action: UiAction,
) -> Result<()> {
    let is_hov = hover_pos
        .is_some_and(|(mx, my)| mx >= x && mx <= x + w && my >= y && my <= y + h);
    rounded_rect(cr, x, y, w, h, 4.0);
    if active {
        cr.set_source_rgba(pal.accent_soft.0, pal.accent_soft.1, pal.accent_soft.2, 0.98);
        cr.fill_preserve()?;
        cr.set_source_rgba(pal.accent_line.0, pal.accent_line.1, pal.accent_line.2, 0.95);
        cr.set_line_width(1.0);
        cr.stroke()?;
    } else {
        let fill = if is_hov { pal.hover } else { pal.bg };
        cr.set_source_rgba(fill.0, fill.1, fill.2, 0.96);
        if is_hov {
            cr.fill_preserve()?;
            cr.set_source_rgba(pal.line_2.0, pal.line_2.1, pal.line_2.2, 0.78);
            cr.set_line_width(1.0);
            cr.stroke()?;
        } else {
            cr.fill()?;
        }
    }
    let lay = pangocairo::functions::create_layout(cr);
    lay.set_font_description(Some(&cached_font_desc(if active {
        "Cantarell Bold 8.3"
    } else {
        "Cantarell 8.2"
    })));
    lay.set_width(((w - 8.0).max(12.0) * pango::SCALE as f64) as i32);
    lay.set_ellipsize(pango::EllipsizeMode::End);
    lay.set_text(label);
    let (tw, th) = lay.pixel_size();
    let tc = if active || is_hov { pal.ink } else { pal.ink_2 };
    cr.move_to(x + ((w - tw as f64) / 2.0).max(4.0), y + (h - th as f64) / 2.0);
    cr.set_source_rgba(tc.0, tc.1, tc.2, 1.0);
    pangocairo::functions::show_layout(cr, &lay);
    hitboxes.push(HitBox { x, y, w, h, action });
    Ok(())
}

/// Settings -> Top Bar & Tray customization view (enhanced layout with borderless tonal surfaces,
/// clean 4px grid spacing, concentric radii, crisp vector checkboxes, and a real standalone floating Preview window).
fn render_settings_topbar_view(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Result<()> {
    let pal = active_palette();
    let is_horiz = state.widgets.hud_orientation == HudOrientation::Horizontal;
    let show_preview = state.hud_preview_enabled;

    let pad = 16.0;
    let sec_gap = 12.0;
    let inner_w = w - pad * 2.0;
    let col_gap = 16.0;
    let col_w = (inner_w - col_gap) / 2.0;
    let lbl_w = 84.0;
    let ctrl_w = (col_w - lbl_w).max(108.0);
    let c1_x = x + pad;
    let c2_x = x + pad + col_w + col_gap;
    let row_h = 24.0;

    // ── SECTION 1: Layout & Size (borderless tonal surface step, r = 6.0) ──
    let c1_h = 132.0;
    draw_tonal_surface(cr, x, y, w, c1_h, pal.surface, 6.0)?;

    let hdr_y = y + 12.0;
    draw_text_exact(cr, c1_x, hdr_y + 3.0, "Layout & Size", "Cantarell Bold 9.4", pal.ink, 140);

    let m = measure_pinned_hud_layout_ex(state, true);
    let dim_txt = if state.widgets.hud_custom_width.is_some() || state.widgets.hud_custom_height.is_some() {
        format!("Custom {}×{} px", m.bar_w, m.bar_h)
    } else {
        format!("Auto {}×{} px", m.bar_w, m.bar_h)
    };
    draw_text_exact(cr, c1_x + 108.0, hdr_y + 4.5, &dim_txt, "JetBrains Mono 8.0", pal.ink_3, 140);

    let reset_w = 64.0;
    let pv_cb_w = 88.0;
    let reset_x = x + w - pad - reset_w;
    let pv_cb_x = reset_x - 8.0 - pv_cb_w;
    draw_vector_checkbox(
        cr,
        hitboxes,
        state.hover_pos,
        &pal,
        pv_cb_x,
        hdr_y,
        pv_cb_w,
        24.0,
        "Preview",
        show_preview,
        UiAction::ToggleHudPreview,
    )?;
    draw_quiet_button(
        cr,
        hitboxes,
        state.hover_pos,
        &pal,
        reset_x,
        hdr_y,
        reset_w,
        24.0,
        "Reset",
        false,
        UiAction::ResetHudLayout,
    )?;

    // Row 1: Top bar (`On | Off`) + Layout (`Horizontal | Vertical`)
    let r1_y = y + 44.0;
    draw_text_exact(cr, c1_x, r1_y + 5.0, "Top bar", "Cantarell 8.5", pal.ink_3, lbl_w as i32);
    draw_segmented_pair(
        cr,
        hitboxes,
        state.hover_pos,
        &pal,
        c1_x + lbl_w,
        r1_y,
        ctrl_w,
        row_h,
        "On",
        "Off",
        state.widgets.floating_tab_enabled,
        UiAction::SetFloatingTab(true),
        UiAction::SetFloatingTab(false),
    )?;

    draw_text_exact(cr, c2_x, r1_y + 5.0, "Layout", "Cantarell 8.5", pal.ink_3, lbl_w as i32);
    draw_segmented_pair(
        cr,
        hitboxes,
        state.hover_pos,
        &pal,
        c2_x + lbl_w,
        r1_y,
        ctrl_w,
        row_h,
        "Horizontal",
        "Vertical",
        is_horiz,
        UiAction::SetHudOrientation(HudOrientation::Horizontal),
        UiAction::SetHudOrientation(HudOrientation::Vertical),
    )?;

    // Row 2: Size (`− S M L XL +`) + Opacity slider
    let r2_y = r1_y + row_h + 8.0;
    let cur_scale = state.widgets.hud_scale.clamp(0.75, 1.60);
    draw_text_exact(
        cr,
        c1_x,
        r2_y + 5.0,
        &format!("Size {}%", (cur_scale * 100.0).round() as i32),
        "Cantarell 8.5",
        pal.ink_3,
        lbl_w as i32,
    );
    let sz_gap = 4.0;
    let sz_btns: [(&str, bool, UiAction); 6] = [
        ("−", false, UiAction::NudgeHudScale(-0.05)),
        ("S", (cur_scale - 0.85).abs() < 0.03, UiAction::SetHudScale(0.85)),
        ("M", (cur_scale - 1.00).abs() < 0.03, UiAction::SetHudScale(1.00)),
        ("L", (cur_scale - 1.20).abs() < 0.03, UiAction::SetHudScale(1.20)),
        ("XL", (cur_scale - 1.40).abs() < 0.03, UiAction::SetHudScale(1.40)),
        ("+", false, UiAction::NudgeHudScale(0.05)),
    ];
    let sb_w = (ctrl_w - sz_gap * 5.0) / 6.0;
    for (i, (lbl, active, act)) in sz_btns.into_iter().enumerate() {
        draw_quiet_button(
            cr,
            hitboxes,
            state.hover_pos,
            &pal,
            c1_x + lbl_w + i as f64 * (sb_w + sz_gap),
            r2_y,
            sb_w,
            row_h,
            lbl,
            active,
            act,
        )?;
    }

    let eff_op = state.widgets.hud_opacity.clamp(0.20, 1.00);
    draw_text_exact(
        cr,
        c2_x,
        r2_y + 5.0,
        &format!("Opacity {}%", (eff_op * 100.0).round() as i32),
        "Cantarell 8.5",
        pal.ink_3,
        lbl_w as i32,
    );
    draw_hud_opacity_slider(
        cr,
        hitboxes,
        state.hover_pos,
        &pal,
        c2_x + lbl_w,
        r2_y,
        ctrl_w,
        row_h,
        eff_op,
        false,
    )?;

    let status_hint = if show_preview {
        if state.widgets.floating_tab_enabled || state.has_pinned_widgets() {
            "Showing your real top bar on screen — changes apply in real time"
        } else {
            "Top bar is off — switch On above to preview it on screen"
        }
    } else {
        "Drag the bar grip to move · Drag an edge to resize · Double-click corner to reset"
    };
    draw_text_single_line(
        cr,
        c1_x,
        r2_y + row_h + 10.0,
        inner_w,
        status_hint,
        "Cantarell 8.2",
        if show_preview && (state.widgets.floating_tab_enabled || state.has_pinned_widgets()) {
            pal.accent_strong
        } else {
            pal.ink_3
        },
    );

    // ── SECTION 2: Buttons & Widgets (borderless tonal surface step, r = 6.0) ──
    let c2_y = y + c1_h + sec_gap;
    let c2_h = 112.0;
    draw_tonal_surface(cr, x, c2_y, w, c2_h, pal.surface, 6.0)?;
    draw_text_exact(cr, c1_x, c2_y + 15.0, "Buttons & Widgets", "Cantarell Bold 9.4", pal.ink, 180);

    let p_gap = 4.0;
    let p_w = 68.0;
    let p_start = x + w - pad - (p_w * 3.0 + p_gap * 2.0);
    for (i, (plbl, preset)) in [
        ("Minimal", HudBarPreset::Minimal),
        ("Trader", HudBarPreset::Trader),
        ("Full Dock", HudBarPreset::FullDock),
    ]
    .into_iter()
    .enumerate()
    {
        draw_quiet_button(
            cr,
            hitboxes,
            state.hover_pos,
            &pal,
            p_start + i as f64 * (p_w + p_gap),
            c2_y + 12.0,
            p_w,
            24.0,
            plbl,
            false,
            UiAction::ApplyHudPreset(preset),
        )?;
    }

    let btns = &state.widgets.hud_buttons;
    let row1_items: [(&str, bool, UiAction); 7] = [
        ("Icon", btns.show_brand, UiAction::ToggleHudButton(HudBarButtonKind::Brand)),
        ("Menu", btns.show_menu_btn, UiAction::ToggleHudButton(HudBarButtonKind::Menu)),
        ("Price", btns.show_price_btn, UiAction::ToggleHudButton(HudBarButtonKind::Price)),
        ("Info", btns.show_info_btn, UiAction::ToggleHudButton(HudBarButtonKind::Info)),
        ("Market", btns.show_market_btn, UiAction::ToggleHudButton(HudBarButtonKind::Market)),
        ("Runs", btns.show_runs_btn, UiAction::ToggleHudButton(HudBarButtonKind::Runs)),
        ("Notes", btns.show_notes_btn, UiAction::ToggleHudButton(HudBarButtonKind::Notes)),
    ];
    let row2_items: [(&str, bool, UiAction); 7] = [
        ("Settings", btns.show_settings_btn, UiAction::ToggleHudButton(HudBarButtonKind::Settings)),
        ("Div Rate", btns.show_league_rate, UiAction::ToggleHudButton(HudBarButtonKind::LeagueRate)),
        ("XP", state.widgets.xp_pinned, UiAction::TogglePinXp),
        ("Timer", state.widgets.stopwatch_pinned, UiAction::TogglePinStopwatch),
        ("Opacity", btns.show_opacity_slider, UiAction::ToggleHudButton(HudBarButtonKind::OpacitySlider)),
        ("Hide", btns.show_hide_btn, UiAction::ToggleHudButton(HudBarButtonKind::HideButton)),
        ("Rewards", state.widgets.image_strip_pinned, UiAction::TogglePinSheets),
    ];

    let chip_gap = 4.0;
    let chip_w = (inner_w - chip_gap * 6.0) / 7.0;
    let b_r1_y = c2_y + 44.0;
    let b_r2_y = b_r1_y + 32.0;
    for (row_y, items) in [(b_r1_y, row1_items), (b_r2_y, row2_items)] {
        for (i, (name, on, act)) in items.into_iter().enumerate() {
            draw_toggle_chip(
                cr,
                hitboxes,
                state.hover_pos,
                &pal,
                c1_x + i as f64 * (chip_w + chip_gap),
                row_y,
                chip_w,
                24.0,
                name,
                on,
                act,
            )?;
        }
    }

    // ── SECTION 3: System Tray & Taskbar (borderless tonal surface step, r = 6.0) ──
    let c3_y = c2_y + c2_h + sec_gap;
    let c3_h = (y + h - c3_y).max(76.0);
    draw_tonal_surface(cr, x, c3_y, w, c3_h, pal.surface, 6.0)?;
    draw_text_exact(cr, c1_x, c3_y + 12.0, "System Tray & Taskbar", "Cantarell Bold 9.4", pal.ink, 220);

    let tb_always = state.widgets.show_in_taskbar_always;
    let cb_y = c3_y + 36.0;
    let cb_w = 176.0;
    draw_vector_checkbox(
        cr,
        hitboxes,
        state.hover_pos,
        &pal,
        c1_x - 4.0,
        cb_y,
        cb_w,
        24.0,
        "Show in taskbar always",
        tb_always,
        UiAction::ToggleShowInTaskbarAlways,
    )?;

    let desc_x = c1_x + cb_w + 8.0;
    let desc_w = (x + w - pad - desc_x).max(120.0);
    draw_text_single_line(
        cr,
        desc_x,
        cb_y + 4.5,
        desc_w,
        if tb_always {
            "Taskbar entry stays visible when minimized or hidden"
        } else {
            "Taskbar shows only while open; system tray stays active"
        },
        "Cantarell 8.3",
        pal.ink_3,
    );
    if c3_h >= 88.0 {
        draw_text_single_line(
            cr,
            c1_x,
            cb_y + 30.0,
            inner_w,
            "System tray icon stays active while running — left-click to open, right-click for quick menu & exit",
            "Cantarell 8.2",
            pal.ink_3,
        );
    }

    Ok(())
}

/// Minimalist Settings -> About view (Clean Identity, Updates & 4 Links)
fn render_settings_about_view(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    state: &DashboardState,
    x: f64,
    y: f64,
    w: f64,
    _h: f64,
) -> Result<()> {
    let pal = active_palette();
    let pad = 18.0;
    let gap = 10.0;
    let inner_w = w - pad * 2.0;

    // ── CARD 1: Exalted-UI Identity + Live Updates ──
    let main_h = 202.0;
    draw_card_surface(cr, x, y, w, main_h, pal.surface, pal.line, 3.0)?;

    draw_brand_mark(cr, x + pad, y + 18.0, 42.0, &pal)?;
    draw_text_exact(
        cr,
        x + pad + 54.0,
        y + 18.0,
        "Exalted-UI",
        "Cantarell Bold 13.0",
        pal.ink,
        160,
    );
    let vx = x + pad + 154.0;
    draw_card_surface(cr, vx, y + 20.0, 56.0, 20.0, pal.accent_soft, pal.accent_line, 3.0)?;
    let vlay = pangocairo::functions::create_layout(cr);
    vlay.set_font_description(Some(&cached_font_desc("JetBrains Mono Bold 8.0")));
    vlay.set_text(&format!("v{APP_VERSION}"));
    let (vw, vh) = vlay.pixel_size();
    let vcol = if pal.is_dark() { pal.warn } else { pal.accent_strong };
    cr.move_to(vx + (56.0 - vw as f64) / 2.0, y + 20.0 + (20.0 - vh as f64) / 2.0);
    cr.set_source_rgba(vcol.0, vcol.1, vcol.2, 1.0);
    pangocairo::functions::show_layout(cr, &vlay);

    draw_text_single_line(
        cr,
        x + pad + 54.0,
        y + 44.0,
        inner_w - 58.0,
        "Lightweight Path of Exile 2 overlay by CanaryBuilds.",
        "Cantarell 8.7",
        pal.ink_2,
    );

    draw_divider(cr, x + pad, x + w - pad, y + 78.0, &pal)?;

    // Updates block inside same card
    let up_y = y + 92.0;
    draw_text_exact(
        cr,
        x + pad,
        up_y,
        "Updates",
        "Cantarell Bold 9.2",
        pal.ink,
        140,
    );
    let auto_on = state.widgets.auto_update_enabled;
    let auto_w = 178.0;
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + w - pad - auto_w,
        up_y - 4.0,
        auto_w,
        24.0,
        if auto_on {
            "✓ Auto-install updates"
        } else {
            "☐ Auto-install updates"
        },
        if auto_on {
            ButtonTone::GoodSoft
        } else {
            ButtonTone::Neutral
        },
        UiAction::ToggleAutoUpdate,
    );

    let (status_line, status_sub, status_col, can_install, busy) = match &state.update_status {
        UpdateCheckStatus::Idle => (
            format!("Version v{APP_VERSION} installed"),
            None,
            pal.ink_2,
            false,
            false,
        ),
        UpdateCheckStatus::Checking => (
            "Checking for updates...".to_string(),
            None,
            pal.accent_strong,
            false,
            true,
        ),
        UpdateCheckStatus::UpToDate(info) => {
            let sub = if !info.version.eq_ignore_ascii_case(APP_VERSION) {
                Some(format!("Latest published release: {}", info.tag_name))
            } else {
                None
            };
            (
                format!("Up to date (v{APP_VERSION})"),
                sub,
                pal.good,
                false,
                false,
            )
        }
        UpdateCheckStatus::UpdateAvailable(info) => (
            format!("Update available: {} ({})", info.release_name, info.tag_name),
            Some(info.notes_summary.clone()),
            pal.warn,
            true,
            false,
        ),
        UpdateCheckStatus::NoPublishedRelease => (
            format!("Version v{APP_VERSION} · No public release yet"),
            None,
            pal.ink_3,
            false,
            false,
        ),
        UpdateCheckStatus::DownloadingBg(ver) => (
            format!("Downloading v{ver} in background..."),
            Some("You can keep playing — a refresh icon will appear when ready.".to_string()),
            pal.accent_strong,
            false,
            true,
        ),
        UpdateCheckStatus::ReadyToRestart(staged) => (
            format!("Update {} ready to apply", staged.tag_name),
            Some("Downloaded & verified in background — click Restart to Update.".to_string()),
            pal.good,
            true,
            false,
        ),
        UpdateCheckStatus::Installing(ver) => (
            format!("Installing v{ver}..."),
            None,
            pal.accent_strong,
            false,
            true,
        ),
        UpdateCheckStatus::Installed(msg) => (
            "Update installed".to_string(),
            Some(msg.clone()),
            pal.good,
            false,
            false,
        ),
        UpdateCheckStatus::Error(err) => (
            "Could not check updates".to_string(),
            Some(err.clone()),
            pal.bad,
            false,
            false,
        ),
    };

    draw_text_single_line(
        cr,
        x + pad,
        up_y + 22.0,
        inner_w,
        &status_line,
        "Cantarell Bold 8.6",
        status_col,
    );
    if let Some(ref sub) = status_sub {
        draw_text_single_line(
            cr,
            x + pad,
            up_y + 40.0,
            inner_w,
            sub,
            "Cantarell 8.1",
            pal.ink_3,
        );
    }

    let btn_y = y + main_h - 42.0;
    let btn_w = 148.0;
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + pad,
        btn_y,
        btn_w,
        28.0,
        if busy { "Checking..." } else { "Check for Updates" },
        if busy { ButtonTone::Neutral } else { ButtonTone::Primary },
        UiAction::CheckForUpdates,
    );
    let install_lbl = match &state.update_status {
        UpdateCheckStatus::ReadyToRestart(_) => "Restart to Update".to_string(),
        UpdateCheckStatus::UpdateAvailable(info) => format!("Install {}", info.tag_name),
        UpdateCheckStatus::DownloadingBg(_) => "Downloading...".to_string(),
        UpdateCheckStatus::Installing(_) => "Restarting...".to_string(),
        _ => "Install Update".to_string(),
    };
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + pad + btn_w + gap,
        btn_y,
        btn_w,
        28.0,
        &install_lbl,
        if can_install { ButtonTone::GoodSolid } else { ButtonTone::Neutral },
        UiAction::InstallUpdate,
    );
    draw_toned_button(
        cr,
        hitboxes,
        state.hover_pos,
        x + pad + (btn_w + gap) * 2.0,
        btn_y,
        124.0,
        28.0,
        "Changelog",
        ButtonTone::AccentSoft,
        UiAction::OpenChangelog,
    );

    // ── CARD 2: Simple 4-Button Links Row ──
    let lk_y = y + main_h + 12.0;
    let lk_h = 84.0;
    draw_card_surface(cr, x, lk_y, w, lk_h, pal.surface, pal.line, 3.0)?;
    draw_text_exact(
        cr,
        x + pad,
        lk_y + 13.0,
        "Links & Feedback",
        "Cantarell Bold 9.2",
        pal.ink,
        200,
    );

    let rel_url = match &state.update_status {
        UpdateCheckStatus::UpdateAvailable(info) | UpdateCheckStatus::UpToDate(info) => {
            info.html_url.clone()
        }
        _ => GITHUB_RELEASES_URL.to_string(),
    };
    let lw = (inner_w - gap * 3.0) / 4.0;
    let ly = lk_y + 40.0;
    let links: [(&str, ButtonTone, String); 4] = [
        ("CanaryBuilds", ButtonTone::Neutral, CANARYBUILDS_ORG_URL.to_string()),
        ("Releases", ButtonTone::Neutral, rel_url),
        ("Report Bug", ButtonTone::BadSoft, github_bug_report_url()),
        ("Feature Request", ButtonTone::AccentSoft, github_feature_request_url()),
    ];
    for (i, (lbl, tone, url)) in links.into_iter().enumerate() {
        draw_toned_button(
            cr,
            hitboxes,
            state.hover_pos,
            x + pad + i as f64 * (lw + gap),
            ly,
            lw,
            28.0,
            lbl,
            tone,
            UiAction::OpenUrl(url),
        );
    }

    Ok(())
}

fn draw_text_single_line(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    max_w: f64,
    text: &str,
    font: &str,
    rgb: Rgb,
) {
    let lay = pangocairo::functions::create_layout(cr);
    lay.set_font_description(Some(&cached_font_desc(font)));
    lay.set_width((max_w.max(20.0) * pango::SCALE as f64) as i32);
    lay.set_ellipsize(pango::EllipsizeMode::End);
    lay.set_height(-1);
    lay.set_text(text);
    cr.move_to(x, y);
    cr.set_source_rgba(rgb.0, rgb.1, rgb.2, 1.0);
    pangocairo::functions::show_layout(cr, &lay);
}

fn draw_sparkline(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    points: &[f64],
    rgb: (f64, f64, f64),
) -> Result<()> {
    let pal = active_palette();
    let line_rgb = pal.adapt_text(rgb);
    draw_card_surface(cr, x, y, w, h, pal.surface_2, pal.line, 7.0)?;

    if points.len() < 2 {
        draw_text_exact(cr, x + 10.0, y + 14.0, "No 7-day trend points", "Cantarell 8.5", pal.ink_3, 200);
        return Ok(());
    }
    let min_v = points.iter().copied().fold(f64::INFINITY, f64::min);
    let max_v = points.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = (max_v - min_v).max(1.0);
    let pad = 6.0;
    let inner_w = w - pad * 2.0;
    let inner_h = h - pad * 2.0;

    let area_grad = cairo::LinearGradient::new(x, y + pad, x, y + h - pad);
    area_grad.add_color_stop_rgba(0.0, line_rgb.0, line_rgb.1, line_rgb.2, 0.24);
    area_grad.add_color_stop_rgba(1.0, line_rgb.0, line_rgb.1, line_rgb.2, 0.02);
    for (i, &v) in points.iter().enumerate() {
        let px = x + pad + (i as f64 / (points.len() - 1) as f64) * inner_w;
        let py = y + h - pad - ((v - min_v) / span) * inner_h;
        if i == 0 {
            cr.move_to(px, y + h - pad);
            cr.line_to(px, py);
        } else {
            cr.line_to(px, py);
        }
    }
    cr.line_to(x + pad + inner_w, y + h - pad);
    cr.close_path();
    cr.set_source(&area_grad)?;
    cr.fill()?;

    cr.set_source_rgba(line_rgb.0, line_rgb.1, line_rgb.2, 0.96);
    cr.set_line_width(2.0);
    let mut last_pt = (x + pad, y + h - pad);
    for (i, &v) in points.iter().enumerate() {
        let px = x + pad + (i as f64 / (points.len() - 1) as f64) * inner_w;
        let py = y + h - pad - ((v - min_v) / span) * inner_h;
        if i == 0 {
            cr.move_to(px, py);
        } else {
            cr.line_to(px, py);
        }
        last_pt = (px, py);
    }
    cr.stroke()?;
    cr.arc(last_pt.0, last_pt.1, 2.8, 0.0, std::f64::consts::TAU);
    cr.fill()?;
    Ok(())
}

fn draw_input_box(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    focused: bool,
    pal: &ThemePalette,
) -> Result<()> {
    let fill = if pal.is_dark() { pal.bg } else { pal.surface };
    let border = if focused {
        if pal.is_dark() { pal.accent_strong } else { pal.accent }
    } else {
        pal.line_2
    };
    rounded_rect(cr, x, y, w, h, 2.5);
    cr.set_source_rgba(fill.0, fill.1, fill.2, 1.0);
    cr.fill_preserve()?;
    cr.set_source_rgba(border.0, border.1, border.2, 1.0);
    cr.set_line_width(if focused { 1.3 } else { 1.0 });
    cr.stroke()?;
    Ok(())
}

/// Reactive text input content renderer: clears placeholder completely when active & draws
/// a real blinking vertical typing cursor at the exact end of the typed text!
#[allow(clippy::too_many_arguments)]
fn draw_reactive_input_text(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    max_w: f64,
    box_h: f64,
    value: &str,
    placeholder: &str,
    font: &str,
    focused: bool,
    selected_all: bool,
    cursor_visible: bool,
    text_col: Rgb,
    pal: &ThemePalette,
) -> Result<()> {
    if focused {
        let mut caret_x = x;
        if !value.is_empty() {
            let lay = pangocairo::functions::create_layout(cr);
            lay.set_font_description(Some(&cached_font_desc(font)));
            lay.set_width((max_w.max(20.0) * pango::SCALE as f64) as i32);
            lay.set_ellipsize(pango::EllipsizeMode::Start);
            lay.set_height(-1);
            lay.set_text(value);
            let (tw, th) = lay.pixel_size();
            if selected_all {
                let pad_v = (box_h * 0.16).clamp(3.0, 5.0);
                let sel_w = (tw as f64 + 4.0).min(max_w);
                rounded_rect(cr, x - 2.0, y + pad_v, sel_w, (box_h - pad_v * 2.0).max(12.0), 2.5);
                cr.set_source_rgba(
                    pal.accent.0,
                    pal.accent.1,
                    pal.accent.2,
                    if pal.is_dark() { 0.45 } else { 0.26 },
                );
                cr.fill()?;
            }
            cr.move_to(x, y + ((box_h - th as f64) / 2.0).max(2.0));
            cr.set_source_rgba(text_col.0, text_col.1, text_col.2, 1.0);
            pangocairo::functions::show_layout(cr, &lay);
            caret_x = (x + tw as f64 + 1.5).min(x + max_w - 2.0);
        }
        if cursor_visible && !selected_all {
            let pad_v = (box_h * 0.20).clamp(4.0, 6.0);
            cr.set_source_rgba(pal.accent_strong.0, pal.accent_strong.1, pal.accent_strong.2, 1.0);
            cr.set_line_width(1.55);
            cr.move_to(caret_x, y + pad_v);
            cr.line_to(caret_x, y + box_h - pad_v);
            cr.stroke()?;
        }
    } else {
        let (shown, col) = if value.is_empty() {
            (placeholder, pal.ink_3)
        } else {
            (value, text_col)
        };
        let lay = pangocairo::functions::create_layout(cr);
        lay.set_font_description(Some(&cached_font_desc(font)));
        lay.set_width((max_w.max(20.0) * pango::SCALE as f64) as i32);
        lay.set_ellipsize(pango::EllipsizeMode::End);
        lay.set_height(-1);
        lay.set_text(shown);
        let (_, th) = lay.pixel_size();
        cr.move_to(x, y + ((box_h - th as f64) / 2.0).max(2.0));
        cr.set_source_rgba(col.0, col.1, col.2, 1.0);
        pangocairo::functions::show_layout(cr, &lay);
    }
    Ok(())
}

fn draw_panel(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    bg: (f64, f64, f64),
    border: (f64, f64, f64),
) {
    let pal = active_palette();
    let (fill, bd) = pal.adapt_panel(bg, border);
    let _ = draw_card_surface(cr, x, y, w, h, fill, bd, 2.5);
}

#[allow(clippy::too_many_arguments)]
fn draw_toned_button(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    hover: Option<(f64, f64)>,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    label: &str,
    tone: ButtonTone,
    action: UiAction,
) {
    let pal = active_palette();
    let is_hover = hover
        .map(|(mx, my)| mx >= x && mx <= x + w && my >= y && my <= y + h)
        .unwrap_or(false);
    let (fill, bd, txt) = pal.button_colors(tone, is_hover);

    rounded_rect(cr, x, y, w, h, 2.5);
    cr.set_source_rgba(fill.0, fill.1, fill.2, 0.99);
    let _ = cr.fill_preserve();
    cr.set_source_rgba(bd.0, bd.1, bd.2, 0.98);
    cr.set_line_width(if is_hover { 1.15 } else { 1.0 });
    let _ = cr.stroke();

    let lay = pangocairo::functions::create_layout(cr);
    lay.set_font_description(Some(&cached_font_desc("Cantarell Bold 8.5")));
    lay.set_width(((w - 10.0).max(14.0) as i32) * pango::SCALE);
    lay.set_ellipsize(pango::EllipsizeMode::End);
    lay.set_text(label);
    let (tw, th) = lay.pixel_size();
    let tx = x + ((w - tw as f64) / 2.0).max(5.0);
    let ty = y + ((h - th as f64) / 2.0).max(1.5);
    cr.move_to(tx, ty);
    cr.set_source_rgba(txt.0, txt.1, txt.2, 1.0);
    pangocairo::functions::show_layout(cr, &lay);

    hitboxes.push(HitBox { x, y, w, h, action });
}

#[allow(clippy::too_many_arguments)]
fn draw_button(
    cr: &CairoCtx,
    hitboxes: &mut Vec<HitBox>,
    hover: Option<(f64, f64)>,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    label: &str,
    bg: (f64, f64, f64),
    border: (f64, f64, f64),
    action: UiAction,
) {
    let pal = active_palette();
    let tone = pal.classify_button_tone(bg, border);
    draw_toned_button(cr, hitboxes, hover, x, y, w, h, label, tone, action);
}

fn measure_text(cr: &CairoCtx, text: &str, font: &str, max_w: i32) -> (i32, i32) {
    let lay = pangocairo::functions::create_layout(cr);
    lay.set_font_description(Some(&cached_font_desc(font)));
    lay.set_width(max_w * pango::SCALE);
    lay.set_wrap(WrapMode::WordChar);
    lay.set_text(text);
    lay.pixel_size()
}

fn draw_text_exact(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    text: &str,
    font: &str,
    rgb: Rgb,
    max_w: i32,
) -> (i32, i32) {
    let lay = pangocairo::functions::create_layout(cr);
    lay.set_font_description(Some(&cached_font_desc(font)));
    lay.set_width(max_w * pango::SCALE);
    lay.set_wrap(WrapMode::WordChar);
    lay.set_text(text);
    let sz = lay.pixel_size();
    cr.move_to(x, y);
    cr.set_source_rgba(rgb.0, rgb.1, rgb.2, 1.0);
    pangocairo::functions::show_layout(cr, &lay);
    sz
}

fn draw_text(
    cr: &CairoCtx,
    x: f64,
    y: f64,
    text: &str,
    font: &str,
    rgb: (f64, f64, f64),
    max_w: i32,
) -> (i32, i32) {
    let pal = active_palette();
    let adapted = pal.adapt_text(rgb);
    draw_text_exact(cr, x, y, text, font, adapted, max_w)
}

#[cfg(target_os = "linux")]
fn find_argb_visual(conn: &RustConnection, screen_num: usize) -> Option<Visualid> {
    let screen = &conn.setup().roots[screen_num];
    for depth in &screen.allowed_depths {
        if depth.depth == 32 {
            for vt in &depth.visuals {
                if vt.class == VisualClass::TRUE_COLOR {
                    return Some(vt.visual_id);
                }
            }
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn x11_keysym_to_key_name(sym: u32) -> Option<&'static str> {
    Some(match sym {
        0x0061 | 0x0041 => "A",
        0x0062 | 0x0042 => "B",
        0x0063 | 0x0043 => "C",
        0x0064 | 0x0044 => "D",
        0x0065 | 0x0045 => "E",
        0x0066 | 0x0046 => "F",
        0x0067 | 0x0047 => "G",
        0x0068 | 0x0048 => "H",
        0x0069 | 0x0049 => "I",
        0x006a | 0x004a => "J",
        0x006b | 0x004b => "K",
        0x006c | 0x004c => "L",
        0x006d | 0x004d => "M",
        0x006e | 0x004e => "N",
        0x006f | 0x004f => "O",
        0x0070 | 0x0050 => "P",
        0x0071 | 0x0051 => "Q",
        0x0072 | 0x0052 => "R",
        0x0073 | 0x0053 => "S",
        0x0074 | 0x0054 => "T",
        0x0075 | 0x0055 => "U",
        0x0076 | 0x0056 => "V",
        0x0077 | 0x0057 => "W",
        0x0078 | 0x0058 => "X",
        0x0079 | 0x0059 => "Y",
        0x007a | 0x005a => "Z",
        0x0030 => "0",
        0x0031 => "1",
        0x0032 => "2",
        0x0033 => "3",
        0x0034 => "4",
        0x0035 => "5",
        0x0036 => "6",
        0x0037 => "7",
        0x0038 => "8",
        0x0039 => "9",
        0xffbe => "F1",
        0xffbf => "F2",
        0xffc0 => "F3",
        0xffc1 => "F4",
        0xffc2 => "F5",
        0xffc3 => "F6",
        0xffc4 => "F7",
        0xffc5 => "F8",
        0xffc6 => "F9",
        0xffc7 => "F10",
        0xffc8 => "F11",
        0xffc9 => "F12",
        0x0020 => "Space",
        0xff09 | 0xfe20 => "Tab",
        0x0060 | 0x007e => "Backtick",
        0x002d | 0x005f => "Minus",
        0x003d | 0x002b => "Equal",
        0x005b | 0x007b => "BracketLeft",
        0x005d | 0x007d => "BracketRight",
        0x003b | 0x003a => "Semicolon",
        0x0027 | 0x0022 => "Quote",
        0x002c | 0x003c => "Comma",
        0x002e | 0x003e => "Period",
        0x002f | 0x003f => "Slash",
        0x005c | 0x007c => "Backslash",
        0xff63 => "Insert",
        0xff50 => "Home",
        0xff57 => "End",
        0xff55 => "PageUp",
        0xff56 => "PageDown",
        _ => return None,
    })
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
                    let row = &reply.keysyms[offset * per..((offset + 1) * per).min(reply.keysyms.len())];
                    let plain = row.first().copied().unwrap_or(0);
                    let shifted = row.get(1).copied().unwrap_or(0);
                    map.insert(kc, (plain, shifted));
                }
            }
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_poe2_item;

    #[test]
    fn renders_all_ee2_dashboard_tabs_and_pinned_hud_without_x11() {
        let mut state = DashboardState::new(
            WidgetsConfig::default(),
            vec!["Conquerors of Wraeclast".to_string()],
            None,
        );
        state.runs = DungeonRunTracker::new_in_memory(crate::runs::RunHistoryStore::default());
        state.live_level = 8;
        state.live_area_level = 7;
        state.live_zone = "G1_7".to_string();
        state.interactive = true;

        // Pinned HUD
        let hud = render_pinned_hud(&state, 0.93).unwrap();
        assert!(hud.width() >= 400 && hud.height() >= 32);

        // Attach sample Price Check & Waystone so every branch is exercised!
        let clip = "Item Class: Belts\nRarity: Rare\nBramble Bond\nLinen Belt\n--------\nCharm Slots: 1\n--------\nItem Level: 60\n--------\n+80 to Maximum Life\n+35% to Fire Resistance";
        let item = parse_poe2_item(clip, None);
        let mut pc = PriceCheckState::build(
            clip.to_string(),
            item.clone(),
            "Conquerors of Wraeclast".to_string(),
            "exalted".to_string(),
            None,
            &HashMap::new(),
        );
        if let Some(last_f) = pc.stat_filters.last_mut() {
            last_f.enabled = false;
        }
        pc.economy_match = Some(crate::trade::EconomyItem {
            name: "Linen Belt".to_string(),
            category: "Currency".to_string(),
            variant: None,
            primary_value_div: 0.25,
            volume_div: 420.0,
            max_volume_currency: "exalted".to_string(),
            max_volume_rate: 75.0,
            sparkline_change: 14.2,
            sparkline: vec![-4.0, -1.0, 3.0, 7.5, 11.0, 14.2],
        });
        let now_ts = chrono::Utc::now().timestamp();
        let make_sample = |id: &str, price: f64, seller: &str, age: &str, days_ago: i64, ilvl: u32, buyout: bool| {
            crate::trade::TradeListing {
                id: id.to_string(),
                price_amount: price,
                price_currency: "ex".to_string(),
                price_div: price / 300.0,
                seller_ign: seller.to_string(),
                seller_account: format!("{seller}#1234"),
                indexed_ago: age.to_string(),
                indexed_epoch_s: Some(now_ts - days_ago * 86_400),
                online: true,
                afk: false,
                instant_buyout: buyout,
                gold_fee: if buyout { Some(12400) } else { None },
                item_name: "Bramble Bond".to_string(),
                base_type: "Linen Belt".to_string(),
                rarity: "Rare".to_string(),
                item_level: ilvl,
                req_level: Some(46),
                quality: None,
                sockets: None,
                corrupted: false,
                fractured: ilvl >= 64,
                identified: true,
                dps: None,
                pdps: None,
                edps: None,
                armour: None,
                evasion: None,
                energy_shield: None,
                properties: vec![crate::trade::ListingProperty {
                    label: "Belts".to_string(),
                    value: String::new(),
                    value_kind: 0,
                }],
                enchant_mods: Vec::new(),
                rune_mods: Vec::new(),
                implicit_mods: vec![crate::trade::ListingMod {
                    text: "Charm Slots: 1".to_string(),
                    tier: None,
                }],
                fractured_mods: if ilvl >= 64 {
                    vec![crate::trade::ListingMod {
                        text: "+94 to maximum Life".to_string(),
                        tier: Some("P1".to_string()),
                    }]
                } else {
                    Vec::new()
                },
                explicit_mods: vec![
                    crate::trade::ListingMod {
                        text: "+38% to Fire Resistance".to_string(),
                        tier: Some("S2".to_string()),
                    },
                    crate::trade::ListingMod {
                        text: "+24 to Strength".to_string(),
                        tier: Some("S3".to_string()),
                    },
                    crate::trade::ListingMod {
                        text: "+31% to Cold Resistance".to_string(),
                        tier: Some("S3".to_string()),
                    },
                ],
                whisper: Some(format!("@{seller} Hi, I would like to buy your Bramble Bond listed for {price:.0} exalted")),
                icon_url: None,
            }
        };
        let sample_listings = vec![
            make_sample("a", 10.0, "PriceFixer99", "6d", 6, 60, false),
            make_sample("b", 65.0, "VeryLongExileTraderName99", "5d", 5, 62, false),
            make_sample("c", 125.5, "WraeclastShop", "3d", 3, 64, true),
            make_sample("d", 75.0, "CraftMaster", "1d", 1, 66, false),
            make_sample("e", 85.0, "VaalMerchant", "18m", 0, 68, false),
        ];
        let est = crate::trade::compute_price_estimate(&sample_listings, "exalted", 300.0, 25.0);
        pc.trade_result = Some(TradeSearchResult {
            league: "Conquerors of Wraeclast".to_string(),
            total_matches: 42,
            query_id: "demo123".to_string(),
            trade_url: "https://www.pathofexile.com/trade2".to_string(),
            listings: sample_listings.clone(),
            all_result_ids: (0..25).map(|i| format!("id{i}")).collect(),
            fetched_count: 5,
            estimate: est.clone(),
            cached: false,
            elapsed_ms: 215,
            status_note: None,
        });
        state.price_check = Some(pc);
        state.item_info_raw = Some(clip.to_string());
        state.item_info_parsed = Some(item);

        // Seed equipped belt so the Listing Inspector exercises live Green/Red worn gear comparison!
        let mut eq_slots = std::collections::BTreeMap::new();
        eq_slots.insert(
            "Belt".to_string(),
            crate::build_profile::SavedEquippedItem {
                slot: "Belt".to_string(),
                raw_text: "Item Class: Belts\nRarity: Rare\nOld Strap\nLinen Belt\n--------\nCharm Slots: 1\n--------\n+62 to Maximum Life\n+20% to Fire Resistance\n+30 to Strength".to_string(),
                saved_at: "2026-12-21".to_string(),
            },
        );
        state
            .equipped_store
            .characters
            .insert("default".to_string(), eq_slots);

        // Seed Live Market Shop sample results (including a fractured 2H Sword + Unique Belt!)
        let sword_listing = crate::trade::TradeListing {
            id: "sw1".to_string(),
            price_amount: 45.0,
            price_currency: "ex".to_string(),
            price_div: 45.0 / 300.0,
            seller_ign: "ForgeLord".to_string(),
            seller_account: "ForgeMaster#9911".to_string(),
            indexed_ago: "2m".to_string(),
            indexed_epoch_s: Some(now_ts - 120),
            online: true,
            afk: false,
            instant_buyout: true,
            gold_fee: Some(14200),
            item_name: "Grim Edge".to_string(),
            base_type: "Expert Greatsword".to_string(),
            rarity: "Rare".to_string(),
            item_level: 72,
            req_level: Some(58),
            quality: Some(20),
            sockets: Some(2),
            corrupted: false,
            fractured: true,
            identified: true,
            dps: Some(412.5),
            pdps: Some(355.0),
            edps: Some(57.5),
            armour: None,
            evasion: None,
            energy_shield: None,
            properties: vec![
                crate::trade::ListingProperty {
                    label: "Two Hand Sword".to_string(),
                    value: String::new(),
                    value_kind: 0,
                },
                crate::trade::ListingProperty {
                    label: "Physical Damage".to_string(),
                    value: "180-310".to_string(),
                    value_kind: 1,
                },
            ],
            enchant_mods: vec![],
            rune_mods: vec![crate::trade::ListingMod {
                text: "40% increased Physical Damage (2x Iron Rune)".to_string(),
                tier: None,
            }],
            implicit_mods: vec![],
            fractured_mods: vec![crate::trade::ListingMod {
                text: "18% increased Attack Speed".to_string(),
                tier: Some("S1".to_string()),
            }],
            explicit_mods: vec![
                crate::trade::ListingMod {
                    text: "145% increased Physical Damage".to_string(),
                    tier: Some("P2".to_string()),
                },
                crate::trade::ListingMod {
                    text: "+4 to Level of all Melee Skills".to_string(),
                    tier: Some("S1".to_string()),
                },
                crate::trade::ListingMod {
                    text: "+32 to Strength".to_string(),
                    tier: Some("S2".to_string()),
                },
            ],
            whisper: Some("@ForgeLord Hi, I would like to buy your Grim Edge listed for 45 exalted".to_string()),
            icon_url: None,
        };
        let mut market_listings = vec![sword_listing];
        market_listings.extend(sample_listings);
        state.market_query.category = MarketCategory::TwoHandSword;
        state.market_query.max_price = Some((50.0, "exalted".to_string()));
        state.market_query.use_my_level = true;
        state.market_query.stats[0].enabled = true;
        state.market_result = Some(TradeSearchResult {
            league: "Conquerors of Wraeclast".to_string(),
            total_matches: 184,
            query_id: "mkt99".to_string(),
            trade_url: "https://www.pathofexile.com/trade2".to_string(),
            listings: market_listings,
            all_result_ids: (0..20).map(|i| format!("id{i}")).collect(),
            fetched_count: 6,
            estimate: est,
            cached: false,
            elapsed_ms: 192,
            status_note: None,
        });
        state.market_selected_idx = Some(0);

        let preview_dir = std::env::var("EXALTED_UI_DASH_PREVIEW_DIR").ok();
        if let Some(ref d) = preview_dir {
            let _ = std::fs::create_dir_all(d);
        }
        let ws = "Item Class: Waystones\nRarity: Rare\nDeadly Core\nWaystone (Tier 10)\n--------\nWaystone Tier: 10\nMonster Level: 74\nRevives Available: 0\nWaystone Drop Chance: +180%\nPack Size: +24%\n--------\nPlayers have -12% to all Maximum Player Resistances\nMonsters fire 2 additional Projectiles\nArea contains 2 additional Shrines";

        let hud_t = render_pinned_hud(&state, 0.93).unwrap();
        assert!(hud_t.width() >= 400 && hud_t.height() >= 32);
        if let Some(ref d) = preview_dir {
            let mut f = File::create(format!("{d}/hud_bar.png")).unwrap();
            hud_t.write_to_png(&mut f).unwrap();
        }

        // Seed sample stat index + custom stats to test PoE2 Market Search Filters + Results!
        state.stat_index.insert("pseudo:+# total maximum life".into(), "pseudo.pseudo_total_life".into());
        state.stat_index.insert("pseudo:+#% total to fire resistance".into(), "pseudo.pseudo_total_fire_resistance".into());
        state.stat_index.insert("explicit:# to stun threshold".into(), "explicit.stat_915769802".into());
        state.stat_index.insert("explicit:#% increased stun buildup".into(), "explicit.stat_1444556985".into());
        state.market_query.rarity = MarketRarityFilter::Rare;
        state.market_query.min_dps = Some(300.0);
        state.market_query.min_ilvl = Some(55);
        state.market_query.min_sockets = Some(2);
        state.market_query.custom_stats = vec![
            MarketStatEntry {
                trade_stat_id: "pseudo.pseudo_total_life".into(),
                group: "PSEUDO".into(),
                label: "+# total Maximum Life".into(),
                min_value: Some(60.0),
                max_value: None,
                enabled: true,
            },
            MarketStatEntry {
                trade_stat_id: "explicit.stat_915769802".into(),
                group: "EXPLICIT".into(),
                label: "# to Stun Threshold".into(),
                min_value: Some(8.0),
                max_value: None,
                enabled: true,
            },
        ];

        for &(dark, tag) in &[(true, "dark"), (false, "light")] {
            state.widgets.dark_mode = dark;
            state.widgets.xp_pinned = true;
            state.widgets.notepad_pinned = false;
            state.widgets.image_strip_pinned = false;
            let (hw, hh, _) = measure_pinned_hud_dims(&state);
            let mut hud_t = ImageSurface::create(Format::ARgb32, hw, hh).unwrap();
            let hud_hbs = render_pinned_hud_into(&mut hud_t, &state, 0.93).unwrap();
            assert!(hud_t.width() >= 400 && hud_t.height() >= 30);
            // Single-line HUD (Area/XP only) MUST NOT show the HUD chevron menu, and MUST have transparency slider!
            assert!(
                !hud_hbs
                    .iter()
                    .any(|h| matches!(h.action, UiAction::ToggleCollapsePinnedHud)),
                "single-line HUD must not show HUD chevron menu"
            );
            assert!(
                hud_hbs
                    .iter()
                    .any(|h| matches!(h.action, UiAction::HudOpacitySlider { .. })),
                "HUD bar must include transparency slider"
            );
            if let Some(ref d) = preview_dir {
                let mut f = File::create(format!("{d}/{tag}_hud.png")).unwrap();
                hud_t.write_to_png(&mut f).unwrap();
            }
            // Also verify compact floating launcher bar (NO Market button!), collapsed HUD, and slid-up chevron!
            state.widgets.xp_pinned = false;
            state.widgets.floating_bar_hidden = false;
            state.widgets.pinned_hud_collapsed = false;
            let tab_t = render_pinned_hud(&state, 0.93).unwrap();
            assert!(tab_t.width() >= 150 && tab_t.height() >= 30);
            if let Some(ref d) = preview_dir {
                let mut f = File::create(format!("{d}/{tag}_floating_tab.png")).unwrap();
                tab_t.write_to_png(&mut f).unwrap();
            }
            // Slid-up hidden bar -> tiny chevron sticking out!
            state.widgets.floating_bar_hidden = true;
            let chev_t = render_pinned_hud(&state, 0.93).unwrap();
            assert_eq!(chev_t.width(), 58);
            assert_eq!(chev_t.height(), 16);
            if let Some(ref d) = preview_dir {
                let mut f = File::create(format!("{d}/{tag}_floating_chevron.png")).unwrap();
                chev_t.write_to_png(&mut f).unwrap();
            }
            state.widgets.floating_bar_hidden = false;
            // Expanded pinned panel (Notes pinned): HUD chevron MUST appear and collapse Notes down to the single bar!
            state.widgets.xp_pinned = true;
            state.widgets.notepad_pinned = true;
            state.widgets.pinned_hud_collapsed = false;
            let (ew, eh, _) = measure_pinned_hud_dims(&state);
            let mut exp_t = ImageSurface::create(Format::ARgb32, ew, eh).unwrap();
            let exp_hbs = render_pinned_hud_into(&mut exp_t, &state, 0.93).unwrap();
            assert!(exp_hbs
                .iter()
                .any(|h| matches!(h.action, UiAction::ToggleCollapsePinnedHud)));
            state.widgets.pinned_hud_collapsed = true;
            let col_t = render_pinned_hud(&state, 0.93).unwrap();
            assert!(col_t.height() <= 34);
            if let Some(ref d) = preview_dir {
                let mut f = File::create(format!("{d}/{tag}_hud_collapsed.png")).unwrap();
                col_t.write_to_png(&mut f).unwrap();
            }
            state.widgets.pinned_hud_collapsed = false;
            state.widgets.notepad_pinned = false;

            // Preview History views for Price, Info, and Market!
            if dark {
                state.widgets.price_history = vec![
                    ItemHistoryEntry {
                        title: "Apocalypse Jack — Chain Mail".into(),
                        base_type: "Chain Mail".into(),
                        rarity: "Rare".into(),
                        slot: "Body Armour".into(),
                        summary: "Est 12.5 ex · 48 hits".into(),
                        timestamp: "Dec 21 18:32".into(),
                        raw_text: String::new(),
                    },
                    ItemHistoryEntry {
                        title: "Headhunter — Heavy Belt".into(),
                        base_type: "Heavy Belt".into(),
                        rarity: "Unique".into(),
                        slot: "Belt".into(),
                        summary: "Est 45.0 div · 19 hits".into(),
                        timestamp: "Dec 21 18:10".into(),
                        raw_text: String::new(),
                    },
                ];
                state.widgets.info_history = vec![
                    ItemHistoryEntry {
                        title: "Deadly Core — Waystone (Tier 10)".into(),
                        base_type: "Waystone (Tier 10)".into(),
                        rarity: "Rare".into(),
                        slot: "Waystone".into(),
                        summary: "T10 · DEADLY · 2 red flags".into(),
                        timestamp: "Dec 21 18:40".into(),
                        raw_text: ws.to_string(),
                    },
                    ItemHistoryEntry {
                        title: "Grim Edge — Expert Greatsword".into(),
                        base_type: "Expert Greatsword".into(),
                        rarity: "Rare".into(),
                        slot: "Weapon".into(),
                        summary: "Weapon · 412 DPS".into(),
                        timestamp: "Dec 21 18:18".into(),
                        raw_text: String::new(),
                    },
                ];
                state.widgets.market_history = vec![
                    SavedMarketSearch {
                        label: "Two-Hand Sword · Rare · ≤ 25 ex".into(),
                        timestamp: "Dec 21 18:41".into(),
                        category_id: "weapon.twosword".into(),
                        rarity: "rare".into(),
                        max_price: Some(25.0),
                        max_price_currency: "exalted".into(),
                        custom_stats: vec![("pseudo.life".into(), "PSEUDO".into(), "+# Life".into(), Some(60.0), None)],
                        ..Default::default()
                    },
                    SavedMarketSearch {
                        label: "Body Armour · Fire Res + Stun Threshold".into(),
                        timestamp: "Dec 21 18:14".into(),
                        category_id: "armour.chest".into(),
                        rarity: "rare".into(),
                        max_price: Some(15.0),
                        max_price_currency: "exalted".into(),
                        ..Default::default()
                    },
                ];
                let saved_pc = state.price_check.take();
                state.tab = DashboardTab::PriceCheck;
                let (ph_surf, _) = render_interactive_dashboard(&state, 0.93).unwrap();
                state.price_check = saved_pc;

                let saved_info = (state.item_info_raw.take(), state.item_info_parsed.take(), state.waystone_report.take());
                state.tab = DashboardTab::ItemInfo;
                let (ih_surf, _) = render_interactive_dashboard(&state, 0.93).unwrap();
                state.item_info_raw = saved_info.0;
                state.item_info_parsed = saved_info.1;
                state.waystone_report = saved_info.2;

                state.tab = DashboardTab::ItemSearch;
                state.search_subtab = SearchSubTab::History;
                let (mh_surf, _) = render_interactive_dashboard(&state, 0.93).unwrap();
                state.search_subtab = SearchSubTab::Filters;

                if let Some(ref d) = preview_dir {
                    let mut f1 = File::create(format!("{d}/dark_price_history.png")).unwrap();
                    ph_surf.write_to_png(&mut f1).unwrap();
                    let mut f2 = File::create(format!("{d}/dark_info_history.png")).unwrap();
                    ih_surf.write_to_png(&mut f2).unwrap();
                    let mut f3 = File::create(format!("{d}/dark_market_history.png")).unwrap();
                    mh_surf.write_to_png(&mut f3).unwrap();
                }
            }

            for &(tab, _) in DashboardTab::ALL {
                state.tab = tab;
                let (surf, hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
                assert_eq!(surf.width(), 760);
                assert_eq!(surf.height(), 560);
                assert!(!hbs.is_empty());
                if let Some(ref d) = preview_dir {
                    if tab == DashboardTab::PriceCheck {
                        let mut f = File::create(format!("{d}/{tag}_price.png")).unwrap();
                        surf.write_to_png(&mut f).unwrap();
                    } else if tab == DashboardTab::ItemSearch {
                        assert!(
                            hbs.iter().any(|h| matches!(h.action, UiAction::ToggleMarketAdvanced)),
                            "Market view must expose Advanced Filters toggle"
                        );
                        assert!(
                            hbs.iter().any(|h| matches!(h.action, UiAction::CycleMarketRarity)),
                            "Minimal Market Search must expose compact Rarity option"
                        );
                        assert!(
                            !hbs.iter().any(|h| matches!(
                                h.action,
                                UiAction::RunMarketHistoryItem(_)
                                    | UiAction::RunSavedMarketSearch(_)
                            )),
                            "Search tab must NOT show Saved or Recent Searches (History tab only!)"
                        );
                        let mut f = File::create(format!("{d}/{tag}_search_filters.png")).unwrap();
                        surf.write_to_png(&mut f).unwrap();
                        let saved_mq = state.market_query.clone();
                        state.market_query.reset_filters();
                        let (clean_m, _) = render_interactive_dashboard(&state, 0.93).unwrap();
                        let mut fc =
                            File::create(format!("{d}/{tag}_market_home_clean.png")).unwrap();
                        clean_m.write_to_png(&mut fc).unwrap();
                        state.market_query = saved_mq;
                        state.market_advanced_open = true;
                        let (adv_surf, _) = render_interactive_dashboard(&state, 0.93).unwrap();
                        let mut fa = File::create(format!("{d}/{tag}_search_advanced.png")).unwrap();
                        adv_surf.write_to_png(&mut fa).unwrap();
                        state.market_advanced_open = false;
                    } else if tab == DashboardTab::XpAndTimer {
                        let mut f = File::create(format!("{d}/{tag}_xp.png")).unwrap();
                        surf.write_to_png(&mut f).unwrap();
                    } else if tab == DashboardTab::CampaignNotes {
                        let mut f = File::create(format!("{d}/{tag}_campaign_rewards.png")).unwrap();
                        surf.write_to_png(&mut f).unwrap();
                    } else if tab == DashboardTab::Settings {
                        assert!(hbs.iter().any(|h| matches!(h.action, UiAction::MinimizeToTray)));
                        assert!(hbs
                            .iter()
                            .any(|h| matches!(h.action, UiAction::SetMinimizeToTray(true))));
                        let mut f = File::create(format!("{d}/{tag}_settings.png")).unwrap();
                        surf.write_to_png(&mut f).unwrap();
                    }
                }
            }

            state.tab = DashboardTab::ItemSearch;
            state.search_subtab = SearchSubTab::Results;
            if std::env::var("EXALTED_UI_LOAD_REAL_ICONS").ok().as_deref() == Some("1") {
                let belt_key = base_icon_cache_key("Linen Belt");
                let sword_key = base_icon_cache_key("Expert Greatsword");
                let icon_sources: &[(&str, &[&str])] = &[
                    (belt_key.as_str(), &["Linen Belt inventory icon.png"]),
                    (sword_key.as_str(), &["Iron Greatsword inventory icon.png"]),
                    (
                        "wiki_ingenuity",
                        &["Ingenuity inventory icon.png", "Utility Belt inventory icon.png"],
                    ),
                    (
                        "wiki_coming_calamity",
                        &[
                            "The Coming Calamity inventory icon.png",
                            "Heroic Armour inventory icon.png",
                        ],
                    ),
                    (
                        "wiki_candlemaker",
                        &[
                            "Candlemaker inventory icon.png",
                            "Sombre Gloves inventory icon.png",
                        ],
                    ),
                    ("wiki_sacrificial", &["Sacrificial Heart inventory icon.png"]),
                    (
                        "wiki_hotg",
                        &[
                            "Hammer of the Gods skill icon.png",
                            "Uncut Skill Gem inventory icon.png",
                        ],
                    ),
                    (
                        "wiki_decompose",
                        &["Decompose skill icon.png", "Corpsewade inventory icon.png"],
                    ),
                    (
                        "wiki_venom",
                        &[
                            "Venom Draught of Clarity inventory icon.png",
                            "Venom Draught inventory icon.png",
                        ],
                    ),
                ];
                for &(cache_key, candidates) in icon_sources {
                    if state.icon_surfaces.contains_key(cache_key) {
                        continue;
                    }
                    for &fname in candidates {
                        if let Some(url) = crate::wiki_db::poe2wiki_static_icon_url(fname) {
                            if let Some(bytes) = fetch_and_cache_item_icon(cache_key, &url) {
                                if let Ok(surf) =
                                    ImageSurface::create_from_png(&mut Cursor::new(bytes))
                                {
                                    state.insert_icon_surface(cache_key.to_string(), surf);
                                    break;
                                }
                            }
                        }
                    }
                }
                if let Some(ref d) = preview_dir {
                    state.tab = DashboardTab::PriceCheck;
                    let (pc_real, _) = render_interactive_dashboard(&state, 0.93).unwrap();
                    let mut fp = File::create(format!("{d}/{tag}_price.png")).unwrap();
                    pc_real.write_to_png(&mut fp).unwrap();
                    state.tab = DashboardTab::ItemSearch;
                    state.search_subtab = SearchSubTab::Results;
                }
            }
            let (res_surf, _) = render_interactive_dashboard(&state, 0.93).unwrap();
            if let Some(ref d) = preview_dir {
                let prev_tab = state.tab;
                let prev_sub = state.guide_subtab;
                state.tab = DashboardTab::CampaignNotes;
                state.guide_subtab = GuideSubTab::MyNotes;
                state.text_focus = TextFocus::Notepad;
                let sample_note = &state.widgets.notepad_text;
                let mid_s = sample_note.find('\n').map(|i| i + 1).unwrap_or(0);
                let mid_e = (mid_s + 60).min(sample_note.len());
                state.note_editor.anchor =
                    Some(NoteEditorState::snap_boundary(sample_note, mid_s));
                state.note_editor.cursor = NoteEditorState::snap_boundary(sample_note, mid_e);
                state.cursor_visible = true;
                let (s_n_both, _) = render_interactive_dashboard(&state, 0.93).unwrap();
                let mut fn_ed = File::create(format!("{d}/{tag}_notes_editing.png")).unwrap();
                s_n_both.write_to_png(&mut fn_ed).unwrap();
                state.note_editor.clear_selection();
                state.text_focus = TextFocus::None;
                state.tab = prev_tab;
                state.guide_subtab = prev_sub;
            }

            // Render Augment & Quality Simulator previews on Body Armour (default hidden slots -> picker -> 3 slots!)
            if dark {
                let armour_clip = "Item Class: Body Armours\nRarity: Rare\nApocalypse Jack\nChain Mail\n--------\nArmour: 29\nEvasion Rating: 18\n--------\nItem Level: 4\n--------\n+11 to maximum Life\n15% increased Armour and Evasion\n+8 to Stun Threshold\n+10% to Fire Resistance\n+9% to Cold Resistance";
                let armour_item = parse_poe2_item(armour_clip, None);
                let mut armour_pc = PriceCheckState::build(
                    armour_clip.to_string(),
                    armour_item.clone(),
                    "Conquerors of Wraeclast".to_string(),
                    "exalted".to_string(),
                    None,
                    &HashMap::new(),
                );
                armour_pc.trade_result = state.price_check.as_ref().and_then(|p| p.trade_result.clone());
                let saved_pc = state.price_check.replace(armour_pc);
                state.tab = DashboardTab::PriceCheck;

                // 1) Default state: slots hidden + `+ Add Slots` + uncropped right-side item image box
                let (s_def, hbs_def) = render_interactive_dashboard(&state, 0.93).unwrap();
                assert!(hbs_def.iter().any(|h| matches!(h.action, UiAction::OpenSlotPicker)));
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/dark_sim_default.png")).unwrap();
                    s_def.write_to_png(&mut f).unwrap();
                }

                // 2) Choosing slot count (`1 Slot`, `2 Slots`, `3 Slots`, `×`)
                state.price_check.as_mut().unwrap().editor.open_slot_picker();
                let (s_pick, hbs_pick) = render_interactive_dashboard(&state, 0.93).unwrap();
                assert!(hbs_pick.iter().any(|h| matches!(h.action, UiAction::SetSlotCount(3))));
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/dark_sim_picker.png")).unwrap();
                    s_pick.write_to_png(&mut f).unwrap();
                }

                // 3) 3 Slots added + Q20% + Iron Rune + Desert Rune + Searchable Slot Augment Dropdown!
                {
                    let ed = &mut state.price_check.as_mut().unwrap().editor;
                    ed.set_slot_count(3);
                    ed.toggle_q20();
                    ed.set_socket(0, AugmentKind::IronRune);
                    ed.set_socket(1, AugmentKind::DesertRune);
                }
                let (s_slots, hbs_slots) = render_interactive_dashboard(&state, 0.93).unwrap();
                assert!(hbs_slots
                    .iter()
                    .any(|h| matches!(h.action, UiAction::OpenSlotAugmentPicker(2))));
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/dark_sim_slots.png")).unwrap();
                    s_slots.write_to_png(&mut f).unwrap();
                }

                // 3b) Open searchable Augment Slot Dropdown on S1 (unfiltered + live filter by stat!)
                state.slot_picker_idx = Some(0);
                state.slot_picker_query.clear();
                state.text_focus = TextFocus::SlotAugmentSearch;
                let (s_drop, hbs_drop) = render_interactive_dashboard(&state, 0.93).unwrap();
                assert!(hbs_drop.iter().any(|h| matches!(
                    h.action,
                    UiAction::SelectSlotAugment {
                        slot_idx: 0,
                        aug: AugmentKind::DesertRune
                    }
                )));
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/dark_price_slot_dropdown.png")).unwrap();
                    s_drop.write_to_png(&mut f).unwrap();
                }
                state.slot_picker_query = "stun".to_string();
                let (_, hbs_drop_filt) = render_interactive_dashboard(&state, 0.93).unwrap();
                assert!(hbs_drop_filt.iter().any(|h| matches!(
                    h.action,
                    UiAction::SelectSlotAugment {
                        slot_idx: 0,
                        aug: AugmentKind::StoneRune
                    }
                )));
                state.slot_picker_idx = None;
                state.slot_picker_query.clear();
                state.text_focus = TextFocus::None;
                state.price_check = saved_pc;

                // 4) Merged Campaign & Notes -> My Notes (Read-Only & Editing) + Resized 960x680 verification!
                state.tab = DashboardTab::CampaignNotes;
                state.guide_subtab = GuideSubTab::MyNotes;
                state.text_focus = TextFocus::None;
                let (s_n_ro, hbs_n_ro) = render_interactive_dashboard(&state, 0.93).unwrap();
                assert!(hbs_n_ro
                    .iter()
                    .any(|h| matches!(h.action, UiAction::ToggleEditNotepad)));
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/dark_notes_readonly.png")).unwrap();
                    s_n_ro.write_to_png(&mut f).unwrap();
                }
                state.text_focus = TextFocus::Notepad;
                // Demonstrate real multi-line selection highlight + blinking vertical caret!
                let sample_note = &state.widgets.notepad_text;
                let mid_s = sample_note.find('\n').map(|i| i + 1).unwrap_or(0);
                let mid_e = (mid_s + 60).min(sample_note.len());
                state.note_editor.anchor = Some(NoteEditorState::snap_boundary(sample_note, mid_s));
                state.note_editor.cursor = NoteEditorState::snap_boundary(sample_note, mid_e);
                state.cursor_visible = true;
                let (s_n_ed, _) = render_interactive_dashboard(&state, 0.93).unwrap();
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/dark_notes_editing.png")).unwrap();
                    s_n_ed.write_to_png(&mut f).unwrap();
                }
                state.note_editor.clear_selection();
                state.text_focus = TextFocus::None;

                // Resized 960x680 dashboard surface
                state.tab = DashboardTab::PriceCheck;
                let mut wide_surf = ImageSurface::create(Format::ARgb32, 960, 680).unwrap();
                let wide_hbs = render_interactive_dashboard_into(&mut wide_surf, &state, 0.93).unwrap();
                assert!(!wide_hbs.is_empty());
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/dark_resized_wide.png")).unwrap();
                    wide_surf.write_to_png(&mut f).unwrap();
                }

                // 5) Merged Campaign & Notes -> Campaign Rewards + Pinned XP/Timer/Rewards HUD!
                state.tab = DashboardTab::CampaignNotes;
                state.guide_subtab = GuideSubTab::CampaignRewards;
                state.widgets.sheet_act_filter = 0;
                let (s_sh_all, hbs_sh) = render_interactive_dashboard(&state, 0.93).unwrap();
                assert!(hbs_sh.iter().any(|h| matches!(h.action, UiAction::SetSheetActFilter(4))));
                assert!(hbs_sh.iter().any(|h| matches!(h.action, UiAction::SetGuideSubTab(GuideSubTab::MyNotes))));
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/dark_sheets_all.png")).unwrap();
                    s_sh_all.write_to_png(&mut f).unwrap();
                }
                state.widgets.sheet_act_filter = 4;
                let (s_sh_a4, _) = render_interactive_dashboard(&state, 0.93).unwrap();
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/dark_sheets_act4.png")).unwrap();
                    s_sh_a4.write_to_png(&mut f).unwrap();
                }

                // Pinned HUD with XP + Timer + Act 4 Rewards pinned simultaneously!
                state.widgets.xp_pinned = true;
                state.widgets.stopwatch_pinned = true;
                state.widgets.image_strip_pinned = true;
                assert!(state.has_any_pinned_hud());
                let hud_combo = render_pinned_hud(&state, 0.93).unwrap();
                assert!(hud_combo.height() > 140 && hud_combo.width() >= 660);
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/dark_hud_xp_timer_sheet.png")).unwrap();
                    hud_combo.write_to_png(&mut f).unwrap();
                }
                state.widgets.sheet_act_filter = 0;
                state.widgets.stopwatch_pinned = false;
                state.widgets.image_strip_pinned = false;

                // 6) Settings -> General (custom keyboard shortcuts) & About & Updates
                state.tab = DashboardTab::Settings;
                state.settings_subtab = SettingsSubTab::General;
                let (_, hbs_gen) = render_interactive_dashboard(&state, 0.93).unwrap();
                assert!(hbs_gen.iter().any(|h| matches!(h.action, UiAction::ResetHotkeys)));
                for act in HotkeyAction::ALL {
                    assert!(
                        hbs_gen
                            .iter()
                            .any(|h| matches!(h.action, UiAction::StartRecordHotkey(a) if a == act)),
                        "missing hotkey button for {act:?}"
                    );
                }
                state.settings_subtab = SettingsSubTab::About;
                state.update_status = UpdateCheckStatus::Idle;
                let (s_ab_idle, hbs_ab) = render_interactive_dashboard(&state, 0.93).unwrap();
                assert!(hbs_ab.iter().any(|h| matches!(h.action, UiAction::CheckForUpdates)));
                assert!(hbs_ab.iter().any(|h| matches!(h.action, UiAction::InstallUpdate)));
                assert!(hbs_ab.iter().any(|h| matches!(h.action, UiAction::ToggleAutoUpdate)));
                assert!(hbs_ab.iter().any(|h| matches!(h.action, UiAction::ExitApp)));
                assert!(hbs_ab.iter().any(|h| matches!(h.action, UiAction::CloseInteractive)));
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/dark_settings_about.png")).unwrap();
                    s_ab_idle.write_to_png(&mut f).unwrap();
                }
                // Background-staged update ready -> refresh icon in main bar + hover tooltip + HUD bar!
                state.update_status = UpdateCheckStatus::ReadyToRestart(StagedUpdate {
                    version: "0.0.5".to_string(),
                    tag_name: "v0.0.5".to_string(),
                    installer_path: None,
                    is_setup_installer: false,
                });
                let (_, hbs_rdy) = render_interactive_dashboard(&state, 0.93).unwrap();
                let ref_hb = hbs_rdy
                    .iter()
                    .find(|h| matches!(h.action, UiAction::RestartToApplyUpdate))
                    .expect("missing main-bar refresh button when update is staged");
                state.hover_pos = Some((ref_hb.x + ref_hb.w / 2.0, ref_hb.y + ref_hb.h / 2.0));
                let (s_rdy_dark, _) = render_interactive_dashboard(&state, 0.93).unwrap();
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/dark_update_ready_hover.png")).unwrap();
                    s_rdy_dark.write_to_png(&mut f).unwrap();
                }
                state.widgets.dark_mode = false;
                let (s_rdy_light, _) = render_interactive_dashboard(&state, 0.93).unwrap();
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/light_update_ready_hover.png")).unwrap();
                    s_rdy_light.write_to_png(&mut f).unwrap();
                }
                state.widgets.dark_mode = true;
                state.hover_pos = None;
                let hud_rdy = render_pinned_hud(&state, 0.93).unwrap();
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/dark_hud_update_ready.png")).unwrap();
                    hud_rdy.write_to_png(&mut f).unwrap();
                }
                state.update_status = UpdateCheckStatus::UpdateAvailable(UpdateReleaseInfo {
                    version: "0.2.0".to_string(),
                    tag_name: "v0.2.0".to_string(),
                    release_name: "Exalted-UI v0.2.0".to_string(),
                    html_url: GITHUB_RELEASES_URL.to_string(),
                    notes_summary: "Faster price checks, Campaign Rewards & draggable HUD bar".to_string(),
                    asset_url: Some("https://github.com/canarybuilds/Exalted-UI/releases/download/v0.2.0/exalted-ui-linux-x86_64.tar.gz".to_string()),
                    asset_name: Some("exalted-ui-linux-x86_64.tar.gz".to_string()),
                    asset_sha256_url: Some("https://github.com/canarybuilds/Exalted-UI/releases/download/v0.2.0/exalted-ui-linux-x86_64.tar.gz.sha256".to_string()),
                    is_newer: true,
                });
                let (s_ab_upd, _) = render_interactive_dashboard(&state, 0.93).unwrap();
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/dark_settings_about_update.png")).unwrap();
                    s_ab_upd.write_to_png(&mut f).unwrap();
                }
                state.settings_subtab = SettingsSubTab::General;
                state.update_status = UpdateCheckStatus::Idle;
            }
            if !dark {
                state.tab = DashboardTab::CampaignNotes;
                state.guide_subtab = GuideSubTab::CampaignRewards;
                state.widgets.sheet_act_filter = 0;
                let (s_lsh, _) = render_interactive_dashboard(&state, 0.93).unwrap();
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/light_sheets_all.png")).unwrap();
                    s_lsh.write_to_png(&mut f).unwrap();
                }
                state.tab = DashboardTab::Settings;
                state.settings_subtab = SettingsSubTab::About;
                let (s_lab, _) = render_interactive_dashboard(&state, 0.93).unwrap();
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/light_settings_about.png")).unwrap();
                    s_lab.write_to_png(&mut f).unwrap();
                }
                state.settings_subtab = SettingsSubTab::General;
            }
            assert_eq!(res_surf.width(), 760);
            if let Some(ref d) = preview_dir {
                let mut f = File::create(format!("{d}/{tag}_search_results.png")).unwrap();
                res_surf.write_to_png(&mut f).unwrap();
            }
            state.search_subtab = SearchSubTab::Filters;
            state.category_picker_open = true;
            let (cat_surf, _) = render_interactive_dashboard(&state, 0.93).unwrap();
            assert_eq!(cat_surf.width(), 760);
            state.category_picker_open = false;

            state.tab = DashboardTab::PriceCheck;
            state.price_selected_listing = Some(2);
            let (insp_surf, insp_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
            assert_eq!(insp_surf.width(), 760);
            assert!(insp_hbs.len() >= 10);
            if let Some(ref d) = preview_dir {
                let mut f = File::create(format!("{d}/{tag}_price_inspector.png")).unwrap();
                insp_surf.write_to_png(&mut f).unwrap();
            }
            state.price_selected_listing = None;

            // Exercise Price Check `+ Add` Custom Stat Picker + Custom Stat Row in Trade2 Query!
            if dark {
                state.tab = DashboardTab::PriceCheck;
                state.price_stat_picker_open = true;
                state.price_stat_query = "stun".to_string();
                if let Some(ref mut pc_mut) = state.price_check {
                    pc_mut.add_custom_stat(
                        "explicit.stat_915769802".into(),
                        "EXPLICIT",
                        "# to Stun Threshold".into(),
                    );
                    let qj = crate::trade::build_trade2_query_json(pc_mut);
                    let qstr = qj.to_string();
                    assert!(qstr.contains("explicit.stat_915769802"));
                }
                let (add_surf, add_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
                assert!(add_hbs
                    .iter()
                    .any(|h| matches!(h.action, UiAction::AddCustomPriceStat { .. })));
                assert!(add_hbs
                    .iter()
                    .any(|h| matches!(h.action, UiAction::RemovePriceStatFilter(0))));
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/dark_price_add_stat.png")).unwrap();
                    add_surf.write_to_png(&mut f).unwrap();
                }
                if let Some(ref mut pc_mut) = state.price_check {
                    pc_mut.remove_stat_filter(0);
                }
                state.price_stat_picker_open = false;
                state.price_stat_query.clear();
            }

            // Exercise Info Database Search Home + Results (Boss Drop, Mob Drop, Quest Reward!)
            state.tab = DashboardTab::ItemInfo;
            state.info_subtab = InfoSubTab::Search;
            state.widgets.info_db_history = vec![
                InfoDbHistoryEntry {
                    query: "Ingenuity".into(),
                    filter_id: "unique".into(),
                    label: "Ingenuity (Unique)".into(),
                    summary: "MOB / BOSS · The King in the Mists at the Crux of Nothingness".into(),
                    timestamp: "Dec 21 19:50".into(),
                },
                InfoDbHistoryEntry {
                    query: "Sacrificial Heart".into(),
                    filter_id: "quest".into(),
                    label: "Sacrificial Heart (Quest)".into(),
                    summary: "MOB / BOSS · Vaal Goliaths in Utzaal and Aggorat".into(),
                    timestamp: "Dec 21 19:42".into(),
                },
            ];
            let (idb_home, idb_home_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
            assert!(idb_home_hbs
                .iter()
                .any(|h| matches!(h.action, UiAction::SetInfoDbFilter(InfoDbFilter::BossOrMob))));
            assert!(idb_home_hbs
                .iter()
                .any(|h| matches!(h.action, UiAction::RunInfoDbHistoryItem(0))));
            if let Some(ref d) = preview_dir {
                let mut f = File::create(format!("{d}/{tag}_info_db_search.png")).unwrap();
                idb_home.write_to_png(&mut f).unwrap();
            }

            state.info_db_query = "herald".into();
            state.info_db_result = Some(WikiDbSearchResult {
                query: "herald".into(),
                filter: InfoDbFilter::All,
                elapsed_ms: 142,
                from_cache: false,
                entries: vec![
                    WikiDbEntry {
                        page_name: "The Coming Calamity".into(),
                        name: "The Coming Calamity".into(),
                        item_class: "Body Armour".into(),
                        rarity: "Unique".into(),
                        base_item: Some("Heroic Armour".into()),
                        required_level: Some(52),
                        drop_level: Some(52),
                        source_category: SourceCategory::GlobalDrop,
                        source_short: "World drop (Area Lv 52+)".into(),
                        where_to_find: vec![
                            "World drop from monsters, chests, and bosses (Area Lv 52+).".into(),
                            "Can also be chanced on a Heroic Armour base.".into(),
                        ],
                        equipment_props: vec![
                            "Armour 257".into(),
                            "Evasion 234".into(),
                            "Move -4%".into(),
                        ],
                        granted_skills: vec![
                            crate::wiki_db::GrantedSkillInfo {
                                header: "Grants Skill: Level (14-20) Herald of Ash".into(),
                                description: None,
                            },
                            crate::wiki_db::GrantedSkillInfo {
                                header: "Grants Skill: Level (14-20) Herald of Ice".into(),
                                description: None,
                            },
                            crate::wiki_db::GrantedSkillInfo {
                                header: "Grants Skill: Level (14-20) Herald of Thunder".into(),
                                description: None,
                            },
                        ],
                        stat_lines: vec![
                            "+(30-40)% to all Elemental Resistances".into(),
                            "Herald Skills deal (50-100)% increased Damage".into(),
                            "Enemies in your Presence have no Elemental Resistances".into(),
                        ],
                        help_text: None,
                        icon_url: None,
                        icon_cache_key: Some("wiki_coming_calamity".into()),
                        wiki_url: "https://www.poe2wiki.net/wiki/The_Coming_Calamity".into(),
                        poe2db_url: "https://poe2db.tw/us/The_Coming_Calamity".into(),
                        extra_notes: None,
                        skill_details: None,
                        match_reason: Some("Grants Skill: Level (14-20) Herald of Ash".into()),
                    },
                    WikiDbEntry {
                        page_name: "Candlemaker".into(),
                        name: "Candlemaker".into(),
                        item_class: "Gloves".into(),
                        rarity: "Unique".into(),
                        base_item: Some("Sombre Gloves".into()),
                        required_level: Some(12),
                        drop_level: Some(12),
                        source_category: SourceCategory::GlobalDrop,
                        source_short: "World drop (Area Lv 12+)".into(),
                        where_to_find: vec!["World drop (Area Lv 12+).".into()],
                        equipment_props: vec!["ES (22-27)".into()],
                        granted_skills: vec![crate::wiki_db::GrantedSkillInfo {
                            header: "Grants Skill: Level (1-20) Candlemaker's Incinerate".into(),
                            description: Some(
                                "Conjure a torrent of Fire from your hand, Igniting enemies in front of you."
                                    .into(),
                            ),
                        }],
                        stat_lines: vec![
                            "(50-80)% increased Energy Shield".into(),
                            "(20-40)% increased Fire Damage".into(),
                            "Flammability Magnitude is doubled".into(),
                        ],
                        help_text: None,
                        icon_url: None,
                        icon_cache_key: Some("wiki_candlemaker".into()),
                        wiki_url: "https://www.poe2wiki.net/wiki/Candlemaker".into(),
                        poe2db_url: "https://poe2db.tw/us/Candlemaker".into(),
                        extra_notes: None,
                        skill_details: None,
                        match_reason: Some("Grants Skill: Level (1-20) Candlemaker's Incinerate".into()),
                    },
                    WikiDbEntry {
                        page_name: "Ingenuity".into(),
                        name: "Ingenuity".into(),
                        item_class: "Belt".into(),
                        rarity: "Unique".into(),
                        base_item: Some("Utility Belt".into()),
                        required_level: Some(64),
                        drop_level: Some(75),
                        source_category: SourceCategory::MobOrBoss,
                        source_short: "The King in the Mists at the Crux of Nothingness".into(),
                        where_to_find: vec![
                            "Drops from The King in the Mists at the Crux of Nothingness.".into(),
                            "Minimum drop area level: 75".into(),
                        ],
                        equipment_props: Vec::new(),
                        granted_skills: Vec::new(),
                        stat_lines: vec![
                            "(40-80)% increased bonuses gained from Equipped Rings".into(),
                            "+(1-2) Charm Slots".into(),
                        ],
                        help_text: None,
                        icon_url: None,
                        icon_cache_key: Some("wiki_ingenuity".into()),
                        wiki_url: "https://www.poe2wiki.net/wiki/Ingenuity".into(),
                        poe2db_url: "https://poe2db.tw/us/Ingenuity".into(),
                        extra_notes: None,
                        skill_details: None,
                        match_reason: Some("(40-80)% increased bonuses gained from Equipped Rings".into()),
                    },
                    WikiDbEntry {
                        page_name: "Hammer of the Gods".into(),
                        name: "Hammer of the Gods".into(),
                        item_class: "Skill Gem".into(),
                        rarity: "Gem".into(),
                        base_item: None,
                        required_level: Some(52),
                        drop_level: None,
                        source_category: SourceCategory::Gemcutting,
                        source_short: "Uncut Skill Gem Lv 13+ (Char Lv 52+)".into(),
                        where_to_find: vec![
                            "Cut from: Uncut Skill Gem Level 13+ (Min Character Level 52 · scales up to Gem Lv 20).".into(),
                            "Uncut Skill Gems drop anywhere from monsters, bosses, and campaign quests at matching area levels.".into(),
                        ],
                        equipment_props: Vec::new(),
                        granted_skills: Vec::new(),
                        stat_lines: vec![
                            "Attack Damage: 580% of base".into(),
                            "Requires Maximum Glory (built via Heavy Stuns)".into(),
                        ],
                        help_text: None,
                        icon_url: None,
                        icon_cache_key: Some("wiki_hotg".into()),
                        wiki_url: "https://www.poe2wiki.net/wiki/Hammer_of_the_Gods".into(),
                        poe2db_url: "https://poe2db.tw/us/Hammer_of_the_Gods".into(),
                        extra_notes: None,
                        skill_details: Some(crate::wiki_db::GemSkillDetails {
                            kind_label: "Skill Gem".into(),
                            uncut_gem_requirement: Some("Uncut Skill Gem — Level 13+".into()),
                            gem_tier: Some(13),
                            min_char_level: Some(52),
                            primary_attribute: Some("Strength".into()),
                            spirit_reservation: None,
                            cost_multiplier: None,
                            cast_time: Some("1.0s".into()),
                            max_level: Some(20),
                            weapon_restriction: Some("One Hand Mace, Two Hand Mace".into()),
                            tags: vec![
                                "Attack".into(),
                                "AoE".into(),
                                "Melee".into(),
                                "Slam".into(),
                                "Duration".into(),
                            ],
                            description: Some(
                                "Manifest a massive hammer that slams the ground after a short delay, dealing immense weapon damage."
                                    .into(),
                            ),
                            skill_id: Some("HammerOfTheGodsPlayer".into()),
                            granted_by: Vec::new(),
                        }),
                        match_reason: Some("Requires Maximum Glory (built via Heavy Stuns)".into()),
                    },
                    WikiDbEntry {
                        page_name: "Decompose".into(),
                        name: "Decompose".into(),
                        item_class: "Granted Skill".into(),
                        rarity: "Gem".into(),
                        base_item: None,
                        required_level: None,
                        drop_level: None,
                        source_category: SourceCategory::GrantedSkill,
                        source_short: "Unique Boots: Corpsewade".into(),
                        where_to_find: vec![
                            "Not a cuttable gem — granted directly by:".into(),
                            "Base Wand: Acrid Wand".into(),
                            "Unique Boots: Corpsewade".into(),
                            "Unique Wand: Cursecarver".into(),
                        ],
                        equipment_props: Vec::new(),
                        granted_skills: Vec::new(),
                        stat_lines: vec![
                            "Consumes a Corpse to create a flammable Poison gas cloud".into(),
                            "Burning effects or Detonator skills explode the cloud".into(),
                        ],
                        help_text: None,
                        icon_url: None,
                        icon_cache_key: Some("wiki_decompose".into()),
                        wiki_url: "https://www.poe2wiki.net/wiki/Decompose".into(),
                        poe2db_url: "https://poe2db.tw/us/Decompose".into(),
                        extra_notes: None,
                        skill_details: Some(crate::wiki_db::GemSkillDetails {
                            kind_label: "Granted Skill".into(),
                            uncut_gem_requirement: None,
                            gem_tier: None,
                            min_char_level: None,
                            primary_attribute: None,
                            spirit_reservation: None,
                            cost_multiplier: None,
                            cast_time: Some("0.8s".into()),
                            max_level: Some(20),
                            weapon_restriction: None,
                            tags: vec!["Spell".into(), "AoE".into(), "Chaos".into(), "Poison".into()],
                            description: Some(
                                "Consume a Corpse to create a cloud of flammable Poisonous gas."
                                    .into(),
                            ),
                            skill_id: Some("CorpseCloudPlayer".into()),
                            granted_by: vec![
                                "Base Wand: Acrid Wand".into(),
                                "Unique Boots: Corpsewade".into(),
                                "Unique Wand: Cursecarver".into(),
                            ],
                        }),
                        match_reason: None,
                    },
                ],
            });
            state.info_subtab = InfoSubTab::History;
            let (idb_hist, idb_hist_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
            assert!(idb_hist_hbs
                .iter()
                .any(|h| matches!(h.action, UiAction::RunInfoDbHistoryItem(0))));
            if let Some(ref d) = preview_dir {
                let mut f = File::create(format!("{d}/{tag}_info_db_history.png")).unwrap();
                idb_hist.write_to_png(&mut f).unwrap();
            }
            state.info_subtab = InfoSubTab::Results;
            state.info_db_selected_idx = Some(0);
            let (idb_res, idb_res_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
            assert!(idb_res_hbs
                .iter()
                .any(|h| matches!(h.action, UiAction::SelectInfoDbEntry(1))));
            assert!(idb_res_hbs
                .iter()
                .any(|h| matches!(h.action, UiAction::SetInfoSubTab(InfoSubTab::History))));
            if let Some(ref d) = preview_dir {
                let mut f = File::create(format!("{d}/{tag}_info_db_results.png")).unwrap();
                idb_res.write_to_png(&mut f).unwrap();
            }
            state.info_db_selected_idx = Some(1);
            let (idb_boss, idb_boss_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
            assert!(idb_boss_hbs
                .iter()
                .any(|h| matches!(h.action, UiAction::ShopCatalogItemLive(_))));
            if let Some(ref d) = preview_dir {
                let mut f = File::create(format!("{d}/{tag}_info_db_boss.png")).unwrap();
                idb_boss.write_to_png(&mut f).unwrap();
            }
            state.info_db_selected_idx = Some(2);
            let (idb_ing, _) = render_interactive_dashboard(&state, 0.93).unwrap();
            if let Some(ref d) = preview_dir {
                let mut f = File::create(format!("{d}/{tag}_info_db_ingenuity.png")).unwrap();
                idb_ing.write_to_png(&mut f).unwrap();
            }
            state.info_db_selected_idx = Some(3);
            let (idb_gem, _) = render_interactive_dashboard(&state, 0.93).unwrap();
            if let Some(ref d) = preview_dir {
                let mut f = File::create(format!("{d}/{tag}_info_db_gem.png")).unwrap();
                idb_gem.write_to_png(&mut f).unwrap();
            }
            state.info_db_selected_idx = Some(4);
            let (idb_skill, _) = render_interactive_dashboard(&state, 0.93).unwrap();
            if let Some(ref d) = preview_dir {
                let mut f = File::create(format!("{d}/{tag}_info_db_skill.png")).unwrap();
                idb_skill.write_to_png(&mut f).unwrap();
            }
            state.info_db_result = None;
            state.info_db_selected_idx = None;
            state.info_db_query.clear();
            state.widgets.info_db_history.clear();

            state.waystone_report = Some(analyze_waystone(ws, &state.widgets.waystone_rules));
            state.info_subtab = InfoSubTab::Inspect;
            state.tab = DashboardTab::ItemInfo;
            let (ws_surf, _) = render_interactive_dashboard(&state, 0.93).unwrap();
            assert_eq!(ws_surf.width(), 760);
            if let Some(ref d) = preview_dir {
                let mut f = File::create(format!("{d}/{tag}_waystone.png")).unwrap();
                ws_surf.write_to_png(&mut f).unwrap();
            }
            state.waystone_report = None;
            state.info_subtab = InfoSubTab::Search;

            // Exercise rebuilt `Runs` Dungeon Tracker (Live Run, Rankings Leaderboard, Completed History!)
            state.live_level = 78;
            state.live_area_level = 79;
            state.widgets.xp_manual_level = Some(78);
            state.runs = DungeonRunTracker::new_in_memory(crate::runs::RunHistoryStore {
                auto_detect: true,
                auto_log_price_checks: true,
                completed: vec![
                    CompletedDungeonRun {
                        id: 1,
                        zone_code: "MapSavannah".into(),
                        zone_name: "Savannah".into(),
                        area_level: 79,
                        player_level: 78,
                        category: DungeonCategory::EndgameMap,
                        started_at: "Dec 21 19:10".into(),
                        ended_at: "Dec 21 19:14".into(),
                        active_secs: 214.0,
                        town_secs: 28.0,
                        portals_used: 1,
                        deaths: 0,
                        level_ups: 1,
                        xp_mult_pct: 100.0,
                        total_value_ex: 138.0,
                        ex_per_hour: 2321.0,
                        waystone: Some(crate::runs::LinkedWaystoneMeta {
                            title: "Brimstone Path".into(),
                            tier: Some(15),
                            item_rarity_pct: Some(74),
                            pack_size_pct: Some(28),
                            waystone_drop_pct: Some(140),
                        }),
                        loot: vec![
                            crate::runs::RunLootEntry {
                                name: "Divine Orb".into(),
                                kind: DropKind::Currency,
                                quantity: 1,
                                unit_value_ex: 120.0,
                                source_hash: None,
                            },
                            crate::runs::RunLootEntry {
                                name: "Exalted Orb".into(),
                                kind: DropKind::Currency,
                                quantity: 6,
                                unit_value_ex: 1.0,
                                source_hash: None,
                            },
                            crate::runs::RunLootEntry {
                                name: "Ingenuity — Utility Belt".into(),
                                kind: DropKind::Unique,
                                quantity: 1,
                                unit_value_ex: 12.0,
                                source_hash: Some(42),
                            },
                        ],
                    },
                    CompletedDungeonRun {
                        id: 2,
                        zone_code: "MapSteamingSprings".into(),
                        zone_name: "Steaming Springs".into(),
                        area_level: 76,
                        player_level: 78,
                        category: DungeonCategory::EndgameMap,
                        started_at: "Dec 21 18:55".into(),
                        ended_at: "Dec 21 18:57".into(),
                        active_secs: 118.0,
                        town_secs: 0.0,
                        portals_used: 0,
                        deaths: 0,
                        level_ups: 0,
                        xp_mult_pct: 100.0,
                        total_value_ex: 24.0,
                        ex_per_hour: 732.0,
                        waystone: None,
                        loot: vec![crate::runs::RunLootEntry {
                            name: "Chaos Orb".into(),
                            kind: DropKind::Currency,
                            quantity: 4,
                            unit_value_ex: 2.0,
                            source_hash: None,
                        }],
                    },
                    CompletedDungeonRun {
                        id: 3,
                        zone_code: "G1_8".into(),
                        zone_name: "Mausoleum of the Praetor".into(),
                        area_level: 72,
                        player_level: 78,
                        category: DungeonCategory::Campaign,
                        started_at: "Dec 21 18:30".into(),
                        ended_at: "Dec 21 18:34".into(),
                        active_secs: 240.0,
                        town_secs: 15.0,
                        portals_used: 1,
                        deaths: 1,
                        level_ups: 0,
                        xp_mult_pct: 84.0,
                        total_value_ex: 5.0,
                        ex_per_hour: 75.0,
                        waystone: None,
                        loot: vec![],
                    },
                ],
            });
            state.runs.active = Some(ActiveDungeonRun {
                zone_code: "MapSavannah".into(),
                zone_name: "Savannah".into(),
                area_level: 79,
                player_level_start: 78,
                instance_id: Some(9001),
                seed: Some(777),
                category: DungeonCategory::EndgameMap,
                status: RunStatus::Running,
                started_at_label: "Dec 21 20:05".into(),
                active_accum: Duration::from_secs(168),
                active_started: None,
                town_accum: Duration::from_secs(24),
                town_started: None,
                loading_secs: 0.0,
                portals_used: 1,
                deaths: 0,
                level_ups: 1,
                xp_mult_pct: 100.0,
                waystone: Some(crate::runs::LinkedWaystoneMeta {
                    title: "Brimstone Path".into(),
                    tier: Some(15),
                    item_rarity_pct: Some(74),
                    pack_size_pct: Some(28),
                    waystone_drop_pct: Some(140),
                }),
                loot: vec![
                    crate::runs::RunLootEntry {
                        name: "Exalted Orb".into(),
                        kind: DropKind::Currency,
                        quantity: 4,
                        unit_value_ex: 1.0,
                        source_hash: None,
                    },
                    crate::runs::RunLootEntry {
                        name: "Chaos Orb".into(),
                        kind: DropKind::Currency,
                        quantity: 3,
                        unit_value_ex: 2.0,
                        source_hash: None,
                    },
                    crate::runs::RunLootEntry {
                        name: "Orb of Annulment".into(),
                        kind: DropKind::Currency,
                        quantity: 1,
                        unit_value_ex: 8.0,
                        source_hash: None,
                    },
                ],
            });
            state.tab = DashboardTab::XpAndTimer;
            state.runs_subtab = RunsSubTab::Live;
            let (r_live, r_live_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
            assert!(r_live_hbs
                .iter()
                .any(|h| matches!(h.action, UiAction::RunStartOrPause)));
            assert!(r_live_hbs
                .iter()
                .any(|h| matches!(h.action, UiAction::RunLogQuickDrop(0))));
            if let Some(ref d) = preview_dir {
                let mut f = File::create(format!("{d}/{tag}_runs_live.png")).unwrap();
                r_live.write_to_png(&mut f).unwrap();
            }
            state.runs_subtab = RunsSubTab::Rankings;
            let (r_rank, r_rank_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
            assert!(r_rank_hbs
                .iter()
                .any(|h| matches!(h.action, UiAction::SetRankingSort(RankingSort::FastestClear))));
            if let Some(ref d) = preview_dir {
                let mut f = File::create(format!("{d}/{tag}_runs_rankings.png")).unwrap();
                r_rank.write_to_png(&mut f).unwrap();
            }
            state.runs_subtab = RunsSubTab::History;
            state.runs_selected_history = Some(0);
            let (r_hist, r_hist_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
            assert!(r_hist_hbs
                .iter()
                .any(|h| matches!(h.action, UiAction::SelectCompletedRun(1))));
            if dark {
                if let Some(ref d) = preview_dir {
                    let mut f = File::create(format!("{d}/dark_runs_history.png")).unwrap();
                    r_hist.write_to_png(&mut f).unwrap();
                }
            }
            state.runs_subtab = RunsSubTab::Live;
            state.runs = DungeonRunTracker::new_in_memory(crate::runs::RunHistoryStore::default());
        }
        state.widgets.dark_mode = true;

        // Benchmark reused-surface repaint speed on the richest Price Check screen!
        state.tab = DashboardTab::PriceCheck;
        let mut reused = ImageSurface::create(Format::ARgb32, 760, 560).unwrap();
        let _ = render_interactive_dashboard_into(&mut reused, &state, 0.93).unwrap();
        let t0 = Instant::now();
        for _ in 0..10 {
            let _ = render_interactive_dashboard_into(&mut reused, &state, 0.93).unwrap();
        }
        let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / 10.0;
        eprintln!("[bench] reused-surface PriceCheck repaint avg: {avg_ms:.2} ms/frame");
        assert!(avg_ms < 50.0, "repaint too slow: {avg_ms:.2} ms");
    }

    #[test]
    fn note_editor_supports_arrows_shift_selection_word_jumps_undo_redo_and_utf8() {
        let mut text = String::from("Act 1 • Bosses\nLine two\nThird — long line here");
        let mut ed = NoteEditorState::new_at_end(&text);

        // Ctrl+Home -> start of doc, Shift+Right x5 -> selects "Act 1"
        ed.move_home(&text, true, false);
        assert_eq!(ed.cursor, 0);
        for _ in 0..5 {
            ed.move_right(&text, false, true);
        }
        assert_eq!(ed.copy_text(&text).as_deref(), Some("Act 1"));

        // Non-shift Left collapses selection to start edge (0)
        ed.move_left(&text, false, false);
        assert_eq!(ed.cursor, 0);
        assert!(ed.selection_range(&text).is_none());

        // Ctrl+Right word jump across ASCII + UTF-8 bullet "•"
        ed.move_right(&text, true, false); // end of "Act"
        assert_eq!(&text[..ed.cursor], "Act");
        ed.move_right(&text, true, false); // end of "1"
        assert_eq!(&text[..ed.cursor], "Act 1");
        ed.move_right(&text, true, false); // end of "•"
        assert_eq!(&text[..ed.cursor], "Act 1 •");
        ed.move_right(&text, true, false); // end of "Bosses"
        assert_eq!(&text[..ed.cursor], "Act 1 • Bosses");

        // Down arrow preserves preferred_col across shorter line ("Line two" len 8 < col 14)
        // and restores col 14 on line 3!
        ed.move_vertical(&text, 1, false);
        assert_eq!(NoteEditorState::line_and_col(&text, ed.cursor), (1, 8));
        ed.move_vertical(&text, 1, false);
        assert_eq!(NoteEditorState::line_and_col(&text, ed.cursor), (2, 14));

        // Up with Shift selects across multiple lines cleanly
        ed.move_vertical(&text, -1, true);
        let sel = ed.copy_text(&text).unwrap();
        assert!(sel.contains('\n') && sel.starts_with("\nThird — long "));

        // Typing replaces active selection + Undo / Redo restores both text & caret!
        assert!(ed.insert_str(&mut text, "\nREPLACED", NOTE_MAX_BYTES));
        assert_eq!(text, "Act 1 • Bosses\nLine two\nREPLACEDine here");
        assert!(ed.undo(&mut text));
        assert_eq!(text, "Act 1 • Bosses\nLine two\nThird — long line here");
        assert!(ed.redo(&mut text));
        assert_eq!(text, "Act 1 • Bosses\nLine two\nREPLACEDine here");

        // Ctrl+A selects all, Ctrl+X cuts all, Undo brings everything back!
        ed.select_all(&text);
        let cut = ed.cut_text(&mut text).unwrap();
        assert_eq!(cut, "Act 1 • Bosses\nLine two\nREPLACEDine here");
        assert!(text.is_empty());
        assert!(ed.undo(&mut text));
        assert_eq!(text, cut);

        // Ctrl+Backspace deletes word before caret, Ctrl+Delete deletes word after caret
        ed.move_home(&text, true, false);
        assert!(ed.delete_forward(&mut text, true)); // deletes "Act"
        assert!(text.starts_with(" 1 • Bosses"));
        ed.move_end(&text, false, false);
        assert!(ed.backspace(&mut text, true)); // deletes "Bosses"
        assert!(text.starts_with(" 1 • \n"));

        // Multi-line Tab / Shift+Tab indent & unindent
        ed.select_all(&text);
        assert!(ed.indent_tab(&mut text, false, NOTE_MAX_BYTES));
        assert!(text.lines().all(|l| l.starts_with("  ")));
        assert!(ed.indent_tab(&mut text, true, NOTE_MAX_BYTES));
        assert!(text.starts_with(" 1 • \nLine two"));

        // Double-click word select & triple-click line select
        ed.select_word_at(&text, text.find("Line").unwrap() + 2);
        assert_eq!(ed.copy_text(&text).as_deref(), Some("Line"));
        ed.select_line_at(&text, text.find("Line").unwrap() + 2);
        assert_eq!(ed.copy_text(&text).as_deref(), Some("Line two\n"));

        // Clear + Undo recovers cleared notes!
        assert!(ed.clear_all(&mut text));
        assert!(text.is_empty());
        assert!(ed.undo(&mut text));
        assert!(!text.is_empty());
    }

    /// Permanent Feature-Retention Regression Guard (see `AGENTS.md`!).
    /// Fails CI immediately if ANY existing tab, sub-tab, history list, artwork layout,
    /// filter, shortcut, HUD control, or user option is ever accidentally removed or reverted.
    #[test]
    fn regression_guard_all_features_and_options_preserved() {
        let mut widgets = WidgetsConfig::default();
        widgets.info_db_history.push(InfoDbHistoryEntry {
            query: "Candlemaker".into(),
            filter_id: "all".into(),
            label: "Candlemaker".into(),
            summary: "WORLD DROP · World drop (Area Lv 12+)".into(),
            timestamp: "Dec 22 10:03".into(),
        });
        widgets.info_history.push(ItemHistoryEntry {
            title: "Deadly Core — Waystone (Tier 10)".into(),
            base_type: "Waystone (Tier 10)".into(),
            rarity: "Rare".into(),
            slot: "Waystone".into(),
            summary: "DEADLY · 2 red flags".into(),
            timestamp: "Dec 22 09:50".into(),
            raw_text: "Item Class: Waystones\nRarity: Rare\nDeadly Core\nWaystone (Tier 10)\n".into(),
        });
        widgets.price_history.push(ItemHistoryEntry {
            title: "Bramble Bond — Linen Belt (Rare)".into(),
            base_type: "Linen Belt".into(),
            rarity: "Rare".into(),
            slot: "Belt".into(),
            summary: "Est: 75 ex".into(),
            timestamp: "Dec 22 09:40".into(),
            raw_text: "Item Class: Belts\nRarity: Rare\nBramble Bond\nLinen Belt\n--------\nItem Level: 60\n--------\n+80 to maximum Life\n".into(),
        });
        widgets.market_history.push(SavedMarketSearch {
            label: "Pragmatism".into(),
            timestamp: "Dec 22 09:30".into(),
            name_query: "Pragmatism".into(),
            ..SavedMarketSearch::default()
        });
        widgets.saved_market_searches.push(SavedMarketSearch {
            label: "High DPS Sword".into(),
            timestamp: "Dec 22 09:20".into(),
            name_query: "Expert Greatsword".into(),
            ..SavedMarketSearch::default()
        });

        // 1) Persistence contract: WidgetsConfig JSON roundtrip never drops history or settings!
        let json = serde_json::to_string(&widgets).expect("serialize WidgetsConfig");
        let rt: WidgetsConfig = serde_json::from_str(&json).expect("deserialize WidgetsConfig");
        assert_eq!(rt.info_db_history.len(), 1, "info_db_history must persist");
        assert_eq!(rt.info_history.len(), 1, "info_history must persist");
        assert_eq!(rt.price_history.len(), 1, "price_history must persist");
        assert_eq!(rt.market_history.len(), 1, "market_history must persist");
        assert_eq!(rt.saved_market_searches.len(), 1, "saved_market_searches must persist");
        assert!(rt.auto_update_enabled, "auto_update_enabled default must remain true");

        let mut state = DashboardState::new(
            widgets,
            vec!["Conquerors of Wraeclast".into()],
            None,
        );
        state.interactive = true;

        // 2) Global shell contract: all 6 tabs + Tray + Hide + bottom-right Exit ALWAYS present
        let (_, base_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
        for &(tab, name) in DashboardTab::ALL {
            assert!(
                base_hbs.iter().any(|h| matches!(h.action, UiAction::SelectTab(t) if t == tab)),
                "Missing required main tab: {name}"
            );
        }
        assert!(base_hbs.iter().any(|h| matches!(h.action, UiAction::MinimizeToTray)), "Missing Tray button");
        assert!(base_hbs.iter().any(|h| matches!(h.action, UiAction::CloseInteractive)), "Missing Hide button");
        assert!(base_hbs.iter().any(|h| matches!(h.action, UiAction::ExitApp)), "Missing bottom-right Exit button");

        // 3) Price tab contract: idle history + active stat checkboxes on left, +Add, Online Only, hidden-by-default slots, Load More
        state.tab = DashboardTab::PriceCheck;
        state.price_check = None;
        let (_, ph_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
        assert!(ph_hbs.iter().any(|h| matches!(h.action, UiAction::OpenPriceHistoryItem(0))), "Price idle view must show clickable Price History");
        assert!(ph_hbs.iter().any(|h| matches!(h.action, UiAction::ClearPriceHistory)), "Price idle view must have Clear history");

        let raw_armour = "Item Class: Body Armours\nRarity: Rare\nApocalypse Jack\nChain Mail\n--------\nArmour: 29\nEvasion Rating: 18\n--------\nItem Level: 60\n--------\n+80 to maximum Life\n+35% to Fire Resistance\n";
        let parsed_armour = crate::parser::parse_poe2_item(raw_armour, None);
        let mut pc = PriceCheckState::build(
            raw_armour.to_string(),
            parsed_armour,
            "Conquerors of Wraeclast".into(),
            "exalted".into(),
            None,
            &HashMap::new(),
        );
        let sample_listing = TradeListing {
            id: "id_0".into(),
            price_amount: 50.0,
            price_currency: "ex".into(),
            price_div: 50.0 / 300.0,
            seller_ign: "TraderIGN".into(),
            seller_account: "TraderA".into(),
            indexed_ago: "5m".into(),
            indexed_epoch_s: None,
            online: true,
            afk: false,
            instant_buyout: true,
            gold_fee: Some(1000),
            item_name: "Bramble Bond".into(),
            base_type: "Linen Belt".into(),
            rarity: "Rare".into(),
            item_level: 60,
            req_level: Some(45),
            quality: Some(0),
            sockets: Some(0),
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
            explicit_mods: vec![crate::trade::ListingMod {
                text: "+80 to maximum Life".into(),
                tier: Some("P1".into()),
            }],
            whisper: Some("@TraderIGN Hi, buy belt".into()),
            icon_url: None,
        };
        let est = crate::trade::compute_price_estimate(
            std::slice::from_ref(&sample_listing),
            "exalted",
            300.0,
            25.0,
        );
        pc.trade_result = Some(TradeSearchResult {
            league: "Conquerors of Wraeclast".into(),
            total_matches: 25,
            query_id: "q_guard".into(),
            trade_url: "https://www.pathofexile.com/trade2".into(),
            listings: vec![sample_listing],
            all_result_ids: (0..25).map(|i| format!("id_{i}")).collect(),
            fetched_count: 1,
            estimate: est,
            cached: false,
            elapsed_ms: 88,
            status_note: None,
        });
        state.price_check = Some(pc);
        let (_, pc_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
        let chk = pc_hbs
            .iter()
            .find(|h| matches!(h.action, UiAction::ToggleStatFilter(0)))
            .expect("Price stat checkbox missing");
        let minus = pc_hbs
            .iter()
            .find(|h| matches!(h.action, UiAction::AdjustStatMin(0, d) if d < 0.0))
            .expect("Price stat minus button missing");
        assert!(chk.x < minus.x, "Stat filter checkbox must stay anchored to the LEFT of - / + buttons");
        assert!(pc_hbs.iter().any(|h| matches!(h.action, UiAction::TogglePriceStatPicker)), "Price +Add custom stat filter missing");
        assert!(pc_hbs.iter().any(|h| matches!(h.action, UiAction::TogglePriceOnlineOnly)), "Price Online Only filter missing");
        assert!(pc_hbs.iter().any(|h| matches!(h.action, UiAction::ToggleQ20)), "Price Q20% simulator toggle missing");
        assert!(pc_hbs.iter().any(|h| matches!(h.action, UiAction::OpenSlotPicker)), "Price +Add Slots toggle missing (sockets must be hidden by default)");
        assert!(!pc_hbs.iter().any(|h| matches!(h.action, UiAction::OpenSlotAugmentPicker(_))), "Price simulator sockets must stay hidden by default until user clicks +Add Slots");
        assert!(pc_hbs.iter().any(|h| matches!(h.action, UiAction::LoadMorePrice)), "Price Load More button missing");
        assert!(pc_hbs.iter().any(|h| matches!(h.action, UiAction::ShopPriceCheckInMarket)), "Price Shop Market handoff button missing");
        state.price_check = None;

        // 4) Info tab contract: Search + Results + dedicated History sub-tabs, History preserved,
        //    BIG left-side item artwork (same scale as Market), Granted Skills, Shop Market ->
        state.tab = DashboardTab::ItemInfo;
        state.info_subtab = InfoSubTab::Search;
        let (_, info_home_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
        assert!(info_home_hbs.iter().any(|h| matches!(h.action, UiAction::SetInfoSubTab(InfoSubTab::Search))), "Info Search sub-tab missing");
        assert!(info_home_hbs.iter().any(|h| matches!(h.action, UiAction::SetInfoSubTab(InfoSubTab::Results))), "Info Results sub-tab missing");
        assert!(info_home_hbs.iter().any(|h| matches!(h.action, UiAction::SetInfoSubTab(InfoSubTab::History))), "Info dedicated History sub-tab missing");
        assert!(info_home_hbs.iter().any(|h| matches!(h.action, UiAction::RunInfoDbHistoryItem(0))), "Info Search home must display recent Info DB search history");
        assert!(info_home_hbs.iter().any(|h| matches!(h.action, UiAction::OpenInfoHistoryItem(0))), "Info Search home must display recent Ctrl+W inspect history");
        for &f in InfoDbFilter::ALL {
            assert!(info_home_hbs.iter().any(|h| matches!(h.action, UiAction::SetInfoDbFilter(x) if x == f)), "Missing Info category filter {:?}", f);
        }

        state.info_subtab = InfoSubTab::History;
        let (_, info_hist_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
        assert!(info_hist_hbs.iter().any(|h| matches!(h.action, UiAction::RunInfoDbHistoryItem(0))), "Info History tab must list clickable DB searches");
        assert!(info_hist_hbs.iter().any(|h| matches!(h.action, UiAction::OpenInfoHistoryItem(0))), "Info History tab must list clickable Ctrl+W checks");
        assert!(info_hist_hbs.iter().any(|h| matches!(h.action, UiAction::ClearInfoDbHistory)), "Info History tab must have Clear button");

        // Verify Info Result detail renders BIG left-side item artwork + Granted Skills + Shop Market
        let fake_icon = ImageSurface::create(Format::ARgb32, 96, 144).unwrap();
        {
            let icr = CairoCtx::new(&fake_icon).unwrap();
            icr.set_source_rgba(0.95, 0.25, 0.15, 1.0);
            icr.paint().unwrap();
        }
        state.insert_icon_surface("wiki_guard_armour".into(), fake_icon);
        state.info_db_query = "herald".into();
        state.info_db_result = Some(WikiDbSearchResult {
            query: "herald".into(),
            filter: InfoDbFilter::All,
            elapsed_ms: 42,
            from_cache: false,
            entries: vec![WikiDbEntry {
                page_name: "The Coming Calamity".into(),
                name: "The Coming Calamity".into(),
                item_class: "Body Armour".into(),
                rarity: "Unique".into(),
                base_item: Some("Heroic Armour".into()),
                required_level: Some(52),
                drop_level: Some(52),
                source_category: SourceCategory::GlobalDrop,
                source_short: "World drop (Area Lv 52+)".into(),
                where_to_find: vec!["World drop (Area Lv 52+).".into()],
                equipment_props: vec!["Armour 257".into(), "Evasion 234".into()],
                granted_skills: vec![crate::wiki_db::GrantedSkillInfo {
                    header: "Grants Skill: Level (14-20) Herald of Ash".into(),
                    description: None,
                }],
                stat_lines: vec!["Herald Skills deal (50-100)% increased Damage".into()],
                help_text: None,
                icon_url: None,
                icon_cache_key: Some("wiki_guard_armour".into()),
                wiki_url: "https://www.poe2wiki.net/wiki/The_Coming_Calamity".into(),
                poe2db_url: "https://poe2db.tw/us/The_Coming_Calamity".into(),
                extra_notes: None,
                skill_details: None,
                match_reason: Some("Grants Skill: Level (14-20) Herald of Ash".into()),
            }],
        });
        state.info_subtab = InfoSubTab::Results;
        state.info_db_selected_idx = Some(0);
        let (mut info_res_surf, info_res_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
        assert!(info_res_hbs.iter().any(|h| matches!(h.action, UiAction::ShopCatalogItemLive(_))), "Info result must retain Shop Market button");
        assert!(info_res_hbs.iter().any(|h| matches!(h.action, UiAction::SetInfoSubTab(InfoSubTab::History))), "Info results must retain 1-click History access");
        // Pixel-check the BIG left-side artwork region inside the Info detail panel (~x=355..430, y=220..330)
        // to guarantee artwork stays large (not shrunk back to a tiny 40x40 inline header icon)!
        let stride = info_res_surf.stride() as usize;
        let red_art_pixels = {
            let data = info_res_surf.data().unwrap();
            let mut count = 0usize;
            for py in 220usize..325usize {
                for px in 355usize..430usize {
                    let off = py * stride + px * 4;
                    let b = data[off];
                    let g = data[off + 1];
                    let r = data[off + 2];
                    if r > 180 && g < 110 && b < 90 {
                        count += 1;
                    }
                }
            }
            count
        };
        assert!(
            red_art_pixels > 3500,
            "Info detail view MUST render a BIG left-side item artwork (like Market), got only {red_art_pixels} artwork pixels"
        );

        // 5) Market tab contract: clean Search home (no history clutter), dedicated History tab
        state.tab = DashboardTab::ItemSearch;
        state.search_subtab = SearchSubTab::Filters;
        let (_, m_home_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
        assert!(m_home_hbs.iter().any(|h| matches!(h.action, UiAction::ToggleMarketAdvanced)), "Market Search must have Advanced Filters toggle");
        assert!(!m_home_hbs.iter().any(|h| matches!(h.action, UiAction::RunMarketHistoryItem(_) | UiAction::RunSavedMarketSearch(_))), "Market Search tab must stay clean (Saved/Recent live in History tab)");
        state.search_subtab = SearchSubTab::History;
        let (_, m_hist_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
        assert!(m_hist_hbs.iter().any(|h| matches!(h.action, UiAction::RunMarketHistoryItem(0))), "Market History tab must show Recent Searches");
        assert!(m_hist_hbs.iter().any(|h| matches!(h.action, UiAction::RunSavedMarketSearch(0))), "Market History tab must show Saved Searches");

        // 6) Runs tab contract: Live Run + Rankings + History
        state.tab = DashboardTab::XpAndTimer;
        state.runs_subtab = RunsSubTab::Live;
        let (_, r_live_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
        assert!(r_live_hbs.iter().any(|h| matches!(h.action, UiAction::ToggleRunsAutoDetect)), "Runs Auto-Detect toggle missing");
        assert!(r_live_hbs.iter().any(|h| matches!(h.action, UiAction::TogglePinXp)), "Runs Pin XP missing");
        assert!(r_live_hbs.iter().any(|h| matches!(h.action, UiAction::TogglePinStopwatch)), "Runs Pin Run missing");

        // 7) Campaign & Notes tab contract: Rewards + My Notes full desktop editor
        state.tab = DashboardTab::CampaignNotes;
        state.guide_subtab = GuideSubTab::CampaignRewards;
        let (_, rew_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
        assert!(rew_hbs.iter().any(|h| matches!(h.action, UiAction::SetGuideSubTab(GuideSubTab::MyNotes))), "My Notes sub-tab missing");
        assert!(rew_hbs.iter().any(|h| matches!(h.action, UiAction::TogglePinSheets)), "Campaign Rewards Pin HUD missing");
        state.guide_subtab = GuideSubTab::MyNotes;
        let (_, note_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
        assert!(note_hbs.iter().any(|h| matches!(h.action, UiAction::ToggleEditNotepad)), "My Notes Edit button missing");
        assert!(note_hbs.iter().any(|h| matches!(h.action, UiAction::OpenNotesFile)), "My Notes Open File missing");
        assert!(note_hbs.iter().any(|h| matches!(h.action, UiAction::TogglePinNotepad)), "My Notes Pin HUD missing");

        // 8) Settings tab contract: General (Theme, Minimize Taskbar/Tray, Pinned HUD, Custom Hotkeys) + About (Updates, Bug/Feature links)
        state.tab = DashboardTab::Settings;
        state.settings_subtab = SettingsSubTab::General;
        let (_, set_gen_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
        assert!(set_gen_hbs.iter().any(|h| matches!(h.action, UiAction::SetDarkMode(_))), "Settings Theme toggle missing");
        assert!(set_gen_hbs.iter().any(|h| matches!(h.action, UiAction::SetMinimizeToTray(true))), "Settings Minimize to Tray option missing");
        assert!(set_gen_hbs.iter().any(|h| matches!(h.action, UiAction::SetMinimizeToTray(false))), "Settings Minimize to Taskbar option missing");
        assert!(set_gen_hbs.iter().any(|h| matches!(h.action, UiAction::StartRecordHotkey(_))), "Settings Custom Keyboard Shortcuts rebinding missing");
        assert!(set_gen_hbs.iter().any(|h| matches!(h.action, UiAction::ResetHotkeys)), "Settings Reset Defaults shortcut button missing");

        state.settings_subtab = SettingsSubTab::TopBar;
        state.widgets.hud_buttons.show_league_rate = true;
        state.widgets.hud_buttons.show_price_btn = true;
        state.widgets.hud_buttons.show_market_btn = true;
        state.hud_preview_enabled = true;
        let (set_tb_surf, set_tb_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
        assert!(!WidgetsConfig::default().show_in_taskbar_always, "Show in taskbar always must default to unchecked (false)");
        assert!(set_tb_hbs.iter().any(|h| matches!(h.action, UiAction::ToggleHudPreview)), "Settings Top Bar Preview tickbox missing");
        assert!(set_tb_hbs.iter().any(|h| matches!(h.action, UiAction::SetHudOrientation(HudOrientation::Horizontal))), "Settings Top Bar Horizontal toggle missing");
        assert!(set_tb_hbs.iter().any(|h| matches!(h.action, UiAction::SetHudOrientation(HudOrientation::Vertical))), "Settings Top Bar Vertical toggle missing");
        assert!(set_tb_hbs.iter().any(|h| matches!(h.action, UiAction::SetHudScale(_))), "Settings Top Bar size presets missing");
        assert!(set_tb_hbs.iter().any(|h| matches!(h.action, UiAction::ToggleHudButton(HudBarButtonKind::Price))), "Settings Top Bar button customization missing");
        assert!(set_tb_hbs.iter().any(|h| matches!(h.action, UiAction::ApplyHudPreset(HudBarPreset::Trader))), "Settings Top Bar presets missing");
        assert!(set_tb_hbs.iter().any(|h| matches!(h.action, UiAction::ResetHudLayout)), "Settings Top Bar Reset Default missing");
        assert!(set_tb_hbs.iter().any(|h| matches!(h.action, UiAction::ToggleShowInTaskbarAlways)), "Settings Show in taskbar always checkbox missing");
        if let Ok(d) = std::env::var("EXALTED_UI_DASH_PREVIEW_DIR") {
            let mut f = File::create(format!("{d}/dark_settings_topbar_horiz.png")).unwrap();
            set_tb_surf.write_to_png(&mut f).unwrap();

            state.widgets.hud_orientation = HudOrientation::Vertical;
            let (vtb, _) = render_interactive_dashboard(&state, 0.93).unwrap();
            let mut fv = File::create(format!("{d}/dark_settings_topbar_vert.png")).unwrap();
            vtb.write_to_png(&mut fv).unwrap();

            state.widgets.dark_mode = false;
            let (lvtb, _) = render_interactive_dashboard(&state, 0.93).unwrap();
            let mut flv = File::create(format!("{d}/light_settings_topbar_vert.png")).unwrap();
            lvtb.write_to_png(&mut flv).unwrap();

            state.widgets.hud_orientation = HudOrientation::Horizontal;
            let (ltb, _) = render_interactive_dashboard(&state, 0.93).unwrap();
            let mut fl = File::create(format!("{d}/light_settings_topbar_horiz.png")).unwrap();
            ltb.write_to_png(&mut fl).unwrap();

            state.widgets.dark_mode = true;
            state.hud_preview_enabled = false;
            let (nopv, _) = render_interactive_dashboard(&state, 0.93).unwrap();
            let mut fnopv = File::create(format!("{d}/dark_settings_topbar_nopreview.png")).unwrap();
            nopv.write_to_png(&mut fnopv).unwrap();
            state.hud_preview_enabled = true;
        }
        state.widgets.hud_buttons = HudBarButtons::default();

        state.settings_subtab = SettingsSubTab::About;
        let (_, set_ab_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
        assert!(set_ab_hbs.iter().any(|h| matches!(h.action, UiAction::CheckForUpdates)), "Settings About Check for Updates missing");
        assert!(set_ab_hbs.iter().any(|h| matches!(h.action, UiAction::ToggleAutoUpdate)), "Settings About Auto-Update toggle missing");
        assert!(set_ab_hbs.iter().any(|h| matches!(h.action, UiAction::OpenChangelog)), "Settings About Changelog button missing");
        assert!(set_ab_hbs.iter().any(|h| matches!(h.action, UiAction::OpenUrl(ref u) if u.contains("issues/new") && u.contains("bug"))), "Settings About Bug Report link missing");
        assert!(set_ab_hbs.iter().any(|h| matches!(h.action, UiAction::OpenUrl(ref u) if u.contains("issues/new") && u.contains("enhancement"))), "Settings About Feature Request link missing");

        // Verify Changelog popup opens cleanly and exposes Close + GitHub Releases
        state.changelog_open = true;
        let (cl_surf, cl_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
        assert!(cl_hbs.iter().any(|h| matches!(h.action, UiAction::CloseChangelog)), "Changelog popup must expose Close button");
        if let Ok(d) = std::env::var("EXALTED_UI_DASH_PREVIEW_DIR") {
            let mut f = File::create(format!("{d}/dark_changelog_popup.png")).unwrap();
            cl_surf.write_to_png(&mut f).unwrap();
        }
        state.changelog_open = false;

        // Verify friendly Error + Retry card & Slow-loading skeleton notice render cleanly in Market Results
        state.tab = DashboardTab::ItemSearch;
        state.search_subtab = SearchSubTab::Results;
        state.market_error = Some("PoE2 Trade rate limit reached — ready again in 15s. Wait a moment and click Retry.".into());
        let (m_err_surf, m_err_hbs) = render_interactive_dashboard(&state, 0.93).unwrap();
        assert!(m_err_hbs.iter().any(|h| matches!(h.action, UiAction::ExecuteMarketSearch)), "Market error card must provide a 1-click Retry button");
        if let Ok(d) = std::env::var("EXALTED_UI_DASH_PREVIEW_DIR") {
            let mut f = File::create(format!("{d}/dark_market_error_retry.png")).unwrap();
            m_err_surf.write_to_png(&mut f).unwrap();
        }
        state.market_error = None;
        state.market_result = None;
        state.market_is_searching = true;
        state.loading_anim_tick = 5;
        state.market_search_started_at = Some(Instant::now() - Duration::from_secs(7));
        let (m_slow_surf, _) = render_interactive_dashboard(&state, 0.93).unwrap();
        assert_eq!(m_slow_surf.width(), 760);
        if let Ok(d) = std::env::var("EXALTED_UI_DASH_PREVIEW_DIR") {
            let mut f = File::create(format!("{d}/dark_market_slow_skeleton.png")).unwrap();
            m_slow_surf.write_to_png(&mut f).unwrap();
        }
        state.market_is_searching = false;
        state.market_search_started_at = None;

        // 9) Pinned HUD contract: single-line HUD hides collapse chevron, expandable HUD shows it, opacity slider & slide-up chevron always present, plus Horizontal/Vertical & custom buttons/scale!
        state.interactive = false;
        state.widgets.floating_tab_enabled = true;
        state.widgets.floating_bar_hidden = false;
        state.widgets.xp_pinned = true;
        state.widgets.notepad_pinned = false;
        state.widgets.image_strip_pinned = false;
        let (hw, hh, _) = measure_pinned_hud_dims(&state);
        let mut hud_surf = ImageSurface::create(Format::ARgb32, hw, hh).unwrap();
        let hud_compact_hbs = render_pinned_hud_into(&mut hud_surf, &state, 0.92).unwrap();
        assert!(hud_compact_hbs.iter().any(|h| matches!(h.action, UiAction::ToggleHideFloatingBar)), "HUD slide-up hide chevron missing");
        assert!(hud_compact_hbs.iter().any(|h| matches!(h.action, UiAction::HudOpacitySlider { .. })), "HUD opacity slider missing");
        assert!(!hud_compact_hbs.iter().any(|h| matches!(h.action, UiAction::ToggleCollapsePinnedHud)), "Compact single-line HUD must NOT show HUD collapse chevron menu");

        // Customized Horizontal Trader Bar + True Slim Vertical Bar previews (exact same thickness!)
        state.widgets.hud_buttons.show_league_rate = true;
        state.widgets.hud_buttons.show_price_btn = true;
        state.widgets.hud_buttons.show_market_btn = true;
        state.widgets.hud_buttons.show_info_btn = true;
        let lay_h = measure_pinned_hud_layout(&state);
        let mut hud_custom_surf = ImageSurface::create(Format::ARgb32, lay_h.total_w, lay_h.total_h).unwrap();
        let hud_custom_hbs = render_pinned_hud_into(&mut hud_custom_surf, &state, 0.92).unwrap();
        assert!(hud_custom_hbs.iter().any(|h| matches!(h.action, UiAction::OpenFromFloatingTab(Some(DashboardTab::PriceCheck)))), "Custom Horizontal Top Bar Price button missing");
        assert!(hud_custom_hbs.iter().any(|h| matches!(h.action, UiAction::HudOpacitySlider { vertical: false, .. })), "Horizontal bar must use horizontal opacity slider");
        if let Ok(d) = std::env::var("EXALTED_UI_DASH_PREVIEW_DIR") {
            let mut f = File::create(format!("{d}/dark_hud_horizontal_custom.png")).unwrap();
            hud_custom_surf.write_to_png(&mut f).unwrap();
        }

        state.widgets.hud_orientation = HudOrientation::Vertical;
        let lay_v = measure_pinned_hud_layout(&state);
        assert!(lay_v.bar_h > lay_v.bar_w, "Vertical Top Bar must be taller than it is wide");
        assert_eq!(lay_v.bar_w, lay_h.bar_h, "Vertical Top Bar MUST have the exact same slim thickness as the Horizontal Top Bar");
        let mut hud_vert_surf = ImageSurface::create(Format::ARgb32, lay_v.total_w, lay_v.total_h).unwrap();
        let hud_vert_hbs = render_pinned_hud_into(&mut hud_vert_surf, &state, 0.92).unwrap();
        assert!(hud_vert_hbs.iter().any(|h| matches!(h.action, UiAction::OpenFromFloatingTab(Some(DashboardTab::ItemSearch)))), "Vertical Top Bar Market button missing");
        assert!(hud_vert_hbs.iter().any(|h| matches!(h.action, UiAction::HudOpacitySlider { vertical: true, .. })), "Vertical Top Bar MUST use a true vertical opacity slider");
        if let Ok(d) = std::env::var("EXALTED_UI_DASH_PREVIEW_DIR") {
            let mut f = File::create(format!("{d}/dark_hud_vertical_custom.png")).unwrap();
            hud_vert_surf.write_to_png(&mut f).unwrap();
        }
        state.widgets.hud_orientation = HudOrientation::Horizontal;
        state.widgets.hud_buttons = HudBarButtons::default();

        state.widgets.notepad_pinned = true;
        let (hw2, hh2, _) = measure_pinned_hud_dims(&state);
        let mut hud_surf2 = ImageSurface::create(Format::ARgb32, hw2, hh2).unwrap();
        let hud_exp_hbs = render_pinned_hud_into(&mut hud_surf2, &state, 0.92).unwrap();
        assert!(hud_exp_hbs.iter().any(|h| matches!(h.action, UiAction::ToggleCollapsePinnedHud)), "Expanded pinned HUD must expose collapse chevron toggle");

        // Short Horizontal & Vertical Top Bars with heavy pinned info must NEVER overflow bar bounds!
        state.widgets.xp_pinned = true;
        state.widgets.stopwatch_pinned = true;
        state.widgets.hud_buttons.show_league_rate = true;
        state.widgets.hud_buttons.show_price_btn = true;
        state.widgets.hud_buttons.show_market_btn = true;
        state.widgets.hud_buttons.show_menu_btn = true;
        state.widgets.hud_buttons.show_opacity_slider = true;
        state.widgets.hud_buttons.show_hide_btn = true;
        state.widgets.hud_orientation = HudOrientation::Horizontal;
        state.widgets.hud_custom_width = Some(150);
        let lay_short_h = measure_pinned_hud_layout_ex(&state, true);
        let mut surf_short_h = ImageSurface::create(Format::ARgb32, lay_short_h.total_w, lay_short_h.total_h).unwrap();
        let hbs_short_h = render_pinned_hud_surface(&mut surf_short_h, &state, 0.92, true).unwrap();
        for hb in &hbs_short_h {
            assert!(hb.x >= 0.0 && hb.y >= 0.0 && hb.x + hb.w <= lay_short_h.bar_w as f64 + 0.5 && hb.y + hb.h <= lay_short_h.bar_h as f64 + 0.5, "Horizontal short bar hitbox overflowed: {hb:?} vs {}x{}", lay_short_h.bar_w, lay_short_h.bar_h);
        }
        state.widgets.hud_orientation = HudOrientation::Vertical;
        state.widgets.hud_custom_width = None;
        state.widgets.hud_custom_height = Some(150);
        let lay_short_v = measure_pinned_hud_layout_ex(&state, true);
        let mut surf_short_v = ImageSurface::create(Format::ARgb32, lay_short_v.total_w, lay_short_v.total_h).unwrap();
        let hbs_short_v = render_pinned_hud_surface(&mut surf_short_v, &state, 0.92, true).unwrap();
        for hb in &hbs_short_v {
            assert!(hb.x >= 0.0 && hb.y >= 0.0 && hb.x + hb.w <= lay_short_v.bar_w as f64 + 0.5 && hb.y + hb.h <= lay_short_v.bar_h as f64 + 0.5, "Vertical short bar hitbox overflowed: {hb:?} vs {}x{}", lay_short_v.bar_w, lay_short_v.bar_h);
        }
        state.widgets.hud_orientation = HudOrientation::Horizontal;
        state.widgets.hud_custom_width = None;
        state.widgets.hud_custom_height = None;
        state.widgets.hud_buttons = HudBarButtons::default();

        // 10) Mandatory Documentation, Website, Tutorial & Dual-Changelog Sync Guard
        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for rel in [
            "CHANGELOG.md",
            "assets/user-changelog.md",
            "README.md",
            "docs/index.html",
            "docs/tutorial.html",
            "docs/changelog.html",
        ] {
            let content = std::fs::read_to_string(manifest_dir.join(rel))
                .unwrap_or_else(|e| panic!("Required documentation file {rel} missing: {e}"));
            assert!(
                content.contains(APP_VERSION),
                "{rel} is out of sync with Cargo.toml version {APP_VERSION} — update technical & user-friendly docs together!"
            );
        }
    }
}
