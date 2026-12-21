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
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, HWND, LPARAM, LRESULT, POINT, RECT, SIZE,
    WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, PROCESS_QUERY_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_CONTROL,
    VK_ESCAPE, VK_F4, VK_MENU, VK_RETURN, VK_SHIFT, VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetForegroundWindow, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, MsgWaitForMultipleObjects, PeekMessageW, PostThreadMessageW,
    RegisterClassExW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE, GWL_USERDATA,
    HTCLIENT, HTTRANSPARENT, HWND_TOPMOST, MSG, PM_REMOVE, QS_ALLINPUT, SM_CXSCREEN, SM_CYSCREEN,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA,
    WM_APP, WM_CHAR, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCHITTEST, WM_PAINT, WM_SYSKEYDOWN, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
pub const WM_EXALTED_WAKE: u32 = WM_APP + 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Win32InputMode {
    ClickThrough,
    FullWindow,
    TopBar(i32),
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub enum Win32Event {
    MouseDown { x: i32, y: i32, root_x: i32, root_y: i32 },
    MouseUp { x: i32, y: i32, root_x: i32, root_y: i32 },
    MouseMove { x: i32, y: i32, root_x: i32, root_y: i32 },
    MouseLeave,
    MouseWheel { delta: i16, x: i32, y: i32 },
    KeySym { keysym: u32, shift: bool },
    RawKeyDown { vk: u16, ctrl: bool, alt: bool, shift: bool },
    FocusOut,
    Paint,
}

thread_local! {
    static WIN32_EVENT_QUEUE: RefCell<VecDeque<(isize, Win32Event)>> =
        RefCell::new(VecDeque::with_capacity(64));
    static WIN32_CLASS_REGISTERED: RefCell<bool> = const { RefCell::new(false) };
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
            // >0 = TopBar height in pixels (HTCLIENT for y < h, HTTRANSPARENT below!)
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
                let sy = hiword_i16(lparam);
                let local_y = sy - rc.top;
                if local_y >= 0 && local_y < mode as i32 {
                    return HTCLIENT as LRESULT;
                }
                return HTTRANSPARENT as LRESULT;
            }
            return HTCLIENT as LRESULT;
        }
        WM_LBUTTONDOWN => {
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
                },
            );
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
                    v if v == VK_RETURN => Some(0xff0du32),
                    v if v == VK_TAB => Some(0xff09u32),
                    _ => None,
                };
                if let Some(ks) = keysym {
                    push_win32_event(hwnd, Win32Event::KeySym { keysym: ks, shift });
                }
                return 0;
            } else if vk != VK_F4 {
                // Suppress Windows system-menu beep when recording Alt+<key> shortcuts.
                return 0;
            }
        }
        WM_CHAR => {
            let ch = wparam as u32;
            if (0x20..=0x7e).contains(&ch) {
                push_win32_event(
                    hwnd,
                    Win32Event::KeySym {
                        keysym: ch,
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
                hCursor: ptr::null_mut(),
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
                Win32InputMode::TopBar(h) => h.max(1) as isize,
            };
            SetWindowLongPtrW(self.hwnd, GWL_USERDATA, user_val);
            let mut ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32;
            if mode == Win32InputMode::ClickThrough {
                ex |= WS_EX_TRANSPARENT;
            } else {
                ex &= !WS_EX_TRANSPARENT;
            }
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, ex as isize);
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
        self.x = x;
        self.y = y;
        self.w = w;
        self.h = h;
        Ok(())
    }

    pub fn move_to(&mut self, x: i32, y: i32) {
        self.x = x;
        self.y = y;
        unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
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
                HWND_TOPMOST,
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
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32;
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, (ex & !WS_EX_NOACTIVATE) as isize);
            SetForegroundWindow(self.hwnd);
            SetFocus(self.hwnd);
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, (ex | WS_EX_NOACTIVATE) as isize);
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
