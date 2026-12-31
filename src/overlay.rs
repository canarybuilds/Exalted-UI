use anyhow::{anyhow, Result};
use cairo::{Context as CairoCtx, Format, ImageSurface};
use pango::{EllipsizeMode, FontDescription, WrapMode};
#[cfg(target_os = "linux")]
use std::sync::mpsc::RecvTimeoutError;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
#[cfg(target_os = "linux")]
use x11rb::connection::{Connection, RequestConnection};
#[cfg(target_os = "linux")]
use x11rb::protocol::shape::SK as ShapeKind;
#[cfg(target_os = "linux")]
use x11rb::protocol::xfixes::ConnectionExt as XFixesExt;
#[cfg(target_os = "linux")]
use x11rb::protocol::xproto::{
    AtomEnum, ColormapAlloc, ConfigureWindowAux, ConnectionExt, CreateGCAux, CreateWindowAux,
    ImageFormat, PropMode, StackMode, VisualClass, Window, WindowClass,
};
#[cfg(target_os = "linux")]
use x11rb::rust_connection::RustConnection;
#[cfg(target_os = "linux")]
use x11rb::wrapper::ConnectionExt as _;

#[cfg(target_os = "linux")]
use crate::capture::find_game_window_x11;
#[cfg(target_os = "windows")]
use crate::capture::find_game_window_win32;
use crate::capture::{GameWindowInfo, Rect};
use crate::config::AppConfig;
use crate::llm::{ItemComparison, ItemVerdict};
use crate::theme::{
    draw_card_surface, draw_divider, draw_section_header, draw_window_frame, rounded_rect, Rgb,
    ThemePalette,
};

#[derive(Debug, Clone)]
pub enum OverlayCommand {
    ShowStatus {
        title: String,
        subtitle: String,
        anchor: Option<GameWindowInfo>,
        tooltip_rect: Option<Rect>,
        ttl: Option<Duration>,
    },
    ShowVerdict {
        verdict: Box<ItemVerdict>,
        footer: String,
        anchor: Option<GameWindowInfo>,
        tooltip_rect: Option<Rect>,
        ttl: Option<Duration>,
    },
    ShowError {
        title: String,
        message: String,
        anchor: Option<GameWindowInfo>,
        tooltip_rect: Option<Rect>,
        ttl: Option<Duration>,
    },
    /// Click-through Path of Exile 2 stash cell beacon (`12×12` Standard or `24×24` Quad)
    /// with a compact `"Tab (col, row)"` pill floating above the highlighted cell.
    #[allow(dead_code)]
    ShowStashCellHighlight {
        tab_name: String,
        col: u32,
        row: u32,
        is_quad: bool,
        anchor: Option<GameWindowInfo>,
        ttl: Duration,
    },
    SetTheme {
        dark: bool,
        accent: crate::theme::ThemeAccent,
    },
    Hide,
    Shutdown,
}

pub struct OverlayHandle {
    tx: Sender<OverlayCommand>,
    #[cfg(target_os = "windows")]
    thread_id: u32,
    join: Option<JoinHandle<()>>,
}

impl OverlayHandle {
    pub fn spawn(
        cfg: AppConfig,
        dark_mode: bool,
        accent: crate::theme::ThemeAccent,
    ) -> Result<Self> {
        #[cfg(target_os = "linux")]
        {
            let (tx, rx) = mpsc::channel();
            let join = thread::Builder::new()
                .name("exalted-ui-overlay".to_string())
                .spawn(move || {
                    if let Err(err) = run_overlay_thread(cfg, dark_mode, accent, rx) {
                        eprintln!("[overlay] X11 overlay thread exited with error: {err:#}");
                    }
                })?;
            Ok(Self {
                tx,
                join: Some(join),
            })
        }
        #[cfg(target_os = "windows")]
        {
            let (tx, rx) = mpsc::channel();
            let (ready_tx, ready_rx) = mpsc::channel::<Result<u32>>();
            let join = thread::Builder::new()
                .name("exalted-ui-win-overlay".to_string())
                .spawn(move || {
                    run_overlay_thread(cfg, dark_mode, accent, rx, ready_tx);
                })?;
            let thread_id = ready_rx
                .recv_timeout(Duration::from_secs(3))
                .map_err(|_| anyhow!("Windows overlay init timed out"))??;
            Ok(Self {
                tx,
                thread_id,
                join: Some(join),
            })
        }
    }

    pub fn send(&self, cmd: OverlayCommand) {
        let _ = self.tx.send(cmd);
        #[cfg(target_os = "windows")]
        crate::win32_overlay::wake_thread(self.thread_id);
    }

    pub fn shutdown(mut self) {
        let _ = self.tx.send(OverlayCommand::Shutdown);
        #[cfg(target_os = "windows")]
        crate::win32_overlay::wake_thread(self.thread_id);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

#[cfg(target_os = "linux")]
struct NativeOverlayWindow {
    conn: RustConnection,
    screen_num: usize,
    window: Window,
    gc: u32,
    mapped: bool,
    width: u16,
    height: u16,
}

#[cfg(target_os = "linux")]
impl NativeOverlayWindow {
    fn create(width: u16, height: u16) -> Result<Self> {
        let (conn, screen_num) = RustConnection::connect(None)
            .map_err(|e| anyhow!("failed connecting to X11 display: {e}"))?;
        let screen = &conn.setup().roots[screen_num];
        let root = screen.root;

        // Locate 32-bit ARGB TrueColor visual so GNOME Mutter renders real alpha transparency.
        let visual_32 = screen
            .allowed_depths
            .iter()
            .find(|d| d.depth == 32)
            .and_then(|d| {
                d.visuals
                    .iter()
                    .find(|v| v.class == VisualClass::TRUE_COLOR)
                    .map(|v| v.visual_id)
            });

        let (depth, visual_id, colormap_opt) = if let Some(vid) = visual_32 {
            let cmap = conn.generate_id()?;
            conn.create_colormap(ColormapAlloc::NONE, cmap, root, vid)?;
            (32u8, vid, Some(cmap))
        } else {
            (screen.root_depth, screen.root_visual, None)
        };

        let win = conn.generate_id()?;
        let mut aux = CreateWindowAux::new()
            .background_pixel(0)
            .border_pixel(0)
            .override_redirect(1);
        if let Some(cmap) = colormap_opt {
            aux = aux.colormap(cmap);
        }

        conn.create_window(
            depth,
            win,
            root,
            0,
            0,
            width.max(100),
            height.max(60),
            0,
            WindowClass::INPUT_OUTPUT,
            visual_id,
            &aux,
        )?;

        // Make window 100% click-through via XFixes empty INPUT shape region (never blocks PoE2 clicks!).
        if conn.xfixes_query_version(5, 0).is_ok() {
            if let Ok(region) = conn.generate_id() {
                let _ = conn.xfixes_create_region(region, &[]);
                let _ = conn.xfixes_set_window_shape_region(
                    win,
                    ShapeKind::INPUT,
                    0,
                    0,
                    region,
                );
                let _ = conn.xfixes_destroy_region(region);
            }
        }

        // Best-effort EWMH & SteamOS Gamescope overlay hints so compositors keep click-through
        // overlays above Path of Exile 2 without ever stealing keyboard/controller focus.
        apply_overlay_wm_hints(&conn, win);

        let gc = conn.generate_id()?;
        conn.create_gc(gc, win, &CreateGCAux::new())?;
        conn.flush()?;

        Ok(Self {
            conn,
            screen_num,
            window: win,
            gc,
            mapped: false,
            width,
            height,
        })
    }

    fn resolve_window_bounds(
        &self,
        cfg: &AppConfig,
        anchor: Option<GameWindowInfo>,
    ) -> (i32, i32, i32, i32) {
        let resolved = anchor.or_else(|| {
            find_game_window_x11(&self.conn, self.screen_num, &cfg.game_window_title)
                .ok()
                .flatten()
        });

        if let Some(g) = resolved {
            (g.x as i32, g.y as i32, g.width as i32, g.height as i32)
        } else {
            let screen = &self.conn.setup().roots[self.screen_num];
            (
                0,
                0,
                screen.width_in_pixels as i32,
                screen.height_in_pixels as i32,
            )
        }
    }

    fn compute_position(
        &self,
        cfg: &AppConfig,
        card_w: u16,
        card_h: u16,
        anchor: Option<GameWindowInfo>,
        tooltip_rect: Option<Rect>,
    ) -> (i32, i32) {
        let bounds = self.resolve_window_bounds(cfg, anchor);
        compute_card_xy(
            &cfg.overlay_position,
            bounds,
            card_w as i32,
            card_h as i32,
            tooltip_rect,
        )
    }

    fn show_surface(
        &mut self,
        cfg: &AppConfig,
        surface: &mut ImageSurface,
        anchor: Option<GameWindowInfo>,
        tooltip_rect: Option<Rect>,
    ) -> Result<()> {
        let w = surface.width() as u16;
        let h = surface.height() as u16;
        let (x, y) = self.compute_position(cfg, w, h, anchor, tooltip_rect);
        self.show_surface_at(surface, x, y)
    }

    fn show_surface_at(
        &mut self,
        surface: &mut ImageSurface,
        x: i32,
        y: i32,
    ) -> Result<()> {
        let w = surface.width() as u16;
        let h = surface.height() as u16;

        let resized = self.width != w || self.height != h;
        // CRITICAL for GNOME Mutter X11 compositor: when growing an already-mapped override-redirect
        // window (e.g. from the 470x85 "Analyzing..." pill to the 650x560 Comparison Card),
        // unmap -> configure -> map -> sync before put_image so Mutter allocates the full new backing buffer!
        if self.mapped && resized {
            self.conn.unmap_window(self.window)?;
            self.mapped = false;
        }

        self.width = w;
        self.height = h;
        self.conn.configure_window(
            self.window,
            &ConfigureWindowAux::new()
                .x(x)
                .y(y)
                .width(w as u32)
                .height(h as u32)
                .stack_mode(StackMode::ABOVE),
        )?;

        if !self.mapped {
            self.conn.map_window(self.window)?;
            self.mapped = true;
        }
        // Re-raise above target window (same trick as Exiled Exchange 2's ow_x11_raise_overlay)
        // and round-trip get_geometry so Xorg finishes allocating the new window size before put_image!
        self.conn.configure_window(
            self.window,
            &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
        )?;
        let _ = self.conn.get_geometry(self.window)?.reply();

        surface.flush();
        let stride = surface.stride() as usize;
        let data = surface.data()?;

        // Blit in safe horizontal strips so we never exceed X11 max request length.
        let max_bytes = self.conn.maximum_request_bytes().saturating_sub(256).max(65536);
        let rows_per_chunk = (max_bytes / stride.max(1)).clamp(1, h as usize);
        let depth = if self.has_depth32() { 32 } else { self.root_depth() };

        let mut row = 0usize;
        while row < h as usize {
            let chunk_rows = rows_per_chunk.min(h as usize - row);
            let start = row * stride;
            let end = (row + chunk_rows) * stride;
            self.conn.put_image(
                ImageFormat::Z_PIXMAP,
                self.window,
                self.gc,
                w,
                chunk_rows as u16,
                0,
                row as i16,
                0,
                depth,
                &data[start..end],
            )?;
            row += chunk_rows;
        }

        self.conn.flush()?;
        Ok(())
    }

    fn has_depth32(&self) -> bool {
        let screen = &self.conn.setup().roots[self.screen_num];
        screen.allowed_depths.iter().any(|d| d.depth == 32)
    }

    fn root_depth(&self) -> u8 {
        self.conn.setup().roots[self.screen_num].root_depth
    }

    fn hide(&mut self) {
        if self.mapped {
            let _ = self.conn.unmap_window(self.window);
            let _ = self.conn.flush();
            self.mapped = false;
        }
    }
}

/// Apply best-effort EWMH (`_NET_WM_WINDOW_TYPE_NOTIFICATION`, `_NET_WM_STATE_ABOVE`,
/// `_NET_WM_STATE_SKIP_TASKBAR`, `_NET_WM_STATE_SKIP_PAGER`) and SteamOS Gamescope
/// (`STEAM_OVERLAY`, `GAMESCOPE_EXTERNAL_OVERLAY`) X11 atom hints to the click-through overlay.
#[cfg(target_os = "linux")]
fn apply_overlay_wm_hints(conn: &RustConnection, win: Window) {
    let intern = |name: &[u8]| -> Option<u32> {
        conn.intern_atom(false, name)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.atom)
            .filter(|&a| a != x11rb::NONE)
    };

    if let (Some(prop_type), Some(val_notif)) = (
        intern(b"_NET_WM_WINDOW_TYPE"),
        intern(b"_NET_WM_WINDOW_TYPE_NOTIFICATION"),
    ) {
        let _ = conn.change_property32(
            PropMode::REPLACE,
            win,
            prop_type,
            AtomEnum::ATOM,
            &[val_notif],
        );
    }

    if let Some(prop_state) = intern(b"_NET_WM_STATE") {
        let mut states = Vec::with_capacity(3);
        if let Some(a) = intern(b"_NET_WM_STATE_ABOVE") {
            states.push(a);
        }
        if let Some(a) = intern(b"_NET_WM_STATE_SKIP_TASKBAR") {
            states.push(a);
        }
        if let Some(a) = intern(b"_NET_WM_STATE_SKIP_PAGER") {
            states.push(a);
        }
        if !states.is_empty() {
            let _ = conn.change_property32(
                PropMode::REPLACE,
                win,
                prop_state,
                AtomEnum::ATOM,
                &states,
            );
        }
    }

    for atom_name in [b"STEAM_OVERLAY".as_slice(), b"GAMESCOPE_EXTERNAL_OVERLAY".as_slice()] {
        if let Some(atom) = intern(atom_name) {
            let _ = conn.change_property32(
                PropMode::REPLACE,
                win,
                atom,
                AtomEnum::CARDINAL,
                &[1u32],
            );
        }
    }
}

#[cfg(target_os = "windows")]
struct NativeOverlayWindow {
    win: crate::win32_overlay::Win32LayeredWindow,
}

#[cfg(target_os = "windows")]
impl NativeOverlayWindow {
    fn create(width: u16, height: u16) -> Result<Self> {
        let win = crate::win32_overlay::Win32LayeredWindow::create(
            width as i32,
            height as i32,
            crate::win32_overlay::Win32InputMode::ClickThrough,
        )?;
        Ok(Self { win })
    }

    fn resolve_window_bounds(
        &self,
        cfg: &AppConfig,
        anchor: Option<GameWindowInfo>,
    ) -> (i32, i32, i32, i32) {
        let resolved = anchor.or_else(|| {
            find_game_window_win32(&cfg.game_window_title).ok().flatten()
        });
        if let Some(g) = resolved {
            (g.x as i32, g.y as i32, g.width as i32, g.height as i32)
        } else {
            let (sw, sh) = crate::win32_overlay::screen_size();
            (0, 0, sw, sh)
        }
    }

    fn show_surface(
        &mut self,
        cfg: &AppConfig,
        surface: &mut ImageSurface,
        anchor: Option<GameWindowInfo>,
        tooltip_rect: Option<Rect>,
    ) -> Result<()> {
        let w = surface.width();
        let h = surface.height();
        let bounds = self.resolve_window_bounds(cfg, anchor);
        let (x, y) = compute_card_xy(&cfg.overlay_position, bounds, w, h, tooltip_rect);
        self.show_surface_at(surface, x, y)
    }

    fn show_surface_at(
        &mut self,
        surface: &mut ImageSurface,
        x: i32,
        y: i32,
    ) -> Result<()> {
        let w = surface.width();
        let h = surface.height();
        surface.flush();
        let data = surface.data()?;
        self.win.blit_argb32(x, y, w, h, &data)
    }

    fn hide(&mut self) {
        self.win.hide();
    }
}

fn handle_overlay_command(
    cmd: OverlayCommand,
    cfg: &AppConfig,
    dark_mode: &mut bool,
    accent: &mut crate::theme::ThemeAccent,
    win: &mut NativeOverlayWindow,
    hide_at: &mut Option<Instant>,
) -> bool {
    match cmd {
        OverlayCommand::Shutdown => {
            win.hide();
            return false;
        }
        OverlayCommand::Hide => {
            win.hide();
            *hide_at = None;
        }
        OverlayCommand::SetTheme { dark, accent: acc } => {
            *dark_mode = dark;
            *accent = acc;
        }
        OverlayCommand::ShowStatus {
            title,
            subtitle,
            anchor,
            tooltip_rect,
            ttl,
        } => {
            let pal = ThemePalette::for_theme(*dark_mode, *accent);
            if let Ok(mut surf) = render_status_card(
                cfg.overlay_width as i32,
                cfg.overlay_opacity,
                &title,
                &subtitle,
                pal.accent,
                &pal,
            ) {
                let _ = win.show_surface(cfg, &mut surf, anchor, tooltip_rect);
                *hide_at = ttl.map(|d| Instant::now() + d);
            }
        }
        OverlayCommand::ShowError {
            title,
            message,
            anchor,
            tooltip_rect,
            ttl,
        } => {
            let pal = ThemePalette::for_theme(*dark_mode, *accent);
            if let Ok(mut surf) = render_status_card(
                cfg.overlay_width as i32,
                cfg.overlay_opacity,
                &title,
                &message,
                pal.bad,
                &pal,
            ) {
                let _ = win.show_surface(cfg, &mut surf, anchor, tooltip_rect);
                *hide_at = ttl.map(|d| Instant::now() + d);
            }
        }
        OverlayCommand::ShowVerdict {
            verdict,
            footer,
            anchor,
            tooltip_rect,
            ttl,
        } => {
            if let Ok(mut surf) = render_verdict_card_themed(
                cfg.overlay_width as i32,
                cfg.overlay_opacity,
                &verdict,
                &footer,
                *dark_mode,
                *accent,
            ) {
                let _ = win.show_surface(cfg, &mut surf, anchor, tooltip_rect);
                *hide_at = ttl.map(|d| Instant::now() + d);
            }
        }
        OverlayCommand::ShowStashCellHighlight {
            tab_name,
            col,
            row,
            is_quad,
            anchor,
            ttl,
        } => {
            let bounds = win.resolve_window_bounds(cfg, anchor);
            let cell_rect = compute_poe2_stash_cell_rect(bounds, col, row, is_quad);
            if let Ok((mut surf, sx, sy)) = render_stash_cell_highlight(
                &tab_name,
                col,
                row,
                is_quad,
                cell_rect,
                bounds,
                *dark_mode,
                *accent,
            ) {
                let _ = win.show_surface_at(&mut surf, sx, sy);
                let effective_ttl = if ttl.is_zero() {
                    Duration::from_secs(8)
                } else {
                    ttl
                };
                *hide_at = Some(Instant::now() + effective_ttl);
            }
        }
    }
    true
}

#[cfg(target_os = "linux")]
fn run_overlay_thread(
    cfg: AppConfig,
    mut dark_mode: bool,
    mut accent: crate::theme::ThemeAccent,
    rx: Receiver<OverlayCommand>,
) -> Result<()> {
    let mut win = NativeOverlayWindow::create(cfg.overlay_width, 140)?;
    let mut hide_at: Option<Instant> = None;

    loop {
        let next_cmd = match hide_at {
            Some(deadline) => {
                let now = Instant::now();
                if now >= deadline {
                    win.hide();
                    hide_at = None;
                    continue;
                }
                match rx.recv_timeout(deadline - now) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => {
                        win.hide();
                        hide_at = None;
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            None => match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => break,
            },
        };

        let Some(cmd) = next_cmd else {
            continue;
        };
        if !handle_overlay_command(cmd, &cfg, &mut dark_mode, &mut accent, &mut win, &mut hide_at) {
            break;
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn run_overlay_thread(
    cfg: AppConfig,
    mut dark_mode: bool,
    mut accent: crate::theme::ThemeAccent,
    rx: Receiver<OverlayCommand>,
    ready_tx: Sender<Result<u32>>,
) {
    use crate::win32_overlay::{
        current_thread_id, drain_win32_events, pump_messages, wait_for_messages,
    };

    let tid = current_thread_id();
    let mut win = match NativeOverlayWindow::create(cfg.overlay_width, 140) {
        Ok(w) => {
            let _ = ready_tx.send(Ok(tid));
            w
        }
        Err(e) => {
            let _ = ready_tx.send(Err(e));
            return;
        }
    };
    let mut hide_at: Option<Instant> = None;

    loop {
        let mut should_exit = false;
        loop {
            match rx.try_recv() {
                Ok(cmd) => {
                    if !handle_overlay_command(cmd, &cfg, &mut dark_mode, &mut accent, &mut win, &mut hide_at) {
                        should_exit = true;
                        break;
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    should_exit = true;
                    break;
                }
            }
        }
        if should_exit {
            break;
        }

        // Actively pump Win32 messages for this thread's top-level overlay HWND so Windows /
        // Explorer / installer broadcasts never stall waiting on an unpumped window queue.
        pump_messages();
        let _ = drain_win32_events();

        let timeout_ms = if let Some(deadline) = hide_at {
            let now = Instant::now();
            if now >= deadline {
                win.hide();
                hide_at = None;
                u32::MAX
            } else {
                deadline
                    .duration_since(now)
                    .as_millis()
                    .clamp(1, u32::MAX as u128) as u32
            }
        } else {
            u32::MAX
        };
        wait_for_messages(timeout_ms);
    }
}

/// Semantic verdict badge `(pill_bg, pill_border, accent_ink, label)` for Dark & Light themes.
fn verdict_badge_style(
    verdict: &str,
    category: &str,
    pal: &ThemePalette,
) -> (Rgb, Rgb, Rgb, &'static str) {
    if category.eq_ignore_ascii_case("QUEST_ITEM") || verdict.eq_ignore_ascii_case("QUEST") {
        return (pal.good_soft, pal.good_line, pal.good, "QUEST ITEM");
    }
    match verdict.to_uppercase().as_str() {
        "UPGRADE" => (pal.good_soft, pal.good_line, pal.good, "UPGRADE"),
        "CRAFTABLE" => (pal.accent_soft, pal.accent_line, pal.accent_strong, "CRAFTABLE"),
        "KEEP_FOR_LATER" => (pal.accent_soft, pal.accent_line, pal.violet, "KEEP FOR LATER"),
        "SIDEGRADE" => (pal.warn_soft, pal.warn_line, pal.warn, "SIDEGRADE"),
        "USE_NOW" => (pal.teal_soft, pal.accent_line, pal.teal, "USE NOW"),
        "KEEP" => (pal.warn_soft, pal.warn_line, pal.warn, "KEEP"),
        "INFO" => (pal.accent_soft, pal.accent_line, pal.accent_strong, "ITEM INFO"),
        "IDENTIFY_FIRST" => (pal.accent_soft, pal.accent_line, pal.accent_strong, "IDENTIFY FIRST"),
        "NOT_FOR_BUILD" => (pal.bad_soft, pal.bad_line, pal.bad, "NOT FOR BUILD"),
        _ => (pal.bad_soft, pal.bad_line, pal.bad, "SKIP"),
    }
}

fn make_pango_layout(cr: &CairoCtx, text: &str, font: &str, max_w_px: i32) -> pango::Layout {
    let layout = pangocairo::functions::create_layout(cr);
    #[cfg(target_os = "windows")]
    let fd = FontDescription::from_string(
        &font
            .replace("Cantarell", "Segoe UI")
            .replace("JetBrains Mono", "Consolas"),
    );
    #[cfg(not(target_os = "windows"))]
    let fd = FontDescription::from_string(font);
    layout.set_font_description(Some(&fd));
    layout.set_width(max_w_px * pango::SCALE);
    layout.set_wrap(WrapMode::WordChar);
    layout.set_ellipsize(EllipsizeMode::None);
    layout.set_text(text);
    layout
}

fn render_status_card(
    width: i32,
    opacity: f64,
    title: &str,
    subtitle: &str,
    accent: Rgb,
    pal: &ThemePalette,
) -> Result<ImageSurface> {
    let pad = 16.0;
    let content_w = (width as f64 - pad * 2.0).max(200.0) as i32;

    let scratch = ImageSurface::create(Format::ARgb32, 16, 16)?;
    let scr = CairoCtx::new(&scratch)?;
    let t_lay = make_pango_layout(&scr, title, "Cantarell Bold 11.5", content_w);
    let s_lay = make_pango_layout(&scr, subtitle, "Cantarell 9.8", content_w);
    let (_, th) = t_lay.pixel_size();
    let (_, sh) = s_lay.pixel_size();
    let height = ((pad * 2.0) as i32 + th + 6 + sh).clamp(72, 220);

    let surface = ImageSurface::create(Format::ARgb32, width, height)?;
    let cr = CairoCtx::new(&surface)?;

    cr.set_operator(cairo::Operator::Clear);
    cr.paint()?;
    cr.set_operator(cairo::Operator::Over);

    let alpha = opacity.clamp(0.75, 0.98);
    draw_window_frame(&cr, width, height, alpha, pal, Some(pal.line), false)?;

    rounded_rect(&cr, 8.0, 12.0, 3.5, height as f64 - 24.0, 1.8);
    cr.set_source_rgba(accent.0, accent.1, accent.2, 0.98);
    cr.fill()?;

    let t_lay = make_pango_layout(&cr, title, "Cantarell Bold 11.5", content_w - 8);
    cr.move_to(pad + 6.0, pad);
    cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, 1.0);
    pangocairo::functions::show_layout(&cr, &t_lay);

    let s_lay = make_pango_layout(&cr, subtitle, "Cantarell 9.8", content_w - 8);
    cr.move_to(pad + 6.0, pad + th as f64 + 6.0);
    cr.set_source_rgba(pal.ink_2.0, pal.ink_2.1, pal.ink_2.2, 1.0);
    pangocairo::functions::show_layout(&cr, &s_lay);

    Ok(surface)
}

#[allow(dead_code)]
pub fn render_verdict_card(
    base_width: i32,
    opacity: f64,
    verdict: &ItemVerdict,
    footer: &str,
    dark_mode: bool,
) -> Result<ImageSurface> {
    render_verdict_card_themed(
        base_width,
        opacity,
        verdict,
        footer,
        dark_mode,
        crate::theme::ThemeAccent::Blue,
    )
}

pub fn render_verdict_card_themed(
    base_width: i32,
    opacity: f64,
    verdict: &ItemVerdict,
    footer: &str,
    dark_mode: bool,
    accent: crate::theme::ThemeAccent,
) -> Result<ImageSurface> {
    let pal = ThemePalette::for_theme(dark_mode, accent);
    if let Some(ref cmp) = verdict.comparison {
        let cmp_width = base_width.max(650);
        return render_comparison_card(cmp_width, opacity, verdict, cmp, footer, &pal);
    }
    render_compact_card(base_width, opacity, verdict, footer, &pal)
}

fn render_comparison_card(
    width: i32,
    opacity: f64,
    verdict: &ItemVerdict,
    cmp: &ItemComparison,
    footer: &str,
    pal: &ThemePalette,
) -> Result<ImageSurface> {
    let pad = 16.0;
    let col_gap = 12.0;
    let content_w = (width as f64 - pad * 2.0).max(520.0);
    let col_w = ((content_w - col_gap) / 2.0).floor();
    let col_text_w = (col_w - 20.0) as i32;
    let (pill_bg, pill_bd, accent, badge_label) =
        verdict_badge_style(&verdict.verdict, &verdict.item_category, pal);

    let scratch = ImageSurface::create(Format::ARgb32, 16, 16)?;
    let scr = CairoCtx::new(&scratch)?;

    let badge_lay = make_pango_layout(&scr, badge_label, "Cantarell Bold 9.8", content_w as i32);
    let (badge_tw, badge_th) = badge_lay.pixel_size();
    let top_row_h = (badge_th + 10).max(26);

    let head_lay = make_pango_layout(&scr, &verdict.headline, "Cantarell Bold 11.5", content_w as i32);
    let (_, head_h) = head_lay.pixel_size();

    let eq_name_lay = make_pango_layout(&scr, &cmp.equipped_name, "Cantarell Bold 9.8", col_text_w);
    let eq_name_h = eq_name_lay.pixel_size().1;
    let mut eq_stat_hs = Vec::new();
    for st in &cmp.equipped_stats {
        let l = make_pango_layout(&scr, &format!("• {st}"), "Cantarell 9.3", col_text_w);
        eq_stat_hs.push(l.pixel_size().1);
    }
    let eq_h = 26 + eq_name_h + 8 + eq_stat_hs.iter().sum::<i32>() + (eq_stat_hs.len() as i32 * 4) + 10;

    let cand_name_lay = make_pango_layout(&scr, &cmp.candidate_name, "Cantarell Bold 9.8", col_text_w);
    let cand_name_h = cand_name_lay.pixel_size().1;
    let mut cand_stat_hs = Vec::new();
    for st in &cmp.candidate_stats {
        let l = make_pango_layout(&scr, &format!("• {st}"), "Cantarell 9.3", col_text_w);
        cand_stat_hs.push(l.pixel_size().1);
    }
    let cand_h = 26 + cand_name_h + 8 + cand_stat_hs.iter().sum::<i32>() + (cand_stat_hs.len() as i32 * 4) + 10;
    let panel_h = eq_h.max(cand_h).max(100);

    let green_diffs: Vec<&crate::llm::ComparisonStatDiff> = cmp
        .diffs
        .iter()
        .filter(|d| d.direction == "better" && !d.delta.eq_ignore_ascii_case("same"))
        .collect();
    let red_diffs: Vec<&crate::llm::ComparisonStatDiff> = cmp
        .diffs
        .iter()
        .filter(|d| d.direction == "worse" && !d.delta.eq_ignore_ascii_case("same"))
        .collect();
    let other_diffs: Vec<&crate::llm::ComparisonStatDiff> = cmp
        .diffs
        .iter()
        .filter(|d| {
            d.direction != "better"
                && d.direction != "worse"
                && !d.delta.eq_ignore_ascii_case("same")
        })
        .collect();

    let col1_w = (content_w * 0.28) as i32;
    let col2_x = pad + content_w * 0.31;
    let col2_w = (content_w * 0.37) as i32;
    let col3_w = (content_w * 0.29) as i32;

    let measure_group = |group: &[&crate::llm::ComparisonStatDiff]| -> Vec<i32> {
        group
            .iter()
            .map(|d| {
                let h1 = make_pango_layout(&scr, &d.stat, "Cantarell Bold 9.3", col1_w)
                    .pixel_size()
                    .1;
                let vs_txt = format!("{}  →  {}", d.equipped, d.candidate);
                let h2 = make_pango_layout(&scr, &vs_txt, "JetBrains Mono 8.6", col2_w)
                    .pixel_size()
                    .1;
                let h3 = make_pango_layout(&scr, &d.delta, "JetBrains Mono Bold 8.6", col3_w)
                    .pixel_size()
                    .1;
                h1.max(h2).max(h3) + 9
            })
            .collect()
    };

    let green_hs = measure_group(&green_diffs);
    let red_hs = measure_group(&red_diffs);
    let other_hs = measure_group(&other_diffs);

    let green_sec_h = if green_diffs.is_empty() { 0 } else { 22 + green_hs.iter().sum::<i32>() + 6 };
    let red_sec_h = if red_diffs.is_empty() { 0 } else { 22 + red_hs.iter().sum::<i32>() + 6 };
    let other_sec_h = if other_diffs.is_empty() { 0 } else { 22 + other_hs.iter().sum::<i32>() + 6 };

    let has_any_diffs = !green_diffs.is_empty() || !red_diffs.is_empty() || !other_diffs.is_empty();
    let mut diffs_inner_h = 0;
    if !has_any_diffs {
        diffs_inner_h = 28;
    } else {
        let mut secs = 0;
        if green_sec_h > 0 {
            diffs_inner_h += green_sec_h;
            secs += 1;
        }
        if red_sec_h > 0 {
            if secs > 0 { diffs_inner_h += 8; }
            diffs_inner_h += red_sec_h;
            secs += 1;
        }
        if other_sec_h > 0 {
            if secs > 0 { diffs_inner_h += 8; }
            diffs_inner_h += other_sec_h;
        }
    }
    let diffs_block_h = 28 + diffs_inner_h + 10;

    let tip_text = format!("Tip: {}", verdict.tip);
    let tip_lay = make_pango_layout(&scr, &tip_text, "Cantarell Bold 9.6", content_w as i32 - 20);
    let (_, tip_th) = tip_lay.pixel_size();
    let tip_box_h = tip_th + 14;

    let foot_lay = make_pango_layout(&scr, footer, "Cantarell 8.6", content_w as i32);
    let (_, foot_h) = foot_lay.pixel_size();

    let total_h = (pad as i32)
        + top_row_h
        + 8
        + head_h
        + 10
        + panel_h
        + 10
        + diffs_block_h
        + 10
        + tip_box_h
        + 8
        + foot_h
        + (pad as i32);
    let height = total_h.clamp(240, 920);

    let surface = ImageSurface::create(Format::ARgb32, width, height)?;
    let cr = CairoCtx::new(&surface)?;
    cr.set_operator(cairo::Operator::Clear);
    cr.paint()?;
    cr.set_operator(cairo::Operator::Over);

    let alpha = opacity.clamp(0.84, 0.98);
    draw_window_frame(&cr, width, height, alpha, pal, Some(pal.line), false)?;

    let mut y = pad;

    // Semantic verdict pill
    let pill_w = (badge_tw + 22) as f64;
    let pill_h = top_row_h as f64;
    draw_card_surface(&cr, pad, y, pill_w, pill_h, pill_bg, pill_bd, pill_h / 2.0)?;

    let b_lay = make_pango_layout(&cr, badge_label, "Cantarell Bold 9.8", content_w as i32);
    cr.move_to(pad + 11.0, y + (pill_h - badge_th as f64) / 2.0);
    cr.set_source_rgba(accent.0, accent.1, accent.2, 1.0);
    pangocairo::functions::show_layout(&cr, &b_lay);

    let right_meta = if verdict.score > 0 {
        format!("COMPARE  ·  {}  ·  {}/10", verdict.slot, verdict.score)
    } else {
        format!("COMPARE  ·  {}", verdict.slot)
    };
    let meta_lay = make_pango_layout(&cr, &right_meta, "JetBrains Mono Bold 8.8", content_w as i32);
    let (mw, mh) = meta_lay.pixel_size();
    let meta_x = (width as f64 - pad - mw as f64).max(pad + pill_w + 10.0);
    let meta_y = y + (pill_h - mh as f64) / 2.0;
    cr.move_to(meta_x, meta_y);
    cr.set_source_rgba(pal.ink_2.0, pal.ink_2.1, pal.ink_2.2, 1.0);
    pangocairo::functions::show_layout(&cr, &meta_lay);
    y += pill_h + 8.0;

    let h_lay = make_pango_layout(&cr, &verdict.headline, "Cantarell Bold 11.5", content_w as i32);
    cr.move_to(pad, y);
    cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, 1.0);
    pangocairo::functions::show_layout(&cr, &h_lay);
    y += head_h as f64 + 10.0;

    // ---- SIDE-BY-SIDE CARDS (LEFT: EQUIPPED | RIGHT: HIGHLIGHTED) ----
    let left_x = pad;
    let right_x = pad + col_w + col_gap;
    let ph = panel_h as f64;

    draw_card_surface(&cr, left_x, y, col_w, ph, pal.surface, pal.line, 2.5)?;
    rounded_rect(&cr, left_x + 1.0, y + 1.0, col_w - 2.0, 22.0, 2.0);
    cr.set_source_rgba(pal.surface_2.0, pal.surface_2.1, pal.surface_2.2, 0.96);
    cr.fill()?;
    let eq_hdr = make_pango_layout(&cr, "CURRENTLY EQUIPPED", "Cantarell Bold 7.8", col_text_w);
    cr.move_to(left_x + 10.0, y + 5.0);
    cr.set_source_rgba(pal.ink_3.0, pal.ink_3.1, pal.ink_3.2, 1.0);
    pangocairo::functions::show_layout(&cr, &eq_hdr);

    let mut ly = y + 27.0;
    let eq_nl = make_pango_layout(&cr, &cmp.equipped_name, "Cantarell Bold 9.8", col_text_w);
    cr.move_to(left_x + 10.0, ly);
    cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, 1.0);
    pangocairo::functions::show_layout(&cr, &eq_nl);
    ly += eq_name_h as f64 + 6.0;

    for (idx, st) in cmp.equipped_stats.iter().enumerate() {
        let sl = make_pango_layout(&cr, &format!("• {st}"), "Cantarell 9.3", col_text_w);
        cr.move_to(left_x + 10.0, ly);
        cr.set_source_rgba(pal.ink_2.0, pal.ink_2.1, pal.ink_2.2, 1.0);
        pangocairo::functions::show_layout(&cr, &sl);
        ly += eq_stat_hs[idx] as f64 + 4.0;
    }

    draw_card_surface(&cr, right_x, y, col_w, ph, pal.surface, pill_bd, 2.5)?;
    rounded_rect(&cr, right_x + 1.0, y + 1.0, col_w - 2.0, 22.0, 2.0);
    cr.set_source_rgba(pill_bg.0, pill_bg.1, pill_bg.2, 0.96);
    cr.fill()?;
    let cand_hdr = make_pango_layout(&cr, "HIGHLIGHTED ITEM", "Cantarell Bold 7.8", col_text_w);
    cr.move_to(right_x + 10.0, y + 5.0);
    cr.set_source_rgba(accent.0, accent.1, accent.2, 1.0);
    pangocairo::functions::show_layout(&cr, &cand_hdr);
    if let Some(ref ptxt) = verdict.inline_price {
        let play = make_pango_layout(&cr, ptxt, "JetBrains Mono Bold 7.8", col_text_w);
        let (pw, ph_t) = play.pixel_size();
        let tag_w = pw as f64 + 12.0;
        let tag_h = (ph_t as f64 + 4.0).max(16.0);
        let tag_x = (right_x + col_w - 8.0 - tag_w).max(right_x + 118.0);
        let tag_y = y + (22.0 - tag_h) / 2.0 + 1.0;
        draw_card_surface(&cr, tag_x, tag_y, tag_w, tag_h, pal.warn_soft, pal.warn_line, 4.0)?;
        cr.move_to(tag_x + 6.0, tag_y + (tag_h - ph_t as f64) / 2.0);
        cr.set_source_rgba(pal.warn.0, pal.warn.1, pal.warn.2, 1.0);
        pangocairo::functions::show_layout(&cr, &play);
    }

    let mut ry = y + 27.0;
    let cand_nl = make_pango_layout(&cr, &cmp.candidate_name, "Cantarell Bold 9.8", col_text_w);
    cr.move_to(right_x + 10.0, ry);
    cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, 1.0);
    pangocairo::functions::show_layout(&cr, &cand_nl);
    ry += cand_name_h as f64 + 6.0;

    for (idx, st) in cmp.candidate_stats.iter().enumerate() {
        let sl = make_pango_layout(&cr, &format!("• {st}"), "Cantarell 9.3", col_text_w);
        cr.move_to(right_x + 10.0, ry);
        cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, 0.92);
        pangocairo::functions::show_layout(&cr, &sl);
        ry += cand_stat_hs[idx] as f64 + 4.0;
    }

    y += ph + 10.0;

    // ---- FOCUSED STAT COMPARISON (EQUIPPED → NEW), NO "SAME" ROWS, GREEN & RED SEGREGATED ----
    draw_card_surface(&cr, pad, y, content_w, diffs_block_h as f64, pal.surface, pal.line, 2.5)?;
    draw_section_header(&cr, pad, y, content_w, 22.0, pal)?;

    let dh = make_pango_layout(
        &cr,
        "▾ STAT COMPARISON (EQUIPPED → NEW)",
        "Cantarell Bold 8.0",
        content_w as i32,
    );
    cr.move_to(pad + 10.0, y + 4.5);
    let hdr_col = if pal.is_dark() { pal.warn } else { pal.ink_2 };
    cr.set_source_rgba(hdr_col.0, hdr_col.1, hdr_col.2, 1.0);
    pangocairo::functions::show_layout(&cr, &dh);

    let mut dy = y + 26.0;

    let draw_diff_group = |cr: &CairoCtx,
                           dy: &mut f64,
                           label: &str,
                           group: &[&crate::llm::ComparisonStatDiff],
                           row_hs: &[i32],
                           sec_h: i32,
                           bg_rgb: Rgb,
                           border_rgb: Rgb,
                           hdr_rgb: Rgb,
                           delta_rgb: Rgb|
     -> Result<()> {
        let gx = pad + 8.0;
        let gw = content_w - 16.0;
        let gh = sec_h as f64;

        draw_card_surface(cr, gx, *dy, gw, gh, bg_rgb, border_rgb, 8.0)?;

        rounded_rect(cr, gx + 2.0, *dy + 5.0, 3.0, (gh - 10.0).max(8.0), 1.5);
        cr.set_source_rgba(hdr_rgb.0, hdr_rgb.1, hdr_rgb.2, 0.96);
        cr.fill()?;

        let gl = make_pango_layout(cr, label, "Cantarell Bold 7.8", (gw - 20.0) as i32);
        cr.move_to(gx + 11.0, *dy + 5.0);
        cr.set_source_rgba(hdr_rgb.0, hdr_rgb.1, hdr_rgb.2, 1.0);
        pangocairo::functions::show_layout(cr, &gl);

        let mut ry = *dy + 22.0;
        for (i, d) in group.iter().enumerate() {
            let row_h = row_hs[i] as f64;
            if i % 2 == 1 {
                rounded_rect(cr, gx + 6.0, ry - 1.0, gw - 12.0, row_h, 4.0);
                cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, 0.035);
                cr.fill()?;
            }

            let st_l = make_pango_layout(cr, &d.stat, "Cantarell Bold 9.3", col1_w);
            cr.move_to(gx + 11.0, ry + 3.0);
            cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, 1.0);
            pangocairo::functions::show_layout(cr, &st_l);

            let vs_txt = format!("{}  →  {}", d.equipped, d.candidate);
            let vs_l = make_pango_layout(cr, &vs_txt, "JetBrains Mono 8.6", col2_w);
            cr.move_to(col2_x, ry + 3.5);
            cr.set_source_rgba(pal.ink_2.0, pal.ink_2.1, pal.ink_2.2, 1.0);
            pangocairo::functions::show_layout(cr, &vs_l);

            let dl = make_pango_layout(cr, &d.delta, "JetBrains Mono Bold 8.6", col3_w);
            let dw = dl.pixel_size().0 as f64;
            cr.move_to(
                (gx + gw - 10.0 - dw).max(col2_x + col2_w as f64),
                ry + 3.5,
            );
            cr.set_source_rgba(delta_rgb.0, delta_rgb.1, delta_rgb.2, 1.0);
            pangocairo::functions::show_layout(cr, &dl);

            ry += row_h;
        }
        *dy += gh;
        Ok(())
    };

    if !has_any_diffs {
        let nl = make_pango_layout(
            &cr,
            "No stat differences between equipped and highlighted item",
            "Cantarell 9.3",
            (content_w - 20.0) as i32,
        );
        cr.move_to(pad + 12.0, dy + 4.0);
        cr.set_source_rgba(pal.ink_3.0, pal.ink_3.1, pal.ink_3.2, 1.0);
        pangocairo::functions::show_layout(&cr, &nl);
    } else {
        let mut drew_any = false;
        if !green_diffs.is_empty() {
            draw_diff_group(
                &cr,
                &mut dy,
                "▲ BETTER / GAINS",
                &green_diffs,
                &green_hs,
                green_sec_h,
                pal.good_soft,
                pal.good_line,
                pal.good,
                pal.good,
            )?;
            drew_any = true;
        }
        if !red_diffs.is_empty() {
            if drew_any { dy += 8.0; }
            draw_diff_group(
                &cr,
                &mut dy,
                "▼ WORSE / LOSSES",
                &red_diffs,
                &red_hs,
                red_sec_h,
                pal.bad_soft,
                pal.bad_line,
                pal.bad,
                pal.bad,
            )?;
            drew_any = true;
        }
        if !other_diffs.is_empty() {
            if drew_any { dy += 8.0; }
            draw_diff_group(
                &cr,
                &mut dy,
                "• ITEM STATS (EQUIPPED NOT SCANNED YET)",
                &other_diffs,
                &other_hs,
                other_sec_h,
                pal.surface_2,
                pal.line_2,
                pal.ink_2,
                pal.ink,
            )?;
        }
    }
    y += diffs_block_h as f64 + 10.0;

    draw_card_surface(&cr, pad, y, content_w, tip_box_h as f64, pal.accent_soft, pal.accent_line, 8.0)?;
    let tl = make_pango_layout(&cr, &tip_text, "Cantarell Bold 9.6", content_w as i32 - 20);
    cr.move_to(pad + 10.0, y + 7.0);
    cr.set_source_rgba(pal.accent_strong.0, pal.accent_strong.1, pal.accent_strong.2, 1.0);
    pangocairo::functions::show_layout(&cr, &tl);
    y += tip_box_h as f64 + 8.0;

    let fl = make_pango_layout(&cr, footer, "Cantarell 8.6", content_w as i32);
    cr.move_to(pad, y);
    cr.set_source_rgba(pal.ink_3.0, pal.ink_3.1, pal.ink_3.2, 1.0);
    pangocairo::functions::show_layout(&cr, &fl);

    Ok(surface)
}

fn render_compact_card(
    width: i32,
    opacity: f64,
    verdict: &ItemVerdict,
    footer: &str,
    pal: &ThemePalette,
) -> Result<ImageSurface> {
    let pad = 16.0;
    let content_w = (width as f64 - pad * 2.0).max(240.0) as i32;
    let (pill_bg, pill_bd, accent, badge_label) =
        verdict_badge_style(&verdict.verdict, &verdict.item_category, pal);
    let is_not_for_build = verdict.verdict.eq_ignore_ascii_case("NOT_FOR_BUILD");

    let scratch = ImageSurface::create(Format::ARgb32, 16, 16)?;
    let scr = CairoCtx::new(&scratch)?;

    let badge_lay = make_pango_layout(&scr, badge_label, "Cantarell Bold 9.8", content_w);
    let (badge_tw, badge_th) = badge_lay.pixel_size();
    let top_row_h = (badge_th + 10).max(26);

    let head_w = if is_not_for_build { content_w - 22 } else { content_w };
    let head_lay = make_pango_layout(&scr, &verdict.headline, "Cantarell Bold 11.5", head_w);
    let (_, head_h) = head_lay.pixel_size();
    let head_block_h = if is_not_for_build { head_h + 16 } else { head_h };

    let mut bullet_heights = Vec::new();
    for r in &verdict.reasons {
        let bl = make_pango_layout(&scr, &format!("•  {r}"), "Cantarell 10", content_w - 4);
        bullet_heights.push(bl.pixel_size().1);
    }
    let bullets_total_h: i32 = bullet_heights.iter().sum::<i32>()
        + (bullet_heights.len().saturating_sub(1) as i32 * 6);

    let tip_prefix = if is_not_for_build || verdict.verdict.eq_ignore_ascii_case("IDENTIFY_FIRST") {
        "Suggestion: "
    } else {
        "Tip: "
    };
    let tip_text = format!("{tip_prefix}{}", verdict.tip);
    let tip_lay = make_pango_layout(&scr, &tip_text, "Cantarell Bold 10", content_w - 20);
    let (_, tip_th) = tip_lay.pixel_size();
    let tip_box_h = tip_th + 16;

    let foot_lay = make_pango_layout(&scr, footer, "Cantarell 8.6", content_w);
    let (_, foot_h) = foot_lay.pixel_size();

    let total_h = (pad as i32)
        + top_row_h
        + 10
        + head_block_h
        + 12
        + 2
        + 10
        + bullets_total_h
        + 12
        + tip_box_h
        + 10
        + foot_h
        + (pad as i32);
    let height = total_h.clamp(160, 680);

    let surface = ImageSurface::create(Format::ARgb32, width, height)?;
    let cr = CairoCtx::new(&surface)?;

    cr.set_operator(cairo::Operator::Clear);
    cr.paint()?;
    cr.set_operator(cairo::Operator::Over);

    let alpha = opacity.clamp(0.84, 0.98);
    draw_window_frame(
        &cr,
        width,
        height,
        alpha,
        pal,
        Some(if is_not_for_build { pal.bad } else { pal.line }),
        is_not_for_build,
    )?;

    let mut y = pad;

    let pill_w = (badge_tw + 22) as f64;
    let pill_h = top_row_h as f64;
    draw_card_surface(&cr, pad, y, pill_w, pill_h, pill_bg, pill_bd, pill_h / 2.0)?;

    let b_lay = make_pango_layout(&cr, badge_label, "Cantarell Bold 9.8", content_w);
    cr.move_to(pad + 11.0, y + (pill_h - badge_th as f64) / 2.0);
    cr.set_source_rgba(accent.0, accent.1, accent.2, 1.0);
    pangocairo::functions::show_layout(&cr, &b_lay);

    let right_meta = if verdict.score > 0 {
        format!("{}  ·  {}/10", verdict.slot, verdict.score)
    } else {
        verdict.slot.clone()
    };
    let meta_lay = make_pango_layout(&cr, &right_meta, "JetBrains Mono Bold 8.8", content_w);
    let (mw, mh) = meta_lay.pixel_size();
    let meta_x = (width as f64 - pad - mw as f64).max(pad + pill_w + 10.0);
    let meta_y = y + (pill_h - mh as f64) / 2.0;
    cr.move_to(meta_x, meta_y);
    cr.set_source_rgba(pal.ink_2.0, pal.ink_2.1, pal.ink_2.2, 1.0);
    pangocairo::functions::show_layout(&cr, &meta_lay);

    if let Some(ref ptxt) = verdict.inline_price {
        let play = make_pango_layout(&cr, ptxt, "JetBrains Mono Bold 8.2", content_w);
        let (pw, ph_t) = play.pixel_size();
        let tag_w = pw as f64 + 14.0;
        let tag_h = (ph_t as f64 + 6.0).max(20.0);
        let tag_x = pad + pill_w + 8.0;
        if tag_x + tag_w + 8.0 <= meta_x {
            let tag_y = y + (pill_h - tag_h) / 2.0;
            draw_card_surface(&cr, tag_x, tag_y, tag_w, tag_h, pal.warn_soft, pal.warn_line, 4.5)?;
            cr.move_to(tag_x + 7.0, tag_y + (tag_h - ph_t as f64) / 2.0);
            cr.set_source_rgba(pal.warn.0, pal.warn.1, pal.warn.2, 1.0);
            pangocairo::functions::show_layout(&cr, &play);
        }
    }

    y += pill_h + 10.0;

    if is_not_for_build {
        draw_card_surface(&cr, pad, y, content_w as f64, head_block_h as f64, pal.bad_soft, pal.bad_line, 8.0)?;
        rounded_rect(&cr, pad + 2.0, y + 4.0, 3.5, head_block_h as f64 - 8.0, 1.8);
        cr.set_source_rgba(pal.bad.0, pal.bad.1, pal.bad.2, 1.0);
        cr.fill()?;

        let h_lay = make_pango_layout(&cr, &verdict.headline, "Cantarell Bold 11.5", head_w);
        cr.move_to(pad + 12.0, y + 8.0);
        cr.set_source_rgba(pal.bad.0, pal.bad.1, pal.bad.2, 1.0);
        pangocairo::functions::show_layout(&cr, &h_lay);
        y += head_block_h as f64 + 12.0;
    } else {
        let h_lay = make_pango_layout(&cr, &verdict.headline, "Cantarell Bold 11.5", content_w);
        cr.move_to(pad, y);
        cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, 1.0);
        pangocairo::functions::show_layout(&cr, &h_lay);
        y += head_h as f64 + 12.0;
    }

    draw_divider(&cr, pad, width as f64 - pad, y, pal)?;
    y += 10.0;

    for (idx, r) in verdict.reasons.iter().enumerate() {
        let bl = make_pango_layout(&cr, &format!("•  {r}"), "Cantarell 10", content_w - 4);
        cr.move_to(pad + 2.0, y);
        cr.set_source_rgba(pal.ink_2.0, pal.ink_2.1, pal.ink_2.2, 1.0);
        pangocairo::functions::show_layout(&cr, &bl);
        y += bullet_heights[idx] as f64 + 6.0;
    }
    y += 6.0;

    let (tbg, tbd, tcol) = if is_not_for_build {
        (pal.warn_soft, pal.warn_line, pal.warn)
    } else {
        (pal.accent_soft, pal.accent_line, pal.accent_strong)
    };
    draw_card_surface(&cr, pad, y, content_w as f64, tip_box_h as f64, tbg, tbd, 8.0)?;
    let tl = make_pango_layout(&cr, &tip_text, "Cantarell Bold 10", content_w - 20);
    cr.move_to(pad + 10.0, y + 8.0);
    cr.set_source_rgba(tcol.0, tcol.1, tcol.2, 1.0);
    pangocairo::functions::show_layout(&cr, &tl);
    y += tip_box_h as f64 + 10.0;

    let fl = make_pango_layout(&cr, footer, "Cantarell 8.6", content_w);
    cr.move_to(pad, y);
    cr.set_source_rgba(pal.ink_3.0, pal.ink_3.1, pal.ink_3.2, 1.0);
    pangocairo::functions::show_layout(&cr, &fl);

    Ok(surface)
}

/// Compute the screen-space `(x, y, w, h)` pixel rectangle of a single Path of Exile 2 stash cell.
///
/// Path of Exile 2 anchors the stash panel to the left edge of the game window and scales the
/// square `12×12` Standard / `24×24` Quad grid proportionally with window height `bh`
/// (`1080p` baseline: left origin `+16px`, top origin `+161px`, grid size `633×633px`), so cell
/// coordinates stay aligned on 1080p, 1440p, 4K, and 21:9 ultrawide monitors.
/// `col` and `row` are 1-indexed (`1..=12` Standard, `1..=24` Quad) and clamped safely.
#[allow(dead_code)]
pub(crate) fn compute_poe2_stash_cell_rect(
    win: (i32, i32, i32, i32),
    col: u32,
    row: u32,
    is_quad: bool,
) -> (i32, i32, i32, i32) {
    let (bx, by, bw, bh) = win;
    let safe_bh = bh.max(1) as f64;
    let safe_bw = bw.max(1) as f64;
    let scale = safe_bh / 1080.0;

    let grid_left = 16.0 * scale;
    let grid_top = 161.0 * scale;
    let max_grid_w = (safe_bw - grid_left - 8.0).max(24.0);
    let max_grid_h = (safe_bh - grid_top - 8.0).max(24.0);
    let grid_size = (633.0 * scale).min(max_grid_w).min(max_grid_h);

    let cells = if is_quad { 24u32 } else { 12u32 };
    let c_idx = col.clamp(1, cells) - 1;
    let r_idx = row.clamp(1, cells) - 1;

    let cell_f = grid_size / (cells as f64);
    let x0 = (bx as f64 + grid_left + (c_idx as f64) * cell_f).round() as i32;
    let y0 = (by as f64 + grid_top + (r_idx as f64) * cell_f).round() as i32;
    let x1 = (bx as f64 + grid_left + ((c_idx + 1) as f64) * cell_f).round() as i32;
    let y1 = (by as f64 + grid_top + ((r_idx + 1) as f64) * cell_f).round() as i32;

    (x0, y0, (x1 - x0).max(4), (y1 - y0).max(4))
}

/// Render a 100% click-through Cairo ARGB32 stash cell beacon with corner brackets, subtle luminous
/// perimeter, and a compact `"Tab (col, row)"` floating pill positioned above (or below near top
/// edge) the exact stash cell. Returns `(surface, screen_x, screen_y)`.
#[allow(clippy::too_many_arguments, dead_code)]
pub(crate) fn render_stash_cell_highlight(
    tab_name: &str,
    col: u32,
    row: u32,
    is_quad: bool,
    cell_rect: (i32, i32, i32, i32),
    win_bounds: (i32, i32, i32, i32),
    dark_mode: bool,
    accent: crate::theme::ThemeAccent,
) -> Result<(ImageSurface, i32, i32)> {
    let pal = ThemePalette::for_theme(dark_mode, accent);
    let (cx, cy, cw_i, ch_i) = cell_rect;
    let cw = cw_i.max(12);
    let ch = ch_i.max(12);
    let (bx, by, bw, bh) = win_bounds;

    let clean_tab: String = {
        let trimmed = tab_name.trim();
        let base = if trimmed.is_empty() { "Stash" } else { trimmed };
        let chars: Vec<char> = base.chars().collect();
        if chars.len() > 22 {
            let mut s: String = chars[..21].iter().collect();
            s.push('…');
            s
        } else {
            base.to_string()
        }
    };
    let coords_text = if is_quad {
        format!("({col}, {row}) 24×24")
    } else {
        format!("({col}, {row})")
    };

    // Measure compact pill text dimensions on a scratch Cairo context.
    let scratch = ImageSurface::create(Format::ARgb32, 16, 16)?;
    let scr = CairoCtx::new(&scratch)?;
    let tab_lay = make_pango_layout(&scr, &clean_tab, "Cantarell Bold 8.6", 200);
    let coord_lay = make_pango_layout(&scr, &coords_text, "JetBrains Mono Bold 8.2", 140);
    let (tab_w, tab_h) = tab_lay.pixel_size();
    let (coord_w, coord_h) = coord_lay.pixel_size();

    let pill_pad_x = 8i32;
    let pill_gap_txt = 6i32;
    let pill_w = (pill_pad_x * 2 + tab_w + pill_gap_txt + coord_w).clamp(84, 300);
    let pill_h = (tab_h.max(coord_h) + 8).clamp(22, 28);
    let pill_cell_gap = 6i32;
    let halo = 8i32;

    // Prefer floating pill directly above the cell; flip below only if clipped at top of window.
    let pill_above_y = cy - pill_cell_gap - pill_h;
    let pill_y_screen = if pill_above_y >= by + 4 {
        pill_above_y
    } else {
        (cy + ch + pill_cell_gap).min((by + bh - pill_h - 4).max(by + 4))
    };
    let ideal_pill_x = cx + (cw - pill_w) / 2;
    let max_pill_x = (bx + bw - pill_w - 4).max(bx + 4);
    let pill_x_screen = ideal_pill_x.clamp(bx + 4, max_pill_x);

    // Union surface bounds of padded cell + floating pill so cell lands pixel-exact on screen.
    let min_x = (cx - halo).min(pill_x_screen - 2);
    let min_y = (cy - halo).min(pill_y_screen - 2);
    let max_x = (cx + cw + halo).max(pill_x_screen + pill_w + 2);
    let max_y = (cy + ch + halo).max(pill_y_screen + pill_h + 2);

    let surf_w = (max_x - min_x).max(32);
    let surf_h = (max_y - min_y).max(32);

    let surface = ImageSurface::create(Format::ARgb32, surf_w, surf_h)?;
    let cr = CairoCtx::new(&surface)?;
    cr.set_operator(cairo::Operator::Clear);
    cr.paint()?;
    cr.set_operator(cairo::Operator::Over);

    // Local coordinates inside the transparent ARGB32 surface.
    let lx = (cx - min_x) as f64;
    let ly = (cy - min_y) as f64;
    let lw = cw as f64;
    let lh = ch as f64;

    // High-contrast beacon color (luminous amber-gold on dark PoE2 stash UI, deep amber on light).
    let beacon: Rgb = if pal.is_dark() {
        (1.00, 0.78, 0.24)
    } else {
        (0.84, 0.48, 0.04)
    };
    let keyline: Rgb = if pal.is_dark() {
        (0.05, 0.06, 0.07)
    } else {
        (0.98, 0.98, 0.99)
    };

    // 1) Subtle interior wash so the target slot stands out immediately without hiding item art.
    rounded_rect(&cr, lx + 1.0, ly + 1.0, lw - 2.0, lh - 2.0, 2.0);
    cr.set_source_rgba(beacon.0, beacon.1, beacon.2, 0.14);
    cr.fill()?;

    // 2) Crisp two-ring soft outer halo for instant peripheral visibility over dense Quad tabs.
    rounded_rect(&cr, lx - 2.0, ly - 2.0, lw + 4.0, lh + 4.0, 4.0);
    cr.set_source_rgba(beacon.0, beacon.1, beacon.2, 0.24);
    cr.set_line_width(4.5);
    cr.stroke()?;

    rounded_rect(&cr, lx - 0.5, ly - 0.5, lw + 1.0, lh + 1.0, 3.0);
    cr.set_source_rgba(beacon.0, beacon.1, beacon.2, 0.62);
    cr.set_line_width(1.5);
    cr.stroke()?;

    // 3) Four crisp L-shaped corner brackets with dark keyline backing (>= 4.5:1 on any item art).
    let arm = (lw.min(lh) * 0.30).clamp(6.0, 15.0);
    let draw_brackets = |cr: &CairoCtx, line_w: f64, col_rgb: Rgb, alpha: f64| -> Result<()> {
        cr.set_source_rgba(col_rgb.0, col_rgb.1, col_rgb.2, alpha);
        cr.set_line_width(line_w);
        cr.set_line_cap(cairo::LineCap::Square);
        cr.set_line_join(cairo::LineJoin::Miter);
        // Top-left
        cr.move_to(lx, ly + arm);
        cr.line_to(lx, ly);
        cr.line_to(lx + arm, ly);
        // Top-right
        cr.move_to(lx + lw - arm, ly);
        cr.line_to(lx + lw, ly);
        cr.line_to(lx + lw, ly + arm);
        // Bottom-right
        cr.move_to(lx + lw, ly + lh - arm);
        cr.line_to(lx + lw, ly + lh);
        cr.line_to(lx + lw - arm, ly + lh);
        // Bottom-left
        cr.move_to(lx + arm, ly + lh);
        cr.line_to(lx, ly + lh);
        cr.line_to(lx, ly + lh - arm);
        cr.stroke()?;
        Ok(())
    };
    draw_brackets(&cr, 4.4, keyline, 0.86)?;
    draw_brackets(&cr, 2.4, beacon, 1.0)?;

    // 4) Compact opaque floating pill `"Tab (col, row)"` above the cell.
    let px = (pill_x_screen - min_x) as f64;
    let py = (pill_y_screen - min_y) as f64;
    let pw = pill_w as f64;
    let ph = pill_h as f64;
    rounded_rect(&cr, px, py, pw, ph, 4.0);
    cr.set_source_rgba(pal.surface.0, pal.surface.1, pal.surface.2, 0.97);
    cr.fill_preserve()?;
    cr.set_source_rgba(beacon.0, beacon.1, beacon.2, 0.95);
    cr.set_line_width(1.2);
    cr.stroke()?;

    let t_lay = make_pango_layout(&cr, &clean_tab, "Cantarell Bold 8.6", tab_w + 4);
    let (_, th) = t_lay.pixel_size();
    cr.move_to(px + pill_pad_x as f64, py + ((ph - th as f64) / 2.0).max(1.0));
    cr.set_source_rgba(pal.ink.0, pal.ink.1, pal.ink.2, 1.0);
    pangocairo::functions::show_layout(&cr, &t_lay);

    let c_lay = make_pango_layout(&cr, &coords_text, "JetBrains Mono Bold 8.2", coord_w + 4);
    let (_, ch_t) = c_lay.pixel_size();
    let coord_col = if pal.is_dark() { pal.warn_icon } else { pal.warn };
    cr.move_to(
        px + (pill_pad_x + tab_w + pill_gap_txt) as f64,
        py + ((ph - ch_t as f64) / 2.0).max(1.0),
    );
    cr.set_source_rgba(coord_col.0, coord_col.1, coord_col.2, 1.0);
    pangocairo::functions::show_layout(&cr, &c_lay);

    Ok((surface, min_x, min_y))
}

/// Compute the exact X11 (x, y) screen coordinate for the overlay card.
/// In "beside-item" mode, places the card right beside the detected PoE2 item tooltip
/// (right side if it fits, automatically flipping to the left side near the right edge)
/// so it never covers the item stats and stays neatly inside the PoE2 window.
pub fn compute_card_xy(
    mode: &str,
    win_bounds: (i32, i32, i32, i32),
    cw: i32,
    ch: i32,
    tooltip_rect: Option<Rect>,
) -> (i32, i32) {
    let (bx, by, bw, bh) = win_bounds;
    let margin: i32 = 18;
    let gap: i32 = 14;

    if let Some(tr) = tooltip_rect.filter(|_| mode == "beside-item" || mode == "auto") {
        let tx = bx + tr.x as i32;
        let ty = by + tr.y as i32;
        let tw = tr.w as i32;

        let win_left = bx + margin;
        let win_right = bx + bw - margin;
        let win_top = by + margin;
        let win_bottom = by + bh - margin;

        let right_x = tx + tw + gap;
        let left_x = tx - cw - gap;

        let x = if right_x + cw <= win_right {
            // Fits cleanly to the right of the item tooltip.
            right_x
        } else if left_x >= win_left {
            // Item is near the right edge (e.g. inventory) -> flip cleanly to the left!
            left_x
        } else {
            // Tight fit: pick whichever side has more room and clamp inside window.
            let space_right = (win_right - (tx + tw)).max(0);
            let space_left = (tx - win_left).max(0);
            if space_left >= space_right {
                win_left
            } else {
                (win_right - cw).max(win_left)
            }
        };

        let max_y = (win_bottom - ch).max(win_top);
        // If tooltip_rect came from a tall fallback band (>75% window height), center vertically
        // instead of sticking awkwardly at the very top edge of the screen.
        let target_y = if tr.h as i32 > (bh * 3) / 4 {
            by + (bh - ch) / 2
        } else {
            ty
        };
        let y = target_y.clamp(win_top, max_y);
        return (x, y);
    }

    match mode {
        "top-left" => (bx + margin, by + margin),
        "bottom-left" => (bx + margin, (by + bh - ch - margin).max(by + margin)),
        "bottom-right" => (
            (bx + bw - cw - margin).max(bx + margin),
            (by + bh - ch - margin).max(by + margin),
        ),
        _ => ((bx + bw - cw - margin).max(bx + margin), by + margin),
    }
}

#[cfg(test)]
pub(crate) fn export_workbench_overlay_specimens(
    out_dir: &std::path::Path,
) -> Vec<serde_json::Value> {
    let mut specs = Vec::new();
    let sample_upgrade = ItemVerdict {
        item_category: "EQUIPMENT".to_string(),
        verdict: "UPGRADE".to_string(),
        score: 9,
        slot: "Two-Handed Sword".to_string(),
        headline: "Strong Endgame Upgrade Sword (+28% DPS)".to_string(),
        reasons: vec![
            "+14 STR (= +28 Max Life) plus +35 flat Life = +63 eff. Life".to_string(),
            "+24% Fire Resistance helps cap endgame resistances".to_string(),
            "High local physical DPS with faster attack speed".to_string(),
        ],
        tip: "Socket 2x Iron Rune before equipping.".to_string(),
        comparison: Some(ItemComparison {
            equipped_name: "Corroded Longsword".to_string(),
            equipped_stats: vec![
                "~42 Phys DPS".to_string(),
                "+8 Strength (+16 Life)".to_string(),
            ],
            candidate_name: "Ember Edge Greatsword".to_string(),
            candidate_stats: vec![
                "~68 Phys+Fire DPS".to_string(),
                "+14 STR (+28 Life) + 35 Life".to_string(),
            ],
            gaining: vec![
                "+62% Weapon DPS".to_string(),
                "+47 Effective Life".to_string(),
            ],
            losing: vec!["-8% Lightning Resistance".to_string()],
            diffs: vec![
                crate::llm::ComparisonStatDiff {
                    stat: "Eff. Life (Life+2×STR)".to_string(),
                    equipped: "+11".to_string(),
                    candidate: "+18".to_string(),
                    delta: "+7 Life".to_string(),
                    direction: "better".to_string(),
                },
                crate::llm::ComparisonStatDiff {
                    stat: "Lightning Resist".to_string(),
                    equipped: "8%".to_string(),
                    candidate: "0".to_string(),
                    delta: "−8% (LOST)".to_string(),
                    direction: "worse".to_string(),
                },
                crate::llm::ComparisonStatDiff {
                    stat: "Charm Slots".to_string(),
                    equipped: "1".to_string(),
                    candidate: "1".to_string(),
                    delta: "Same".to_string(),
                    direction: "neutral".to_string(),
                },
            ],
        }),
        inline_price: None,
        latency_ms: 420,
    };

    let sample_nfb = ItemVerdict {
        item_category: "EQUIPMENT".to_string(),
        verdict: "NOT_FOR_BUILD".to_string(),
        score: 0,
        slot: "Weapon".to_string(),
        headline: "Not for your build — Shortbow".to_string(),
        reasons: vec![
            "Weapon class is Bow, but active build expects Two-Handed Swords".to_string(),
            "No upgrade value — disenchant or salvage if socketed".to_string(),
        ],
        tip: "Disenchant or salvage for crafting materials.".to_string(),
        comparison: None,
        inline_price: None,
        latency_ms: 140,
    };

    let save_pair = |id: &str,
                     name: &str,
                     file_path: &str,
                     desc: &str,
                     tag: &str,
                     tag_tone: &str,
                     scope: &str,
                     dark_surf: ImageSurface,
                     light_surf: ImageSurface|
     -> serde_json::Value {
        let dark_name = format!("{id}_dark.png");
        let light_name = format!("{id}_light.png");
        let mut f_d = std::fs::File::create(out_dir.join(&dark_name)).unwrap();
        dark_surf.write_to_png(&mut f_d).unwrap();
        let mut f_l = std::fs::File::create(out_dir.join(&light_name)).unwrap();
        light_surf.write_to_png(&mut f_l).unwrap();
        serde_json::json!({
            "id": id,
            "column": "verdicts",
            "name": name,
            "filePath": file_path,
            "description": desc,
            "tag": tag,
            "tagTone": tag_tone,
            "scope": scope,
            "variants": {
                "dark": {
                    "std": { "src": dark_name, "width": dark_surf.width(), "height": dark_surf.height(), "hitboxes": [] }
                },
                "light": {
                    "std": { "src": light_name, "width": light_surf.width(), "height": light_surf.height(), "hitboxes": [] }
                }
            }
        })
    };

    let footer = "Lv 78 · Savannah · Client.txt/ee2-clipboard · 420ms · [Esc / B hide]";
    specs.push(save_pair(
        "verdict_upgrade",
        "Gear Comparison Verdict Card (UPGRADE)",
        "src/overlay.rs · render_verdict_card",
        "Click-through hover overlay comparing a hovered drop against saved equipped gear with segregated Gains & Losses.",
        "F9 / Hold L3",
        "good",
        "overlays",
        render_verdict_card(470, 0.94, &sample_upgrade, footer, true).unwrap(),
        render_verdict_card(470, 0.94, &sample_upgrade, footer, false).unwrap(),
    ));

    specs.push(save_pair(
        "verdict_not_for_build",
        "Incompatible Build Verdict Card (NOT_FOR_BUILD)",
        "src/overlay.rs · render_verdict_card",
        "Compact 470px hover card warning when a weapon class or slot does not match the active build profile.",
        "Build gate",
        "bad",
        "overlays",
        render_verdict_card(470, 0.94, &sample_nfb, "Lv 78 · Client.txt · 140ms", true).unwrap(),
        render_verdict_card(470, 0.94, &sample_nfb, "Lv 78 · Client.txt · 140ms", false).unwrap(),
    ));

    let pal_d = ThemePalette::dark();
    let pal_l = ThemePalette::light();
    specs.push(save_pair(
        "verdict_analyzing",
        "Status Overlay Card (Analyzing Item)",
        "src/overlay.rs · render_status_card",
        "Immediate click-through feedback pill shown beside the cursor while capturing or evaluating an item.",
        "Loading card",
        "info",
        "states",
        render_status_card(
            420,
            0.94,
            "Analyzing hovered item…",
            "Reading clipboard item data & comparing against equipped gear.",
            pal_d.accent_strong,
            &pal_d,
        )
        .unwrap(),
        render_status_card(
            420,
            0.94,
            "Analyzing hovered item…",
            "Reading clipboard item data & comparing against equipped gear.",
            pal_l.accent_strong,
            &pal_l,
        )
        .unwrap(),
    ));

    specs.push(save_pair(
        "verdict_admin_error",
        "Elevation / Error Overlay Card",
        "src/overlay.rs · render_status_card",
        "Diagnostic hover card surfaced on Windows when Path of Exile 2 runs elevated as Administrator (UIPI block).",
        "Error notice",
        "bad",
        "states",
        render_status_card(
            470,
            0.94,
            "Path of Exile 2 is running as Administrator",
            "Windows blocks hotkeys from reaching elevated games. Launch Exalted-UI as Administrator or run PoE2 normally.",
            pal_d.bad,
            &pal_d,
        )
        .unwrap(),
        render_status_card(
            470,
            0.94,
            "Path of Exile 2 is running as Administrator",
            "Windows blocks hotkeys from reaching elevated games. Launch Exalted-UI as Administrator or run PoE2 normally.",
            pal_l.bad,
            &pal_l,
        )
        .unwrap(),
    ));

    specs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_card_beside_item_right_or_flips_left() {
        let win = (2454, 257, 2380, 1400);
        // Tooltip on the left/center -> card goes right beside it on the RIGHT.
        let left_tip = Rect { x: 400, y: 300, w: 420, h: 500 };
        let (x1, y1) = compute_card_xy("beside-item", win, 470, 320, Some(left_tip));
        assert_eq!(x1, 2454 + 400 + 420 + 14);
        assert_eq!(y1, 257 + 300);

        // Tooltip near the right edge (inventory) -> card flips cleanly to the LEFT.
        let right_tip = Rect { x: 1850, y: 1150, w: 420, h: 240 };
        let (x2, y2) = compute_card_xy("beside-item", win, 470, 320, Some(right_tip));
        assert_eq!(x2, 2454 + 1850 - 470 - 14);
        // Vertically clamped inside bottom of PoE2 window!
        assert_eq!(y2, 257 + 1400 - 18 - 320);
    }

    #[test]
    fn renders_verdict_card_without_x11() {
        let v = ItemVerdict {
            item_category: "EQUIPMENT".to_string(),
            verdict: "UPGRADE".to_string(),
            score: 9,
            slot: "Two-Handed Sword".to_string(),
            headline: "Great Lv 23 Cyclone pivot Sword (+28% DPS)".to_string(),
            reasons: vec![
                "+14 STR (= +28 Max Life) plus +35 flat Life = +63 eff. Life".to_string(),
                "+24% Fire Res = +48% total elemental res with Coal Stoker".to_string(),
                "Strong local phys + attack speed ready for Cyclone".to_string(),
            ],
            tip: "Socket 2x Iron Rune before equipping at Lv 23.".to_string(),
            comparison: Some(ItemComparison {
                equipped_name: "Magic Corroded Longsword".to_string(),
                equipped_stats: vec!["~42 Phys DPS".to_string(), "+8 Strength (+16 Life)".to_string()],
                candidate_name: "Ember Edge Broadsword".to_string(),
                candidate_stats: vec![
                    "~68 Phys+Fire DPS".to_string(),
                    "+14 STR (+28 Life) + 35 Life".to_string(),
                ],
                gaining: vec!["+62% Weapon DPS".to_string(), "+47 Effective Life".to_string()],
                losing: vec!["Missing: Fire Resistance".to_string()],
                diffs: vec![
                    crate::llm::ComparisonStatDiff {
                        stat: "Eff. Life (Life+2×STR)".to_string(),
                        equipped: "+11".to_string(),
                        candidate: "+18".to_string(),
                        delta: "+7 Life".to_string(),
                        direction: "better".to_string(),
                    },
                    crate::llm::ComparisonStatDiff {
                        stat: "Lightning Resist".to_string(),
                        equipped: "8%".to_string(),
                        candidate: "0".to_string(),
                        delta: "−8% (LOST)".to_string(),
                        direction: "worse".to_string(),
                    },
                    crate::llm::ComparisonStatDiff {
                        stat: "Charm Slots".to_string(),
                        equipped: "1".to_string(),
                        candidate: "1".to_string(),
                        delta: "Same".to_string(),
                        direction: "neutral".to_string(),
                    },
                    crate::llm::ComparisonStatDiff {
                        stat: "Mana Flask Recov.".to_string(),
                        equipped: "38%".to_string(),
                        candidate: "39%".to_string(),
                        delta: "+1%".to_string(),
                        direction: "better".to_string(),
                    },
                ],
            }),
            inline_price: Some("85–98 ex".to_string()),
            latency_ms: 420,
        };
        let footer = "Lv 7 Warrior · G1_town · Smith of Kitava · Client.txt/ee2-clipboard · 980ms · [Change item / B hide]";
        let surf_dark = render_verdict_card(470, 0.93, &v, footer, true).unwrap();
        let surf_light = render_verdict_card(470, 0.93, &v, footer, false).unwrap();
        assert_eq!(surf_dark.width(), 650);
        assert_eq!(surf_light.width(), 650);
        assert!(surf_dark.height() >= 240 && surf_dark.height() <= 920);
        if let Ok(dir) = std::env::var("EXALTED_UI_PREVIEW_DIR") {
            let _ = std::fs::create_dir_all(&dir);
            let mut f1 = std::fs::File::create(format!("{dir}/dark_verdict_cmp.png")).unwrap();
            surf_dark.write_to_png(&mut f1).unwrap();
            let mut f2 = std::fs::File::create(format!("{dir}/light_verdict_cmp.png")).unwrap();
            surf_light.write_to_png(&mut f2).unwrap();
        }

        let nfb = ItemVerdict {
            item_category: "EQUIPMENT".to_string(),
            verdict: "NOT_FOR_BUILD".to_string(),
            score: 0,
            slot: "Weapon".to_string(),
            headline: "Not for your build — Shortbow (use 2H Sword)".to_string(),
            reasons: vec![
                "Weapon type is Bow, but your active build uses Two-Handed Swords".to_string(),
                "No upgrade value — disenchant or salvage if socketed".to_string(),
            ],
            tip: "Disenchant or salvage for crafting materials".to_string(),
            comparison: None,
            inline_price: None,
            latency_ms: 900,
        };
        let surf2 = render_verdict_card(
            470,
            0.93,
            &nfb,
            "Lv 6 Warrior · Smith of Kitava · 900ms",
            false,
        )
        .unwrap();
        assert_eq!(surf2.width(), 470);
        assert!(surf2.height() >= 180 && surf2.height() <= 680);
        if let Ok(dir) = std::env::var("EXALTED_UI_PREVIEW_DIR") {
            let mut f3 = std::fs::File::create(format!("{dir}/light_verdict_nfb.png")).unwrap();
            surf2.write_to_png(&mut f3).unwrap();
        }
    }

    #[test]
    fn computes_poe2_stash_cell_rects_across_resolutions_and_quad_tabs() {
        // 1080p 12x12 Standard cell (1,1) vs (12,12)
        let win_1080 = (0, 0, 1920, 1080);
        let (x1, y1, w1, h1) = compute_poe2_stash_cell_rect(win_1080, 1, 1, false);
        assert_eq!((x1, y1), (16, 161));
        assert!((52..=54).contains(&w1) && (52..=54).contains(&h1));

        let (x12, y12, w12, h12) = compute_poe2_stash_cell_rect(win_1080, 12, 12, false);
        assert!(x12 > x1 + 500 && y12 > y1 + 500);
        assert!((52..=54).contains(&w12) && (52..=54).contains(&h12));

        // 1080p 24x24 Quad cells are half the width/height of 12x12 cells within the exact same outer grid!
        let (qx1, qy1, qw1, qh1) = compute_poe2_stash_cell_rect(win_1080, 1, 1, true);
        assert_eq!((qx1, qy1), (x1, y1));
        assert!((25..=28).contains(&qw1) && (25..=28).contains(&qh1));
        let (qx24, qy24, qw24, qh24) = compute_poe2_stash_cell_rect(win_1080, 24, 24, true);
        assert_eq!(
            qx24 + qw24,
            x12 + w12,
            "quad grid right edge must match standard grid right edge"
        );
        assert_eq!(
            qy24 + qh24,
            y12 + h12,
            "quad grid bottom edge must match standard grid bottom edge"
        );

        // 1440p scales proportionally by 4/3 vs 1080p
        let win_1440 = (0, 0, 2560, 1440);
        let r_1440 = compute_poe2_stash_cell_rect(win_1440, 4, 2, false);
        assert!((69..=72).contains(&r_1440.2) && (69..=72).contains(&r_1440.3));

        // 21:9 ultrawide (3440x1440) MUST stay left-anchored identically to 16:9 1440p!
        let win_21_9 = (0, 0, 3440, 1440);
        let r_21_9 = compute_poe2_stash_cell_rect(win_21_9, 4, 2, false);
        assert_eq!(
            r_21_9, r_1440,
            "21:9 ultrawide stash must align identically to 16:9 of same height"
        );

        // 4K (3840x2160) scales cleanly 2x vs 1080p + non-zero window origin shifts cleanly
        let win_4k_off = (120, 40, 3840, 2160);
        let (x4k, y4k, w4k, h4k) = compute_poe2_stash_cell_rect(win_4k_off, 1, 1, false);
        assert_eq!((x4k, y4k), (120 + 32, 40 + 322));
        assert!((104..=107).contains(&w4k) && (104..=107).contains(&h4k));

        // Out-of-bounds indices clamp cleanly instead of panicking or escaping grid
        assert_eq!(
            compute_poe2_stash_cell_rect(win_1080, 0, 0, false),
            compute_poe2_stash_cell_rect(win_1080, 1, 1, false)
        );
        assert_eq!(
            compute_poe2_stash_cell_rect(win_1080, 99, 99, false),
            compute_poe2_stash_cell_rect(win_1080, 12, 12, false)
        );
    }

    #[test]
    fn renders_stash_cell_highlight_without_x11() {
        let win = (100, 50, 2560, 1440);
        for &(is_quad, col, row, dark) in &[
            (false, 4, 2, true),
            (true, 18, 14, true),
            (false, 1, 1, false),
            (true, 24, 24, false),
        ] {
            let cell = compute_poe2_stash_cell_rect(win, col, row, is_quad);
            let (mut surf, sx, sy) = render_stash_cell_highlight(
                "Sell Quad",
                col,
                row,
                is_quad,
                cell,
                win,
                dark,
                crate::theme::ThemeAccent::Blue,
            )
            .expect("stash cell highlight should render cleanly without X11");
            assert!(surf.width() >= cell.2 + 16);
            assert!(surf.height() >= cell.3 + 28);
            // Cell must lie completely inside the rendered surface bounds at exact screen coords.
            assert!(sx <= cell.0 && sx + surf.width() >= cell.0 + cell.2);
            assert!(sy <= cell.1 && sy + surf.height() >= cell.1 + cell.3);
            surf.flush();
            let bytes = surf.data().unwrap();
            assert!(
                bytes.iter().any(|&b| b != 0),
                "rendered stash highlight surface must contain visible non-zero pixels"
            );
            drop(bytes);
            if let Ok(dir) = std::env::var("EXALTED_UI_PREVIEW_DIR") {
                let _ = std::fs::create_dir_all(&dir);
                let tag = if dark { "dark" } else { "light" };
                let kind = if is_quad { "quad" } else { "std" };
                let mut f = std::fs::File::create(format!(
                    "{dir}/{tag}_stash_highlight_{kind}_{col}_{row}.png"
                ))
                .unwrap();
                surf.write_to_png(&mut f).unwrap();
            }
        }
    }
}
