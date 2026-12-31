//! Native Windows (Win32) per-pixel alpha layered overlay window helper.
//!
//! Renders Cairo `Format::ARgb32` (premultiplied 32-bit BGRA on little-endian x86_64) directly
//! to a borderless, topmost `WS_EX_LAYERED` window via `CreateDIBSection` + `UpdateLayeredWindow`
//! with zero pixel conversion, zero taskbar icon, and true click-through / partial TopBar regions.
#![cfg(target_os = "windows")]
#![allow(clippy::too_many_arguments)]

use anyhow::{anyhow, Result};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM,
    LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentThreadId, OpenProcess, ReleaseMutex, PROCESS_QUERY_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_CONTROL,
    VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F4, VK_HOME, VK_LEFT, VK_MENU, VK_NEXT, VK_PRIOR,
    VK_RETURN, VK_RIGHT, VK_SHIFT, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, FindWindowW, GetCursorPos, GetForegroundWindow, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, LoadCursorW,
    LoadIconW, MsgWaitForMultipleObjects, PeekMessageW, PostMessageW, PostThreadMessageW,
    RegisterClassExW, RegisterWindowMessageW, SetCursor, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, TrackPopupMenu, TranslateMessage, UpdateLayeredWindow, CS_HREDRAW,
    CS_VREDRAW, GWL_EXSTYLE, GWL_USERDATA, HICON, HTCLIENT, HTTRANSPARENT, HWND_NOTOPMOST,
    HWND_TOP, HWND_TOPMOST,
    IDC_ARROW, IDI_APPLICATION, MA_ACTIVATE, MA_NOACTIVATE, MF_CHECKED, MF_SEPARATOR, MF_STRING,
    MSG, PM_NOREMOVE, PM_REMOVE, QS_ALLINPUT, SC_MAXIMIZE, SC_RESTORE, SM_CXSCREEN, SM_CYSCREEN,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE,
    SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    ULW_ALPHA, WM_APP, WM_CHAR, WM_CLOSE, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDBLCLK, WM_MBUTTONDOWN, WM_MBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_NULL, WM_PAINT,
    WM_RBUTTONDBLCLK, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_SYSCOMMAND, WM_SYSKEYDOWN,
    WM_XBUTTONDOWN, WM_XBUTTONUP, WNDCLASSEXW, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_MINIMIZE,
    WS_MINIMIZEBOX, WS_OVERLAPPED, WS_POPUP, WS_SYSMENU,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_QUERYOPEN: u32 = 0x0013;
pub const WM_EXALTED_WAKE: u32 = WM_APP + 7;
const WM_EXALTED_TRAY: u32 = WM_APP + 9;
pub const WM_EXALTED_SHOW_EXISTING: u32 = WM_APP + 10;
const TASKBAR_HOST_CLASS: &str = "ExaltedUITaskbarHost";
const TRAY_ICON_UID: u32 = 1;
const TRAY_CMD_OPEN: usize = 1001;
const TRAY_CMD_TOGGLE_BAR: usize = 1002;
const TRAY_CMD_PRICE: usize = 1003;
const TRAY_CMD_MARKET: usize = 1004;
const TRAY_CMD_INFO: usize = 1005;
const TRAY_CMD_SETTINGS: usize = 1006;
const TRAY_CMD_TASKBAR_ALWAYS: usize = 1007;
const TRAY_CMD_UPDATES: usize = 1008;
const TRAY_CMD_EXIT: usize = 1009;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Win32InputMode {
    ClickThrough,
    FullWindow,
    TopBarRect(i32, i32),
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub enum Win32Event {
    MouseDown { x: i32, y: i32, root_x: i32, root_y: i32, shift: bool },
    MouseUp { x: i32, y: i32, root_x: i32, root_y: i32 },
    MouseMove { x: i32, y: i32, root_x: i32, root_y: i32 },
    MouseLeave,
    MouseWheel { delta: i16, x: i32, y: i32 },
    KeySym { keysym: u32, ctrl: bool, shift: bool },
    RawKeyDown { vk: u16, ctrl: bool, alt: bool, shift: bool },
    FocusOut,
    Paint,
    TaskbarRestore,
    TrayRestore,
    TrayToggleTopBar,
    TrayOpenTab(u8),
    TrayToggleShowInTaskbar,
    TrayCheckUpdates,
    TaskbarClose,
}

thread_local! {
    static WIN32_EVENT_QUEUE: RefCell<VecDeque<(isize, Win32Event)>> =
        RefCell::new(VecDeque::with_capacity(64));
    static WIN32_CLASS_REGISTERED: RefCell<bool> = const { RefCell::new(false) };
    static WIN32_TASKBAR_CLASS_REGISTERED: RefCell<bool> = const { RefCell::new(false) };
    static WIN32_TASKBAR_CREATED_MSG: RefCell<u32> = const { RefCell::new(0) };
    static WIN32_TRAY_ACTIVE: RefCell<bool> = const { RefCell::new(false) };
    static WIN32_TRAY_SHOW_TASKBAR_ALWAYS: RefCell<bool> = const { RefCell::new(false) };
    static WIN32_TRAY_ICON_HANDLE: RefCell<HICON> = const { RefCell::new(ptr::null_mut()) };
    static WIN32_LAST_TASKBAR_RESTORE: RefCell<Option<std::time::Instant>> = const { RefCell::new(None) };
}

fn push_win32_event(hwnd: HWND, ev: Win32Event) {
    WIN32_EVENT_QUEUE.with(|q| q.borrow_mut().push_back((hwnd as isize, ev)));
}

pub fn drain_win32_events() -> Vec<(isize, Win32Event)> {
    WIN32_EVENT_QUEUE.with(|q| q.borrow_mut().drain(..).collect())
}

pub fn current_thread_id() -> u32 {
    unsafe { GetCurrentThreadId() }
}

pub fn wake_thread(thread_id: u32) {
    if thread_id != 0 {
        unsafe {
            PostThreadMessageW(thread_id, WM_EXALTED_WAKE, 0, 0);
        }
    }
}

/// Signal Windows input-idle on the main GUI thread immediately at startup so the OS
/// clears the `IDC_APPSTARTING` round loading cursor right away instead of holding it
/// for several seconds after launching from Explorer, Start Menu, or the installer.
pub fn dismiss_startup_cursor() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_NOREMOVE);
        let tid = GetCurrentThreadId();
        if PostThreadMessageW(tid, WM_NULL, 0, 0) != 0 {
            let _ = GetMessageW(&mut msg, ptr::null_mut(), 0, 0);
        }
        PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE);
    }
}

pub fn pump_messages() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

pub fn wait_for_messages(timeout_ms: u32) {
    unsafe {
        MsgWaitForMultipleObjects(0, ptr::null(), 0, timeout_ms, QS_ALLINPUT);
    }
}

pub fn screen_size() -> (i32, i32) {
    unsafe {
        (
            GetSystemMetrics(SM_CXSCREEN).max(800),
            GetSystemMetrics(SM_CYSCREEN).max(600),
        )
    }
}

pub fn focus_hwnd(hwnd_id: u64) {
    if hwnd_id != 0 {
        unsafe {
            SetForegroundWindow(hwnd_id as usize as HWND);
        }
    }
}

/// True if the currently focused foreground window belongs to Exalted-UI itself.
pub fn is_foreground_our_process() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, &mut pid);
        pid != 0 && pid == std::process::id()
    }
}

/// Returns the currently focused foreground window handle (or `0` if none).
pub fn foreground_hwnd() -> isize {
    unsafe { GetForegroundWindow() as isize }
}

/// True when `hwnd_id` belongs to a higher-privilege (Administrator) process that blocks
/// unelevated `SendInput` and low-level hooks via Windows UIPI.
pub fn is_window_elevated_mismatch(hwnd_id: u64) -> bool {
    if hwnd_id == 0 {
        return false;
    }
    unsafe {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd_id as usize as HWND, &mut pid);
        if pid == 0 || pid == std::process::id() {
            return false;
        }
        let h = OpenProcess(PROCESS_QUERY_INFORMATION, 0, pid);
        if h.is_null() {
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        CloseHandle(h);
        false
    }
}

fn loword_i16(v: isize) -> i32 {
    ((v as u32) & 0xffff) as i16 as i32
}

fn hiword_i16(v: isize) -> i32 {
    (((v as u32) >> 16) & 0xffff) as i16 as i32
}

fn is_shift_down() -> bool {
    unsafe { (GetKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0 }
}

fn is_ctrl_down() -> bool {
    unsafe { (GetKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0 }
}

fn is_alt_down() -> bool {
    unsafe { (GetKeyState(VK_MENU as i32) as u16 & 0x8000) != 0 }
}

fn cursor_root_xy() -> (i32, i32) {
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut pt);
    }
    (pt.x, pt.y)
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => {
            // GWL_USERDATA encodes input mode:
            //  0 = FullWindow (HTCLIENT everywhere)
            // -1 = ClickThrough (HTTRANSPARENT everywhere)
            // >0 = packed TopBarRect `(w << 16) | h` (HTCLIENT inside `0..w x 0..h`, HTTRANSPARENT outside!)
            let mode = GetWindowLongPtrW(hwnd, GWL_USERDATA);
            if mode < 0 {
                return HTTRANSPARENT as LRESULT;
            }
            if mode > 0 {
                let mut rc = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                GetWindowRect(hwnd, &mut rc);
                let sx = loword_i16(lparam);
                let sy = hiword_i16(lparam);
                let local_x = sx - rc.left;
                let local_y = sy - rc.top;
                let rect_w = ((mode >> 16) & 0x7fff) as i32;
                let rect_h = (mode & 0xffff) as i32;
                if local_x >= 0 && local_x < rect_w && local_y >= 0 && local_y < rect_h {
                    return HTCLIENT as LRESULT;
                }
                return HTTRANSPARENT as LRESULT;
            }
            return HTCLIENT as LRESULT;
        }
        WM_SETCURSOR => {
            if ((lparam as u32) & 0xffff) == HTCLIENT {
                SetCursor(LoadCursorW(ptr::null_mut(), IDC_ARROW));
                return 1;
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        WM_MOUSEACTIVATE => {
            // In FullWindow interactive mode, activate Exalted-UI BEFORE mouse down fires so
            // Path of Exile 2 loses foreground focus and never receives clicks behind the window!
            let mode = GetWindowLongPtrW(hwnd, GWL_USERDATA);
            if mode == 0 {
                return MA_ACTIVATE as LRESULT;
            }
            return MA_NOACTIVATE as LRESULT;
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            if GetWindowLongPtrW(hwnd, GWL_USERDATA) == 0 && GetForegroundWindow() != hwnd {
                SetForegroundWindow(hwnd);
                SetFocus(hwnd);
            }
            let x = loword_i16(lparam);
            let y = hiword_i16(lparam);
            let (rx, ry) = cursor_root_xy();
            push_win32_event(
                hwnd,
                Win32Event::MouseDown {
                    x,
                    y,
                    root_x: rx,
                    root_y: ry,
                    shift: is_shift_down(),
                },
            );
            return 0;
        }
        WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => {
            // Absorb right/middle/side clicks completely so they never pass through to the game!
            if GetWindowLongPtrW(hwnd, GWL_USERDATA) == 0 && GetForegroundWindow() != hwnd {
                SetForegroundWindow(hwnd);
                SetFocus(hwnd);
            }
            return 0;
        }
        WM_RBUTTONUP | WM_RBUTTONDBLCLK | WM_MBUTTONUP | WM_MBUTTONDBLCLK | WM_XBUTTONUP => {
            return 0;
        }
        WM_LBUTTONUP => {
            let x = loword_i16(lparam);
            let y = hiword_i16(lparam);
            let (rx, ry) = cursor_root_xy();
            push_win32_event(
                hwnd,
                Win32Event::MouseUp {
                    x,
                    y,
                    root_x: rx,
                    root_y: ry,
                },
            );
            return 0;
        }
        WM_MOUSEMOVE => {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut tme);
            let x = loword_i16(lparam);
            let y = hiword_i16(lparam);
            let (rx, ry) = cursor_root_xy();
            push_win32_event(
                hwnd,
                Win32Event::MouseMove {
                    x,
                    y,
                    root_x: rx,
                    root_y: ry,
                },
            );
            return 0;
        }
        WM_MOUSELEAVE => {
            push_win32_event(hwnd, Win32Event::MouseLeave);
            return 0;
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam as u32 >> 16) & 0xffff) as i16;
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            GetWindowRect(hwnd, &mut rc);
            let sx = loword_i16(lparam);
            let sy = hiword_i16(lparam);
            push_win32_event(
                hwnd,
                Win32Event::MouseWheel {
                    delta,
                    x: sx - rc.left,
                    y: sy - rc.top,
                },
            );
            return 0;
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wparam as u16;
            let ctrl = is_ctrl_down();
            let alt = is_alt_down() || msg == WM_SYSKEYDOWN;
            let shift = is_shift_down();
            push_win32_event(
                hwnd,
                Win32Event::RawKeyDown {
                    vk,
                    ctrl,
                    alt,
                    shift,
                },
            );
            if msg == WM_KEYDOWN {
                let keysym = match vk {
                    v if v == VK_ESCAPE => Some(0xff1bu32),
                    v if v == VK_BACK => Some(0xff08u32),
                    v if v == VK_DELETE => Some(0xffffu32),
                    v if v == VK_RETURN => Some(0xff0du32),
                    v if v == VK_TAB => Some(0xff09u32),
                    v if v == VK_HOME => Some(0xff50u32),
                    v if v == VK_LEFT => Some(0xff51u32),
                    v if v == VK_UP => Some(0xff52u32),
                    v if v == VK_RIGHT => Some(0xff53u32),
                    v if v == VK_DOWN => Some(0xff54u32),
                    v if v == VK_PRIOR => Some(0xff55u32),
                    v if v == VK_NEXT => Some(0xff56u32),
                    v if v == VK_END => Some(0xff57u32),
                    0x41 | 0x43 | 0x56 | 0x58 | 0x59 | 0x5a if ctrl && !alt => {
                        // Ctrl+A / C / V / X / Y / Z standard text-editor shortcuts
                        Some((vk as u8).to_ascii_lowercase() as u32)
                    }
                    _ => None,
                };
                if let Some(ks) = keysym {
                    push_win32_event(
                        hwnd,
                        Win32Event::KeySym {
                            keysym: ks,
                            ctrl,
                            shift,
                        },
                    );
                }
                return 0;
            } else if vk != VK_F4 {
                // Suppress Windows system-menu beep when recording Alt+<key> shortcuts.
                return 0;
            }
        }
        WM_CHAR => {
            let ch = wparam as u32;
            let altgr = is_ctrl_down() && is_alt_down();
            if (!is_ctrl_down() || altgr) && ch >= 0x20 && ch != 0x7f && !(0xd800..=0xdfff).contains(&ch) {
                let keysym = if ch <= 0xff { ch } else { 0x0100_0000 | ch };
                push_win32_event(
                    hwnd,
                    Win32Event::KeySym {
                        keysym,
                        ctrl: false,
                        shift: is_shift_down(),
                    },
                );
            }
            return 0;
        }
        WM_KILLFOCUS => {
            push_win32_event(hwnd, Win32Event::FocusOut);
            return 0;
        }
        WM_PAINT => {
            push_win32_event(hwnd, Win32Event::Paint);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn ensure_window_class_registered() -> Result<Vec<u16>> {
    let class_name = wide_null("ExaltedUiLayeredOverlayClass");
    let already = WIN32_CLASS_REGISTERED.with(|r| *r.borrow());
    if !already {
        unsafe {
            let hinst = GetModuleHandleW(ptr::null());
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(overlay_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: ptr::null_mut(),
                hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
                hbrBackground: ptr::null_mut(),
                lpszMenuName: ptr::null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: ptr::null_mut(),
            };
            RegisterClassExW(&wc);
        }
        WIN32_CLASS_REGISTERED.with(|r| *r.borrow_mut() = true);
    }
    Ok(class_name)
}

pub struct Win32LayeredWindow {
    hwnd: HWND,
    mem_dc: HDC,
    dib: HBITMAP,
    old_bitmap: HGDIOBJ,
    dib_bits: *mut u8,
    dib_w: i32,
    dib_h: i32,
    pub visible: bool,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    input_mode: Win32InputMode,
    topmost: bool,
}

impl Win32LayeredWindow {
    pub fn create(w: i32, h: i32, input_mode: Win32InputMode) -> Result<Self> {
        let class_name = ensure_window_class_registered()?;
        let title = wide_null("Exalted-UI");
        let mut ex_style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        if input_mode == Win32InputMode::ClickThrough {
            ex_style |= WS_EX_TRANSPARENT;
        }
        let hwnd = unsafe {
            let hinst = GetModuleHandleW(ptr::null());
            CreateWindowExW(
                ex_style,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                w.max(16),
                h.max(16),
                ptr::null_mut(),
                ptr::null_mut(),
                hinst,
                ptr::null(),
            )
        };
        if hwnd.is_null() {
            return Err(anyhow!("CreateWindowExW failed for Exalted-UI overlay"));
        }

        let mem_dc = unsafe {
            let screen_dc = GetDC(ptr::null_mut());
            let dc = CreateCompatibleDC(screen_dc);
            ReleaseDC(ptr::null_mut(), screen_dc);
            dc
        };
        if mem_dc.is_null() {
            unsafe {
                DestroyWindow(hwnd);
            }
            return Err(anyhow!("CreateCompatibleDC failed for Exalted-UI overlay"));
        }
        let mut win = Self {
            hwnd,
            mem_dc,
            dib: ptr::null_mut(),
            old_bitmap: ptr::null_mut(),
            dib_bits: ptr::null_mut(),
            dib_w: 0,
            dib_h: 0,
            visible: false,
            x: 0,
            y: 0,
            w: w.max(16),
            h: h.max(16),
            input_mode,
            topmost: true,
        };
        win.set_input_mode(input_mode);
        Ok(win)
    }

    pub fn hwnd_id(&self) -> isize {
        self.hwnd as isize
    }

    pub fn set_input_mode(&mut self, mode: Win32InputMode) {
        self.input_mode = mode;
        unsafe {
            let user_val: isize = match mode {
                Win32InputMode::FullWindow => 0,
                Win32InputMode::ClickThrough => -1,
                Win32InputMode::TopBarRect(w, h) => {
                    let pw = w.clamp(1, 32767) as isize;
                    let ph = h.clamp(1, 32767) as isize;
                    (pw << 16) | ph
                }
            };
            SetWindowLongPtrW(self.hwnd, GWL_USERDATA, user_val);
            let mut ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32;
            match mode {
                Win32InputMode::FullWindow => {
                    ex &= !(WS_EX_TRANSPARENT | WS_EX_NOACTIVATE);
                }
                Win32InputMode::TopBarRect(_, _) => {
                    ex = (ex & !WS_EX_TRANSPARENT) | WS_EX_NOACTIVATE;
                }
                Win32InputMode::ClickThrough => {
                    ex |= WS_EX_TRANSPARENT | WS_EX_NOACTIVATE;
                }
            }
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, ex as isize);
            // Required by Win32 so cached GWL_EXSTYLE changes (WS_EX_TRANSPARENT/NOACTIVATE) take effect immediately!
            let z_after = if self.topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
            SetWindowPos(
                self.hwnd,
                z_after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    fn ensure_dib(&mut self, w: i32, h: i32) -> Result<()> {
        if self.dib_w == w && self.dib_h == h && !self.dib.is_null() && !self.dib_bits.is_null() {
            return Ok(());
        }
        unsafe {
            if !self.dib.is_null() {
                // Deselect the bitmap from the DC before deleting it to prevent GDI handle leaks.
                if !self.old_bitmap.is_null() {
                    SelectObject(self.mem_dc, self.old_bitmap);
                    self.old_bitmap = ptr::null_mut();
                }
                DeleteObject(self.dib);
                self.dib = ptr::null_mut();
                self.dib_bits = ptr::null_mut();
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down DIB matching Cairo Format::ARgb32 row order
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [std::mem::zeroed(); 1],
            };
            let mut bits: *mut c_void = ptr::null_mut();
            let hbm = CreateDIBSection(
                self.mem_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                ptr::null_mut(),
                0,
            );
            if hbm.is_null() || bits.is_null() {
                return Err(anyhow!("CreateDIBSection failed"));
            }
            self.old_bitmap = SelectObject(self.mem_dc, hbm);
            self.dib = hbm;
            self.dib_bits = bits as *mut u8;
            self.dib_w = w;
            self.dib_h = h;
        }
        Ok(())
    }

    pub fn blit_argb32(&mut self, x: i32, y: i32, w: i32, h: i32, pixels: &[u8]) -> Result<()> {
        let w = w.max(1);
        let h = h.max(1);
        self.ensure_dib(w, h)?;
        let need = (w as usize) * (h as usize) * 4;
        let copy_n = need.min(pixels.len());
        unsafe {
            ptr::copy_nonoverlapping(pixels.as_ptr(), self.dib_bits, copy_n);
            if copy_n < need {
                ptr::write_bytes(self.dib_bits.add(copy_n), 0, need - copy_n);
            }
            let screen_dc = GetDC(ptr::null_mut());
            let pt_dst = POINT { x, y };
            let size = SIZE { cx: w, cy: h };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                self.hwnd,
                screen_dc,
                &pt_dst,
                &size,
                self.mem_dc,
                &pt_src,
                0,
                &blend,
                ULW_ALPHA,
            );
            ReleaseDC(ptr::null_mut(), screen_dc);
            if !self.visible {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.visible = true;
            }
            if self.topmost {
                SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
        }
        self.x = x;
        self.y = y;
        self.w = w;
        self.h = h;
        Ok(())
    }

    pub fn set_topmost(&mut self, topmost: bool) {
        self.topmost = topmost;
        unsafe {
            SetWindowPos(
                self.hwnd,
                if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST },
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    pub fn demote_behind(&mut self, fg_hwnd: isize) {
        self.topmost = false;
        unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            if fg_hwnd != 0 && fg_hwnd != self.hwnd as isize {
                SetWindowPos(
                    self.hwnd,
                    fg_hwnd as HWND,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    pub fn bring_to_front(&mut self, topmost: bool) {
        self.topmost = topmost;
        unsafe {
            if !self.visible {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.visible = true;
            }
            if topmost {
                SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            } else {
                SetWindowPos(
                    self.hwnd,
                    HWND_NOTOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                SetWindowPos(
                    self.hwnd,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE,
                );
            }
            self.grab_keyboard_focus();
        }
    }

    pub fn move_to(&mut self, x: i32, y: i32) {
        self.x = x;
        self.y = y;
        unsafe {
            let z_after = if self.topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
            SetWindowPos(
                self.hwnd,
                z_after,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }

    pub fn raise(&self) {
        unsafe {
            SetWindowPos(
                self.hwnd,
                if self.topmost { HWND_TOPMOST } else { HWND_TOP },
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
            );
        }
    }

    pub fn grab_keyboard_focus(&self) {
        unsafe {
            let z_after = if self.topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32;
            if (ex & WS_EX_NOACTIVATE) != 0 {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, (ex & !WS_EX_NOACTIVATE) as isize);
                SetWindowPos(
                    self.hwnd,
                    z_after,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
            SetForegroundWindow(self.hwnd);
            SetFocus(self.hwnd);
            if self.input_mode != Win32InputMode::FullWindow {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, (ex | WS_EX_NOACTIVATE) as isize);
                SetWindowPos(
                    self.hwnd,
                    z_after,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }

    pub fn hide(&mut self) {
        if self.visible {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
    }
}

impl Drop for Win32LayeredWindow {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.is_null() {
                DestroyWindow(self.hwnd);
                self.hwnd = ptr::null_mut();
            }
            if !self.dib.is_null() {
                if !self.mem_dc.is_null() && !self.old_bitmap.is_null() {
                    SelectObject(self.mem_dc, self.old_bitmap);
                    self.old_bitmap = ptr::null_mut();
                }
                DeleteObject(self.dib);
                self.dib = ptr::null_mut();
            }
            if !self.mem_dc.is_null() {
                DeleteDC(self.mem_dc);
                self.mem_dc = ptr::null_mut();
            }
        }
    }
}

/// Capture an RGB24 rectangle directly from the Windows desktop via GDI `BitBlt`.
pub fn capture_screen_rect_rgb(x: i32, y: i32, width: u32, height: u32) -> Result<Vec<u8>> {
    if width == 0 || height == 0 {
        return Err(anyhow!("empty capture rect"));
    }
    unsafe {
        let screen_dc = GetDC(ptr::null_mut());
        if screen_dc.is_null() {
            return Err(anyhow!("GetDC failed"));
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_null() {
            ReleaseDC(ptr::null_mut(), screen_dc);
            return Err(anyhow!("CreateCompatibleDC failed during capture"));
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [std::mem::zeroed(); 1],
        };
        let mut bits: *mut c_void = ptr::null_mut();
        let hbm = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        if hbm.is_null() || bits.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(ptr::null_mut(), screen_dc);
            return Err(anyhow!("CreateDIBSection failed during capture"));
        }
        let old_obj = SelectObject(mem_dc, hbm);
        BitBlt(
            mem_dc,
            0,
            0,
            width as i32,
            height as i32,
            screen_dc,
            x,
            y,
            SRCCOPY,
        );
        let px_count = (width as usize) * (height as usize);
        let bgra = std::slice::from_raw_parts(bits as *const u8, px_count * 4);
        let mut rgb = Vec::with_capacity(px_count * 3);
        for chunk in bgra.as_chunks::<4>().0 {
            rgb.push(chunk[2]); // R
            rgb.push(chunk[1]); // G
            rgb.push(chunk[0]); // B
        }
        SelectObject(mem_dc, old_obj);
        DeleteObject(hbm);
        DeleteDC(mem_dc);
        ReleaseDC(ptr::null_mut(), screen_dc);
        Ok(rgb)
    }
}

fn build_notify_icon_data(hwnd: HWND, hicon: HICON) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ICON_UID;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_EXALTED_TRAY;
    nid.hIcon = hicon;
    let tip = "Exalted-UI — Click to open";
    for (i, ch) in tip.encode_utf16().take(nid.szTip.len() - 1).enumerate() {
        nid.szTip[i] = ch;
    }
    nid
}

fn push_debounced_taskbar_restore(hwnd: HWND) {
    let should_emit = WIN32_LAST_TASKBAR_RESTORE.with(|last| {
        let now = std::time::Instant::now();
        let ok = last
            .borrow()
            .is_none_or(|prev| now.duration_since(prev) >= std::time::Duration::from_millis(200));
        if ok {
            *last.borrow_mut() = Some(now);
        }
        ok
    });
    if should_emit {
        push_win32_event(hwnd, Win32Event::TaskbarRestore);
    }
}

unsafe extern "system" fn taskbar_host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let taskbar_created = WIN32_TASKBAR_CREATED_MSG.with(|m| *m.borrow());
    if taskbar_created != 0 && msg == taskbar_created {
        let tray_on = WIN32_TRAY_ACTIVE.with(|a| *a.borrow());
        if tray_on {
            let hicon = WIN32_TRAY_ICON_HANDLE.with(|i| *i.borrow());
            let nid = build_notify_icon_data(hwnd, hicon);
            Shell_NotifyIconW(NIM_ADD, &nid);
        }
        return 0;
    }

    match msg {
        WM_QUERYOPEN => {
            push_debounced_taskbar_restore(hwnd);
            0
        }
        WM_SYSCOMMAND => {
            let cmd = (wparam as u32) & 0xFFF0;
            if cmd == SC_RESTORE || cmd == SC_MAXIMIZE {
                push_debounced_taskbar_restore(hwnd);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            push_win32_event(hwnd, Win32Event::TaskbarClose);
            0
        }
        WM_EXALTED_SHOW_EXISTING => {
            push_win32_event(hwnd, Win32Event::TrayRestore);
            0
        }
        WM_EXALTED_TRAY => {
            let ev = (lparam as u32) & 0xFFFF;
            if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                push_win32_event(hwnd, Win32Event::TrayRestore);
                return 0;
            }
            if ev == WM_RBUTTONUP {
                let menu = CreatePopupMenu();
                if !menu.is_null() {
                    let open_lbl = wide_null("Open Exalted-UI");
                    let bar_lbl = wide_null("Show / Hide Top Bar");
                    let price_lbl = wide_null("Price Check");
                    let market_lbl = wide_null("Market Search");
                    let info_lbl = wide_null("Item Info DB");
                    let settings_lbl = wide_null("Settings");
                    let taskbar_lbl = wide_null("Show in Taskbar Always");
                    let updates_lbl = wide_null("Check for Updates");
                    let exit_lbl = wide_null("Exit Exalted-UI");
                    let tb_checked = WIN32_TRAY_SHOW_TASKBAR_ALWAYS.with(|b| *b.borrow());
                    let tb_flags = if tb_checked {
                        MF_STRING | MF_CHECKED
                    } else {
                        MF_STRING
                    };
                    AppendMenuW(menu, MF_STRING, TRAY_CMD_OPEN, open_lbl.as_ptr());
                    AppendMenuW(menu, MF_STRING, TRAY_CMD_TOGGLE_BAR, bar_lbl.as_ptr());
                    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
                    AppendMenuW(menu, MF_STRING, TRAY_CMD_PRICE, price_lbl.as_ptr());
                    AppendMenuW(menu, MF_STRING, TRAY_CMD_MARKET, market_lbl.as_ptr());
                    AppendMenuW(menu, MF_STRING, TRAY_CMD_INFO, info_lbl.as_ptr());
                    AppendMenuW(menu, MF_STRING, TRAY_CMD_SETTINGS, settings_lbl.as_ptr());
                    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
                    AppendMenuW(menu, tb_flags, TRAY_CMD_TASKBAR_ALWAYS, taskbar_lbl.as_ptr());
                    AppendMenuW(menu, MF_STRING, TRAY_CMD_UPDATES, updates_lbl.as_ptr());
                    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
                    AppendMenuW(menu, MF_STRING, TRAY_CMD_EXIT, exit_lbl.as_ptr());
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    SetForegroundWindow(hwnd);
                    let chosen = TrackPopupMenu(
                        menu,
                        TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                        pt.x,
                        pt.y,
                        0,
                        hwnd,
                        ptr::null(),
                    );
                    PostMessageW(hwnd, 0, 0, 0);
                    DestroyMenu(menu);
                    match chosen as usize {
                        TRAY_CMD_OPEN => push_win32_event(hwnd, Win32Event::TrayRestore),
                        TRAY_CMD_TOGGLE_BAR => push_win32_event(hwnd, Win32Event::TrayToggleTopBar),
                        TRAY_CMD_PRICE => push_win32_event(hwnd, Win32Event::TrayOpenTab(0)),
                        TRAY_CMD_INFO => push_win32_event(hwnd, Win32Event::TrayOpenTab(1)),
                        TRAY_CMD_MARKET => push_win32_event(hwnd, Win32Event::TrayOpenTab(2)),
                        TRAY_CMD_SETTINGS => push_win32_event(hwnd, Win32Event::TrayOpenTab(3)),
                        TRAY_CMD_TASKBAR_ALWAYS => {
                            push_win32_event(hwnd, Win32Event::TrayToggleShowInTaskbar)
                        }
                        TRAY_CMD_UPDATES => push_win32_event(hwnd, Win32Event::TrayCheckUpdates),
                        TRAY_CMD_EXIT => push_win32_event(hwnd, Win32Event::TaskbarClose),
                        _ => {}
                    }
                }
                return 0;
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Lightweight Win32 System Tray notification icon + optional Taskbar presence host.
/// Always keeps a golden-icon notification entry in the Windows System Tray with right-click
/// options while running, and shows/hides the Windows Taskbar entry dynamically (by default
/// only while the main window is open, or always when `Show in taskbar always` is checked).
pub struct Win32TaskbarTrayHost {
    hwnd: HWND,
    hicon: HICON,
    taskbar_visible: bool,
}

impl Win32TaskbarTrayHost {
    pub fn create(show_taskbar: bool, show_in_taskbar_always: bool) -> Result<Self> {
        let class_name = wide_null(TASKBAR_HOST_CLASS);
        let hinst = unsafe { GetModuleHandleW(ptr::null()) };
        let hicon = unsafe {
            // MAKEINTRESOURCEW(1): embedded icon resource ID 1 from packaging/windows/exalted-ui.rc.
            let embedded = LoadIconW(hinst, ptr::without_provenance::<u16>(1));
            if embedded.is_null() {
                LoadIconW(ptr::null_mut(), IDI_APPLICATION)
            } else {
                embedded
            }
        };

        let already = WIN32_TASKBAR_CLASS_REGISTERED.with(|r| *r.borrow());
        if !already {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(taskbar_host_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: hicon,
                hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
                hbrBackground: ptr::null_mut(),
                lpszMenuName: ptr::null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: hicon,
            };
            unsafe {
                RegisterClassExW(&wc);
                let msg = RegisterWindowMessageW(wide_null("TaskbarCreated").as_ptr());
                WIN32_TASKBAR_CREATED_MSG.with(|m| *m.borrow_mut() = msg);
            }
            WIN32_TASKBAR_CLASS_REGISTERED.with(|r| *r.borrow_mut() = true);
        }

        let title = wide_null("Exalted-UI");
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MINIMIZE;
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_APPWINDOW,
                class_name.as_ptr(),
                title.as_ptr(),
                style,
                -32000,
                -32000,
                160,
                40,
                ptr::null_mut(),
                ptr::null_mut(),
                hinst,
                ptr::null(),
            )
        };
        if hwnd.is_null() {
            return Err(anyhow!("CreateWindowExW failed for Exalted-UI taskbar host"));
        }
        WIN32_TRAY_ICON_HANDLE.with(|i| *i.borrow_mut() = hicon);
        WIN32_TRAY_ACTIVE.with(|a| *a.borrow_mut() = true);
        WIN32_TRAY_SHOW_TASKBAR_ALWAYS.with(|b| *b.borrow_mut() = show_in_taskbar_always);

        // Always keep the notification icon visible in the Windows System Tray while running!
        unsafe {
            let nid = build_notify_icon_data(hwnd, hicon);
            Shell_NotifyIconW(NIM_ADD, &nid);
            if show_taskbar {
                ShowWindow(hwnd, SW_SHOWMINNOACTIVE);
            } else {
                ShowWindow(hwnd, SW_HIDE);
            }
        }

        Ok(Self {
            hwnd,
            hicon,
            taskbar_visible: show_taskbar,
        })
    }

    pub fn set_taskbar_visible(&mut self, visible: bool, show_in_taskbar_always: bool) {
        WIN32_TRAY_SHOW_TASKBAR_ALWAYS.with(|b| *b.borrow_mut() = show_in_taskbar_always);
        if self.hwnd.is_null() || self.taskbar_visible == visible {
            return;
        }
        self.taskbar_visible = visible;
        unsafe {
            if visible {
                ShowWindow(self.hwnd, SW_SHOWMINNOACTIVE);
            } else {
                ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }
}

impl Drop for Win32TaskbarTrayHost {
    fn drop(&mut self) {
        WIN32_TRAY_ACTIVE.with(|a| *a.borrow_mut() = false);
        unsafe {
            if !self.hwnd.is_null() {
                let nid = build_notify_icon_data(self.hwnd, self.hicon);
                Shell_NotifyIconW(NIM_DELETE, &nid);
                DestroyWindow(self.hwnd);
                self.hwnd = ptr::null_mut();
            }
        }
    }
}

/// Cross-process Win32 named mutex ensuring only one Exalted-UI instance can run at a time.
/// If a second instance starts, it wakes the already-running instance and returns `None`.
pub struct Win32SingleInstance {
    handle: HANDLE,
}

impl Win32SingleInstance {
    pub fn acquire(name: &str, wake_existing: bool) -> Option<Self> {
        let wide_name = wide_null(name);
        let max_attempts = if std::env::var_os("EXALTED_UI_RESTARTING").is_some() {
            30
        } else {
            1
        };
        for attempt in 0..max_attempts {
            unsafe {
                let handle = CreateMutexW(ptr::null(), 1, wide_name.as_ptr());
                if handle.is_null() {
                    return None;
                }
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    CloseHandle(handle);
                    if attempt + 1 < max_attempts {
                        std::thread::sleep(std::time::Duration::from_millis(120));
                        continue;
                    }
                    if wake_existing {
                        let cls = wide_null(TASKBAR_HOST_CLASS);
                        let existing = FindWindowW(cls.as_ptr(), ptr::null());
                        if !existing.is_null() {
                            PostMessageW(existing, WM_EXALTED_SHOW_EXISTING, 0, 0);
                        }
                    }
                    return None;
                }
                return Some(Self { handle });
            }
        }
        None
    }
}

impl Drop for Win32SingleInstance {
    fn drop(&mut self) {
        unsafe {
            if !self.handle.is_null() {
                ReleaseMutex(self.handle);
                CloseHandle(self.handle);
                self.handle = ptr::null_mut();
            }
        }
    }
}
