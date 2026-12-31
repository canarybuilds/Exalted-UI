use anyhow::{anyhow, Result};
#[cfg(target_os = "linux")]
use anyhow::Context;
use std::collections::VecDeque;
#[cfg(target_os = "linux")]
use x11rb::connection::Connection;
#[cfg(target_os = "linux")]
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageData, ClientMessageEvent, ConnectionExt, EventMask, ImageFormat,
    InputFocus, Window, CLIENT_MESSAGE_EVENT,
};
#[cfg(target_os = "linux")]
use x11rb::CURRENT_TIME;
#[cfg(target_os = "linux")]
use x11rb::rust_connection::RustConnection;
#[cfg(target_os = "linux")]
use x11rb::wrapper::ConnectionExt as _;

/// Cross-platform display connection handle (X11 connection on Linux, zero-sized Win32 handle on Windows).
pub struct DisplayConn {
    #[cfg(target_os = "linux")]
    conn: RustConnection,
    #[cfg(target_os = "linux")]
    screen_num: usize,
}

impl DisplayConn {
    pub fn connect() -> Result<Self> {
        #[cfg(target_os = "linux")]
        {
            let (conn, screen_num) = RustConnection::connect(None)
                .map_err(|e| anyhow!("cannot connect to X11 display: {e}"))?;
            Ok(Self { conn, screen_num })
        }
        #[cfg(target_os = "windows")]
        {
            Ok(Self {})
        }
    }
}

/// Send a standard EWMH `_NET_ACTIVE_WINDOW` request to the X11 window manager so it updates
/// `_NET_ACTIVE_WINDOW` cleanly (critical for Proton/Wine releasing its fullscreen `XGrabPointer`
/// clip-cursor lock when Exalted-UI opens, and restoring PoE2 focus cleanly when it hides).
#[cfg(target_os = "linux")]
pub fn send_ewmh_active_window_x11(conn: &RustConnection, screen_num: usize, win: Window) {
    let root = conn.setup().roots[screen_num].root;
    if let Ok(net_active) = intern_atom(conn, b"_NET_ACTIVE_WINDOW") {
        let ev = ClientMessageEvent {
            response_type: CLIENT_MESSAGE_EVENT,
            format: 32,
            sequence: 0,
            window: win,
            type_: net_active,
            data: ClientMessageData::from([2u32, CURRENT_TIME, 0, 0, 0]),
        };
        let _ = conn.send_event(
            false,
            root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            ev,
        );
    }
    let _ = conn.flush();
}

/// True when Exalted-UI's own interactive dashboard or minimal price popup currently holds
/// foreground focus (cross-platform: Win32 foreground PID check on Windows, X11
/// `_EXALTED_UI_MAIN_WIN` check against `_NET_ACTIVE_WINDOW` / input focus on Linux).
pub fn is_our_dashboard_focused(conn: &DisplayConn) -> bool {
    #[cfg(target_os = "windows")]
    {
        let _ = conn;
        crate::win32_overlay::is_foreground_our_process()
    }
    #[cfg(target_os = "linux")]
    {
        let root = conn.conn.setup().roots[conn.screen_num].root;
        let Ok(atom) = intern_atom(&conn.conn, b"_EXALTED_UI_MAIN_WIN") else {
            return false;
        };
        let Some(our_win) = conn
            .conn
            .get_property(false, root, atom, AtomEnum::WINDOW, 0, 1)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32()?.next())
            .filter(|&w| w != 0)
        else {
            return false;
        };
        if get_active_window(&conn.conn, root) == Some(our_win) {
            return true;
        }
        conn.conn
            .get_input_focus()
            .ok()
            .and_then(|c| c.reply().ok())
            .is_some_and(|r| r.focus == our_win)
    }
}

/// Explicitly bring Path of Exile 2 into keyboard focus (used before synthesizing in-game chat
/// whispers or stash searches so keystrokes always land in the game instead of the overlay).
pub fn focus_game_window(conn: &DisplayConn, title_substr: &str) -> bool {
    let Ok(Some(gw)) = find_game_window(conn, title_substr) else {
        return false;
    };
    #[cfg(target_os = "linux")]
    {
        send_ewmh_active_window_x11(&conn.conn, conn.screen_num, gw.window as Window);
        let _ = conn.conn.set_input_focus(
            InputFocus::POINTER_ROOT,
            gw.window as Window,
            CURRENT_TIME,
        );
        let _ = conn.conn.sync();
        true
    }
    #[cfg(target_os = "windows")]
    {
        crate::win32_overlay::focus_hwnd(gw.window);
        true
    }
}

#[derive(Debug, Clone, Copy)]
pub struct GameWindowInfo {
    /// X11 `Window` ID on Linux, Win32 `HWND` cast to `u64` on Windows.
    pub window: u64,
    pub x: i16,
    pub y: i16,
    pub width: u16,
    pub height: u16,
    pub focused: bool,
}

#[derive(Debug, Clone)]
pub struct RgbFrame {
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGB24 bytes (3 bytes per pixel).
    pub rgb: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone)]
pub struct TooltipCrop {
    pub rect: Rect,
    /// Grayscale pixels (1 byte per pixel, black text on white background) ready for Tesseract PGM.
    pub width: u32,
    pub height: u32,
    pub gray: Vec<u8>,
    pub score: f32,
    /// Rarity inferred from the PoE2 tooltip header text/banner color (Critical for Unidentified items!).
    pub rarity_hint: Option<&'static str>,
}

#[cfg(target_os = "linux")]
fn intern_atom(conn: &RustConnection, name: &[u8]) -> Result<u32> {
    Ok(conn.intern_atom(false, name)?.reply()?.atom)
}

#[cfg(target_os = "linux")]
fn get_string_prop(conn: &RustConnection, win: Window, atom: u32) -> Option<String> {
    let reply = conn
        .get_property(false, win, atom, AtomEnum::ANY, 0, 1024)
        .ok()?
        .reply()
        .ok()?;
    if reply.value.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&reply.value).to_string())
}

#[cfg(target_os = "linux")]
pub fn get_active_window(conn: &RustConnection, root: Window) -> Option<Window> {
    let atom = intern_atom(conn, b"_NET_ACTIVE_WINDOW").ok()?;
    let reply = conn
        .get_property(false, root, atom, AtomEnum::WINDOW, 0, 1)
        .ok()?
        .reply()
        .ok()?;
    let res = reply.value32()?.next().filter(|&w| w != 0);
    res
}

#[cfg(target_os = "linux")]
fn is_window_or_descendant_x11(conn: &RustConnection, root: Window, mut cur: Window, target: Window) -> bool {
    if cur == 0 || cur == root {
        return false;
    }
    for _ in 0..5 {
        if cur == target {
            return true;
        }
        let Ok(tree) = conn.query_tree(cur).ok().and_then(|c| c.reply().ok()).ok_or(()) else {
            return false;
        };
        if tree.parent == 0 || tree.parent == root || tree.parent == cur {
            return false;
        }
        cur = tree.parent;
    }
    false
}

#[cfg(target_os = "linux")]
pub fn find_game_window_x11(
    conn: &RustConnection,
    screen_num: usize,
    title_hint: &str,
) -> Result<Option<GameWindowInfo>> {
    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;
    let active = get_active_window(conn, root);
    let cur_focus = conn
        .get_input_focus()
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.focus)
        .unwrap_or(0);

    let net_client_list = intern_atom(conn, b"_NET_CLIENT_LIST")?;
    let net_wm_name = intern_atom(conn, b"_NET_WM_NAME")?;
    let wm_name: u32 = AtomEnum::WM_NAME.into();
    let wm_class: u32 = AtomEnum::WM_CLASS.into();

    let mut candidates: Vec<Window> = Vec::new();
    if let Ok(cookie) = conn.get_property(false, root, net_client_list, AtomEnum::WINDOW, 0, 2048) {
        if let Ok(reply) = cookie.reply() {
            if let Some(iter) = reply.value32() {
                candidates.extend(iter);
            }
        }
    }
    if candidates.is_empty() {
        if let Ok(tree) = conn.query_tree(root)?.reply() {
            candidates = tree.children;
        }
    }

    let hint_lower = title_hint.to_lowercase();
    for win in candidates {
        let name = get_string_prop(conn, win, net_wm_name)
            .or_else(|| get_string_prop(conn, win, wm_name))
            .unwrap_or_default();
        let class = get_string_prop(conn, win, wm_class).unwrap_or_default();
        let name_l = name.to_lowercase();
        let class_l = class.to_lowercase();

        let is_poe2 = (!hint_lower.is_empty() && name_l == hint_lower)
            || class_l.contains("steam_app_2694490")
            || class_l.contains("pathofexile.exe")
            || (name_l.contains("path of exile 2")
                && !class_l.contains("brave")
                && !class_l.contains("firefox")
                && !class_l.contains("chrome")
                && !class_l.contains("terminal"));

        if is_poe2 {
            let geom = conn.get_geometry(win)?.reply()?;
            let trans = conn.translate_coordinates(win, root, 0, 0)?.reply()?;
            let focused = active == Some(win)
                || is_window_or_descendant_x11(conn, root, cur_focus, win);
            return Ok(Some(GameWindowInfo {
                window: win as u64,
                x: trans.dst_x,
                y: trans.dst_y,
                width: geom.width,
                height: geom.height,
                focused,
            }));
        }
    }
    Ok(None)
}

#[cfg(target_os = "windows")]
pub fn find_game_window_win32(title_hint: &str) -> Result<Option<GameWindowInfo>> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowTextW,
        IsWindowVisible,
    };

    struct SearchState {
        hint_lower: String,
        fg: HWND,
        best_priority: u8,
        found: Option<GameWindowInfo>,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let state = &mut *(lparam as *mut SearchState);

        let mut cls_buf = [0u16; 128];
        let cls_len = GetClassNameW(hwnd, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
        let class_name = if cls_len > 0 {
            String::from_utf16_lossy(&cls_buf[..cls_len as usize])
        } else {
            String::new()
        };
        // Never misidentify browsers, File Explorer, terminals, or our own overlay as PoE2.
        if matches!(
            class_name.as_str(),
            "ExaltedUiLayeredOverlayClass"
                | "Chrome_WidgetWin_1"
                | "Chrome_WidgetWin_0"
                | "MozillaWindowClass"
                | "CabinetWClass"
                | "ExploreWClass"
                | "ApplicationFrameWindow"
                | "ConsoleWindowClass"
                | "CASCADIA_HOSTING_WINDOW_CLASS"
        ) {
            return 1;
        }

        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        let title = if len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        };
        let title_l = title.to_lowercase();

        // Priority 3: official GGG game window class (`POEWindowClass`).
        // Priority 2: exact title match ("Path of Exile 2") on non-browser window.
        // Priority 1: substring match excluding browsers/launchers/chat windows.
        let priority = if class_name.eq_ignore_ascii_case("POEWindowClass") {
            3u8
        } else if !state.hint_lower.is_empty() && title_l == state.hint_lower {
            2u8
        } else if title_l.contains("path of exile 2")
            && !title_l.contains("chrome")
            && !title_l.contains("edge")
            && !title_l.contains("firefox")
            && !title_l.contains("brave")
            && !title_l.contains("opera")
            && !title_l.contains("vivaldi")
            && !title_l.contains("discord")
            && !title_l.contains("steam")
            && !title_l.contains("exalted-ui")
            && !title_l.contains("path of building")
        {
            1u8
        } else {
            0u8
        };

        if priority == 0 {
            return 1;
        }

        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut rc) != 0 {
            let w = (rc.right - rc.left).max(0) as u16;
            let h = (rc.bottom - rc.top).max(0) as u16;
            if w >= 320 && h >= 240 {
                let focused = hwnd == state.fg;
                if priority > state.best_priority
                    || (priority == state.best_priority && focused)
                {
                    state.best_priority = priority;
                    state.found = Some(GameWindowInfo {
                        window: hwnd as usize as u64,
                        x: rc.left as i16,
                        y: rc.top as i16,
                        width: w,
                        height: h,
                        focused,
                    });
                    if priority == 3 && focused {
                        return 0;
                    }
                }
            }
        }
        1
    }

    let mut st = SearchState {
        hint_lower: title_hint.to_lowercase(),
        fg: unsafe { GetForegroundWindow() },
        best_priority: 0,
        found: None,
    };
    unsafe {
        EnumWindows(Some(enum_cb), &mut st as *mut SearchState as LPARAM);
    }
    Ok(st.found)
}

pub fn find_game_window(conn: &DisplayConn, title_hint: &str) -> Result<Option<GameWindowInfo>> {
    #[cfg(target_os = "linux")]
    {
        find_game_window_x11(&conn.conn, conn.screen_num, title_hint)
    }
    #[cfg(target_os = "windows")]
    {
        let _ = conn;
        find_game_window_win32(title_hint)
    }
}

/// Query the mouse cursor position relative to the PoE2 window.
pub fn query_pointer_in_window(
    conn: &DisplayConn,
    info: &GameWindowInfo,
) -> Option<(i32, i32)> {
    #[cfg(target_os = "linux")]
    {
        let reply = conn.conn.query_pointer(info.window as Window).ok()?.reply().ok()?;
        let x = reply.win_x as i32;
        let y = reply.win_y as i32;
        if x >= 0 && y >= 0 && x < info.width as i32 && y < info.height as i32 {
            Some((x, y))
        } else {
            None
        }
    }
    #[cfg(target_os = "windows")]
    {
        let _ = conn;
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut pt = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut pt) } == 0 {
            return None;
        }
        let x = pt.x - info.x as i32;
        let y = pt.y - info.y as i32;
        if x >= 0 && y >= 0 && x < info.width as i32 && y < info.height as i32 {
            Some((x, y))
        } else {
            None
        }
    }
}

pub fn capture_window_rgb(
    conn: &DisplayConn,
    info: &GameWindowInfo,
) -> Result<RgbFrame> {
    if info.width == 0 || info.height == 0 {
        return Err(anyhow!("game window has zero dimensions"));
    }
    #[cfg(target_os = "linux")]
    {
        let reply = conn
            .conn
            .get_image(
                ImageFormat::Z_PIXMAP,
                info.window as Window,
                0,
                0,
                info.width,
                info.height,
                !0u32,
            )
            .context("X11 get_image request failed")?
            .reply()
            .context("X11 get_image reply failed")?;

        let w = info.width as usize;
        let h = info.height as usize;
        let pixel_count = w * h;
        let bpp = reply.data.len().checked_div(pixel_count).unwrap_or(0);
        if bpp < 3 {
            return Err(anyhow!(
                "unexpected X11 image format: len={} for {}x{} (depth={})",
                reply.data.len(),
                w,
                h,
                reply.depth
            ));
        }

        let mut rgb = Vec::with_capacity(pixel_count * 3);
        for chunk in reply.data.chunks_exact(bpp) {
            // X11 TrueColor ZPixmap on x86_64 little-endian is BGR(X/A).
            rgb.push(chunk[2]); // R
            rgb.push(chunk[1]); // G
            rgb.push(chunk[0]); // B
        }

        Ok(RgbFrame {
            width: info.width as u32,
            height: info.height as u32,
            rgb,
        })
    }
    #[cfg(target_os = "windows")]
    {
        let _ = conn;
        let rgb = crate::win32_overlay::capture_screen_rect_rgb(
            info.x as i32,
            info.y as i32,
            info.width as u32,
            info.height as u32,
        )?;
        Ok(RgbFrame {
            width: info.width as u32,
            height: info.height as u32,
            rgb,
        })
    }
}

/// Detect 1 or 2 Path of Exile 2 item tooltip boxes inside a captured window frame.
/// PoE2 tooltips are dark near-black rectangular panels with crisp bright text inside.
pub fn detect_tooltips(frame: &RgbFrame) -> Vec<TooltipCrop> {
    let w = frame.width as usize;
    let h = frame.height as usize;
    if w < 320 || h < 240 {
        return Vec::new();
    }

    const CELL: usize = 4;
    let gw = w / CELL;
    let gh = h / CELL;
    let mut is_dark_cell = vec![false; gw * gh];
    let mut is_text_cell = vec![false; gw * gh];

    for cy in 0..gh {
        let py0 = cy * CELL;
        for cx in 0..gw {
            let px0 = cx * CELL;
            let mut dark = 0u8;
            let mut bright = 0u8;
            for dy in 0..CELL {
                let row_off = ((py0 + dy) * w + px0) * 3;
                for dx in 0..CELL {
                    let i = row_off + dx * 3;
                    let r = frame.rgb[i];
                    let g = frame.rgb[i + 1];
                    let b = frame.rgb[i + 2];
                    let vmax = r.max(g).max(b);
                    // Sweet-spot dark tooltip background (<= 42) separates PoE2 tooltips cleanly
                    // from dark grey inventory/vendor panels (~45-65) for fast ~250ms OCR.
                    if vmax <= 42 {
                        dark += 1;
                    } else if vmax >= 115 {
                        bright += 1;
                    }
                }
            }
            let idx = cy * gw + cx;
            if dark >= 7 || (dark >= 3 && bright >= 2) {
                is_dark_cell[idx] = true;
            }
            if bright >= 1 && dark >= 2 {
                is_text_cell[idx] = true;
            }
        }
    }

    // Connected component search over dark tooltip cells (4-connectivity).
    let mut visited = vec![false; gw * gh];
    let mut raw_boxes: Vec<(Rect, usize, usize)> = Vec::new(); // (rect, dark_cells, text_cells)
    let mut queue = VecDeque::new();

    for sy in 0..gh {
        for sx in 0..gw {
            let sidx = sy * gw + sx;
            if !is_dark_cell[sidx] || visited[sidx] {
                continue;
            }
            visited[sidx] = true;
            queue.push_back((sx, sy));

            let mut min_x = sx;
            let mut max_x = sx;
            let mut min_y = sy;
            let mut max_y = sy;
            let mut area_cells = 0usize;
            let mut text_cells = 0usize;

            while let Some((x, y)) = queue.pop_front() {
                area_cells += 1;
                let idx = y * gw + x;
                if is_text_cell[idx] {
                    text_cells += 1;
                }
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);

                let neighbors = [
                    (x.wrapping_sub(1), y),
                    (x + 1, y),
                    (x, y.wrapping_sub(1)),
                    (x, y + 1),
                ];
                for (nx, ny) in neighbors {
                    if nx < gw && ny < gh {
                        let nidx = ny * gw + nx;
                        if is_dark_cell[nidx] && !visited[nidx] {
                            visited[nidx] = true;
                            queue.push_back((nx, ny));
                        }
                    }
                }
            }

            let rw = (max_x - min_x + 1) * CELL;
            let rh = (max_y - min_y + 1) * CELL;
            if rw >= 190 && rh >= 85 && text_cells >= 25 {
                let rect = Rect {
                    x: (min_x * CELL) as u32,
                    y: (min_y * CELL) as u32,
                    w: rw as u32,
                    h: rh as u32,
                };
                raw_boxes.push((rect, area_cells, text_cells));
            }
        }
    }

    // One PoE2 tooltip at 2380x1400 is ~340-560px wide; two side-by-side Compare tooltips
    // are ~750-1150px wide. Split ANY dark region wider than ~600px into separate tooltip boxes
    // so Tesseract NEVER reads across two adjacent tooltips on the same line!
    let mut split_boxes: Vec<Rect> = Vec::new();
    let max_single_w = ((w as f32) * 0.27).clamp(440.0, 620.0) as u32;
    for (rect, _, _) in raw_boxes {
        if rect.w <= max_single_w {
            split_boxes.push(rect);
        } else {
            let subs = try_split_wide_dark_region(
                rect,
                gw,
                &is_dark_cell,
                &is_text_cell,
                CELL,
                max_single_w,
            );
            split_boxes.extend(subs);
        }
    }

    // Score each candidate rectangle as a PoE2 item tooltip.
    let mut scored: Vec<(Rect, f32)> = Vec::new();
    for rect in split_boxes {
        let min_w = ((w as f32) * 0.09).clamp(180.0, 260.0) as u32;
        let max_w = ((w as f32) * 0.32).clamp(520.0, 740.0) as u32;
        let min_h = 90u32;
        let max_h = ((h as f32) * 0.94) as u32;
        if rect.w < min_w || rect.w > max_w || rect.h < min_h || rect.h > max_h {
            continue;
        }
        // Reject bottom HUD bar strip (very wide and pinned to bottom 14%).
        let bottom_band = (h as f32 * 0.86) as u32;
        if rect.y > bottom_band && rect.w > rect.h * 2 {
            continue;
        }

        let (fill_ratio, text_ratio, header_bonus) =
            evaluate_tooltip_box(frame, rect, gw, gh, &is_dark_cell, &is_text_cell, CELL);
        if fill_ratio < 0.44 || !(0.02..=0.68).contains(&text_ratio) {
            continue;
        }

        // Ignore the top-right Minimap / Zone Name / Quest Tracker HUD strip pinned at y≈0.
        if rect.y <= 32 && rect.x >= ((w as f32) * 0.72) as u32 && rect.h <= ((h as f32) * 0.48) as u32 {
            continue;
        }

        // Aspect ratio preference: PoE2 tooltips are usually vertical or near-square (0.18..3.2).
        let aspect = rect.w as f32 / rect.h as f32;
        if !(0.18..=3.2).contains(&aspect) {
            continue;
        }

        // Prefer realistic tooltip sizes (~350-550w x 250-750h); don't over-reward giant full-height strips.
        let area_frac = (rect.w * rect.h) as f32 / (w * h) as f32;
        let area_factor = area_frac.min(0.18).sqrt();
        let score = fill_ratio * 2.0
            + (text_ratio.min(0.28) * 6.0)
            + header_bonus
            + area_factor * 1.5;
        scored.push((rect, score));
    }

    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    // Keep up to top 4 non-overlapping candidate boxes (handles inventory/vendor chrome +
    // side-by-side comparison tooltips cleanly; OCR filters down to real item tooltips).
    let mut chosen: Vec<(Rect, f32)> = Vec::new();
    for (rect, score) in scored {
        if chosen.iter().any(|(other, _)| rects_overlap(*other, rect)) {
            continue;
        }
        if let Some((_, best)) = chosen.first() {
            if score < best * 0.48 {
                continue;
            }
        }
        chosen.push((rect, score));
        if chosen.len() == 4 {
            break;
        }
    }

    // Order left-to-right so primary vs comparison order is deterministic.
    chosen.sort_by_key(|(r, _)| r.x);

    chosen
        .into_iter()
        .map(|(rect, score)| {
            // Expand slightly (+8px, clamped) so colored rarity title bar at very top is included!
            let expanded = expand_rect(rect, frame.width, frame.height, 8, 28, 8, 8);
            let rarity_hint = detect_header_rarity(frame, expanded);
            let (pw, ph, gray) = prep_tooltip_for_ocr(frame, expanded);
            TooltipCrop {
                rect: expanded,
                width: pw,
                height: ph,
                gray,
                score,
                rarity_hint,
            }
        })
        .collect()
}

/// Detect PoE2 item rarity from the colored pixels in the top header band of a tooltip box.
/// Crucial because OCR strips color, and Unidentified Rare/Magic/Unique tooltips don't print the word "Rare"!
pub fn detect_header_rarity(frame: &RgbFrame, rect: Rect) -> Option<&'static str> {
    let w = frame.width as usize;
    let y0 = rect.y as usize;
    let y1 = (rect.y + 120).min(rect.y + rect.h).min(frame.height) as usize;
    let x0 = rect.x as usize;
    let x1 = (rect.x + rect.w).min(frame.width) as usize;

    let mut rare_yellow = 0usize;
    let mut unique_orange = 0usize;
    let mut magic_blue = 0usize;
    let mut quest_green = 0usize;
    let mut normal_white = 0usize;

    for py in (y0..y1).step_by(2) {
        for px in (x0..x1).step_by(2) {
            let i = (py * w + px) * 3;
            if i + 2 >= frame.rgb.len() {
                continue;
            }
            let r = frame.rgb[i] as i32;
            let g = frame.rgb[i + 1] as i32;
            let b = frame.rgb[i + 2] as i32;
            let vmax = r.max(g).max(b);
            if vmax < 95 {
                continue;
            }
            if g >= 135 && g - r >= 35 && g - b >= 35 {
                quest_green += 1;
            } else if r >= 150 && (55..=130).contains(&g) && b <= 65 && r - g >= 40 {
                unique_orange += 1;
            } else if r >= 165 && g >= 135 && b <= 115 && (r - b) >= 55 {
                rare_yellow += 1;
            } else if b >= 150 && b - r >= 35 && r <= 155 {
                magic_blue += 1;
            } else if vmax >= 175 && (vmax - r.min(g).min(b)) <= 32 {
                normal_white += 1;
            }
        }
    }

    let colored = [
        (quest_green, "Quest (Green)"),
        (unique_orange, "Unique (Orange)"),
        (rare_yellow, "Rare (Yellow)"),
        (magic_blue, "Magic (Blue)"),
    ];
    let (best_n, best_label) = colored.into_iter().max_by_key(|(n, _)| *n).unwrap();
    if best_n >= 22 {
        Some(best_label)
    } else if normal_white >= 25 {
        Some("Normal (White)")
    } else {
        None
    }
}

fn try_split_wide_dark_region(
    rect: Rect,
    gw: usize,
    _is_dark: &[bool],
    is_text: &[bool],
    cell: usize,
    max_single_w: u32,
) -> Vec<Rect> {
    let gx0 = rect.x as usize / cell;
    let gy0 = rect.y as usize / cell;
    let gx1 = ((rect.x + rect.w) as usize / cell).min(gw);
    let gy1 = (rect.y + rect.h) as usize / cell;
    let cols = gx1.saturating_sub(gx0);
    let rows = gy1.saturating_sub(gy0);
    if cols < 40 || rows < 15 {
        return vec![rect];
    }

    // Ignore top 8% and bottom 14% when computing vertical gutters so bottom controller prompts
    // ("(A) Equip (Y) Sell (R3) Compare") spanning across both tooltips NEVER block the split!
    let inner_y0 = gy0 + (rows * 8) / 100;
    let inner_y1 = (gy1 - (rows * 14) / 100).max(inner_y0 + 1);

    let mut col_text = vec![0usize; cols];
    for (i, gx) in (gx0..gx1).enumerate() {
        let mut t = 0;
        for gy in inner_y0..inner_y1 {
            if is_text[gy * gw + gx] {
                t += 1;
            }
        }
        col_text[i] = t;
    }

    // 1) First find runs of text-bearing columns separated by empty text gutters (0 text cells).
    let mut segments: Vec<(usize, usize)> = Vec::new();
    let mut in_seg = false;
    let mut seg_start = 0usize;
    let mut low_run = 0usize;
    for (i, &t) in col_text.iter().enumerate() {
        if t > 0 {
            if !in_seg {
                in_seg = true;
                seg_start = i;
            }
            low_run = 0;
        } else if in_seg {
            low_run += 1;
            if low_run >= 3 {
                let seg_end = i + 1 - low_run;
                if seg_end > seg_start {
                    segments.push((seg_start, seg_end));
                }
                in_seg = false;
                low_run = 0;
            }
        }
    }
    if in_seg {
        segments.push((seg_start, cols - low_run));
    }

    // 2) Any segment STILL wider than max_single_w (e.g., two PoE2 Compare tooltips touching with
    //    only a thin border between them!) -> split at its deepest interior text valley!
    let max_cols = (max_single_w as usize / cell).max(60);
    let min_side_cols = 46usize; // >= 184px each side
    let mut refined: Vec<(usize, usize)> = Vec::new();
    let mut work: Vec<(usize, usize)> = if segments.is_empty() {
        vec![(0, cols)]
    } else {
        segments
    };
    while let Some((sx, ex)) = work.pop() {
        let span = ex.saturating_sub(sx);
        if span <= max_cols || span < min_side_cols * 2 + 4 {
            refined.push((sx, ex));
            continue;
        }
        let search_lo = sx + (span * 30) / 100;
        let search_hi = sx + (span * 70) / 100;
        let mut best_c = (search_lo + search_hi) / 2;
        let mut best_val = usize::MAX;
        for c in search_lo..search_hi {
            let v = col_text[c.saturating_sub(1)] + col_text[c] + col_text[(c + 1).min(cols - 1)];
            if v < best_val {
                best_val = v;
                best_c = c;
            }
        }
        if best_c > sx + min_side_cols && ex > best_c + min_side_cols {
            work.push((best_c + 1, ex));
            work.push((sx, best_c));
        } else {
            refined.push((sx, ex));
        }
    }
    refined.sort_by_key(|(s, _)| *s);

    let mut out = Vec::new();
    for (sx, ex) in refined {
        let seg_w = (ex - sx) * cell;
        if seg_w < 180 {
            continue;
        }
        // Split VERTICALLY on >= 10 empty rows (40px gap) so a top-right Minimap/Quest Tracker
        // at y=0..300 is NEVER glued to an item tooltip sitting below it at y=550..1100!
        let mut v_clusters: Vec<(usize, usize, usize)> = Vec::new(); // (start_gy, end_gy, text_rows)
        let mut in_cluster = false;
        let mut c_start = 0usize;
        let mut c_last = 0usize;
        let mut c_rows = 0usize;
        let mut empty_run = 0usize;

        for gy in gy0..gy1 {
            let mut row_t = 0usize;
            for gx in (gx0 + sx)..(gx0 + ex) {
                if is_text[gy * gw + gx] {
                    row_t += 1;
                }
            }
            if row_t >= 2 {
                if !in_cluster {
                    in_cluster = true;
                    c_start = gy;
                    c_rows = 0;
                }
                c_last = gy;
                c_rows += 1;
                empty_run = 0;
            } else if in_cluster {
                empty_run += 1;
                if empty_run >= 10 {
                    v_clusters.push((c_start, c_last, c_rows));
                    in_cluster = false;
                    empty_run = 0;
                }
            }
        }
        if in_cluster {
            v_clusters.push((c_start, c_last, c_rows));
        }

        for (min_ty, max_ty, text_rows) in v_clusters {
            if text_rows >= 4 && max_ty > min_ty {
                let y0 = min_ty.saturating_sub(7).max(gy0);
                let y1 = (max_ty + 7).min(gy1.saturating_sub(1));
                let h_px = (y1 - y0 + 1) * cell;
                if h_px >= 85 {
                    out.push(Rect {
                        x: ((gx0 + sx) * cell) as u32,
                        y: (y0 * cell) as u32,
                        w: seg_w as u32,
                        h: h_px as u32,
                    });
                }
            }
        }
    }
    if out.is_empty() {
        vec![rect]
    } else {
        out
    }
}

fn evaluate_tooltip_box(
    frame: &RgbFrame,
    rect: Rect,
    gw: usize,
    gh: usize,
    is_dark: &[bool],
    is_text: &[bool],
    cell: usize,
) -> (f32, f32, f32) {
    let gx0 = (rect.x as usize / cell).min(gw.saturating_sub(1));
    let gy0 = (rect.y as usize / cell).min(gh.saturating_sub(1));
    let gx1 = ((rect.x + rect.w) as usize / cell).min(gw);
    let gy1 = ((rect.y + rect.h) as usize / cell).min(gh);
    let total = ((gx1 - gx0) * (gy1 - gy0)).max(1);
    let mut dark = 0usize;
    let mut text = 0usize;
    for gy in gy0..gy1 {
        for gx in gx0..gx1 {
            let idx = gy * gw + gx;
            if is_dark[idx] {
                dark += 1;
            }
            if is_text[idx] {
                text += 1;
            }
        }
    }

    // Check top 40px band for PoE2 rarity-colored header text/banner (yellow/orange/blue/white).
    let w = frame.width as usize;
    let header_y0 = rect.y.saturating_sub(12) as usize;
    let header_y1 = (rect.y + 44).min(frame.height) as usize;
    let mut tinted_px = 0usize;
    let mut sampled = 0usize;
    for py in (header_y0..header_y1).step_by(2) {
        for px in (rect.x as usize..(rect.x + rect.w) as usize).step_by(4) {
            let i = (py * w + px) * 3;
            if i + 2 >= frame.rgb.len() {
                continue;
            }
            let r = frame.rgb[i] as i32;
            let g = frame.rgb[i + 1] as i32;
            let b = frame.rgb[i + 2] as i32;
            sampled += 1;
            let is_rare = r > 140 && g > 115 && b < 110;
            let is_magic = b > 140 && r < 140;
            let is_unique = r > 130 && g > 60 && g < 130 && b < 60;
            let is_bright_title = r > 175 && g > 175 && b > 175;
            if is_rare || is_magic || is_unique || is_bright_title {
                tinted_px += 1;
            }
        }
    }
    let header_ratio = tinted_px as f32 / sampled.max(1) as f32;
    let header_bonus = if header_ratio >= 0.04 { 0.9 } else { 0.0 };

    (dark as f32 / total as f32, text as f32 / total as f32, header_bonus)
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    let x1 = a.x.max(b.x);
    let y1 = a.y.max(b.y);
    let x2 = (a.x + a.w).min(b.x + b.w);
    let y2 = (a.y + a.h).min(b.y + b.h);
    if x2 <= x1 || y2 <= y1 {
        return false;
    }
    let inter = (x2 - x1) * (y2 - y1);
    let min_area = (a.w * a.h).min(b.w * b.h).max(1);
    inter * 4 >= min_area
}

fn expand_rect(r: Rect, fw: u32, fh: u32, left: u32, top: u32, right: u32, bottom: u32) -> Rect {
    let x0 = r.x.saturating_sub(left);
    let y0 = r.y.saturating_sub(top);
    let x1 = (r.x + r.w + right).min(fw);
    let y1 = (r.y + r.h + bottom).min(fh);
    Rect {
        x: x0,
        y: y0,
        w: x1.saturating_sub(x0),
        h: y1.saturating_sub(y0),
    }
}

/// Preprocess a PoE2 tooltip crop for fast, high-accuracy Tesseract 5 OCR:
/// - Uses max(R, G, B) luminance so bright blue explicit mods (#8888FF) and gold titles stay crisp.
/// - Inverts to black text on pure white background.
/// - Upscales 2x when narrow so small font glyphs read cleanly.
/// - Adds a 16px white padding border.
pub fn prep_tooltip_for_ocr(frame: &RgbFrame, rect: Rect) -> (u32, u32, Vec<u8>) {
    let scale: u32 = if rect.w < 640 { 2 } else { 1 };
    let pad: u32 = 16;
    let out_w = rect.w * scale + pad * 2;
    let out_h = rect.h * scale + pad * 2;
    let mut gray = vec![255u8; (out_w * out_h) as usize];

    let fw = frame.width as usize;
    let rx = rect.x as usize;
    let ry = rect.y as usize;
    let rw = rect.w as usize;
    let rh = rect.h as usize;

    // Extract max(R, G, B) channel on source crop with adaptive per-row background subtraction!
    // On pitch-black body rows, bg ≈ 12 -> low stays 48.
    // On colored Rare (gold) / Magic (blue) / Unique (orange) header banners, bg ≈ 70-120 ->
    // low rises to bg + 34 so the ornate banner background turns pure white while text stays crisp black!
    let mut src_lum = vec![0u8; rw * rh];
    let mut row_low = vec![48.0f32; rh];
    let mut row_high = vec![172.0f32; rh];
    let x_sample_start = (rw * 12) / 100;
    let x_sample_end = (rw * 88) / 100;
    let mut sample_buf: Vec<u8> = Vec::with_capacity(rw / 4 + 4);

    for y in 0..rh {
        let row_off = ((ry + y) * fw + rx) * 3;
        for x in 0..rw {
            let i = row_off + x * 3;
            let r = frame.rgb[i];
            let g = frame.rgb[i + 1];
            let b = frame.rgb[i + 2];
            src_lum[y * rw + x] = r.max(g).max(b);
        }
        sample_buf.clear();
        let mut sx = x_sample_start;
        while sx < x_sample_end {
            sample_buf.push(src_lum[y * rw + sx]);
            sx += 4;
        }
        if !sample_buf.is_empty() {
            sample_buf.sort_unstable();
            let bg = sample_buf[sample_buf.len() / 3] as f32;
            let lo = (bg + 34.0).clamp(48.0, 155.0);
            let hi = (lo + 58.0).clamp(172.0, 240.0);
            row_low[y] = lo;
            row_high[y] = hi;
            // Blank ornate corner filigree on colored top header banners (top 18% when bg >= 45).
            if y < (rh * 18) / 100 && bg >= 45.0 {
                let edge = (rw * 7) / 100;
                for x in 0..edge {
                    src_lum[y * rw + x] = 0;
                }
                for x in rw.saturating_sub(edge)..rw {
                    src_lum[y * rw + x] = 0;
                }
            }
        }
    }

    let map_inverted = |lum: u8, lo: f32, hi: f32| -> u8 {
        if (lum as f32) <= lo {
            255
        } else if (lum as f32) >= hi {
            0
        } else {
            let t = (lum as f32 - lo) / (hi - lo);
            ((1.0 - t) * 255.0).round().clamp(0.0, 255.0) as u8
        }
    };

    if scale == 1 {
        for y in 0..rh {
            let dst_row = (y as u32 + pad) * out_w + pad;
            let lo = row_low[y];
            let hi = row_high[y];
            for x in 0..rw {
                gray[(dst_row + x as u32) as usize] = map_inverted(src_lum[y * rw + x], lo, hi);
            }
        }
    } else {
        // Fast 2x bilinear upscale for crisp small PoE2 fonts.
        let sw = (rw * 2) as u32;
        let sh = (rh * 2) as u32;
        for oy in 0..sh {
            let sy_f = (oy as f32 + 0.5) / 2.0 - 0.5;
            let y0 = sy_f.floor().clamp(0.0, (rh - 1) as f32) as usize;
            let y1 = (y0 + 1).min(rh - 1);
            let fy = (sy_f - y0 as f32).clamp(0.0, 1.0);
            let lo = row_low[y0];
            let hi = row_high[y0];
            let dst_row = (oy + pad) * out_w + pad;
            for ox in 0..sw {
                let sx_f = (ox as f32 + 0.5) / 2.0 - 0.5;
                let x0 = sx_f.floor().clamp(0.0, (rw - 1) as f32) as usize;
                let x1 = (x0 + 1).min(rw - 1);
                let fx = (sx_f - x0 as f32).clamp(0.0, 1.0);

                let v00 = src_lum[y0 * rw + x0] as f32;
                let v10 = src_lum[y0 * rw + x1] as f32;
                let v01 = src_lum[y1 * rw + x0] as f32;
                let v11 = src_lum[y1 * rw + x1] as f32;
                let top = v00 + (v10 - v00) * fx;
                let bot = v01 + (v11 - v01) * fx;
                let val = (top + (bot - top) * fy).round().clamp(0.0, 255.0) as u8;
                gray[(dst_row + ox) as usize] = map_inverted(val, lo, hi);
            }
        }
    }

    (out_w, out_h, gray)
}

/// Compact binary bright-text fingerprint of a tooltip's top region (title + core lines).
/// Ignores dark background shimmer while immediately detecting when the tooltip closes
/// or switches to a different item.
#[derive(Debug, Clone)]
pub struct TooltipTextMask {
    pub watch_rect: Rect,
    pub step: u32,
    pub bits: Vec<bool>,
    pub bright_count: usize,
}

/// Choose the compact upper region (title + first stat lines) of a tooltip to watch cleanly.
pub fn watch_subrect(rect: Rect, win_w: u32, win_h: u32) -> Rect {
    let x = rect.x.min(win_w.saturating_sub(1));
    let y = rect.y.min(win_h.saturating_sub(1));
    let w = rect.w.min(win_w.saturating_sub(x)).max(1);
    // Top 55% (capped at 360px tall) captures item header + core lines while keeping X11 reads <1ms.
    let h = ((rect.h * 55) / 100)
        .clamp(96, 360)
        .min(rect.h)
        .min(win_h.saturating_sub(y))
        .max(1);
    Rect { x, y, w, h }
}

/// Extract a bright-text mask directly from an already-captured RGB window frame (zero X11 cost).
pub fn extract_text_mask_from_frame(frame: &RgbFrame, tooltip_rect: Rect) -> TooltipTextMask {
    let wr = watch_subrect(tooltip_rect, frame.width, frame.height);
    let step: u32 = 4;
    let mut bits = Vec::new();
    let mut bright_count = 0usize;
    let fw = frame.width as usize;

    let mut y = wr.y;
    while y < wr.y + wr.h {
        let mut x = wr.x;
        while x < wr.x + wr.w {
            let i = (y as usize * fw + x as usize) * 3;
            let is_bright = if i + 2 < frame.rgb.len() {
                frame.rgb[i].max(frame.rgb[i + 1]).max(frame.rgb[i + 2]) >= 115
            } else {
                false
            };
            if is_bright {
                bright_count += 1;
            }
            bits.push(is_bright);
            x += step;
        }
        y += step;
    }

    TooltipTextMask {
        watch_rect: wr,
        step,
        bits,
        bright_count,
    }
}

/// Fast sub-rectangle capture (~1ms) of ONLY the watched tooltip header region.
pub fn capture_subrect_text_mask(
    conn: &DisplayConn,
    win: &GameWindowInfo,
    baseline: &TooltipTextMask,
) -> Result<TooltipTextMask> {
    let wr = baseline.watch_rect;
    if wr.x + wr.w > win.width as u32 || wr.y + wr.h > win.height as u32 {
        return Err(anyhow!("watched tooltip rect outside current window bounds"));
    }
    #[cfg(target_os = "linux")]
    let (data, bpp) = {
        let reply = conn
            .conn
            .get_image(
                ImageFormat::Z_PIXMAP,
                win.window as Window,
                wr.x as i16,
                wr.y as i16,
                wr.w as u16,
                wr.h as u16,
                !0u32,
            )
            .context("X11 sub-rect get_image failed")?
            .reply()
            .context("X11 sub-rect get_image reply failed")?;
        let rw = wr.w as usize;
        let rh = wr.h as usize;
        let bpp = reply.data.len() / (rw * rh).max(1);
        if bpp < 3 {
            return Err(anyhow!("unexpected sub-rect image bpp={bpp}"));
        }
        (reply.data, bpp)
    };
    #[cfg(target_os = "windows")]
    let (data, bpp) = {
        let _ = conn;
        let rgb = crate::win32_overlay::capture_screen_rect_rgb(
            win.x as i32 + wr.x as i32,
            win.y as i32 + wr.y as i32,
            wr.w,
            wr.h,
        )?;
        (rgb, 3usize)
    };

    let rw = wr.w as usize;
    let rh = wr.h as usize;
    let step = baseline.step as usize;
    let mut bits = Vec::with_capacity(baseline.bits.len());
    let mut bright_count = 0usize;
    let mut y = 0usize;
    while y < rh {
        let mut x = 0usize;
        while x < rw {
            let i = (y * rw + x) * bpp;
            let is_bright = if i + 2 < data.len() {
                data[i].max(data[i + 1]).max(data[i + 2]) >= 115
            } else {
                false
            };
            if is_bright {
                bright_count += 1;
            }
            bits.push(is_bright);
            x += step;
        }
        y += step;
    }

    Ok(TooltipTextMask {
        watch_rect: wr,
        step: baseline.step,
        bits,
        bright_count,
    })
}

/// Returns mismatch ratio in [0.0, 1.0] between two bright-text masks.
/// ~0.00-0.05 means the exact same item tooltip is still highlighted;
/// >= 0.28 means a different item is highlighted or the tooltip disappeared.
pub fn text_mask_diff_ratio(a: &TooltipTextMask, b: &TooltipTextMask) -> f32 {
    if a.bits.len() != b.bits.len() || a.bits.is_empty() {
        return 1.0;
    }
    let denom = a.bright_count.max(b.bright_count);
    if denom == 0 {
        return 0.0;
    }
    let diff = a
        .bits
        .iter()
        .zip(b.bits.iter())
        .filter(|(&x, &y)| x != y)
        .count();
    diff as f32 / denom as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_mask_detects_item_change_and_ignores_dark_shimmer() {
        let w = 640u32;
        let h = 480u32;
        let rect = Rect { x: 100, y: 80, w: 300, h: 240 };
        let mut rgb1 = vec![8u8; (w * h * 3) as usize];
        // Draw bright item text lines inside rect
        for y in 100..120u32 {
            for x in 140..340u32 {
                let i = ((y * w + x) * 3) as usize;
                rgb1[i] = 220;
                rgb1[i + 1] = 210;
                rgb1[i + 2] = 160;
            }
        }
        let f1 = RgbFrame { width: w, height: h, rgb: rgb1.clone() };
        let m1 = extract_text_mask_from_frame(&f1, rect);
        assert!(m1.bright_count > 50);

        // Minor background dark shimmer (8 -> 24) should have 0.0 diff!
        let mut rgb_shimmer = rgb1.clone();
        for p in rgb_shimmer.iter_mut() {
            if *p == 8 {
                *p = 24;
            }
        }
        let m_shimmer = extract_text_mask_from_frame(&RgbFrame { width: w, height: h, rgb: rgb_shimmer }, rect);
        assert!(text_mask_diff_ratio(&m1, &m_shimmer) < 0.01);

        // Tooltip closed (plain dark or different bright pattern) -> huge diff!
        let f_closed = RgbFrame { width: w, height: h, rgb: vec![20u8; (w * h * 3) as usize] };
        let m_closed = extract_text_mask_from_frame(&f_closed, rect);
        assert!(text_mask_diff_ratio(&m1, &m_closed) >= 0.95);
    }

    #[test]
    fn splits_two_side_by_side_compare_tooltips_cleanly() {
        let w = 2380u32;
        let h = 1400u32;
        let mut rgb = vec![105u8; (w * h * 3) as usize];

        // Dark background spanning both adjacent compare tooltips (1380..2260, y=500..1120)
        // PLUS a bottom controller bar spanning across both tooltips!
        for y in 500..1120u32 {
            for x in 1380..2260u32 {
                let i = ((y * w + x) * 3) as usize;
                rgb[i] = 10;
                rgb[i + 1] = 12;
                rgb[i + 2] = 16;
            }
        }
        // Left tooltip text (EQUIPPED Rare chest: x=1420..1780)
        for line in 0..8u32 {
            let y0 = 540 + line * 48;
            for y in y0..(y0 + 12) {
                for x in 1430..1760u32 {
                    if (x / 2) % 2 == 0 {
                        let i = ((y * w + x) * 3) as usize;
                        rgb[i] = 235;
                        rgb[i + 1] = 210;
                        rgb[i + 2] = 85;
                    }
                }
            }
        }
        // Right tooltip text (CANDIDATE White chest: x=1860..2210)
        for line in 0..5u32 {
            let y0 = 560 + line * 48;
            for y in y0..(y0 + 12) {
                for x in 1870..2190u32 {
                    if (x / 2) % 2 == 0 {
                        let i = ((y * w + x) * 3) as usize;
                        rgb[i] = 220;
                        rgb[i + 1] = 220;
                        rgb[i + 2] = 220;
                    }
                }
            }
        }
        // Bottom controller prompt bar spanning across BOTH tooltips (y=1080..1100, x=1400..2240)
        for y in 1080..1096u32 {
            for x in 1400..2240u32 {
                if (x / 3) % 2 == 0 {
                    let i = ((y * w + x) * 3) as usize;
                    rgb[i] = 200;
                    rgb[i + 1] = 200;
                    rgb[i + 2] = 200;
                }
            }
        }

        let frame = RgbFrame { width: w, height: h, rgb };
        let crops = detect_tooltips(&frame);
        assert_eq!(crops.len(), 2, "must split two side-by-side compare tooltips into 2 separate boxes");
        assert!(crops[0].rect.w < 500 && crops[1].rect.w < 500);
        assert_eq!(crops[0].rarity_hint, Some("Rare (Yellow)"));
        assert_eq!(crops[1].rarity_hint, Some("Normal (White)"));
    }

    #[test]
    fn detects_synthetic_dark_tooltip_box_with_blue_mods() {
        let w = 1280u32;
        let h = 720u32;
        // Bright textured game background (mid-brown/grey terrain).
        let mut rgb = vec![110u8; (w * h * 3) as usize];
        // Draw a PoE2-style dark tooltip at (700, 140), size 400x360.
        for y in 140..500u32 {
            for x in 700..1100u32 {
                let i = ((y * w + x) * 3) as usize;
                rgb[i] = 10;
                rgb[i + 1] = 12;
                rgb[i + 2] = 16;
            }
        }
        // Gold rare header text band
        for y in 152..172u32 {
            for x in 760..1040u32 {
                if (x / 3) % 2 == 0 {
                    let i = ((y * w + x) * 3) as usize;
                    rgb[i] = 245;
                    rgb[i + 1] = 220;
                    rgb[i + 2] = 80;
                }
            }
        }
        // Bright blue explicit mod lines
        for line in 0..8u32 {
            let y0 = 210 + line * 28;
            for y in y0..(y0 + 10) {
                for x in 740..1050u32 {
                    if (x / 2) % 2 == 0 {
                        let i = ((y * w + x) * 3) as usize;
                        rgb[i] = 136;
                        rgb[i + 1] = 136;
                        rgb[i + 2] = 255;
                    }
                }
            }
        }

        let frame = RgbFrame { width: w, height: h, rgb };
        let crops = detect_tooltips(&frame);
        assert_eq!(crops.len(), 1, "should detect exactly 1 tooltip box");
        let r = crops[0].rect;
        assert!(r.x <= 705 && r.x >= 685);
        assert!(r.w >= 390 && r.w <= 430);
        // Verify blue mod text became crisp dark pixels (< 40) on white background (255).
        let dark_text_px = crops[0].gray.iter().filter(|&&p| p < 40).count();
        let white_bg_px = crops[0].gray.iter().filter(|&&p| p > 240).count();
        assert!(dark_text_px > 1000, "blue text must remain crisp dark after max(R,G,B) inversion");
        assert!(white_bg_px > 10000);
    }
}
