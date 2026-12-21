use anyhow::{anyhow, Context, Result};
#[cfg(target_os = "linux")]
use std::os::fd::AsRawFd;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
#[cfg(target_os = "linux")]
use x11rb::connection::Connection;
#[cfg(target_os = "linux")]
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt, CreateWindowAux, EventMask,
    PropMode, SelectionNotifyEvent, SelectionRequestEvent, Window, WindowClass, KEY_PRESS_EVENT,
    KEY_RELEASE_EVENT, SELECTION_NOTIFY_EVENT,
};
#[cfg(target_os = "linux")]
use x11rb::protocol::xtest;
#[cfg(target_os = "linux")]
use x11rb::protocol::Event;
#[cfg(target_os = "linux")]
use x11rb::rust_connection::RustConnection;
#[cfg(target_os = "linux")]
use x11rb::wrapper::ConnectionExt as _;
#[cfg(target_os = "linux")]
use x11rb::CURRENT_TIME;

/// Exiled Exchange 2 exact PoE2 clipboard header detection (`isPoeItem`).
/// Strips optional UTF-8 BOM and PoE2's Zero-Width Space (`\u{200b}`) before checking.
pub fn is_poe_clipboard_item(text: &str) -> bool {
    let trimmed = text.trim_start_matches(['\u{feff}', '\u{200b}', '\r', '\n', ' ']);
    trimmed.starts_with("Item Class: ") || trimmed.starts_with("Rarity: ")
}

/// Normalize a chat command or whisper into a clean single line (no embedded newlines).
pub fn sanitize_chat_line(raw: &str) -> String {
    raw.replace("\r\n", " ")
        .replace(['\r', '\n'], " ")
        .trim()
        .to_string()
}

/// Format an outgoing PoE2 whisper cleanly (`@Player message`), stripping any stray `@`
/// on the player name or accidental duplicate `@Player ` prefix in the message body.
pub fn format_whisper_message(player: &str, body: &str) -> String {
    let clean_player = player
        .trim()
        .trim_start_matches('@')
        .split_whitespace()
        .next()
        .unwrap_or("");
    let clean_body = sanitize_chat_line(body);
    if clean_player.is_empty() {
        return clean_body;
    }
    let trimmed_body = if let Some(rest) = clean_body.strip_prefix('@') {
        if let Some((target, tail)) = rest.split_once(char::is_whitespace) {
            if target.eq_ignore_ascii_case(clean_player) {
                tail.trim_start()
            } else {
                clean_body.as_str()
            }
        } else {
            clean_body.as_str()
        }
    } else {
        clean_body.as_str()
    };
    format!("@{clean_player} {trimmed_body}")
}

#[derive(Debug, Clone)]
pub struct ClipboardCopyResult {
    pub text: String,
    pub elapsed_ms: u64,
}

enum ClipReq {
    Read {
        reply: mpsc::Sender<Option<String>>,
    },
    Write {
        text: String,
        reply: mpsc::Sender<Result<()>>,
    },
    CopyPoe2Item {
        timeout_ms: u64,
        restore_clipboard: bool,
        reply: mpsc::Sender<Result<Option<ClipboardCopyResult>>>,
    },
    StashSearch {
        text: String,
        restore_clipboard: bool,
        reply: mpsc::Sender<Result<()>>,
    },
    TypeInChat {
        text: String,
        send: bool,
        restore_clipboard: bool,
        reply: mpsc::Sender<Result<()>>,
    },
    SendArrow {
        right: bool,
    },
    Shutdown,
}

/// Persistent native X11 CLIPBOARD + XTEST service modeled directly on Exiled Exchange 2's
/// `HostClipboard.ts` + `Shortcuts.ts`:
/// - Zero external binaries (`xclip`/`xsel`/`xdotool` NOT required!)
/// - True 0.0% idle CPU via `libc::poll()` on the X11 socket + self-pipe wakeup fd
/// - Properly serves X11 ICCCM `SelectionRequest` (`TARGETS`, `UTF8_STRING`, `STRING`, `TEXT`,
///   `text/plain;charset=utf-8`, `TIMESTAMP`) so Wine/Proton 10+/11 and desktop apps always read
///   the sentinel & restored clipboard reliably
/// - Implements the Proton 10+ `__EXALTED_UI_FORCE_EMPTY_<ts>` workaround (EE2 issue #1846)
/// - Simulates clean `Ctrl + C` via X11 XTEST with safe modifier hold/release timing
#[cfg(target_os = "linux")]
pub struct ClipboardHandle {
    tx: mpsc::Sender<ClipReq>,
    wake_write_fd: i32,
    join: Option<thread::JoinHandle<()>>,
}

#[cfg(target_os = "linux")]
impl ClipboardHandle {
    pub fn spawn() -> Result<Self> {
        let mut pipe_fds = [0i32; 2];
        let rc = unsafe { libc::pipe(pipe_fds.as_mut_ptr()) };
        if rc != 0 {
            return Err(anyhow!("failed creating clipboard wakeup pipe"));
        }
        let wake_read_fd = pipe_fds[0];
        let wake_write_fd = pipe_fds[1];
        unsafe {
            let flags = libc::fcntl(wake_read_fd, libc::F_GETFL);
            libc::fcntl(wake_read_fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
            let wflags = libc::fcntl(wake_write_fd, libc::F_GETFL);
            libc::fcntl(wake_write_fd, libc::F_SETFL, wflags | libc::O_NONBLOCK);
        }

        let (tx, rx) = mpsc::channel::<ClipReq>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();

        let join = thread::Builder::new()
            .name("exalted-ui-clipboard".to_string())
            .spawn(move || {
                let mut worker = match ClipboardWorker::connect() {
                    Ok(w) => {
                        let _ = ready_tx.send(Ok(()));
                        w
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        unsafe {
                            libc::close(wake_read_fd);
                        }
                        return;
                    }
                };
                worker.run_loop(rx, wake_read_fd);
                unsafe {
                    libc::close(wake_read_fd);
                }
            })
            .context("failed spawning clipboard worker thread")?;

        ready_rx
            .recv_timeout(Duration::from_secs(3))
            .map_err(|_| anyhow!("clipboard worker init timed out"))??;

        Ok(Self {
            tx,
            wake_write_fd,
            join: Some(join),
        })
    }

    fn wake(&self) {
        let byte: u8 = 1;
        unsafe {
            let _ = libc::write(
                self.wake_write_fd,
                &byte as *const u8 as *const libc::c_void,
                1,
            );
        }
    }

    /// Read current X11 CLIPBOARD text natively (returns None if empty or non-text).
    pub fn read_text(&self) -> Option<String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        if self.tx.send(ClipReq::Read { reply: reply_tx }).is_err() {
            return None;
        }
        self.wake();
        reply_rx.recv_timeout(Duration::from_millis(400)).ok().flatten()
    }

    /// Write text to X11 CLIPBOARD natively (served cleanly to Proton & X11 apps).
    pub fn write_text(&self, text: &str) -> Result<()> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(ClipReq::Write {
                text: text.to_string(),
                reply: reply_tx,
            })
            .map_err(|_| anyhow!("clipboard worker stopped"))?;
        self.wake();
        reply_rx
            .recv_timeout(Duration::from_millis(500))
            .map_err(|_| anyhow!("clipboard write timed out"))?
    }

    /// Exiled Exchange 2 exact zero-memory item copy:
    /// 1. Save previous non-PoE clipboard text
    /// 2. Write Proton 10+/11 sentinel (`__EXALTED_UI_FORCE_EMPTY_<ts>`) to X11 CLIPBOARD
    /// 3. Send clean `Ctrl + C` via X11 XTEST
    /// 4. Poll X11 CLIPBOARD until PoE2 writes `Item Class: ` or `Rarity: ` (or timeout)
    /// 5. Restore previous non-PoE clipboard text
    pub fn copy_poe2_item(
        &self,
        timeout_ms: u64,
        restore_clipboard: bool,
    ) -> Result<Option<ClipboardCopyResult>> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(ClipReq::CopyPoe2Item {
                timeout_ms,
                restore_clipboard,
                reply: reply_tx,
            })
            .map_err(|_| anyhow!("clipboard worker stopped"))?;
        self.wake();
        reply_rx
            .recv_timeout(Duration::from_millis(timeout_ms + 800))
            .map_err(|_| anyhow!("clipboard copy timed out waiting on worker"))?
    }

    /// Exiled Exchange 2 exact `stashSearch`:
    /// Saves clipboard -> writes search text -> Ctrl+F -> Ctrl+V -> Enter -> restores clipboard!
    pub fn stash_search(&self, text: &str, restore_clipboard: bool) -> Result<()> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(ClipReq::StashSearch {
                text: text.to_string(),
                restore_clipboard,
                reply: reply_tx,
            })
            .map_err(|_| anyhow!("clipboard worker stopped"))?;
        self.wake();
        reply_rx
            .recv_timeout(Duration::from_millis(1200))
            .map_err(|_| anyhow!("stash search timed out"))?
    }

    /// Exiled Exchange 2 exact `typeInChat`:
    /// Supports `@last`, auto-clear prefixes (`# % @ $ & /`), pastes cleanly, optionally sends + restores chat.
    pub fn type_in_chat(&self, text: &str, send: bool, restore_clipboard: bool) -> Result<()> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(ClipReq::TypeInChat {
                text: text.to_string(),
                send,
                restore_clipboard,
                reply: reply_tx,
            })
            .map_err(|_| anyhow!("clipboard worker stopped"))?;
        self.wake();
        reply_rx
            .recv_timeout(Duration::from_millis(1200))
            .map_err(|_| anyhow!("type_in_chat timed out"))?
    }

    /// Send ArrowLeft / ArrowRight via X11 XTEST (for EE2 `Ctrl + Mouse Wheel` stash tab scrolling!).
    pub fn send_stash_arrow(&self, right: bool) {
        let _ = self.tx.send(ClipReq::SendArrow { right });
        self.wake();
    }

    pub fn shutdown(mut self) {
        let _ = self.tx.send(ClipReq::Shutdown);
        self.wake();
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
        unsafe {
            libc::close(self.wake_write_fd);
        }
    }
}

#[cfg(target_os = "linux")]
impl Drop for ClipboardHandle {
    fn drop(&mut self) {
        if self.join.is_some() {
            let _ = self.tx.send(ClipReq::Shutdown);
            self.wake();
            if let Some(j) = self.join.take() {
                let _ = j.join();
            }
            unsafe {
                libc::close(self.wake_write_fd);
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod linux_impl {
    use super::*;

struct ClipAtoms {
    clipboard: Atom,
    targets: Atom,
    timestamp: Atom,
    utf8_string: Atom,
    string: Atom,
    text: Atom,
    text_plain: Atom,
    text_plain_utf8: Atom,
    incr: Atom,
    prop: Atom,
}

struct KeyCodes {
    ctrl: u8,
    ctrl_keys: Vec<u8>,
    shift_keys: Vec<u8>,
    alt_keys: Vec<u8>,
    c: u8,
    v: u8,
    a: u8,
    f: u8,
    enter: u8,
    backspace: u8,
    home: u8,
    delete: u8,
    left: u8,
    right: u8,
}

pub(super) struct ClipboardWorker {
    conn: RustConnection,
    win: Window,
    atoms: ClipAtoms,
    owned_text: Option<String>,
    owned_timestamp: u32,
    selection_cleared_seq: u64,
    keys: KeyCodes,
}

impl ClipboardWorker {
    pub(super) fn connect() -> Result<Self> {
        let (conn, screen_num) =
            RustConnection::connect(None).context("failed connecting clipboard worker to X11")?;
        let screen = &conn.setup().roots[screen_num];

        let intern = |name: &[u8]| -> Result<Atom> {
            Ok(conn.intern_atom(false, name)?.reply()?.atom)
        };
        let atoms = ClipAtoms {
            clipboard: intern(b"CLIPBOARD")?,
            targets: intern(b"TARGETS")?,
            timestamp: intern(b"TIMESTAMP")?,
            utf8_string: intern(b"UTF8_STRING")?,
            string: AtomEnum::STRING.into(),
            text: intern(b"TEXT")?,
            text_plain: intern(b"text/plain")?,
            text_plain_utf8: intern(b"text/plain;charset=utf-8")?,
            incr: intern(b"INCR")?,
            prop: intern(b"EXALTED_UI_CLIP_PROP")?,
        };

        let win = conn.generate_id()?;
        conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            win,
            screen.root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?;
        conn.flush()?;

        let keys = resolve_x11_keycodes(&conn);

        Ok(Self {
            conn,
            win,
            atoms,
            owned_text: None,
            owned_timestamp: CURRENT_TIME,
            selection_cleared_seq: 0,
            keys,
        })
    }

    pub(super) fn run_loop(&mut self, rx: mpsc::Receiver<ClipReq>, wake_read_fd: i32) {
        let x_fd = self.conn.stream().as_raw_fd();
        loop {
            // Drain any already-buffered X11 events before sleeping in poll().
            self.pump_x11_events();

            // Drain any pending requests.
            let mut should_exit = false;
            while let Ok(req) = rx.try_recv() {
                if !self.handle_req(req) {
                    should_exit = true;
                    break;
                }
            }
            if should_exit {
                break;
            }

            // Block with TRUE 0.0% CPU on BOTH X11 events (SelectionRequest!) and our wakeup pipe.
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
            let rc = unsafe { libc::poll(pfds.as_mut_ptr(), 2, -1) };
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
    }

    fn handle_req(&mut self, req: ClipReq) -> bool {
        match req {
            ClipReq::Read { reply } => {
                let val = self.read_clipboard();
                let _ = reply.send(val);
                true
            }
            ClipReq::Write { text, reply } => {
                let res = self.write_clipboard(text);
                let _ = reply.send(res);
                true
            }
            ClipReq::CopyPoe2Item {
                timeout_ms,
                restore_clipboard,
                reply,
            } => {
                let res = self.copy_poe2_item_flow(timeout_ms, restore_clipboard);
                let _ = reply.send(res);
                true
            }
            ClipReq::StashSearch {
                text,
                restore_clipboard,
                reply,
            } => {
                let res = self.stash_search_flow(&text, restore_clipboard);
                let _ = reply.send(res);
                true
            }
            ClipReq::TypeInChat {
                text,
                send,
                restore_clipboard,
                reply,
            } => {
                let res = self.type_in_chat_flow(&text, send, restore_clipboard);
                let _ = reply.send(res);
                true
            }
            ClipReq::SendArrow { right } => {
                let kc = if right { self.keys.right } else { self.keys.left };
                let _ = self.tap_key(kc);
                true
            }
            ClipReq::Shutdown => false,
        }
    }

    fn pump_x11_events(&mut self) {
        while let Ok(Some(ev)) = self.conn.poll_for_event() {
            self.handle_background_event(ev);
        }
    }

    fn handle_background_event(&mut self, ev: Event) {
        match ev {
            Event::SelectionRequest(req) => {
                self.serve_selection_request(req);
            }
            Event::SelectionClear(clear) if clear.selection == self.atoms.clipboard => {
                self.owned_text = None;
                self.selection_cleared_seq = self.selection_cleared_seq.wrapping_add(1);
            }
            _ => {}
        }
    }

    fn serve_selection_request(&mut self, req: SelectionRequestEvent) {
        let mut reply_prop = if req.property == x11rb::NONE {
            req.target
        } else {
            req.property
        };

        let mut served = false;
        if req.selection == self.atoms.clipboard {
            if let Some(ref text) = self.owned_text {
                if req.target == self.atoms.targets {
                    let supported: [u32; 7] = [
                        self.atoms.targets,
                        self.atoms.timestamp,
                        self.atoms.utf8_string,
                        self.atoms.text_plain_utf8,
                        self.atoms.text_plain,
                        self.atoms.text,
                        self.atoms.string,
                    ];
                    if self
                        .conn
                        .change_property32(
                            PropMode::REPLACE,
                            req.requestor,
                            reply_prop,
                            AtomEnum::ATOM,
                            &supported,
                        )
                        .is_ok()
                    {
                        served = true;
                    }
                } else if req.target == self.atoms.timestamp {
                    if self
                        .conn
                        .change_property32(
                            PropMode::REPLACE,
                            req.requestor,
                            reply_prop,
                            AtomEnum::INTEGER,
                            &[self.owned_timestamp],
                        )
                        .is_ok()
                    {
                        served = true;
                    }
                } else if (req.target == self.atoms.utf8_string
                    || req.target == self.atoms.string
                    || req.target == self.atoms.text
                    || req.target == self.atoms.text_plain
                    || req.target == self.atoms.text_plain_utf8)
                    && self
                        .conn
                        .change_property8(
                            PropMode::REPLACE,
                            req.requestor,
                            reply_prop,
                            req.target,
                            text.as_bytes(),
                        )
                        .is_ok()
                {
                    served = true;
                }
            }
        }

        if !served {
            reply_prop = x11rb::NONE;
        }

        let notify = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: req.time,
            requestor: req.requestor,
            selection: req.selection,
            target: req.target,
            property: reply_prop,
        };
        let _ = self
            .conn
            .send_event(false, req.requestor, EventMask::NO_EVENT, notify);
        let _ = self.conn.flush();
    }

    fn write_clipboard(&mut self, text: String) -> Result<()> {
        self.owned_text = Some(text);
        self.owned_timestamp = CURRENT_TIME;
        self.conn
            .set_selection_owner(self.win, self.atoms.clipboard, CURRENT_TIME)?;
        // Sync (full X11 round-trip) so the X11 server has definitively updated CLIPBOARD
        // ownership BEFORE any subsequent Ctrl+C or read happens!
        self.conn.sync()?;
        Ok(())
    }

    fn clear_clipboard_ownership(&mut self) {
        self.owned_text = None;
        let _ = self
            .conn
            .set_selection_owner(x11rb::NONE, self.atoms.clipboard, CURRENT_TIME);
        let _ = self.conn.flush();
    }

    fn read_clipboard(&mut self) -> Option<String> {
        self.pump_x11_events();
        let owner = self
            .conn
            .get_selection_owner(self.atoms.clipboard)
            .ok()?
            .reply()
            .ok()?
            .owner;
        if owner == x11rb::NONE {
            return None;
        }
        if owner == self.win {
            return self.owned_text.clone();
        }

        // Try UTF8_STRING first, fall back to STRING if owner rejects UTF8_STRING.
        if let Some(s) = self.request_selection_target(self.atoms.utf8_string) {
            return Some(s);
        }
        self.request_selection_target(self.atoms.string)
    }

    fn request_selection_target(&mut self, target: Atom) -> Option<String> {
        let _ = self.conn.delete_property(self.win, self.atoms.prop);
        self.conn
            .convert_selection(
                self.win,
                self.atoms.clipboard,
                target,
                self.atoms.prop,
                CURRENT_TIME,
            )
            .ok()?;
        self.conn.flush().ok()?;

        let deadline = Instant::now() + Duration::from_millis(120);
        let x_fd = self.conn.stream().as_raw_fd();
        while Instant::now() < deadline {
            while let Ok(Some(ev)) = self.conn.poll_for_event() {
                match ev {
                    Event::SelectionNotify(sn)
                        if sn.requestor == self.win
                            && sn.selection == self.atoms.clipboard
                            && sn.target == target =>
                    {
                        if sn.property == x11rb::NONE {
                            return None;
                        }
                        let prop = self
                            .conn
                            .get_property(true, self.win, sn.property, AtomEnum::ANY, 0, 262_144)
                            .ok()?
                            .reply()
                            .ok()?;
                        if prop.type_ == self.atoms.incr {
                            return self.read_incr_property();
                        }
                        if prop.value.is_empty() {
                            return Some(String::new());
                        }
                        return Some(String::from_utf8_lossy(&prop.value).into_owned());
                    }
                    other => self.handle_background_event(other),
                }
            }
            let rem_ms = deadline
                .saturating_duration_since(Instant::now())
                .as_millis()
                .min(20) as i32;
            if rem_ms <= 0 {
                break;
            }
            let mut pfd = libc::pollfd {
                fd: x_fd,
                events: libc::POLLIN,
                revents: 0,
            };
            unsafe {
                libc::poll(&mut pfd, 1, rem_ms);
            }
        }
        None
    }

    fn read_incr_property(&mut self) -> Option<String> {
        // Ensure PROPERTY_CHANGE is selected and collect chunks until a zero-length chunk arrives.
        let _ = self.conn.change_window_attributes(
            self.win,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        );
        let _ = self.conn.flush();
        let mut buf: Vec<u8> = Vec::new();
        let deadline = Instant::now() + Duration::from_millis(250);
        let x_fd = self.conn.stream().as_raw_fd();
        while Instant::now() < deadline {
            while let Ok(Some(ev)) = self.conn.poll_for_event() {
                match ev {
                    Event::PropertyNotify(pn)
                        if pn.window == self.win && pn.atom == self.atoms.prop =>
                    {
                        if let Ok(cookie) = self.conn.get_property(
                            true,
                            self.win,
                            self.atoms.prop,
                            AtomEnum::ANY,
                            0,
                            262_144,
                        ) {
                            if let Ok(reply) = cookie.reply() {
                                if reply.value.is_empty() {
                                    return Some(String::from_utf8_lossy(&buf).into_owned());
                                }
                                buf.extend_from_slice(&reply.value);
                            }
                        }
                    }
                    other => self.handle_background_event(other),
                }
            }
            let mut pfd = libc::pollfd {
                fd: x_fd,
                events: libc::POLLIN,
                revents: 0,
            };
            unsafe {
                libc::poll(&mut pfd, 1, 15);
            }
        }
        if buf.is_empty() {
            None
        } else {
            Some(String::from_utf8_lossy(&buf).into_owned())
        }
    }

    fn tap_key(&mut self, kc: u8) -> Result<()> {
        xtest::fake_input(&self.conn, KEY_PRESS_EVENT, kc, CURRENT_TIME, x11rb::NONE, 0, 0, 0)?;
        self.conn.flush()?;
        thread::sleep(Duration::from_millis(10));
        xtest::fake_input(&self.conn, KEY_RELEASE_EVENT, kc, CURRENT_TIME, x11rb::NONE, 0, 0, 0)?;
        self.conn.sync()?;
        Ok(())
    }

    fn tap_ctrl_key(&mut self, kc: u8) -> Result<()> {
        let ctrl = self.keys.ctrl;
        xtest::fake_input(&self.conn, KEY_PRESS_EVENT, ctrl, CURRENT_TIME, x11rb::NONE, 0, 0, 0)?;
        self.conn.sync()?;
        thread::sleep(Duration::from_millis(12));

        xtest::fake_input(&self.conn, KEY_PRESS_EVENT, kc, CURRENT_TIME, x11rb::NONE, 0, 0, 0)?;
        self.conn.flush()?;
        thread::sleep(Duration::from_millis(12));

        xtest::fake_input(&self.conn, KEY_RELEASE_EVENT, kc, CURRENT_TIME, x11rb::NONE, 0, 0, 0)?;
        self.conn.flush()?;
        thread::sleep(Duration::from_millis(16));

        xtest::fake_input(&self.conn, KEY_RELEASE_EVENT, ctrl, CURRENT_TIME, x11rb::NONE, 0, 0, 0)?;
        self.conn.sync()?;
        Ok(())
    }

    /// Pump X11 SelectionRequest events for `ms` milliseconds so Wine/Proton reliably reads our clipboard!
    fn pump_for_ms(&mut self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            self.pump_x11_events();
            thread::sleep(Duration::from_millis(4));
        }
    }

    fn release_held_keys(&mut self, keycodes: &[u8]) {
        let Ok(cookie) = self.conn.query_keymap() else {
            return;
        };
        let Ok(reply) = cookie.reply() else {
            return;
        };
        let mut released_any = false;
        for &kc in keycodes {
            let byte = (kc >> 3) as usize;
            let bit = 1u8 << (kc & 7);
            if byte < reply.keys.len() && (reply.keys[byte] & bit) != 0 {
                let _ = xtest::fake_input(
                    &self.conn,
                    KEY_RELEASE_EVENT,
                    kc,
                    CURRENT_TIME,
                    x11rb::NONE,
                    0,
                    0,
                    0,
                );
                released_any = true;
            }
        }
        if released_any {
            let _ = self.conn.sync();
            thread::sleep(Duration::from_millis(8));
        }
    }

    /// Release any currently pressed Alt (`Mod1`) keycodes via XTEST so Alt+W triggers
    /// a crystal-clean `Ctrl + C` without held Alt interfering with item copying.
    fn release_held_alt_keys(&mut self) {
        let alts = self.keys.alt_keys.clone();
        self.release_held_keys(&alts);
    }

    /// Release any currently pressed Shift/Ctrl/Alt modifiers before opening PoE2 chat so
    /// `Enter` never becomes `Ctrl+Enter` (which auto-inserts the previous whisper target!).
    fn release_held_modifiers(&mut self) {
        let mut mods = Vec::with_capacity(
            self.keys.alt_keys.len() + self.keys.shift_keys.len() + self.keys.ctrl_keys.len(),
        );
        mods.extend_from_slice(&self.keys.alt_keys);
        mods.extend_from_slice(&self.keys.shift_keys);
        mods.extend_from_slice(&self.keys.ctrl_keys);
        self.release_held_keys(&mods);
    }

    /// Synthesize clean `Ctrl + C` via X11 XTEST following Exiled Exchange 2's exact safety sequence.
    fn send_ctrl_c(&mut self) -> Result<()> {
        self.release_held_alt_keys();
        let c_key = self.keys.c;
        self.tap_ctrl_key(c_key)
    }

    /// Stash highlight search: requires Stash to be open in PoE2 -> write clipboard -> Ctrl+F -> Ctrl+A -> Ctrl+V -> restore!
    /// Intentionally NEVER presses Enter so it never accidentally opens the in-game chat box when Stash is closed.
    fn stash_search_flow(&mut self, text: &str, restore_clipboard: bool) -> Result<()> {
        let saved = self.read_clipboard();
        self.write_clipboard(text.to_string())?;
        self.pump_for_ms(20);

        let f_key = self.keys.f;
        let a_key = self.keys.a;
        let v_key = self.keys.v;
        self.tap_ctrl_key(f_key)?;
        self.pump_for_ms(25);
        self.tap_ctrl_key(a_key)?;
        self.pump_for_ms(15);
        self.tap_ctrl_key(v_key)?;
        self.pump_for_ms(110);

        if restore_clipboard {
            if let Some(prev) = saved {
                let _ = self.write_clipboard(prev);
            }
        }
        Ok(())
    }

    /// Clean PoE2 in-game chat paste & send: always clears any existing `@PreviousPlayer ` prefix
    /// with `Ctrl+A -> Backspace` (twice for sticky prefix chips / frame drops) before pasting!
    fn type_in_chat_flow(&mut self, raw_text: &str, send: bool, restore_clipboard: bool) -> Result<()> {
        let clean_text = sanitize_chat_line(raw_text);
        if clean_text.is_empty() {
            return Ok(());
        }
        let saved = self.read_clipboard();
        let enter = self.keys.enter;
        let a_key = self.keys.a;
        let v_key = self.keys.v;
        let backspace = self.keys.backspace;
        let home = self.keys.home;
        let del = self.keys.delete;

        self.release_held_modifiers();

        if let Some(rest) = clean_text.strip_prefix("@last ") {
            self.write_clipboard(rest.to_string())?;
            self.pump_for_ms(20);
            self.tap_ctrl_key(enter)?;
            self.pump_for_ms(45);
        } else if let Some(rest) = clean_text.strip_suffix("@last") {
            self.write_clipboard(rest.to_string())?;
            self.pump_for_ms(20);
            self.tap_ctrl_key(enter)?;
            self.pump_for_ms(45);
            self.tap_key(home)?;
            self.tap_key(home)?;
            self.tap_key(del)?;
        } else {
            self.write_clipboard(clean_text)?;
            self.pump_for_ms(20);
            self.tap_key(enter)?;
            self.pump_for_ms(50);
            // Always wipe the entire PoE2 chat input (including any pre-filled `@OldPlayer `
            // whisper target!) — running twice handles both a separate sticky channel prefix
            // and any single dropped frame right after opening chat.
            self.tap_ctrl_key(a_key)?;
            self.pump_for_ms(18);
            self.tap_key(backspace)?;
            self.pump_for_ms(16);
            self.tap_ctrl_key(a_key)?;
            self.pump_for_ms(14);
            self.tap_key(backspace)?;
            self.pump_for_ms(16);
        }

        self.tap_ctrl_key(v_key)?;
        self.pump_for_ms(110);

        if send {
            self.tap_key(enter)?;
            self.pump_for_ms(25);
        }

        if restore_clipboard {
            if let Some(prev) = saved {
                let _ = self.write_clipboard(prev);
            }
        }
        Ok(())
    }

    /// Exiled Exchange 2 exact Linux/Proton 10+ clipboard copy + poll + restore flow.
    fn copy_poe2_item_flow(
        &mut self,
        timeout_ms: u64,
        restore_clipboard: bool,
    ) -> Result<Option<ClipboardCopyResult>> {
        let t0 = Instant::now();

        // 1. Save previous clipboard text ONLY if it is not already a PoE2 item (exact EE2 rule).
        let prev_non_poe = self
            .read_clipboard()
            .filter(|s| !s.is_empty() && !is_poe_clipboard_item(s));

        // 2. Write unique Proton 10+/11 sentinel (`__EXALTED_UI_FORCE_EMPTY_<ts>`) so Wine/Proton
        //    never skips syncing the host clipboard when PoE2 writes the item text!
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let sentinel = format!("__EXALTED_UI_FORCE_EMPTY_{ts}");
        self.write_clipboard(sentinel)?;

        // Event-driven micro-settle (<=5ms) instead of blind 16ms sleep: `write_clipboard` already
        // synced with Xorg, so we only yield briefly if a clipboard manager asks for TARGETS right away.
        let x_fd = self.conn.stream().as_raw_fd();
        {
            let mut pfd = libc::pollfd {
                fd: x_fd,
                events: libc::POLLIN,
                revents: 0,
            };
            unsafe {
                libc::poll(&mut pfd, 1, 5);
            }
            self.pump_x11_events();
        }

        let mut last_seen_seq = self.selection_cleared_seq;

        // 3. Send clean `Ctrl + C` to PoE2 via X11 XTEST.
        self.send_ctrl_c()?;

        // 4. Pure event-driven X11 `poll()` loop with instant zero-sleep read on `SelectionClear`!
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let mut found_text: Option<String> = None;
        let mut next_poll = Instant::now() + Duration::from_millis(12);
        let mut poll_step_ms = 14u64;

        while Instant::now() < deadline {
            self.pump_x11_events();

            let owner_changed = self.selection_cleared_seq != last_seen_seq;
            if owner_changed {
                last_seen_seq = self.selection_cleared_seq;
            }
            if owner_changed || Instant::now() >= next_poll {
                // Try immediately with ZERO artificial sleep first!
                if let Some(txt) = self.read_clipboard() {
                    if is_poe_clipboard_item(&txt) {
                        found_text = Some(txt);
                        break;
                    }
                }
                if owner_changed {
                    // Wine occasionally claims ownership 2-4ms before filling UTF8_STRING; one micro-retry!
                    let mut pfd = libc::pollfd {
                        fd: x_fd,
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    unsafe {
                        libc::poll(&mut pfd, 1, 5);
                    }
                    self.pump_x11_events();
                    if let Some(txt) = self.read_clipboard() {
                        if is_poe_clipboard_item(&txt) {
                            found_text = Some(txt);
                            break;
                        }
                    }
                    poll_step_ms = 10;
                } else {
                    poll_step_ms = (poll_step_ms + 6).min(28);
                }
                next_poll = Instant::now() + Duration::from_millis(poll_step_ms);
            }

            let wait_ms = next_poll
                .saturating_duration_since(Instant::now())
                .min(deadline.saturating_duration_since(Instant::now()))
                .as_millis()
                .min(16) as i32;
            if wait_ms > 0 {
                let mut pfd = libc::pollfd {
                    fd: x_fd,
                    events: libc::POLLIN,
                    revents: 0,
                };
                unsafe {
                    libc::poll(&mut pfd, 1, wait_ms);
                }
            }
        }

        // 5. Restore user's previous non-PoE clipboard text cleanly (never leave sentinel behind!).
        if restore_clipboard {
            if let Some(prev) = prev_non_poe {
                let _ = self.write_clipboard(prev);
            } else if found_text.is_none() {
                // Don't leave our internal sentinel in the clipboard if copy timed out.
                self.clear_clipboard_ownership();
            }
        } else if found_text.is_none() {
            self.clear_clipboard_ownership();
        }

        Ok(found_text.map(|text| ClipboardCopyResult {
            text,
            elapsed_ms: t0.elapsed().as_millis() as u64,
        }))
    }
}

/// Resolve live X11 keycodes for Ctrl, Shift, Alt, C, V, A, F, Enter, Backspace, Home, Delete, Left, Right.
fn resolve_x11_keycodes(conn: &RustConnection) -> KeyCodes {
    const XK_CONTROL_L: u32 = 0xffe3;
    const XK_C: u32 = 0x0063;
    const XK_V: u32 = 0x0076;
    const XK_A: u32 = 0x0061;
    const XK_F: u32 = 0x0066;
    const XK_RETURN: u32 = 0xff0d;
    const XK_BACKSPACE: u32 = 0xff08;
    const XK_HOME: u32 = 0xff50;
    const XK_DELETE: u32 = 0xffff;
    const XK_LEFT: u32 = 0xff51;
    const XK_RIGHT: u32 = 0xff53;

    let min_kc = conn.setup().min_keycode;
    let max_kc = conn.setup().max_keycode;
    let count = max_kc.saturating_sub(min_kc).saturating_add(1);

    let mut ks = KeyCodes {
        ctrl: 37,
        ctrl_keys: vec![37, 105],
        shift_keys: vec![50, 62],
        alt_keys: vec![64, 108],
        c: 54,
        v: 55,
        a: 38,
        f: 41,
        enter: 36,
        backspace: 22,
        home: 110,
        delete: 119,
        left: 113,
        right: 114,
    };

    if let Ok(cookie) = conn.get_modifier_mapping() {
        if let Ok(reply) = cookie.reply() {
            let kpm = reply.keycodes_per_modifier() as usize;
            if kpm > 0 && reply.keycodes.len() >= kpm * 4 {
                let collect_row = |row: usize| -> Vec<u8> {
                    let mut out = Vec::new();
                    for &kc in &reply.keycodes[row * kpm..(row + 1) * kpm] {
                        if (8..200).contains(&kc) && !out.contains(&kc) {
                            out.push(kc);
                        }
                    }
                    out
                };
                // Row 0 = Shift, Row 2 = Control, Row 3 = Mod1 (Alt)
                let shifts = collect_row(0);
                if !shifts.is_empty() {
                    ks.shift_keys = shifts;
                }
                let ctrls = collect_row(2);
                if !ctrls.is_empty() {
                    ks.ctrl_keys = ctrls;
                }
                let alts = collect_row(3);
                if !alts.is_empty() {
                    ks.alt_keys = alts;
                }
            }
        }
    }

    if let Ok(cookie) = conn.get_keyboard_mapping(min_kc, count) {
        if let Ok(reply) = cookie.reply() {
            let per = reply.keysyms_per_keycode as usize;
            if per > 0 {
                for offset in 0..(count as usize) {
                    let kc = min_kc.wrapping_add(offset as u8);
                    let row_start = offset * per;
                    let row_end = (row_start + per).min(reply.keysyms.len());
                    let Some(&sym) = reply.keysyms[row_start..row_end].first() else {
                        continue;
                    };
                    match sym {
                        XK_CONTROL_L => ks.ctrl = kc,
                        XK_C => ks.c = kc,
                        XK_V => ks.v = kc,
                        XK_A => ks.a = kc,
                        XK_F => ks.f = kc,
                        XK_RETURN => ks.enter = kc,
                        XK_BACKSPACE => ks.backspace = kc,
                        XK_HOME => ks.home = kc,
                        XK_DELETE => ks.delete = kc,
                        XK_LEFT => ks.left = kc,
                        XK_RIGHT => ks.right = kc,
                        _ => {}
                    }
                }
            }
        }
    }
    ks
}
} // mod linux_impl

#[cfg(target_os = "linux")]
use linux_impl::ClipboardWorker;

#[cfg(target_os = "windows")]
mod windows_impl {
    use super::*;
    use std::ptr;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VK_A, VK_BACK, VK_C, VK_F,
        VK_HOME, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_RCONTROL, VK_RETURN, VK_RIGHT,
        VK_RMENU, VK_RSHIFT, VK_V,
    };

    const CF_UNICODETEXT: u32 = 13;

    pub fn read_windows_clipboard_once() -> Option<String> {
        unsafe {
            for _ in 0..5 {
                if OpenClipboard(ptr::null_mut()) != 0 {
                    let h = GetClipboardData(CF_UNICODETEXT);
                    let res = if !h.is_null() {
                        let ptr_u16 = GlobalLock(h) as *const u16;
                        if !ptr_u16.is_null() {
                            let mut len = 0usize;
                            while *ptr_u16.add(len) != 0 && len < 1_000_000 {
                                len += 1;
                            }
                            let slice = std::slice::from_raw_parts(ptr_u16, len);
                            let s = String::from_utf16_lossy(slice);
                            GlobalUnlock(h);
                            if s.is_empty() { None } else { Some(s) }
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    CloseClipboard();
                    return res;
                }
                thread::sleep(Duration::from_millis(8));
            }
        }
        None
    }

    fn write_windows_clipboard(text: &str) -> Result<()> {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes_len = wide.len() * 2;
        unsafe {
            for _ in 0..8 {
                if OpenClipboard(ptr::null_mut()) != 0 {
                    EmptyClipboard();
                    let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes_len);
                    if hmem.is_null() {
                        CloseClipboard();
                        return Err(anyhow!("GlobalAlloc failed for clipboard"));
                    }
                    let dst = GlobalLock(hmem) as *mut u16;
                    if dst.is_null() {
                        CloseClipboard();
                        return Err(anyhow!("GlobalLock failed for clipboard"));
                    }
                    ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
                    GlobalUnlock(hmem);
                    SetClipboardData(CF_UNICODETEXT, hmem);
                    CloseClipboard();
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(8));
            }
        }
        Err(anyhow!("OpenClipboard failed on Windows"))
    }

    fn vk_down(vk: u16) -> bool {
        unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
    }

    fn send_vk(vk: u16, keyup: bool) {
        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
        let is_ext = matches!(
            vk,
            v if v == VK_LEFT
                || v == VK_RIGHT
                || v == VK_HOME
                || v == VK_RCONTROL
                || v == VK_RMENU
        );
        let mut flags = if keyup { KEYEVENTF_KEYUP } else { 0 };
        if is_ext {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        let inp = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        unsafe {
            SendInput(1, &inp, std::mem::size_of::<INPUT>() as i32);
        }
    }

    fn tap_vk(vk: u16) {
        send_vk(vk, false);
        thread::sleep(Duration::from_millis(16));
        send_vk(vk, true);
    }

    fn send_ctrl_combo(vk: u16) {
        send_vk(VK_LCONTROL, false);
        thread::sleep(Duration::from_millis(16));
        send_vk(vk, false);
        thread::sleep(Duration::from_millis(22));
        send_vk(vk, true);
        thread::sleep(Duration::from_millis(14));
        send_vk(VK_LCONTROL, true);
    }

    fn release_held_modifiers() {
        let mut released = false;
        for vk in [VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU, VK_LCONTROL, VK_RCONTROL] {
            if vk_down(vk) {
                send_vk(vk, true);
                released = true;
            }
        }
        if released {
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// Synthesize a reliable hardware-scancode `Ctrl + C` for Path of Exile 2 on Windows.
    /// When the user is already holding `Ctrl` (e.g. during `Ctrl + D`), taps `C` without
    /// breaking their held `Ctrl`; on retry (`force_fresh_ctrl`), sends a full `LCtrl + C`.
    fn send_poe2_copy_ctrl_c(force_fresh_ctrl: bool) {
        if vk_down(VK_LSHIFT) {
            send_vk(VK_LSHIFT, true);
        }
        if vk_down(VK_RSHIFT) {
            send_vk(VK_RSHIFT, true);
        }
        if force_fresh_ctrl {
            if vk_down(VK_LMENU) {
                send_vk(VK_LMENU, true);
            }
            if vk_down(VK_RMENU) {
                send_vk(VK_RMENU, true);
            }
            send_ctrl_combo(VK_C);
            return;
        }
        let user_held_ctrl = vk_down(VK_LCONTROL) || vk_down(VK_RCONTROL);
        if user_held_ctrl {
            send_vk(VK_C, false);
            thread::sleep(Duration::from_millis(24));
            send_vk(VK_C, true);
        } else {
            send_ctrl_combo(VK_C);
        }
    }

    pub struct ClipboardHandle {
        tx: mpsc::Sender<ClipReq>,
        join: Option<thread::JoinHandle<()>>,
    }

    impl ClipboardHandle {
        pub fn spawn() -> Result<Self> {
            let (tx, rx) = mpsc::channel::<ClipReq>();
            let join = thread::Builder::new()
                .name("exalted-ui-win-clipboard".to_string())
                .spawn(move || {
                    while let Ok(req) = rx.recv() {
                        match req {
                            ClipReq::Shutdown => break,
                            ClipReq::Read { reply } => {
                                let _ = reply.send(read_windows_clipboard_once());
                            }
                            ClipReq::Write { text, reply } => {
                                let _ = reply.send(write_windows_clipboard(&text));
                            }
                            ClipReq::CopyPoe2Item {
                                timeout_ms,
                                restore_clipboard,
                                reply,
                            } => {
                                let t0 = Instant::now();
                                let prev = if restore_clipboard {
                                    read_windows_clipboard_once()
                                        .filter(|s| !is_poe_clipboard_item(s))
                                } else {
                                    None
                                };
                                let ts = SystemTime::now()
                                    .duration_since(UNIX_EPOCH)
                                    .map(|d| d.as_millis())
                                    .unwrap_or(0);
                                let sentinel = format!("__EXALTED_UI_FORCE_EMPTY_{ts}");
                                let _ = write_windows_clipboard(&sentinel);
                                thread::sleep(Duration::from_millis(22));
                                send_poe2_copy_ctrl_c(false);

                                let effective_timeout = timeout_ms.max(450);
                                let deadline = Instant::now() + Duration::from_millis(effective_timeout);
                                let retry_at = Instant::now() + Duration::from_millis(145);
                                let mut retried = false;
                                let mut found: Option<String> = None;
                                while Instant::now() < deadline {
                                    thread::sleep(Duration::from_millis(16));
                                    if let Some(txt) = read_windows_clipboard_once() {
                                        if txt != sentinel && is_poe_clipboard_item(&txt) {
                                            found = Some(txt);
                                            break;
                                        }
                                    }
                                    if !retried && Instant::now() >= retry_at {
                                        retried = true;
                                        send_poe2_copy_ctrl_c(true);
                                    }
                                }
                                if let Some(orig) = prev {
                                    let _ = write_windows_clipboard(&orig);
                                }
                                let out = found.map(|text| ClipboardCopyResult {
                                    text,
                                    elapsed_ms: t0.elapsed().as_millis() as u64,
                                });
                                let _ = reply.send(Ok(out));
                            }
                            ClipReq::StashSearch {
                                text,
                                restore_clipboard,
                                reply,
                            } => {
                                let prev = if restore_clipboard {
                                    read_windows_clipboard_once()
                                } else {
                                    None
                                };
                                let res = write_windows_clipboard(&text).map(|()| {
                                    thread::sleep(Duration::from_millis(25));
                                    send_ctrl_combo(VK_F);
                                    thread::sleep(Duration::from_millis(35));
                                    send_ctrl_combo(VK_A);
                                    thread::sleep(Duration::from_millis(16));
                                    send_ctrl_combo(VK_V);
                                    thread::sleep(Duration::from_millis(22));
                                    tap_vk(VK_RETURN);
                                    if let Some(orig) = prev {
                                        thread::sleep(Duration::from_millis(60));
                                        let _ = write_windows_clipboard(&orig);
                                    }
                                });
                                let _ = reply.send(res);
                            }
                            ClipReq::TypeInChat {
                                text,
                                send,
                                restore_clipboard,
                                reply,
                            } => {
                                let clean_text = sanitize_chat_line(&text);
                                if clean_text.is_empty() {
                                    let _ = reply.send(Ok(()));
                                    continue;
                                }
                                let prev = if restore_clipboard {
                                    read_windows_clipboard_once()
                                } else {
                                    None
                                };
                                let res = write_windows_clipboard(&clean_text).map(|()| {
                                    release_held_modifiers();
                                    thread::sleep(Duration::from_millis(24));
                                    tap_vk(VK_RETURN);
                                    thread::sleep(Duration::from_millis(50));
                                    // Always clear any pre-filled `@OldPlayer ` whisper target &
                                    // draft text with Backspace (twice for sticky prefix chips /
                                    // dropped frames) before pasting the new whisper!
                                    send_ctrl_combo(VK_A);
                                    thread::sleep(Duration::from_millis(18));
                                    tap_vk(VK_BACK);
                                    thread::sleep(Duration::from_millis(16));
                                    send_ctrl_combo(VK_A);
                                    thread::sleep(Duration::from_millis(14));
                                    tap_vk(VK_BACK);
                                    thread::sleep(Duration::from_millis(16));
                                    send_ctrl_combo(VK_V);
                                    thread::sleep(Duration::from_millis(45));
                                    if send {
                                        tap_vk(VK_RETURN);
                                    } else {
                                        tap_vk(VK_HOME);
                                    }
                                    if let Some(orig) = prev {
                                        thread::sleep(Duration::from_millis(80));
                                        let _ = write_windows_clipboard(&orig);
                                    }
                                });
                                let _ = reply.send(res);
                            }
                            ClipReq::SendArrow { right } => {
                                tap_vk(if right { VK_RIGHT } else { VK_LEFT });
                            }
                        }
                    }
                })
                .context("failed spawning Windows clipboard worker")?;
            Ok(Self {
                tx,
                join: Some(join),
            })
        }

        pub fn read_text(&self) -> Option<String> {
            let (reply_tx, reply_rx) = mpsc::channel();
            if self.tx.send(ClipReq::Read { reply: reply_tx }).is_err() {
                return None;
            }
            reply_rx.recv_timeout(Duration::from_millis(400)).ok().flatten()
        }

        pub fn write_text(&self, text: &str) -> Result<()> {
            let (reply_tx, reply_rx) = mpsc::channel();
            self.tx
                .send(ClipReq::Write {
                    text: text.to_string(),
                    reply: reply_tx,
                })
                .map_err(|_| anyhow!("clipboard worker stopped"))?;
            reply_rx
                .recv_timeout(Duration::from_millis(500))
                .map_err(|_| anyhow!("clipboard write timed out"))?
        }

        pub fn copy_poe2_item(
            &self,
            timeout_ms: u64,
            restore_clipboard: bool,
        ) -> Result<Option<ClipboardCopyResult>> {
            let (reply_tx, reply_rx) = mpsc::channel();
            self.tx
                .send(ClipReq::CopyPoe2Item {
                    timeout_ms,
                    restore_clipboard,
                    reply: reply_tx,
                })
                .map_err(|_| anyhow!("clipboard worker stopped"))?;
            reply_rx
                .recv_timeout(Duration::from_millis(timeout_ms + 800))
                .map_err(|_| anyhow!("clipboard copy timed out"))?
        }

        pub fn stash_search(&self, text: &str, restore_clipboard: bool) -> Result<()> {
            let (reply_tx, reply_rx) = mpsc::channel();
            self.tx
                .send(ClipReq::StashSearch {
                    text: text.to_string(),
                    restore_clipboard,
                    reply: reply_tx,
                })
                .map_err(|_| anyhow!("clipboard worker stopped"))?;
            reply_rx
                .recv_timeout(Duration::from_millis(1200))
                .map_err(|_| anyhow!("stash search timed out"))?
        }

        pub fn type_in_chat(&self, text: &str, send: bool, restore_clipboard: bool) -> Result<()> {
            let (reply_tx, reply_rx) = mpsc::channel();
            self.tx
                .send(ClipReq::TypeInChat {
                    text: text.to_string(),
                    send,
                    restore_clipboard,
                    reply: reply_tx,
                })
                .map_err(|_| anyhow!("clipboard worker stopped"))?;
            reply_rx
                .recv_timeout(Duration::from_millis(1200))
                .map_err(|_| anyhow!("type_in_chat timed out"))?
        }

        pub fn send_stash_arrow(&self, right: bool) {
            let _ = self.tx.send(ClipReq::SendArrow { right });
        }

        pub fn shutdown(mut self) {
            let _ = self.tx.send(ClipReq::Shutdown);
            if let Some(j) = self.join.take() {
                let _ = j.join();
            }
        }
    }

    impl Drop for ClipboardHandle {
        fn drop(&mut self) {
            if self.join.is_some() {
                let _ = self.tx.send(ClipReq::Shutdown);
                if let Some(j) = self.join.take() {
                    let _ = j.join();
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
pub use windows_impl::ClipboardHandle;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_poe2_clipboard_headers_including_zwsp_and_bom() {
        assert!(is_poe_clipboard_item("Item Class: Two Hand Swords\nRarity: Rare\n--------"));
        assert!(is_poe_clipboard_item("\u{200b}Rarity: Gem\nCyclone\n--------"));
        assert!(is_poe_clipboard_item("\u{feff}Item Class: Belts\nRarity: Magic"));
        assert!(!is_poe_clipboard_item("__EXALTED_UI_FORCE_EMPTY_123456"));
        assert!(!is_poe_clipboard_item("https://mobalytics.gg/poe-2/"));
    }

    #[test]
    fn formats_clean_single_line_whispers_without_duplicate_player_prefix() {
        assert_eq!(
            format_whisper_message("SellerOne", "Hi, I would like to buy your item"),
            "@SellerOne Hi, I would like to buy your item"
        );
        assert_eq!(
            format_whisper_message("@SellerOne", "@sellerone  on my way!\nThanks"),
            "@SellerOne on my way! Thanks"
        );
        assert_eq!(
            sanitize_chat_line("  @SellerTwo Hi\r\nline2  "),
            "@SellerTwo Hi line2"
        );
    }
}
