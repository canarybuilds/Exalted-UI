use anyhow::Result;
#[cfg(target_os = "linux")]
use evdev::{AbsoluteAxisType, Device, InputEventKind, Key, RelativeAxisType};
#[cfg(target_os = "linux")]
use std::collections::HashSet;
#[cfg(target_os = "linux")]
use std::fs;
#[cfg(target_os = "linux")]
use std::path::Path;
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, RwLock};
#[cfg(target_os = "linux")]
use std::sync::Mutex;
use std::thread;
use std::time::Duration;
#[cfg(target_os = "linux")]
use x11rb::protocol::xproto::ConnectionExt as _;
#[cfg(target_os = "linux")]
use x11rb::rust_connection::RustConnection;

use crate::widgets::{CustomHotkeys, HotkeyAction, KeyBinding};

/// Live cross-platform controller connection indicator (updated by Linux `evdev` and Windows `XInput`).
static GAMEPAD_CONNECTED: AtomicBool = AtomicBool::new(false);

/// True while a gamepad/controller is actively connected to Exalted-UI.
pub fn is_gamepad_connected() -> bool {
    GAMEPAD_CONNECTED.load(Ordering::Relaxed)
}

/// Type alias matching external hotkey-binding naming conventions (`widgets::KeyBinding`).
#[allow(dead_code)]
pub type HotkeyBinding = KeyBinding;

/// Gamepad popup navigation & global loot-filter strictness cycle events.
/// Face/D-Pad popup events are ONLY emitted while `popup_active` is `true` so normal
/// Path of Exile 2 combat and inventory controls remain 100% untouched.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupGamepadEvent {
    ConfirmShopNow,
    ExpandShowMore,
    Dismiss,
    Nav { dx: i8, dy: i8 },
    CycleFilterStrictness,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PopupGamepadButton {
    South,
    West,
    East,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
}

/// Gate gamepad face/D-Pad popup navigation strictly behind `popup_active && !lb_held`.
pub(crate) fn map_popup_gamepad_button(
    button: PopupGamepadButton,
    popup_active: bool,
    lb_held: bool,
) -> Option<PopupGamepadEvent> {
    if !popup_active || lb_held {
        return None;
    }
    Some(match button {
        PopupGamepadButton::South => PopupGamepadEvent::ConfirmShopNow,
        PopupGamepadButton::West => PopupGamepadEvent::ExpandShowMore,
        PopupGamepadButton::East => PopupGamepadEvent::Dismiss,
        PopupGamepadButton::DpadUp => PopupGamepadEvent::Nav { dx: 0, dy: -1 },
        PopupGamepadButton::DpadDown => PopupGamepadEvent::Nav { dx: 0, dy: 1 },
        PopupGamepadButton::DpadLeft => PopupGamepadEvent::Nav { dx: -1, dy: 0 },
        PopupGamepadButton::DpadRight => PopupGamepadEvent::Nav { dx: 1, dy: 0 },
    })
}

/// Check whether a keyboard press matches the optional global `cycle_filter_hotkey`.
pub(crate) fn match_cycle_filter_hotkey(
    cycle_filter_hotkey: &Arc<RwLock<Option<HotkeyBinding>>>,
    ctrl: bool,
    alt: bool,
    shift: bool,
    key_name: &str,
) -> bool {
    cycle_filter_hotkey
        .read()
        .ok()
        .and_then(|g| g.as_ref().map(|b| b.matches(ctrl, alt, shift, key_name)))
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
pub(crate) fn is_xpad_xy_layout(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.contains("xbox")
        || low.contains("x-box")
        || low.contains("xinput")
        || low.contains("xpad")
        || (low.contains("microsoft") && low.contains("controller"))
        || low.contains("steam virtual")
}

#[cfg(target_os = "linux")]
pub(crate) fn evdev_key_to_popup_button(
    key: Key,
    is_xpad_xy: bool,
) -> Option<PopupGamepadButton> {
    match key {
        Key::BTN_SOUTH => Some(PopupGamepadButton::South),
        Key::BTN_EAST => Some(PopupGamepadButton::East),
        // Linux kernel `xpad` aliases physical Xbox X (West) to `BTN_X == BTN_NORTH (0x133)`,
        // whereas modern HID drivers (DualSense/DualShock/Switch) map physical West to `BTN_WEST (0x134)`.
        Key::BTN_NORTH if is_xpad_xy => Some(PopupGamepadButton::West),
        Key::BTN_WEST if !is_xpad_xy => Some(PopupGamepadButton::West),
        Key::BTN_DPAD_UP => Some(PopupGamepadButton::DpadUp),
        Key::BTN_DPAD_DOWN => Some(PopupGamepadButton::DpadDown),
        Key::BTN_DPAD_LEFT => Some(PopupGamepadButton::DpadLeft),
        Key::BTN_DPAD_RIGHT => Some(PopupGamepadButton::DpadRight),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn map_hat_to_popup_nav(
    prev: i32,
    cur: i32,
    is_y: bool,
    popup_active: bool,
    lb_held: bool,
) -> Option<PopupGamepadEvent> {
    if prev != 0 || cur == 0 || !popup_active || lb_held {
        return None;
    }
    if is_y {
        Some(PopupGamepadEvent::Nav {
            dx: 0,
            dy: if cur < 0 { -1 } else { 1 },
        })
    } else {
        Some(PopupGamepadEvent::Nav {
            dx: if cur < 0 { -1 } else { 1 },
            dy: 0,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerEvent {
    /// Long-press on Left Joystick (L3) or F9: capture highlighted item & compare/evaluate.
    InspectItem,
    /// LB + Long-press on Left Joystick (L3) or F10: capture & save item as currently equipped.
    SaveEquipped,
    /// Ctrl+D (or Ctrl+Alt+D locked): Exiled Exchange 2 live Price Check!
    PriceCheck { locked: bool },
    /// Alt+W: Exiled Exchange 2 Item Info, Waystone Danger Check & Quick Links (Wiki/PoE2DB/CoE/FilterBlade)!
    ItemInfoCheck,
    /// Shift+Space: Toggle Exiled Exchange 2 interactive Overlay Dashboard & Widget Bar!
    ToggleDashboard,
    /// Alt+S: Quick Item Search popup (fuzzy search uniques, currency, gems, runes)!
    OpenItemSearch,
    /// F7: Start/Pause Stopwatch widget.
    StopwatchToggle,
    /// F8: Reset Stopwatch widget.
    StopwatchReset,
    /// Ctrl + Mouse Wheel Up/Down: Flip stash tabs left/right (EE2 stashScroll!).
    #[allow(dead_code)]
    StashScroll { right: bool },
    /// B button or Escape: dismiss visible overlay / exit interactive overlay mode.
    Dismiss,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamepadChordKey {
    DpadUp,
    DpadRight,
    DpadDown,
    DpadLeft,
    Start,
    Select,
}

/// Shared LB-chord mapping across both Linux (`evdev`) and Windows (`XInput`) controllers.
pub fn map_lb_gamepad_chord(key: GamepadChordKey) -> TriggerEvent {
    match key {
        GamepadChordKey::DpadUp => TriggerEvent::PriceCheck { locked: false },
        GamepadChordKey::DpadRight => TriggerEvent::ItemInfoCheck,
        GamepadChordKey::DpadDown => TriggerEvent::OpenItemSearch,
        GamepadChordKey::DpadLeft => TriggerEvent::StopwatchToggle,
        GamepadChordKey::Start => TriggerEvent::ToggleDashboard,
        GamepadChordKey::Select => TriggerEvent::StopwatchReset,
    }
}

pub fn trigger_for_hotkey_action(action: HotkeyAction) -> TriggerEvent {
    match action {
        HotkeyAction::PriceCheck => TriggerEvent::PriceCheck { locked: false },
        HotkeyAction::MarketSearch => TriggerEvent::OpenItemSearch,
        HotkeyAction::ItemInfo => TriggerEvent::ItemInfoCheck,
        HotkeyAction::ToggleMenu => TriggerEvent::ToggleDashboard,
        HotkeyAction::GearCompare => TriggerEvent::InspectItem,
        HotkeyAction::SaveEquipped => TriggerEvent::SaveEquipped,
        HotkeyAction::RunToggle => TriggerEvent::StopwatchToggle,
        HotkeyAction::RunEnd => TriggerEvent::StopwatchReset,
    }
}

/// Convert a standard Windows Virtual-Key code into a canonical cross-platform key name.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn win_vk_to_key_name(vk: u16) -> Option<&'static str> {
    Some(match vk {
        0x41 => "A",
        0x42 => "B",
        0x43 => "C",
        0x44 => "D",
        0x45 => "E",
        0x46 => "F",
        0x47 => "G",
        0x48 => "H",
        0x49 => "I",
        0x4A => "J",
        0x4B => "K",
        0x4C => "L",
        0x4D => "M",
        0x4E => "N",
        0x4F => "O",
        0x50 => "P",
        0x51 => "Q",
        0x52 => "R",
        0x53 => "S",
        0x54 => "T",
        0x55 => "U",
        0x56 => "V",
        0x57 => "W",
        0x58 => "X",
        0x59 => "Y",
        0x5A => "Z",
        0x30 => "0",
        0x31 => "1",
        0x32 => "2",
        0x33 => "3",
        0x34 => "4",
        0x35 => "5",
        0x36 => "6",
        0x37 => "7",
        0x38 => "8",
        0x39 => "9",
        0x70 => "F1",
        0x71 => "F2",
        0x72 => "F3",
        0x73 => "F4",
        0x74 => "F5",
        0x75 => "F6",
        0x76 => "F7",
        0x77 => "F8",
        0x78 => "F9",
        0x79 => "F10",
        0x7A => "F11",
        0x7B => "F12",
        0x20 => "Space",
        0x09 => "Tab",
        0xC0 => "Backtick",
        0xBD => "Minus",
        0xBB => "Equal",
        0xDB => "BracketLeft",
        0xDD => "BracketRight",
        0xBA => "Semicolon",
        0xDE => "Quote",
        0xBC => "Comma",
        0xBE => "Period",
        0xBF => "Slash",
        0xDC => "Backslash",
        0x2D => "Insert",
        0x24 => "Home",
        0x23 => "End",
        0x21 => "PageUp",
        0x22 => "PageDown",
        _ => return None,
    })
}

/// Convert a canonical key name back into a Windows Virtual-Key code (for UIPI-tolerant polling).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn key_name_to_win_vk(name: &str) -> Option<u16> {
    Some(match name.to_ascii_uppercase().as_str() {
        "A" => 0x41,
        "B" => 0x42,
        "C" => 0x43,
        "D" => 0x44,
        "E" => 0x45,
        "F" => 0x46,
        "G" => 0x47,
        "H" => 0x48,
        "I" => 0x49,
        "J" => 0x4A,
        "K" => 0x4B,
        "L" => 0x4C,
        "M" => 0x4D,
        "N" => 0x4E,
        "O" => 0x4F,
        "P" => 0x50,
        "Q" => 0x51,
        "R" => 0x52,
        "S" => 0x53,
        "T" => 0x54,
        "U" => 0x55,
        "V" => 0x56,
        "W" => 0x57,
        "X" => 0x58,
        "Y" => 0x59,
        "Z" => 0x5A,
        "0" => 0x30,
        "1" => 0x31,
        "2" => 0x32,
        "3" => 0x33,
        "4" => 0x34,
        "5" => 0x35,
        "6" => 0x36,
        "7" => 0x37,
        "8" => 0x38,
        "9" => 0x39,
        "F1" => 0x70,
        "F2" => 0x71,
        "F3" => 0x72,
        "F4" => 0x73,
        "F5" => 0x74,
        "F6" => 0x75,
        "F7" => 0x76,
        "F8" => 0x77,
        "F9" => 0x78,
        "F10" => 0x79,
        "F11" => 0x7A,
        "F12" => 0x7B,
        "SPACE" => 0x20,
        "TAB" => 0x09,
        "BACKTICK" => 0xC0,
        "MINUS" => 0xBD,
        "EQUAL" => 0xBB,
        "BRACKETLEFT" => 0xDB,
        "BRACKETRIGHT" => 0xDD,
        "SEMICOLON" => 0xBA,
        "QUOTE" => 0xDE,
        "COMMA" => 0xBC,
        "PERIOD" => 0xBE,
        "SLASH" => 0xBF,
        "BACKSLASH" => 0xDC,
        "INSERT" => 0x2D,
        "HOME" => 0x24,
        "END" => 0x23,
        "PAGEUP" => 0x21,
        "PAGEDOWN" => 0x22,
        _ => return None,
    })
}

#[derive(Debug, Clone)]
pub struct DetectedDevice {
    pub path: PathBuf,
    pub name: String,
    #[allow(dead_code)]
    pub kind: &'static str,
}

#[cfg(target_os = "linux")]
pub(crate) fn is_evdev_gamepad_caps(
    has_thumbl: bool,
    has_stick_axes: bool,
    has_full_keyboard: bool,
) -> bool {
    has_thumbl && has_stick_axes && !has_full_keyboard
}

#[cfg(target_os = "linux")]
pub(crate) fn is_evdev_keyboard_caps(
    has_f9: bool,
    has_esc: bool,
    has_a: bool,
    has_z: bool,
) -> bool {
    has_f9 && has_esc && has_a && has_z
}

#[cfg(target_os = "linux")]
pub fn discover_gamepads() -> Vec<DetectedDevice> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir("/dev/input") else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !fname.starts_with("event") {
            continue;
        }
        if let Ok(dev) = Device::open(&path) {
            if let Some(keys) = dev.supported_keys() {
                let has_thumbl = keys.contains(Key::BTN_THUMBL);
                let has_full_keyboard = keys.contains(Key::KEY_A)
                    && keys.contains(Key::KEY_Z)
                    && keys.contains(Key::KEY_ESC);
                let has_stick_axes = dev.supported_absolute_axes().is_some_and(|axes| {
                    axes.contains(AbsoluteAxisType::ABS_X)
                        && axes.contains(AbsoluteAxisType::ABS_Y)
                });
                if is_evdev_gamepad_caps(has_thumbl, has_stick_axes, has_full_keyboard) {
                    let name = dev.name().unwrap_or("Unknown Gamepad").to_string();
                    found.push(DetectedDevice {
                        path,
                        name,
                        kind: "gamepad",
                    });
                }
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

#[cfg(target_os = "linux")]
mod linux_input {
    use super::*;

pub fn discover_keyboards() -> Vec<DetectedDevice> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir("/dev/input") else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !fname.starts_with("event") {
            continue;
        }
        if let Ok(dev) = Device::open(&path) {
            if let Some(keys) = dev.supported_keys() {
                // Real or virtual keyboard (including Sunshine/libvirtualhid & uinput keyboards
                // that expose the full evdev key bitmask including BTN_THUMBL).
                if is_evdev_keyboard_caps(
                    keys.contains(Key::KEY_F9),
                    keys.contains(Key::KEY_ESC),
                    keys.contains(Key::KEY_A),
                    keys.contains(Key::KEY_Z),
                ) {
                    let name = dev.name().unwrap_or("Keyboard").to_string();
                    found.push(DetectedDevice {
                        path,
                        name,
                        kind: "keyboard",
                    });
                }
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

pub fn discover_mice() -> Vec<DetectedDevice> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir("/dev/input") else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !fname.starts_with("event") {
            continue;
        }
        if let Ok(dev) = Device::open(&path) {
            let has_wheel = dev
                .supported_relative_axes()
                .map(|axes| axes.contains(RelativeAxisType::REL_WHEEL))
                .unwrap_or(false);
            let has_left_btn = dev
                .supported_keys()
                .map(|k| k.contains(Key::BTN_LEFT))
                .unwrap_or(false);
            if has_wheel && has_left_btn {
                let name = dev.name().unwrap_or("Mouse").to_string();
                found.push(DetectedDevice {
                    path,
                    name,
                    kind: "mouse",
                });
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

#[derive(Debug, Clone)]
pub(super) struct ModifierEvdevMap {
    pub(super) shift_keys: Vec<u16>,
    pub(super) ctrl_keys: Vec<u16>,
    pub(super) alt_keys: Vec<u16>,
}

impl ModifierEvdevMap {
    fn fallback_standard() -> Self {
        Self {
            shift_keys: vec![Key::KEY_LEFTSHIFT.code(), Key::KEY_RIGHTSHIFT.code()],
            ctrl_keys: vec![Key::KEY_LEFTCTRL.code(), Key::KEY_RIGHTCTRL.code()],
            alt_keys: vec![Key::KEY_LEFTALT.code(), Key::KEY_RIGHTALT.code()],
        }
    }

    /// Parse X11 `GetModifierMapping` rows (0=Shift, 2=Control, 3=Mod1/Alt) into Linux evdev keycodes
    /// (`evdev = x11_keycode - 8`). Automatically respects XKB options like `altwin:swap_alt_win`
    /// and `ctrl:swapcaps` so Alt+W, Alt+S, Ctrl+D, and Shift+Space ALWAYS match the user's real keys!
    pub(super) fn from_x11_mapping(kpm: usize, keycodes: &[u8]) -> Self {
        let mut map = Self::fallback_standard();
        if kpm == 0 || keycodes.len() < kpm * 4 {
            return map;
        }
        let extract_row = |row: usize| -> Vec<u16> {
            let mut out = Vec::new();
            let start = row * kpm;
            let end = (start + kpm).min(keycodes.len());
            for &xkc in &keycodes[start..end] {
                // Physical Linux evdev keycodes live in X11 range 8..200 (200+ are virtual XKB keysyms).
                if (8..200).contains(&xkc) {
                    let ev = (xkc - 8) as u16;
                    if !out.contains(&ev) {
                        out.push(ev);
                    }
                }
            }
            out
        };
        let sh = extract_row(0);
        let ct = extract_row(2);
        let al = extract_row(3);
        if !sh.is_empty() {
            map.shift_keys = sh;
        }
        if !ct.is_empty() {
            map.ctrl_keys = ct;
        }
        if !al.is_empty() {
            map.alt_keys = al;
        }
        map
    }

    fn resolve_live() -> Self {
        if let Ok((conn, _)) = RustConnection::connect(None) {
            if let Ok(cookie) = conn.get_modifier_mapping() {
                if let Ok(reply) = cookie.reply() {
                    let map = Self::from_x11_mapping(
                        reply.keycodes_per_modifier() as usize,
                        &reply.keycodes,
                    );
                    let std_alt = [Key::KEY_LEFTALT.code(), Key::KEY_RIGHTALT.code()];
                    if map.alt_keys.as_slice() != std_alt {
                        eprintln!(
                            "[input] Detected remapped X11 modifiers: Alt=evdev{:?}, Ctrl=evdev{:?}",
                            map.alt_keys, map.ctrl_keys
                        );
                    }
                    return map;
                }
            }
        }
        Self::fallback_standard()
    }
}

#[derive(Default)]
struct SharedModState {
    map: Option<ModifierEvdevMap>,
    shift: HashSet<(usize, u16)>,
    ctrl: HashSet<(usize, u16)>,
    alt: HashSet<(usize, u16)>,
}

pub(super) struct SharedModifiers {
    state: Mutex<SharedModState>,
    ctrl_fast: AtomicBool,
}

impl SharedModifiers {
    pub(super) fn new(map: ModifierEvdevMap) -> Self {
        Self {
            state: Mutex::new(SharedModState {
                map: Some(map),
                ..SharedModState::default()
            }),
            ctrl_fast: AtomicBool::new(false),
        }
    }

    fn refresh_live_map(&self) {
        let fresh = ModifierEvdevMap::resolve_live();
        if let Ok(mut st) = self.state.lock() {
            st.map = Some(fresh);
        }
    }

    /// Update modifier state if `code` is a mapped Shift/Ctrl/Alt key. Returns `true` if handled.
    pub(super) fn update_if_modifier(&self, dev_id: usize, code: u16, down: bool) -> bool {
        if let Ok(mut st) = self.state.lock() {
            let Some(ref map) = st.map else {
                return false;
            };
            let is_shift = map.shift_keys.contains(&code);
            let is_ctrl = map.ctrl_keys.contains(&code);
            let is_alt = map.alt_keys.contains(&code);
            if !is_shift && !is_ctrl && !is_alt {
                return false;
            }
            let k = (dev_id, code);
            if is_shift {
                if down {
                    st.shift.insert(k);
                } else {
                    st.shift.remove(&k);
                }
            }
            if is_ctrl {
                if down {
                    st.ctrl.insert(k);
                } else {
                    st.ctrl.remove(&k);
                }
                self.ctrl_fast.store(!st.ctrl.is_empty(), Ordering::Relaxed);
            }
            if is_alt {
                if down {
                    st.alt.insert(k);
                } else {
                    st.alt.remove(&k);
                }
            }
            return true;
        }
        false
    }

    pub(super) fn snapshot(&self) -> (bool, bool, bool) {
        if let Ok(st) = self.state.lock() {
            (!st.ctrl.is_empty(), !st.shift.is_empty(), !st.alt.is_empty())
        } else {
            (self.ctrl_fast.load(Ordering::Relaxed), false, false)
        }
    }

    fn is_ctrl_down(&self) -> bool {
        self.ctrl_fast.load(Ordering::Relaxed)
    }

    fn clear_device(&self, dev_id: usize) {
        if let Ok(mut st) = self.state.lock() {
            st.shift.retain(|&(d, _)| d != dev_id);
            st.ctrl.retain(|&(d, _)| d != dev_id);
            st.alt.retain(|&(d, _)| d != dev_id);
            self.ctrl_fast.store(!st.ctrl.is_empty(), Ordering::Relaxed);
        }
    }
}

/// Spawn zero-CPU-idle blocking evdev listener threads for gamepad, keyboards, and mice
/// (for Ctrl+Wheel stash tab scrolling). Automatically hotplug-reconnects keyboards, mice,
/// and controllers whenever USB devices unplug, KVM-switch, or wake from sleep!
pub fn spawn_input_listeners(
    tx: Sender<TriggerEvent>,
    hold_ms: u64,
    enable_keyboard_hotkeys: bool,
    hotkeys: Arc<RwLock<CustomHotkeys>>,
    recording_hotkey: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) -> Result<()> {
    let (popup_tx, _popup_rx) = std::sync::mpsc::channel();
    spawn_input_listeners_ext(
        tx,
        hold_ms,
        enable_keyboard_hotkeys,
        hotkeys,
        recording_hotkey,
        stop,
        Arc::new(AtomicBool::new(false)),
        Arc::new(RwLock::new(None)),
        popup_tx,
    )
}

/// Extended input listener spawning gamepad popup navigation (strictly gated on `popup_active`)
/// and optional global `cycle_filter_hotkey` emission on `popup_tx`.
#[allow(dead_code, clippy::too_many_arguments)]
pub fn spawn_input_listeners_ext(
    tx: Sender<TriggerEvent>,
    hold_ms: u64,
    enable_keyboard_hotkeys: bool,
    hotkeys: Arc<RwLock<CustomHotkeys>>,
    recording_hotkey: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    popup_active: Arc<AtomicBool>,
    cycle_filter_hotkey: Arc<RwLock<Option<HotkeyBinding>>>,
    popup_tx: Sender<PopupGamepadEvent>,
) -> Result<()> {
    let tx_pad = tx.clone();
    let stop_pad = stop.clone();
    let popup_active_pad = popup_active;
    let popup_tx_pad = popup_tx.clone();
    thread::Builder::new()
        .name("poe2-gamepad".to_string())
        .spawn(move || {
            gamepad_loop(tx_pad, hold_ms, stop_pad, popup_active_pad, popup_tx_pad)
        })?;

    if enable_keyboard_hotkeys {
        // Resolve live X11 modifier keycodes (respects altwin:swap_alt_win, ctrl:swapcaps, etc.)
        // and share active modifier state across all hotplugged keyboard & mouse endpoints!
        let mods = Arc::new(SharedModifiers::new(ModifierEvdevMap::resolve_live()));
        let active_keyboards = Arc::new(Mutex::new(HashSet::<PathBuf>::new()));
        let active_mice = Arc::new(Mutex::new(HashSet::<PathBuf>::new()));
        let next_dev_id = Arc::new(AtomicUsize::new(1));

        let tx_sup = tx.clone();
        let stop_sup = stop.clone();
        thread::Builder::new()
            .name("poe2-input-plug".to_string())
            .spawn(move || {
                let mut first_scan = true;
                while !stop_sup.load(Ordering::Relaxed) {
                    let keyboards = discover_keyboards();
                    let mut newly_attached_kbd = false;
                    for kb in keyboards {
                        let should_spawn = active_keyboards
                            .lock()
                            .map(|mut set| set.insert(kb.path.clone()))
                            .unwrap_or(false);
                        if should_spawn {
                            newly_attached_kbd = true;
                            let dev_id = next_dev_id.fetch_add(1, Ordering::Relaxed);
                            let tx_kb = tx_sup.clone();
                            let stop_kb = stop_sup.clone();
                            let mods_kb = mods.clone();
                            let hotkeys_kb = hotkeys.clone();
                            let cycle_kb = cycle_filter_hotkey.clone();
                            let popup_tx_kb = popup_tx.clone();
                            let rec_kb = recording_hotkey.clone();
                            let active_kb = active_keyboards.clone();
                            let path = kb.path.clone();
                            let name = kb.name.clone();
                            eprintln!(
                                "[input] Attached keyboard: {} ({})",
                                name,
                                path.display()
                            );
                            let _ = thread::Builder::new()
                                .name(format!(
                                    "poe2-kbd-{}",
                                    name.chars().take(12).collect::<String>()
                                ))
                                .spawn(move || {
                                    keyboard_loop(
                                        dev_id,
                                        &path,
                                        &name,
                                        tx_kb,
                                        mods_kb,
                                        hotkeys_kb,
                                        cycle_kb,
                                        popup_tx_kb,
                                        rec_kb,
                                        stop_kb,
                                    );
                                    if let Ok(mut set) = active_kb.lock() {
                                        set.remove(&path);
                                    }
                                });
                        }
                    }
                    if newly_attached_kbd && !first_scan {
                        mods.refresh_live_map();
                    }

                    let mice = discover_mice();
                    for mouse in mice {
                        let should_spawn = active_mice
                            .lock()
                            .map(|mut set| set.insert(mouse.path.clone()))
                            .unwrap_or(false);
                        if should_spawn {
                            let tx_m = tx_sup.clone();
                            let stop_m = stop_sup.clone();
                            let mods_m = mods.clone();
                            let active_m = active_mice.clone();
                            let path = mouse.path.clone();
                            let name = mouse.name.clone();
                            let _ = thread::Builder::new()
                                .name(format!(
                                    "poe2-mouse-{}",
                                    name.chars().take(10).collect::<String>()
                                ))
                                .spawn(move || {
                                    mouse_loop(&path, tx_m, mods_m, stop_m);
                                    if let Ok(mut set) = active_m.lock() {
                                        set.remove(&path);
                                    }
                                });
                        }
                    }

                    first_scan = false;
                    // Sleep in short slices so clean shutdown never waits 2 seconds.
                    for _ in 0..10 {
                        if stop_sup.load(Ordering::Relaxed) {
                            break;
                        }
                        thread::sleep(Duration::from_millis(200));
                    }
                }
            })?;
    }

    Ok(())
}

fn gamepad_loop(
    tx: Sender<TriggerEvent>,
    hold_ms: u64,
    stop: Arc<AtomicBool>,
    popup_active: Arc<AtomicBool>,
    popup_tx: Sender<PopupGamepadEvent>,
) {
    let hold_dur = Duration::from_millis(hold_ms.max(150));
    let mut announced_missing = false;

    while !stop.load(Ordering::Relaxed) {
        let pads = discover_gamepads();
        let Some(pad_info) = pads.into_iter().next() else {
            GAMEPAD_CONNECTED.store(false, Ordering::Relaxed);
            if !announced_missing {
                eprintln!("[input] Waiting for controller (Xbox/gamepad with Left Stick click)...");
                announced_missing = true;
            }
            thread::sleep(Duration::from_secs(2));
            continue;
        };

        announced_missing = false;
        let Ok(mut dev) = Device::open(&pad_info.path) else {
            GAMEPAD_CONNECTED.store(false, Ordering::Relaxed);
            thread::sleep(Duration::from_secs(2));
            continue;
        };
        GAMEPAD_CONNECTED.store(true, Ordering::Relaxed);
        let is_xpad_xy = is_xpad_xy_layout(&pad_info.name);
        eprintln!(
            "[input] Connected to gamepad: {} ({}) — LB+D-Pad Up (or RB+Hold L3) Price Check | Hold L3 {}ms Compare | LB+Hold L3 Save",
            pad_info.name,
            pad_info.path.display(),
            hold_ms
        );

        let press_gen = Arc::new(AtomicU64::new(0));
        let thumbl_held = Arc::new(AtomicBool::new(false));
        let lb_held = Arc::new(AtomicBool::new(false));
        let rb_held = Arc::new(AtomicBool::new(false));
        let mut prev_hat_x: i32 = 0;
        let mut prev_hat_y: i32 = 0;

        loop {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            match dev.fetch_events() {
                Ok(events) => {
                    for ev in events {
                        match ev.kind() {
                            InputEventKind::Key(key) => {
                                let val = ev.value();
                                let lb_now = lb_held.load(Ordering::SeqCst);
                                match key {
                                    Key::BTN_TL => {
                                        lb_held.store(val != 0, Ordering::SeqCst);
                                    }
                                    Key::BTN_TR => {
                                        rb_held.store(val != 0, Ordering::SeqCst);
                                    }
                                    Key::BTN_THUMBL => {
                                        if val == 1 {
                                            // Fresh press down: arm long-press timer.
                                            thumbl_held.store(true, Ordering::SeqCst);
                                            let gen = press_gen.fetch_add(1, Ordering::SeqCst) + 1;
                                            let tx_c = tx.clone();
                                            let gen_c = press_gen.clone();
                                            let held_c = thumbl_held.clone();
                                            let lb_c = lb_held.clone();
                                            let rb_c = rb_held.clone();
                                            let stop_c = stop.clone();
                                            let _ = thread::Builder::new()
                                                .name("poe2-hold-timer".to_string())
                                                .spawn(move || {
                                                    thread::sleep(hold_dur);
                                                    if stop_c.load(Ordering::Relaxed) {
                                                        return;
                                                    }
                                                    if held_c.load(Ordering::SeqCst)
                                                        && gen_c.load(Ordering::SeqCst) == gen
                                                    {
                                                        let event = if lb_c.load(Ordering::SeqCst) {
                                                            TriggerEvent::SaveEquipped
                                                        } else if rb_c.load(Ordering::SeqCst) {
                                                            TriggerEvent::PriceCheck { locked: true }
                                                        } else {
                                                            TriggerEvent::InspectItem
                                                        };
                                                        let _ = tx_c.send(event);
                                                    }
                                                });
                                        } else if val == 0 {
                                            thumbl_held.store(false, Ordering::SeqCst);
                                            press_gen.fetch_add(1, Ordering::SeqCst);
                                        }
                                    }
                                    Key::BTN_DPAD_UP if val == 1 && lb_now => {
                                        let _ = tx.send(map_lb_gamepad_chord(GamepadChordKey::DpadUp));
                                    }
                                    Key::BTN_DPAD_RIGHT if val == 1 && lb_now => {
                                        let _ = tx.send(map_lb_gamepad_chord(GamepadChordKey::DpadRight));
                                    }
                                    Key::BTN_DPAD_DOWN if val == 1 && lb_now => {
                                        let _ = tx.send(map_lb_gamepad_chord(GamepadChordKey::DpadDown));
                                    }
                                    Key::BTN_DPAD_LEFT if val == 1 && lb_now => {
                                        let _ = tx.send(map_lb_gamepad_chord(GamepadChordKey::DpadLeft));
                                    }
                                    Key::BTN_START if val == 1 && lb_now => {
                                        let _ = tx.send(map_lb_gamepad_chord(GamepadChordKey::Start));
                                    }
                                    Key::BTN_SELECT if val == 1 && lb_now => {
                                        let _ = tx.send(map_lb_gamepad_chord(GamepadChordKey::Select));
                                    }
                                    Key::BTN_EAST if val == 1 => {
                                        if let Some(pev) = map_popup_gamepad_button(
                                            PopupGamepadButton::East,
                                            popup_active.load(Ordering::Relaxed),
                                            lb_now,
                                        ) {
                                            let _ = popup_tx.send(pev);
                                        }
                                        let _ = tx.send(TriggerEvent::Dismiss);
                                    }
                                    other if val == 1 => {
                                        if let Some(btn) = evdev_key_to_popup_button(other, is_xpad_xy) {
                                            if let Some(pev) = map_popup_gamepad_button(
                                                btn,
                                                popup_active.load(Ordering::Relaxed),
                                                lb_now,
                                            ) {
                                                let _ = popup_tx.send(pev);
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            InputEventKind::AbsAxis(AbsoluteAxisType::ABS_HAT0X) => {
                                let v = ev.value();
                                let lb_now = lb_held.load(Ordering::SeqCst);
                                if prev_hat_x == 0 && lb_now {
                                    if v < 0 {
                                        let _ = tx.send(map_lb_gamepad_chord(GamepadChordKey::DpadLeft));
                                    } else if v > 0 {
                                        let _ = tx.send(map_lb_gamepad_chord(GamepadChordKey::DpadRight));
                                    }
                                } else if let Some(pev) = map_hat_to_popup_nav(
                                    prev_hat_x,
                                    v,
                                    false,
                                    popup_active.load(Ordering::Relaxed),
                                    lb_now,
                                ) {
                                    let _ = popup_tx.send(pev);
                                }
                                prev_hat_x = v;
                            }
                            InputEventKind::AbsAxis(AbsoluteAxisType::ABS_HAT0Y) => {
                                let v = ev.value();
                                let lb_now = lb_held.load(Ordering::SeqCst);
                                if prev_hat_y == 0 && lb_now {
                                    if v < 0 {
                                        let _ = tx.send(map_lb_gamepad_chord(GamepadChordKey::DpadUp));
                                    } else if v > 0 {
                                        let _ = tx.send(map_lb_gamepad_chord(GamepadChordKey::DpadDown));
                                    }
                                } else if let Some(pev) = map_hat_to_popup_nav(
                                    prev_hat_y,
                                    v,
                                    true,
                                    popup_active.load(Ordering::Relaxed),
                                    lb_now,
                                ) {
                                    let _ = popup_tx.send(pev);
                                }
                                prev_hat_y = v;
                            }
                            _ => {}
                        }
                    }
                }
                Err(err) => {
                    GAMEPAD_CONNECTED.store(false, Ordering::Relaxed);
                    eprintln!(
                        "[input] Gamepad disconnected ({}); waiting to reconnect...",
                        err
                    );
                    thumbl_held.store(false, Ordering::SeqCst);
                    press_gen.fetch_add(1, Ordering::SeqCst);
                    thread::sleep(Duration::from_secs(2));
                    break;
                }
            }
        }
    }
}

fn evdev_key_to_name(key: Key) -> Option<&'static str> {
    Some(match key {
        Key::KEY_A => "A",
        Key::KEY_B => "B",
        Key::KEY_C => "C",
        Key::KEY_D => "D",
        Key::KEY_E => "E",
        Key::KEY_F => "F",
        Key::KEY_G => "G",
        Key::KEY_H => "H",
        Key::KEY_I => "I",
        Key::KEY_J => "J",
        Key::KEY_K => "K",
        Key::KEY_L => "L",
        Key::KEY_M => "M",
        Key::KEY_N => "N",
        Key::KEY_O => "O",
        Key::KEY_P => "P",
        Key::KEY_Q => "Q",
        Key::KEY_R => "R",
        Key::KEY_S => "S",
        Key::KEY_T => "T",
        Key::KEY_U => "U",
        Key::KEY_V => "V",
        Key::KEY_W => "W",
        Key::KEY_X => "X",
        Key::KEY_Y => "Y",
        Key::KEY_Z => "Z",
        Key::KEY_0 => "0",
        Key::KEY_1 => "1",
        Key::KEY_2 => "2",
        Key::KEY_3 => "3",
        Key::KEY_4 => "4",
        Key::KEY_5 => "5",
        Key::KEY_6 => "6",
        Key::KEY_7 => "7",
        Key::KEY_8 => "8",
        Key::KEY_9 => "9",
        Key::KEY_F1 => "F1",
        Key::KEY_F2 => "F2",
        Key::KEY_F3 => "F3",
        Key::KEY_F4 => "F4",
        Key::KEY_F5 => "F5",
        Key::KEY_F6 => "F6",
        Key::KEY_F7 => "F7",
        Key::KEY_F8 => "F8",
        Key::KEY_F9 => "F9",
        Key::KEY_F10 => "F10",
        Key::KEY_F11 => "F11",
        Key::KEY_F12 => "F12",
        Key::KEY_SPACE => "Space",
        Key::KEY_TAB => "Tab",
        Key::KEY_GRAVE => "Backtick",
        Key::KEY_MINUS => "Minus",
        Key::KEY_EQUAL => "Equal",
        Key::KEY_LEFTBRACE => "BracketLeft",
        Key::KEY_RIGHTBRACE => "BracketRight",
        Key::KEY_SEMICOLON => "Semicolon",
        Key::KEY_APOSTROPHE => "Quote",
        Key::KEY_COMMA => "Comma",
        Key::KEY_DOT => "Period",
        Key::KEY_SLASH => "Slash",
        Key::KEY_BACKSLASH => "Backslash",
        Key::KEY_INSERT => "Insert",
        Key::KEY_HOME => "Home",
        Key::KEY_END => "End",
        Key::KEY_PAGEUP => "PageUp",
        Key::KEY_PAGEDOWN => "PageDown",
        _ => return None,
    })
}

#[allow(clippy::too_many_arguments)]
fn keyboard_loop(
    dev_id: usize,
    path: &Path,
    name: &str,
    tx: Sender<TriggerEvent>,
    mods: Arc<SharedModifiers>,
    hotkeys: Arc<RwLock<CustomHotkeys>>,
    cycle_filter_hotkey: Arc<RwLock<Option<HotkeyBinding>>>,
    popup_tx: Sender<PopupGamepadEvent>,
    recording_hotkey: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    let Ok(mut dev) = Device::open(path) else {
        return;
    };

    while !stop.load(Ordering::Relaxed) {
        match dev.fetch_events() {
            Ok(events) => {
                for ev in events {
                    if let InputEventKind::Key(key) = ev.kind() {
                        let val = ev.value();
                        let down = val != 0;
                        if mods.update_if_modifier(dev_id, key.code(), down) {
                            continue;
                        }
                        if val == 1 {
                            if recording_hotkey.load(Ordering::Relaxed) {
                                continue;
                            }
                            if key == Key::KEY_ESC {
                                let _ = tx.send(TriggerEvent::Dismiss);
                                continue;
                            }
                            if let Some(key_name) = evdev_key_to_name(key) {
                                let (ctrl, shift, alt) = mods.snapshot();
                                let matched = hotkeys
                                    .read()
                                    .ok()
                                    .and_then(|hk| hk.match_action(ctrl, alt, shift, key_name));
                                if let Some(action) = matched {
                                    let _ = tx.send(trigger_for_hotkey_action(action));
                                }
                                if match_cycle_filter_hotkey(
                                    &cycle_filter_hotkey,
                                    ctrl,
                                    alt,
                                    shift,
                                    key_name,
                                ) {
                                    let _ = popup_tx.send(PopupGamepadEvent::CycleFilterStrictness);
                                }
                            }
                        }
                    }
                }
            }
            Err(_) => {
                eprintln!(
                    "[input] Keyboard disconnected: {} ({}); waiting for reconnect...",
                    name,
                    path.display()
                );
                mods.clear_device(dev_id);
                break;
            }
        }
    }
}

fn mouse_loop(
    path: &Path,
    tx: Sender<TriggerEvent>,
    mods: Arc<SharedModifiers>,
    stop: Arc<AtomicBool>,
) {
    let Ok(mut dev) = Device::open(path) else {
        return;
    };
    while !stop.load(Ordering::Relaxed) {
        match dev.fetch_events() {
            Ok(events) => {
                for ev in events {
                    if let InputEventKind::RelAxis(RelativeAxisType::REL_WHEEL) = ev.kind() {
                        if mods.is_ctrl_down() {
                            let v = ev.value();
                            if v > 0 {
                                // Wheel up -> previous stash tab (ArrowLeft)
                                let _ = tx.send(TriggerEvent::StashScroll { right: false });
                            } else if v < 0 {
                                // Wheel down -> next stash tab (ArrowRight)
                                let _ = tx.send(TriggerEvent::StashScroll { right: true });
                            }
                        }
                    }
                }
            }
            Err(_) => {
                thread::sleep(Duration::from_secs(3));
                break;
            }
        }
    }
}
} // mod linux_input

#[cfg(target_os = "linux")]
#[allow(unused_imports)]
pub use linux_input::{
    discover_keyboards, discover_mice, spawn_input_listeners, spawn_input_listeners_ext,
};

#[cfg(target_os = "windows")]
mod windows_input {
    use super::*;
    use std::ptr;
    use std::sync::atomic::AtomicU64;
    use std::sync::{Mutex, OnceLock};
    use std::time::Instant;
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_MENU,
        VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_SHIFT,
    };
    use windows_sys::Win32::UI::Input::XboxController::{
        XInputGetState, XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_BACK,
        XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT,
        XINPUT_GAMEPAD_DPAD_UP, XINPUT_GAMEPAD_LEFT_SHOULDER, XINPUT_GAMEPAD_LEFT_THUMB,
        XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_GAMEPAD_START, XINPUT_GAMEPAD_X, XINPUT_STATE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, MsgWaitForMultipleObjects, PeekMessageW,
        SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, KBDLLHOOKSTRUCT, LLKHF_INJECTED,
        MSG, PM_REMOVE, QS_ALLINPUT, WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
    };

    pub fn discover_gamepads() -> Vec<DetectedDevice> {
        let mut found = Vec::new();
        for idx in 0..4u32 {
            let mut st: XINPUT_STATE = unsafe { std::mem::zeroed() };
            if unsafe { XInputGetState(idx, &mut st) } == 0 {
                found.push(DetectedDevice {
                    path: PathBuf::from(format!("XInput#{idx}")),
                    name: format!("Xbox / XInput Controller {}", idx + 1),
                    kind: "gamepad",
                });
            }
        }
        found
    }

    pub fn discover_keyboards() -> Vec<DetectedDevice> {
        vec![DetectedDevice {
            path: PathBuf::from("Win32-Keyboard"),
            name: "Windows Keyboard (Win32)".to_string(),
            kind: "keyboard",
        }]
    }

    pub fn discover_mice() -> Vec<DetectedDevice> {
        vec![DetectedDevice {
            path: PathBuf::from("Win32-Mouse"),
            name: "Windows Mouse (Win32)".to_string(),
            kind: "mouse",
        }]
    }

    fn key_down(vk: u16) -> bool {
        unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
    }

    fn ctrl_down() -> bool {
        key_down(VK_LCONTROL) || key_down(VK_RCONTROL) || key_down(VK_CONTROL)
    }

    fn alt_down() -> bool {
        key_down(VK_LMENU) || key_down(VK_RMENU) || key_down(VK_MENU)
    }

    fn shift_down() -> bool {
        key_down(VK_LSHIFT) || key_down(VK_RSHIFT) || key_down(VK_SHIFT)
    }

    fn trigger_slot(ev: TriggerEvent) -> usize {
        match ev {
            TriggerEvent::PriceCheck { .. } => 0,
            TriggerEvent::ItemInfoCheck => 1,
            TriggerEvent::OpenItemSearch => 2,
            TriggerEvent::ToggleDashboard => 3,
            TriggerEvent::InspectItem => 4,
            TriggerEvent::SaveEquipped => 5,
            TriggerEvent::StopwatchToggle => 6,
            TriggerEvent::StopwatchReset => 7,
            TriggerEvent::Dismiss => 8,
            TriggerEvent::StashScroll { .. } => 9,
        }
    }

    struct WinHookShared {
        tx: Mutex<Option<Sender<TriggerEvent>>>,
        popup_tx: Mutex<Option<Sender<PopupGamepadEvent>>>,
        hotkeys: Mutex<Option<Arc<RwLock<CustomHotkeys>>>>,
        cycle_filter_hotkey: Mutex<Option<Arc<RwLock<Option<HotkeyBinding>>>>>,
        recording: Mutex<Option<Arc<AtomicBool>>>,
        origin: Instant,
        last_ms: [AtomicU64; 10],
        last_cycle_ms: AtomicU64,
    }

    static WIN_HOOK_SHARED: OnceLock<WinHookShared> = OnceLock::new();

    fn shared_state() -> &'static WinHookShared {
        WIN_HOOK_SHARED.get_or_init(|| WinHookShared {
            tx: Mutex::new(None),
            popup_tx: Mutex::new(None),
            hotkeys: Mutex::new(None),
            cycle_filter_hotkey: Mutex::new(None),
            recording: Mutex::new(None),
            origin: Instant::now(),
            last_ms: std::array::from_fn(|_| AtomicU64::new(0)),
            last_cycle_ms: AtomicU64::new(0),
        })
    }

    fn emit_cycle_filter_deduped() {
        let st = shared_state();
        let now_ms = st.origin.elapsed().as_millis() as u64 + 1;
        let prev = st.last_cycle_ms.load(Ordering::Relaxed);
        if prev != 0 && now_ms.saturating_sub(prev) < 220 {
            return;
        }
        if st
            .last_cycle_ms
            .compare_exchange(prev, now_ms, Ordering::SeqCst, Ordering::Relaxed)
            .is_err()
        {
            return;
        }
        if let Ok(guard) = st.popup_tx.lock() {
            if let Some(ref ptx) = *guard {
                let _ = ptx.send(PopupGamepadEvent::CycleFilterStrictness);
            }
        }
    }

    fn is_recording_paused() -> bool {
        shared_state()
            .recording
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|a| a.load(Ordering::Relaxed)))
            .unwrap_or(false)
    }

    /// Deduplicated trigger dispatch shared between the instant `WH_KEYBOARD_LL` hook
    /// and the UIPI-tolerant `GetAsyncKeyState` fallback watcher (prevents double-firing).
    fn emit_deduped(ev: TriggerEvent) {
        let st = shared_state();
        let slot = trigger_slot(ev);
        let now_ms = st.origin.elapsed().as_millis() as u64 + 1;
        let prev = st.last_ms[slot].load(Ordering::Relaxed);
        if prev != 0 && now_ms.saturating_sub(prev) < 220 {
            return;
        }
        if st.last_ms[slot]
            .compare_exchange(prev, now_ms, Ordering::SeqCst, Ordering::Relaxed)
            .is_err()
        {
            return;
        }
        if let Ok(guard) = st.tx.lock() {
            if let Some(ref tx) = *guard {
                let _ = tx.send(ev);
            }
        }
    }

    unsafe extern "system" fn ll_keyboard_proc(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if code >= 0
            && (wparam == WM_KEYDOWN as usize || wparam == WM_SYSKEYDOWN as usize)
            && !is_recording_paused()
        {
            let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
            if (kb.flags & LLKHF_INJECTED) == 0 {
                let vk = kb.vkCode as u16;
                if vk == VK_ESCAPE {
                    emit_deduped(TriggerEvent::Dismiss);
                } else if let Some(key_name) = win_vk_to_key_name(vk) {
                    let ctrl = ctrl_down();
                    let alt = alt_down();
                    let shift = shift_down();
                    let matched = shared_state()
                        .hotkeys
                        .lock()
                        .ok()
                        .and_then(|g| g.clone())
                        .and_then(|arc| {
                            arc.read()
                                .ok()
                                .and_then(|hk| hk.match_action(ctrl, alt, shift, key_name))
                        });
                    if let Some(action) = matched {
                        emit_deduped(trigger_for_hotkey_action(action));
                    }
                    let cycle_matched = shared_state()
                        .cycle_filter_hotkey
                        .lock()
                        .ok()
                        .and_then(|g| g.clone())
                        .is_some_and(|arc| {
                            match_cycle_filter_hotkey(&arc, ctrl, alt, shift, key_name)
                        });
                    if cycle_matched {
                        emit_cycle_filter_deduped();
                    }
                }
            }
        }
        CallNextHookEx(ptr::null_mut(), code, wparam, lparam)
    }

    pub fn spawn_input_listeners(
        tx: Sender<TriggerEvent>,
        hold_ms: u64,
        enable_keyboard_hotkeys: bool,
        hotkeys: Arc<RwLock<CustomHotkeys>>,
        recording_hotkey: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
    ) -> Result<()> {
        let (popup_tx, _popup_rx) = std::sync::mpsc::channel();
        spawn_input_listeners_ext(
            tx,
            hold_ms,
            enable_keyboard_hotkeys,
            hotkeys,
            recording_hotkey,
            stop,
            Arc::new(AtomicBool::new(false)),
            Arc::new(RwLock::new(None)),
            popup_tx,
        )
    }

    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn spawn_input_listeners_ext(
        tx: Sender<TriggerEvent>,
        hold_ms: u64,
        enable_keyboard_hotkeys: bool,
        hotkeys: Arc<RwLock<CustomHotkeys>>,
        recording_hotkey: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
        popup_active: Arc<AtomicBool>,
        cycle_filter_hotkey: Arc<RwLock<Option<HotkeyBinding>>>,
        popup_tx: Sender<PopupGamepadEvent>,
    ) -> Result<()> {
        // 1) XInput gamepad listener (Hold L3 + LB chords + popup-gated A/X/B/D-Pad, 20ms poll)
        let tx_pad = tx.clone();
        let stop_pad = stop.clone();
        let popup_active_pad = popup_active;
        let popup_tx_pad = popup_tx.clone();
        thread::Builder::new()
            .name("poe2-win-gamepad".to_string())
            .spawn(move || {
                let mut l3_since: Option<Instant> = None;
                let mut l3_fired = false;
                let mut a_prev = false;
                let mut x_prev = false;
                let mut b_prev = false;
                let mut prev_chord = [false; 6];
                while !stop_pad.load(Ordering::Relaxed) {
                    let mut any_connected = false;
                    let mut any_l3 = false;
                    let mut lb = false;
                    let mut rb = false;
                    let mut a_now = false;
                    let mut x_now = false;
                    let mut b_now = false;
                    let mut cur_chord = [false; 6];
                    for idx in 0..4u32 {
                        let mut st: XINPUT_STATE = unsafe { std::mem::zeroed() };
                        if unsafe { XInputGetState(idx, &mut st) } == 0 {
                            any_connected = true;
                            let btns = st.Gamepad.wButtons;
                            if (btns & XINPUT_GAMEPAD_LEFT_THUMB) != 0 {
                                any_l3 = true;
                            }
                            if (btns & XINPUT_GAMEPAD_LEFT_SHOULDER) != 0 {
                                lb = true;
                            }
                            if (btns & XINPUT_GAMEPAD_RIGHT_SHOULDER) != 0 {
                                rb = true;
                            }
                            if (btns & XINPUT_GAMEPAD_A) != 0 {
                                a_now = true;
                            }
                            if (btns & XINPUT_GAMEPAD_X) != 0 {
                                x_now = true;
                            }
                            if (btns & XINPUT_GAMEPAD_B) != 0 {
                                b_now = true;
                            }
                            if (btns & XINPUT_GAMEPAD_DPAD_UP) != 0 {
                                cur_chord[0] = true;
                            }
                            if (btns & XINPUT_GAMEPAD_DPAD_RIGHT) != 0 {
                                cur_chord[1] = true;
                            }
                            if (btns & XINPUT_GAMEPAD_DPAD_DOWN) != 0 {
                                cur_chord[2] = true;
                            }
                            if (btns & XINPUT_GAMEPAD_DPAD_LEFT) != 0 {
                                cur_chord[3] = true;
                            }
                            if (btns & XINPUT_GAMEPAD_START) != 0 {
                                cur_chord[4] = true;
                            }
                            if (btns & XINPUT_GAMEPAD_BACK) != 0 {
                                cur_chord[5] = true;
                            }
                        }
                    }
                    GAMEPAD_CONNECTED.store(any_connected, Ordering::Relaxed);
                    let active = popup_active_pad.load(Ordering::Relaxed);
                    if a_now && !a_prev {
                        if let Some(pev) =
                            map_popup_gamepad_button(PopupGamepadButton::South, active, lb)
                        {
                            let _ = popup_tx_pad.send(pev);
                        }
                    }
                    if x_now && !x_prev {
                        if let Some(pev) =
                            map_popup_gamepad_button(PopupGamepadButton::West, active, lb)
                        {
                            let _ = popup_tx_pad.send(pev);
                        }
                    }
                    if b_now && !b_prev {
                        if let Some(pev) =
                            map_popup_gamepad_button(PopupGamepadButton::East, active, lb)
                        {
                            let _ = popup_tx_pad.send(pev);
                        }
                        let _ = tx_pad.send(TriggerEvent::Dismiss);
                    }
                    a_prev = a_now;
                    x_prev = x_now;
                    b_prev = b_now;

                    if lb {
                        let keys = [
                            GamepadChordKey::DpadUp,
                            GamepadChordKey::DpadRight,
                            GamepadChordKey::DpadDown,
                            GamepadChordKey::DpadLeft,
                            GamepadChordKey::Start,
                            GamepadChordKey::Select,
                        ];
                        for (i, ck) in keys.into_iter().enumerate() {
                            if cur_chord[i] && !prev_chord[i] {
                                let _ = tx_pad.send(map_lb_gamepad_chord(ck));
                            }
                        }
                    } else if active {
                        let nav_btns = [
                            PopupGamepadButton::DpadUp,
                            PopupGamepadButton::DpadRight,
                            PopupGamepadButton::DpadDown,
                            PopupGamepadButton::DpadLeft,
                        ];
                        for (i, btn) in nav_btns.into_iter().enumerate() {
                            if cur_chord[i] && !prev_chord[i] {
                                if let Some(pev) = map_popup_gamepad_button(btn, true, false) {
                                    let _ = popup_tx_pad.send(pev);
                                }
                            }
                        }
                    }
                    prev_chord = cur_chord;

                    if any_l3 {
                        let start = *l3_since.get_or_insert_with(Instant::now);
                        if !l3_fired && start.elapsed() >= Duration::from_millis(hold_ms) {
                            l3_fired = true;
                            let ev = if lb {
                                TriggerEvent::SaveEquipped
                            } else if rb {
                                TriggerEvent::PriceCheck { locked: false }
                            } else {
                                TriggerEvent::InspectItem
                            };
                            let _ = tx_pad.send(ev);
                        }
                    } else {
                        l3_since = None;
                        l3_fired = false;
                    }
                    thread::sleep(Duration::from_millis(20));
                }
            })?;

        // 2) Instant low-level Win32 keyboard hook (`WH_KEYBOARD_LL`, 0ms latency, 0% idle CPU)
        //    paired with a deduplicated `GetAsyncKeyState` fallback so hotkeys are still detected
        //    even if Path of Exile 2 is running elevated as Administrator (Windows UIPI).
        if enable_keyboard_hotkeys {
            if let Ok(mut guard) = shared_state().tx.lock() {
                *guard = Some(tx);
            }
            if let Ok(mut guard) = shared_state().popup_tx.lock() {
                *guard = Some(popup_tx);
            }
            if let Ok(mut guard) = shared_state().hotkeys.lock() {
                *guard = Some(hotkeys.clone());
            }
            if let Ok(mut guard) = shared_state().cycle_filter_hotkey.lock() {
                *guard = Some(cycle_filter_hotkey.clone());
            }
            if let Ok(mut guard) = shared_state().recording.lock() {
                *guard = Some(recording_hotkey.clone());
            }

            let stop_hook = stop.clone();
            thread::Builder::new()
                .name("poe2-win-kb-hook".to_string())
                .spawn(move || unsafe {
                    let hook = SetWindowsHookExW(
                        WH_KEYBOARD_LL,
                        Some(ll_keyboard_proc),
                        ptr::null_mut(),
                        0,
                    );
                    if hook.is_null() {
                        return;
                    }
                    let mut msg: MSG = std::mem::zeroed();
                    while !stop_hook.load(Ordering::Relaxed) {
                        MsgWaitForMultipleObjects(0, ptr::null(), 0, 200, QS_ALLINPUT);
                        while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                            TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                    UnhookWindowsHookEx(hook);
                })?;

            let stop_kb = stop.clone();
            let hotkeys_poll = hotkeys;
            let cycle_poll = cycle_filter_hotkey;
            let rec_poll = recording_hotkey;
            thread::Builder::new()
                .name("poe2-win-hotkeys".to_string())
                .spawn(move || {
                    let mut prev_actions = [false; 8];
                    let mut prev_cycle = false;
                    let mut prev_esc = false;
                    while !stop_kb.load(Ordering::Relaxed) {
                        if rec_poll.load(Ordering::Relaxed) {
                            prev_actions = [false; 8];
                            prev_cycle = false;
                            prev_esc = false;
                            thread::sleep(Duration::from_millis(25));
                            continue;
                        }
                        let ctrl = ctrl_down();
                        let alt = alt_down();
                        let shift = shift_down();
                        let esc_now = key_down(VK_ESCAPE);
                        if esc_now && !prev_esc {
                            emit_deduped(TriggerEvent::Dismiss);
                        }
                        prev_esc = esc_now;

                        let snapshot = hotkeys_poll.read().ok().map(|hk| hk.clone());
                        if let Some(hk) = snapshot {
                            for (i, action) in HotkeyAction::ALL.into_iter().enumerate() {
                                let b = hk.get(action);
                                let down = key_name_to_win_vk(&b.key)
                                    .is_some_and(key_down);
                                if down
                                    && !prev_actions[i]
                                    && b.ctrl == ctrl
                                    && b.alt == alt
                                    && b.shift == shift
                                {
                                    emit_deduped(trigger_for_hotkey_action(action));
                                }
                                prev_actions[i] = down;
                            }
                        }
                        let cycle_snap = cycle_poll.read().ok().and_then(|g| g.clone());
                        if let Some(cb) = cycle_snap {
                            let down = key_name_to_win_vk(&cb.key).is_some_and(key_down);
                            if down
                                && !prev_cycle
                                && cb.ctrl == ctrl
                                && cb.alt == alt
                                && cb.shift == shift
                            {
                                emit_cycle_filter_deduped();
                            }
                            prev_cycle = down;
                        } else {
                            prev_cycle = false;
                        }
                        thread::sleep(Duration::from_millis(16));
                    }
                })?;
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
#[allow(unused_imports)]
pub use windows_input::{
    discover_gamepads, discover_keyboards, discover_mice, spawn_input_listeners,
    spawn_input_listeners_ext,
};

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::linux_input::*;
    use super::*;

    #[test]
    fn resolves_swapped_alt_win_x11_modifier_mapping() {
        // Real X11 GetModifierMapping with `altwin:swap_alt_win` (kpm = 4):
        // Row 0 (Shift): 0x32 (50), 0x3e (62)
        // Row 1 (Lock):  0x42 (66)
        // Row 2 (Ctrl):  0x25 (37), 0x69 (105)
        // Row 3 (Mod1):  0x85 (133 = KEY_LEFTMETA), 0x86 (134 = KEY_RIGHTMETA), 0xcc (virtual), 0xcd (virtual)
        let keycodes = vec![
            0x32, 0x3e, 0, 0,
            0x42, 0, 0, 0,
            0x25, 0x69, 0, 0,
            0x85, 0x86, 0xcc, 0xcd,
        ];
        let map = ModifierEvdevMap::from_x11_mapping(4, &keycodes);
        assert_eq!(map.shift_keys, vec![Key::KEY_LEFTSHIFT.code(), Key::KEY_RIGHTSHIFT.code()]);
        assert_eq!(map.ctrl_keys, vec![Key::KEY_LEFTCTRL.code(), Key::KEY_RIGHTCTRL.code()]);
        assert_eq!(map.alt_keys, vec![Key::KEY_LEFTMETA.code(), Key::KEY_RIGHTMETA.code()]);

        let mods = SharedModifiers::new(map);
        // Pressing raw KEY_LEFTALT (now Super) must NOT activate Alt!
        assert!(!mods.update_if_modifier(0, Key::KEY_LEFTALT.code(), true));
        assert_eq!(mods.snapshot(), (false, false, false));

        // Pressing swapped Alt (KEY_LEFTMETA) MUST activate Alt across all devices!
        assert!(mods.update_if_modifier(0, Key::KEY_LEFTMETA.code(), true));
        assert_eq!(mods.snapshot(), (false, false, true));
        assert!(mods.update_if_modifier(0, Key::KEY_LEFTMETA.code(), false));
        assert_eq!(mods.snapshot(), (false, false, false));

        // Controller LB-chord mapping verification
        assert_eq!(
            map_lb_gamepad_chord(GamepadChordKey::DpadUp),
            TriggerEvent::PriceCheck { locked: false }
        );
        assert_eq!(
            map_lb_gamepad_chord(GamepadChordKey::DpadRight),
            TriggerEvent::ItemInfoCheck
        );
        assert_eq!(
            map_lb_gamepad_chord(GamepadChordKey::DpadDown),
            TriggerEvent::OpenItemSearch
        );
        assert_eq!(
            map_lb_gamepad_chord(GamepadChordKey::DpadLeft),
            TriggerEvent::StopwatchToggle
        );
        assert_eq!(
            map_lb_gamepad_chord(GamepadChordKey::Start),
            TriggerEvent::ToggleDashboard
        );
        assert_eq!(
            map_lb_gamepad_chord(GamepadChordKey::Select),
            TriggerEvent::StopwatchReset
        );
    }

    #[test]
    fn gates_popup_gamepad_events_and_cycle_filter_hotkey() {
        let all_btns = [
            PopupGamepadButton::South,
            PopupGamepadButton::West,
            PopupGamepadButton::East,
            PopupGamepadButton::DpadUp,
            PopupGamepadButton::DpadDown,
            PopupGamepadButton::DpadLeft,
            PopupGamepadButton::DpadRight,
        ];

        // 1) When popup_active is FALSE, ZERO popup gamepad events may ever be emitted!
        for btn in all_btns {
            assert_eq!(map_popup_gamepad_button(btn, false, false), None);
            assert_eq!(map_popup_gamepad_button(btn, false, true), None);
        }
        assert_eq!(map_hat_to_popup_nav(0, -1, true, false, false), None);
        assert_eq!(map_hat_to_popup_nav(0, 1, false, false, false), None);

        // 2) When popup_active is TRUE and LB is NOT held, every popup control maps accurately!
        assert_eq!(
            map_popup_gamepad_button(PopupGamepadButton::South, true, false),
            Some(PopupGamepadEvent::ConfirmShopNow)
        );
        assert_eq!(
            map_popup_gamepad_button(PopupGamepadButton::West, true, false),
            Some(PopupGamepadEvent::ExpandShowMore)
        );
        assert_eq!(
            map_popup_gamepad_button(PopupGamepadButton::East, true, false),
            Some(PopupGamepadEvent::Dismiss)
        );
        assert_eq!(
            map_popup_gamepad_button(PopupGamepadButton::DpadUp, true, false),
            Some(PopupGamepadEvent::Nav { dx: 0, dy: -1 })
        );
        assert_eq!(
            map_popup_gamepad_button(PopupGamepadButton::DpadDown, true, false),
            Some(PopupGamepadEvent::Nav { dx: 0, dy: 1 })
        );
        assert_eq!(
            map_popup_gamepad_button(PopupGamepadButton::DpadLeft, true, false),
            Some(PopupGamepadEvent::Nav { dx: -1, dy: 0 })
        );
        assert_eq!(
            map_popup_gamepad_button(PopupGamepadButton::DpadRight, true, false),
            Some(PopupGamepadEvent::Nav { dx: 1, dy: 0 })
        );

        // 3) Holding LB yields cleanly to LB-chords so they never double-fire popup nav!
        for btn in all_btns {
            assert_eq!(map_popup_gamepad_button(btn, true, true), None);
        }
        assert_eq!(map_hat_to_popup_nav(0, -1, true, true, true), None);

        // 4) Hat axis rising edge vs held repeat
        assert_eq!(
            map_hat_to_popup_nav(0, -1, true, true, false),
            Some(PopupGamepadEvent::Nav { dx: 0, dy: -1 })
        );
        assert_eq!(
            map_hat_to_popup_nav(0, 1, true, true, false),
            Some(PopupGamepadEvent::Nav { dx: 0, dy: 1 })
        );
        assert_eq!(
            map_hat_to_popup_nav(0, -1, false, true, false),
            Some(PopupGamepadEvent::Nav { dx: -1, dy: 0 })
        );
        assert_eq!(
            map_hat_to_popup_nav(0, 1, false, true, false),
            Some(PopupGamepadEvent::Nav { dx: 1, dy: 0 })
        );
        assert_eq!(map_hat_to_popup_nav(-1, -1, true, true, false), None);

        // 5) Linux evdev Xbox xpad (BTN_NORTH == BTN_X) vs DualSense (BTN_WEST) mapping
        assert!(is_xpad_xy_layout("Microsoft X-Box 360 pad"));
        assert!(!is_xpad_xy_layout("Sony Interactive Entertainment DualSense Wireless Controller"));
        assert_eq!(
            evdev_key_to_popup_button(Key::BTN_NORTH, true),
            Some(PopupGamepadButton::West)
        );
        assert_eq!(evdev_key_to_popup_button(Key::BTN_WEST, true), None);
        assert_eq!(
            evdev_key_to_popup_button(Key::BTN_WEST, false),
            Some(PopupGamepadButton::West)
        );
        assert_eq!(evdev_key_to_popup_button(Key::BTN_NORTH, false), None);
        assert_eq!(
            evdev_key_to_popup_button(Key::BTN_SOUTH, true),
            Some(PopupGamepadButton::South)
        );

        // 6) Global cycle_filter_hotkey matching (None -> false, Some(binding) -> exact match)
        let cycle = Arc::new(RwLock::new(None));
        assert!(!match_cycle_filter_hotkey(&cycle, false, true, false, "F"));
        *cycle.write().unwrap() = Some(HotkeyBinding::new(false, true, false, "F"));
        assert!(match_cycle_filter_hotkey(&cycle, false, true, false, "F"));
        assert!(!match_cycle_filter_hotkey(&cycle, true, true, false, "F"));
        assert!(!match_cycle_filter_hotkey(&cycle, false, true, false, "G"));

        // 7) Sunshine / uinput virtual keyboards (full keymask incl. BTN_THUMBL, no stick axes)
        // must classify as keyboards and never hijack gamepad detection
        #[cfg(target_os = "linux")]
        {
            assert!(!is_evdev_gamepad_caps(true, false, true));
            assert!(!is_evdev_gamepad_caps(true, true, true));
            assert!(is_evdev_gamepad_caps(true, true, false));
            assert!(is_evdev_keyboard_caps(true, true, true, true));
            assert!(!is_evdev_keyboard_caps(false, true, false, false));
        }
    }
}
