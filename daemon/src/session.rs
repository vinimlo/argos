//! One session: its PTY, the process in it, and the screen kept for a window that attaches.
//!
//! Lock order: the daemon's state, then a session's `screen`, then its `pty`, then its
//! `last_input`. A thread that holds a session lock never takes the daemon's state.

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::num::NonZeroU16;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use argos_core::input_box::{self, Drawn};
use argos_core::proto::{self, Message};
use argos_core::terminal;
use base64::Engine;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

use crate::server::Client;

/// What a program hung up on the alternate screen never got to write: its shell leads the PTY's
/// session and dies first, which revokes the terminal under it. The next process would run on a
/// screen that keeps no history, with the mouse going nowhere.
const LEAVE_FULL_SCREEN: &[u8] = b"\x1b[?1049l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l";
/// What a shell killed at its prompt never got to write: the next process would read as at a
/// prompt before it printed one.
const LEAVE_BRACKETED_PASTE: &[u8] = b"\x1b[?2004l";
/// The size of a PTY before any window attaches.
const DEFAULT_ROWS: u16 = 24;
const DEFAULT_COLS: u16 = 80;
/// A window never asks for more; a bigger number would only cost memory.
pub(crate) const MAX_ROWS: u16 = 500;
pub(crate) const MAX_COLS: u16 = 1000;
const READ_CHUNK: usize = 64 * 1024;
/// How long a command typed by argos waits before its Enter. Claude Code's input takes a chunk
/// with the Enter inside as pasted text, so the Enter goes as a key of its own.
const ENTER_DELAY: Duration = Duration::from_millis(150);
/// How long after his last key the screen shows what the key did: until then, what the input box
/// shows may be behind his typing, and only the count of his keys tells it (`Draft`).
const SCREEN_SETTLED: Duration = Duration::from_secs(1);
/// How old a placement may be when its turn comes on the write thread; an older one is refused
/// and nothing is written. Behind keys stuck in a full PTY input its turn may come late, and the
/// window stops waiting for the reply (10 s, of which a shell just born may take 5): a line
/// written after that would land at whatever prompt is there then, long after his click.
const PLACE_WITHIN: Duration = Duration::from_secs(3);
/// How long `place` waits for the write thread's answer: a little longer than `PLACE_WITHIN`. The
/// deadline is checked when the placement's turn comes, before the prompt check and the write, so
/// once `place` stops waiting, a placement whose turn has not come is refused when it comes; one
/// whose write was already under way (a full PTY input holds it) still lands, at the prompt that
/// was checked and with no line break.
const PLACE_ANSWER: Duration = PLACE_WITHIN.saturating_add(Duration::from_millis(500));

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// `portable-pty` reports errors as `anyhow::Error`; this keeps their text.
fn other(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}

/// Keeps the last title the program wrote (OSC 0 or 2); Claude Code writes `✳ <name>` there.
#[derive(Default)]
pub struct Title {
    pub last: Option<String>,
}

impl vt100::Callbacks for Title {
    fn set_window_title(&mut self, _: &mut vt100::Screen, title: &[u8]) {
        self.last = Some(String::from_utf8_lossy(title).into_owned());
    }
}

/// The terminal kept on this side, and the windows that receive its output.
struct Screen {
    parser: vt100::Parser<Title>,
    subscribers: Vec<Arc<Client>>,
    /// In a column terminal, how many times bracketed paste turned on, across its processes: each
    /// one a new prompt of the shell (zsh turns it off when it takes a line and on at the next
    /// prompt).
    prompts: u64,
    /// When the program last drew anything on it.
    last_output: Option<Instant>,
    /// A session's last bytes and size changes, for `raw`; a column terminal keeps none.
    recent: crate::recent::Recent,
}

impl Screen {
    /// Feeds `bytes` and counts the prompts: up to each escape in turn, so that a prompt read in
    /// one piece with the end of the line before it still counts.
    fn process_counting_prompts(&mut self, bytes: &[u8]) {
        let mut on = self.parser.screen().bracketed_paste();
        let mut rest = bytes;
        while !rest.is_empty() {
            let end = rest
                .iter()
                .skip(1)
                .position(|&b| b == 0x1b)
                .map_or(rest.len(), |at| at + 1);
            let (piece, after) = rest.split_at(end);
            self.parser.process(piece);
            let now = self.parser.screen().bracketed_paste();
            if now && !on {
                self.prompts += 1;
            }
            on = now;
            rest = after;
        }
    }
}

/// What a session is: one of the rail, or a row's column terminal (its shell). A window tells
/// their output apart by the kind of message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Session,
    Terminal,
}

impl Kind {
    /// The message that carries the whole screen.
    fn screen(self, key: String, data: String) -> Message {
        match self {
            Kind::Session => Message::Screen { key, data },
            Kind::Terminal => Message::TerminalScreen { key, data },
        }
    }

    /// The message that carries new output.
    fn output(self, key: String, data: String) -> Message {
        match self {
            Kind::Session => Message::Output { key, data },
            Kind::Terminal => Message::TerminalOutput { key, data },
        }
    }
}

/// What goes to the program, in order: bytes, a pause before the next ones, or bytes placed at
/// the shell's prompt, asked for at the `Instant` they carry, written only if, when their turn
/// comes, that was at most `PLACE_WITHIN` ago and the shell is at a prompt that came after his
/// last Enter (`Session::place`), with that answer sent back.
enum Typed {
    Bytes(Vec<u8>),
    Pause(Duration),
    Place(Vec<u8>, Instant, mpsc::Sender<bool>),
}

/// What the program's input box may hold, told from what the windows typed: argos types a
/// command (`/rename x`, `/exit`) only into a box known to be empty, or it would join his draft.
/// A count of the characters typed and not erased, or unknown after a key whose effect cannot be
/// told (an arrow brings an earlier prompt back, Tab completes, Esc may clear or open a menu, a
/// paste). Enter sends the box, unless it follows a `\` (a new line in the box), and Ctrl+C
/// empties it; while a question or a permission waits on him, both go to it and not to the box,
/// and any other key leaves the box unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Draft {
    chars: Option<usize>,
    after_backslash: bool,
}

impl Draft {
    const EMPTY: Draft = Draft {
        chars: Some(0),
        after_backslash: false,
    };
    const UNKNOWN: Draft = Draft {
        chars: None,
        after_backslash: false,
    };

    fn is_empty(self) -> bool {
        self.chars == Some(0)
    }

    /// The box after the window typed `bytes`; `waiting` while the session waits on him.
    fn typed(self, bytes: &[u8], waiting: bool) -> Draft {
        let keys = without_reports(bytes);
        match keys.as_slice() {
            [] => self,
            [b'\r' | 0x03] if waiting => self,
            // Keys that went to a question or a permission (a digit, an arrow, his answer): the
            // box comes back as Claude Code left it, which only the screen tells.
            _ if waiting => Draft::UNKNOWN,
            [b'\r'] if self.after_backslash => Draft::UNKNOWN,
            [b'\r' | 0x03] => Draft::EMPTY,
            [0x7f | 0x08] => Draft {
                chars: self.chars.map(|n| n.saturating_sub(1)),
                after_backslash: false,
            },
            text if text.iter().all(|&b| b >= 0x20 && b != 0x7f) => Draft {
                // A character is a byte that does not continue a UTF-8 sequence.
                chars: self
                    .chars
                    .map(|n| n + text.iter().filter(|&&b| b & 0xc0 != 0x80).count()),
                after_backslash: text.last() == Some(&b'\\'),
            },
            _ => Draft::UNKNOWN,
        }
    }
}

/// `bytes` without the reports a terminal sends when its window gains or loses the focus.
fn without_reports(bytes: &[u8]) -> Vec<u8> {
    let mut keys = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match report_len(&bytes[i..]) {
            Some(n) => i += n,
            None => {
                keys.push(bytes[i]);
                i += 1;
            }
        }
    }
    keys
}

/// The length of the report at the start of `bytes`, if one is there: what the terminal sends by
/// itself and no key types. Focus going and coming (`ESC[I`, `ESC[O`), and xterm's answers to
/// what the program asks: who it is (`ESC[?…c`, `ESC[>…c`), a device's state (`ESC[0n`), where
/// the cursor is (`ESC[…R`), a mode (`ESC[…$y`), the window's size (`ESC[8;…t`, `4;`, `6;`), a
/// setting (DCS) and a color (OSC). Only a whole one counts: its start alone is a key.
fn report_len(bytes: &[u8]) -> Option<usize> {
    const ESC: u8 = 0x1b;
    match bytes {
        [ESC, b'[', b'I' | b'O', ..] => Some(3),
        [ESC, b'[', rest @ ..] => {
            let params = rest
                .iter()
                .take_while(|&&b| (0x30..=0x3f).contains(&b))
                .count();
            let between = rest[params..]
                .iter()
                .take_while(|&&b| (0x20..=0x2f).contains(&b))
                .count();
            let last = *rest.get(params + between)?;
            let (p, i) = (&rest[..params], &rest[params..params + between]);
            let report = match (last, i) {
                (b'c', []) => matches!(p.first(), Some(b'?' | b'>')),
                (b'n', []) => p == b"0",
                (b'R', []) => p.contains(&b';'),
                (b'y', [b'$']) => true,
                (b't', []) => [&b"8;"[..], b"4;", b"6;"].iter().any(|s| p.starts_with(s)),
                _ => false,
            };
            report.then_some(2 + params + between + 1)
        }
        // A string ends at ST (`ESC \`), and an OSC also at BEL.
        [ESC, kind @ (b']' | b'P'), rest @ ..] => {
            let end = rest
                .windows(2)
                .position(|w| w == [ESC, b'\\'])
                .map(|at| at + 2);
            let bell = if *kind == b']' {
                rest.iter().position(|&b| b == 0x07).map(|at| at + 1)
            } else {
                None
            };
            let len = match (end, bell) {
                (Some(a), Some(b)) => a.min(b),
                (a, b) => a.or(b)?,
            };
            Some(2 + len)
        }
        _ => None,
    }
}

/// The live half of a session; gone once its process exits.
struct Pty {
    master: Box<dyn MasterPty + Send>,
    input: mpsc::Sender<Typed>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    pid: u32,
    /// What its input box may hold.
    draft: Draft,
    /// When a window or a program last sent it a key.
    last_key: Option<Instant>,
}

impl Pty {
    /// Whether the input box is empty: known from his keys, or, only when they cannot tell (an
    /// arrow, Tab, Esc, keys that went to a question), from the screen. `drawn` is when the
    /// screen was last drawn, if its box holds nothing he typed: Claude Code's suggestion, drawn
    /// faint, is no text of his (defect of 18/11/2026: a rename was refused over a box with only
    /// the suggestion in it). The screen counts only if it was drawn after his last key, and that
    /// key is `SCREEN_SETTLED` old: a frame from before it, or late (the Mac in swap), may not
    /// show what it did. Letters the count knows are his whatever the screen shows (review of
    /// #84).
    fn box_empty(&self, drawn: Option<Instant>) -> bool {
        let settled = |out: Instant| {
            self.last_key
                .is_none_or(|key| out > key && key.elapsed() >= SCREEN_SETTLED)
        };
        self.draft.is_empty() || (self.draft.chars.is_none() && drawn.is_some_and(settled))
    }

    /// Whether the PTY's foreground process group is its process's own: a shell with no command
    /// of his running. With no pid, never.
    #[cfg(unix)]
    fn foreground_is_shell(&self) -> bool {
        self.master
            .process_group_leader()
            .and_then(|leader| u32::try_from(leader).ok())
            == Some(self.pid)
    }

    /// Windows has no foreground group: the shell runs nothing of his when it has no child (the
    /// console host of ConPTY is not its child). With no process table, never.
    #[cfg(windows)]
    fn foreground_is_shell(&self) -> bool {
        crate::platform::win::processes().is_some_and(|table| {
            !table.iter().any(|(pid, (parent, name))| {
                *parent == self.pid && *pid != self.pid && !name.eq_ignore_ascii_case("conhost.exe")
            })
        })
    }
}

pub struct Session {
    pub key: String,
    kind: Kind,
    screen: Mutex<Screen>,
    pty: Mutex<Option<Pty>>,
    /// When a window or a program last typed into it (Unix seconds), across its processes in
    /// this life of the daemon. What argos types itself (`type_command`) or places (`place`)
    /// does not count. Taken last, after the `pty`.
    last_input: Mutex<Option<i64>>,
    /// Set once a column terminal's row left the rail (`cut_off`): nothing more is written to it
    /// nor sized, whatever was already on its way. Shared with the write thread; never unset.
    cut: Arc<AtomicBool>,
    /// The row's name while its window is attached to a conversation it sent into Claude Code's
    /// background (`forked`), set at each look at Janus: nothing argos types goes in unless the
    /// box at the end of the screen names that row (`input_box::box_name`, `names_row`).
    background: Mutex<Option<String>>,
}

fn clamp(cols: u16, rows: u16) -> (NonZeroU16, NonZeroU16) {
    let fit = |n: u16, max: u16| NonZeroU16::new(n.clamp(1, max)).expect("clamped to at least 1");
    (fit(rows, MAX_ROWS), fit(cols, MAX_COLS))
}

/// What a window of the screen's size writes into a reset terminal to show the screen and, above
/// it, the lines that went up into the scrollback (`argos_core::history::kept_lines` at most): every line, history and
/// screen, as text and colors one row each, and then the screen's own state drawn over the last
/// rows. The window's terminal keeps the lines above in its own scrollback.
/// The rows `screen` shows as drawn: each character, and whether it is faint. A wide character's
/// second cell adds nothing; an empty cell is a space.
pub(crate) fn drawn_rows(screen: &vt100::Screen) -> Vec<Drawn> {
    let (rows, cols) = screen.size();
    (0..rows.get())
        .map(|row| {
            let mut drawn = Drawn::default();
            for cell in (0..cols.get()).filter_map(|col| screen.cell(row, col)) {
                if cell.is_wide_continuation() {
                    continue;
                }
                let text = match cell.contents() {
                    "" => " ",
                    text => text,
                };
                for c in text.chars() {
                    drawn.text.push(c);
                    drawn.faint.push(cell.dim());
                }
            }
            drawn
        })
        .collect()
}

pub(crate) fn redraw(screen: &vt100::Screen) -> String {
    let mut out = String::new();
    if screen.scrollback_len() > 0 {
        let mut state = vt100::capture::BasicFormattedCaptureState::default();
        // Writing into a String cannot fail.
        let _ = screen.write_contents_formatted_basic(
            &mut out,
            vt100::capture::BasicFormattedCaptureRange::Full(&mut state),
        );
        // The capture breaks lines with a bare `\n`; a terminal also needs the carriage return.
        out = out.replace('\n', "\r\n");
    }
    out.push_str(&screen.state_formatted());
    out
}

impl Session {
    /// A session of `kind` with an empty screen and no process yet.
    pub fn new(key: String, kind: Kind) -> Arc<Session> {
        let (rows, cols) = clamp(DEFAULT_COLS, DEFAULT_ROWS);
        Arc::new(Session {
            key,
            kind,
            screen: Mutex::new(Screen {
                parser: vt100::Parser::new_with_callbacks(
                    rows,
                    cols,
                    argos_core::history::kept_lines(kind == Kind::Terminal),
                    Title::default(),
                ),
                subscribers: Vec::new(),
                prompts: 0,
                last_output: None,
                recent: crate::recent::Recent::new(cols.get(), rows.get()),
            }),
            pty: Mutex::new(None),
            last_input: Mutex::new(None),
            cut: Arc::new(AtomicBool::new(false)),
            background: Mutex::new(None),
        })
    }

    /// Runs `argv` in a new PTY of the screen's size, in `cwd`, with exactly `env`. A thread reads
    /// the PTY into the screen and out to the windows, one writes what the windows type, and one
    /// waits for the process and then calls `on_exit` with its pid. The screen of an earlier
    /// process stays, but its title goes, since the new process has written none yet, and so do
    /// a full screen it never left and bracketed paste it left on.
    pub fn start(
        self: &Arc<Self>,
        argv: &[String],
        cwd: &str,
        env: &BTreeMap<String, String>,
        on_exit: impl FnOnce(u32) + Send + 'static,
    ) -> io::Result<u32> {
        let (rows, cols) = {
            let mut screen = lock(&self.screen);
            screen.parser.callbacks_mut().last = None;
            if screen.parser.screen().alternate_screen() {
                self.feed(&mut screen, LEAVE_FULL_SCREEN);
            }
            if screen.parser.screen().bracketed_paste() {
                self.feed(&mut screen, LEAVE_BRACKETED_PASTE);
            }
            screen.parser.screen().size()
        };
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: rows.get(),
                cols: cols.get(),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(other)?;
        let mut cmd = CommandBuilder::new(&argv[0]);
        cmd.args(&argv[1..]);
        cmd.cwd(cwd);
        cmd.env_clear();
        for (k, v) in env {
            cmd.env(k, v);
        }
        let mut child = pair.slave.spawn_command(cmd).map_err(other)?;
        drop(pair.slave);
        let pid = child.process_id().unwrap_or(0);
        let killer = child.clone_killer();
        // The writer and the child reach their threads only once every thread runs: a thread
        // that does not start drops what was moved into it, and the writer's drop ends a line
        // while the process lives (`exited`). On a failure the process is ended and reaped here,
        // and only then does the writer go.
        let mut writer = None;
        let started = (|| -> io::Result<_> {
            let mut reader = pair.master.try_clone_reader().map_err(other)?;
            writer = Some(pair.master.take_writer().map_err(other)?);
            let session = Arc::clone(self);
            thread::Builder::new()
                .name("argosd-read".into())
                .spawn(move || {
                    let mut buf = vec![0u8; READ_CHUNK];
                    #[cfg(windows)]
                    let mut first = true;
                    loop {
                        match reader.read(&mut buf) {
                            Ok(0) => break,
                            #[cfg(windows)]
                            Ok(n) if std::mem::take(&mut first) => {
                                match argos_core::windows::opening_query(&buf[..n]) {
                                    Some(rest) => {
                                        session.answer_opening_query();
                                        if !rest.is_empty() {
                                            session.output(rest);
                                        }
                                    }
                                    None => session.output(&buf[..n]),
                                }
                            }
                            Ok(n) => session.output(&buf[..n]),
                            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                            Err(_) => break,
                        }
                    }
                })?;
            let (input, typed) = mpsc::channel::<Typed>();
            let (to_write, writer_rx) = mpsc::channel::<Box<dyn Write + Send>>();
            // Weak: the session owns the queue's sender, so a strong one would keep both alive.
            let owner = Arc::downgrade(self);
            let kind = self.kind;
            let cut = Arc::clone(&self.cut);
            thread::Builder::new()
                .name("argosd-write".into())
                .spawn(move || {
                    let Ok(mut writer) = writer_rx.recv() else {
                        return;
                    };
                    // The prompt count when his last Enter was written, in this process.
                    let mut entered = None;
                    for chunk in typed {
                        // Cut off, on its turn: nothing more is written, and a placement is
                        // refused. The loop goes on until the queue closes, so the writer, whose
                        // drop ends a line, still goes only after the process (`exited`).
                        if cut.load(Ordering::Acquire) {
                            if let Typed::Place(_, _, placed) = chunk {
                                let _ = placed.send(false);
                            }
                            continue;
                        }
                        let (bytes, placed) = match chunk {
                            Typed::Bytes(bytes) => {
                                if matches!(kind, Kind::Terminal)
                                    && bytes.iter().any(|&b| b == b'\r' || b == b'\n')
                                    && let Some(s) = owner.upgrade()
                                {
                                    entered = Some(s.prompts());
                                }
                                (bytes, None)
                            }
                            Typed::Pause(pause) => {
                                thread::sleep(pause);
                                continue;
                            }
                            // Checked here, on its turn: every key queued before it is written
                            // by now, and none queued after it yet. Too old, it is refused
                            // before anything is asked of the shell.
                            Typed::Place(bytes, asked, placed) => {
                                let ready = asked.elapsed() <= PLACE_WITHIN
                                    && owner
                                        .upgrade()
                                        .is_some_and(|s| s.shell_at_prompt(pid, entered));
                                if !ready {
                                    let _ = placed.send(false);
                                    continue;
                                }
                                (bytes, Some(placed))
                            }
                        };
                        let wrote = writer
                            .write_all(&bytes)
                            .and_then(|()| writer.flush())
                            .is_ok();
                        if let Some(placed) = placed {
                            let _ = placed.send(wrote);
                        }
                        if !wrote {
                            break;
                        }
                    }
                })?;
            let (to_wait, child_rx) = mpsc::channel::<Box<dyn portable_pty::Child + Send + Sync>>();
            thread::Builder::new()
                .name("argosd-wait".into())
                .spawn(move || {
                    let Ok(mut child) = child_rx.recv() else {
                        return;
                    };
                    let _ = child.wait();
                    on_exit(pid);
                })?;
            Ok((input, to_write, to_wait))
        })();
        let (input, to_write, to_wait) = match started {
            Ok(threads) => threads,
            Err(e) => {
                // A hang-up, then a kill if it does not go (`Child::kill`), and the wait.
                let _ = child.kill();
                let _ = child.wait();
                drop(writer);
                return Err(e);
            }
        };
        *lock(&self.pty) = Some(Pty {
            master: pair.master,
            input,
            killer,
            pid,
            draft: Draft::EMPTY,
            last_key: None,
        });
        if let Some(writer) = writer {
            let _ = to_write.send(writer);
        }
        let _ = to_wait.send(child);
        Ok(pid)
    }

    /// Bytes from the PTY: into the kept screen, then to every attached window. A window whose
    /// queue is full is closed and dropped here; the PTY never waits for it.
    fn output(&self, bytes: &[u8]) {
        let mut screen = lock(&self.screen);
        self.feed(&mut screen, bytes);
    }

    fn feed(&self, screen: &mut Screen, bytes: &[u8]) {
        match self.kind {
            Kind::Session => {
                screen.parser.process(bytes);
                screen.last_output = Some(Instant::now());
                screen.recent.output(bytes);
            }
            Kind::Terminal => screen.process_counting_prompts(bytes),
        }
        if screen.subscribers.is_empty() {
            return;
        }
        let line: Arc<str> = proto::encode(&self.kind.output(self.key.clone(), b64(bytes))).into();
        screen.subscribers.retain(|c| c.push(Arc::clone(&line)));
    }

    /// With the screen locked: resizes the PTY and the screen to the window's size, sends the
    /// whole screen with the history above it, and only then subscribes the window, so nothing
    /// is lost or repeated. A client that says no size (a zero) only reads, at the session's own
    /// size. False when the window's queue is gone.
    pub fn attach(&self, client: &Arc<Client>, cols: u16, rows: u16) -> bool {
        let mut screen = lock(&self.screen);
        self.resize_locked(&mut screen, cols, rows);
        let line = proto::encode(&self.kind.screen(
            self.key.clone(),
            b64(redraw(screen.parser.screen()).as_bytes()),
        ));
        if !client.push(line.into()) {
            return false;
        }
        if !screen.subscribers.iter().any(|c| c.id == client.id) {
            screen.subscribers.push(Arc::clone(client));
        }
        true
    }

    /// The window's size, to the PTY and the screen; none once cut off (`cut_off`).
    pub fn resize(&self, cols: u16, rows: u16) {
        if self.cut.load(Ordering::Acquire) {
            return;
        }
        let mut screen = lock(&self.screen);
        self.resize_locked(&mut screen, cols, rows);
    }

    /// A zero in the size means "keep it": resizing the PTY under the open window makes that
    /// window draw over itself.
    fn resize_locked(&self, screen: &mut Screen, cols: u16, rows: u16) {
        if cols == 0 || rows == 0 {
            return;
        }
        let (rows, cols) = clamp(cols, rows);
        if screen.parser.screen().size() == (rows, cols) {
            return;
        }
        if let Some(pty) = lock(&self.pty).as_ref() {
            let _ = pty.master.resize(PtySize {
                rows: rows.get(),
                cols: cols.get(),
                pixel_width: 0,
                pixel_height: 0,
            });
        }
        screen.parser.set_size(rows, cols);
        if self.kind == Kind::Session {
            screen.recent.resize(cols.get(), rows.get());
        }
    }

    /// What `raw` tells of a session: the size its kept stretch starts at, `(cols, rows)`, and
    /// what came after, oldest first.
    pub fn recent(&self) -> ((u16, u16), Vec<crate::recent::Piece>) {
        let screen = lock(&self.screen);
        (
            screen.recent.start(),
            screen.recent.pieces().cloned().collect(),
        )
    }

    pub fn detach(&self, client_id: u64) {
        lock(&self.screen).subscribers.retain(|c| c.id != client_id);
    }

    /// Every window off this screen: for a shell gone from its row, whose PTY a process it left
    /// behind may still write into.
    pub fn detach_all(&self) {
        lock(&self.screen).subscribers.clear();
    }

    /// What a window typed, to the program, at `at` (Unix seconds); dropped when the process is
    /// gone. `waiting` while the session waits on him (a question or a permission takes the keys).
    /// Only a key is his input: what the terminal sends by itself leaves the time as it was.
    /// Answers ConPTY's opening question (`argos_core::windows::opening_query`) on another
    /// thread: the PTY's input queue is set once `start` returns, which may be after the first read.
    #[cfg(windows)]
    fn answer_opening_query(self: &Arc<Self>) {
        let session = Arc::clone(self);
        let _ = thread::Builder::new()
            .name("argosd-cursor".into())
            .spawn(move || {
                for _ in 0..200 {
                    if let Some(pty) = lock(&session.pty).as_ref() {
                        let reply = argos_core::windows::CURSOR_HOME.to_vec();
                        let _ = pty.input.send(Typed::Bytes(reply));
                        return;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
            });
    }

    pub fn write(&self, bytes: Vec<u8>, waiting: bool, at: i64) {
        if let Some(pty) = lock(&self.pty).as_mut() {
            if !without_reports(&bytes).is_empty() {
                *lock(&self.last_input) = Some(at);
                pty.last_key = Some(Instant::now());
            }
            pty.draft = pty.draft.typed(&bytes, waiting);
            let _ = pty.input.send(Typed::Bytes(bytes));
        }
    }

    /// The rows the screen shows now, as text: no colors and no spaces at their ends.
    pub fn rows(&self) -> Vec<String> {
        let screen = lock(&self.screen);
        let (_, cols) = screen.parser.screen().size();
        screen
            .parser
            .screen()
            .rows(0, cols.get())
            .map(|row| row.trim_end().to_string())
            .collect()
    }

    /// When a window or a program last typed into it.
    pub fn last_input(&self) -> Option<i64> {
        *lock(&self.last_input)
    }

    /// When a window or a program last sent it a key, to the instant: a key of the same second as
    /// an earlier one still tells apart.
    pub fn last_key(&self) -> Option<Instant> {
        lock(&self.pty).as_ref().and_then(|p| p.last_key)
    }

    /// The row's name while its window is attached to a conversation in Claude Code's
    /// background; None when it is not.
    pub fn set_background(&self, row: Option<String>) {
        *lock(&self.background) = row;
    }

    /// Whether its window is attached to a conversation in the background and the screen does
    /// not end with a box that names the row: the agent view, another session's box, a screen
    /// argos does not know. Nothing is typed then; it fails closed, whatever the screen's words.
    pub fn off_its_conversation(&self) -> bool {
        let Some(row) = lock(&self.background).clone() else {
            return false;
        };
        !input_box::box_name(&self.rows()).is_some_and(|name| input_box::names_row(&name, &row))
    }

    /// Whether the program's input box is known to be empty (`Pty::box_empty`).
    pub fn box_empty(&self) -> bool {
        let drawn = self.empty_box_drawn();
        lock(&self.pty).as_ref().is_some_and(|p| p.box_empty(drawn))
    }

    /// When the screen was last drawn, if it ends with Claude Code's input box holding nothing he
    /// typed. Taken before the `pty`, never under it.
    fn empty_box_drawn(&self) -> Option<Instant> {
        let screen = lock(&self.screen);
        input_box::contents(&drawn_rows(screen.parser.screen()))
            .filter(|c| c.typed.is_empty())
            .and(screen.last_output)
    }

    /// A command argos types for the person (`/rename x`, `/exit`), only into an empty input box:
    /// the text, then its Enter as a key of its own. False when the process is gone or the box
    /// may hold text.
    pub fn type_command(&self, text: &str) -> bool {
        // Claude Code's agent view has a box like a conversation's, and its Enter starts a new
        // background session: nothing argos types belongs there, whatever the key count says.
        if input_box::agent_view(&self.rows()) || self.off_its_conversation() {
            return false;
        }
        let drawn = self.empty_box_drawn();
        let mut pty = lock(&self.pty);
        let Some(pty) = pty.as_mut().filter(|p| p.box_empty(drawn)) else {
            return false;
        };
        // The command and its Enter leave the box empty.
        pty.draft = Draft::EMPTY;
        [
            Typed::Bytes(text.as_bytes().to_vec()),
            Typed::Pause(ENTER_DELAY),
            Typed::Bytes(b"\r".to_vec()),
        ]
        .into_iter()
        .all(|chunk| pty.input.send(chunk).is_ok())
    }

    /// Whether the PTY's foreground is anything but its shell: a command of his runs. With no
    /// process too, so that nothing is placed.
    pub fn busy(&self) -> bool {
        !lock(&self.pty)
            .as_ref()
            .is_some_and(Pty::foreground_is_shell)
    }

    /// Whether the program turned bracketed paste on (`ESC[?2004h`), as zsh does while it reads
    /// a line.
    #[cfg(test)]
    pub fn bracketed(&self) -> bool {
        lock(&self.screen).parser.screen().bracketed_paste()
    }

    /// How many prompts the screen has seen (`Screen::prompts`): none while a shell just born has
    /// not reached its first.
    pub fn prompts(&self) -> u64 {
        lock(&self.screen).prompts
    }

    /// Whether the process `pid`, this PTY's shell, is at a prompt that came after his last
    /// Enter: `entered` is the prompt count when that Enter was written, none before the first.
    fn shell_at_prompt(&self, pid: u32, entered: Option<u64>) -> bool {
        let (bracketed, prompts) = {
            let screen = lock(&self.screen);
            (screen.parser.screen().bracketed_paste(), screen.prompts)
        };
        let shell = lock(&self.pty)
            .as_ref()
            .filter(|p| p.pid == pid)
            .is_some_and(Pty::foreground_is_shell);
        terminal::at_prompt(shell, bracketed) && entered.is_none_or(|at| prompts > at)
    }

    /// The command `raw` placed at the shell's prompt of a column terminal, as the bytes
    /// `terminal::paste` makes of it: the one way to them, so the write thread never gets a text
    /// the rule refused (`Err` is the rule's phrase). Behind the keys already on their way; a
    /// session of the rail takes none. The write thread writes them, in one write, only if, when
    /// their turn comes, the PTY's foreground is the shell's own, bracketed paste is on, and the
    /// shell printed a prompt (turned bracketed paste on) after the last key with an Enter in it,
    /// so that an Enter it has not answered yet keeps them out. A command that holds the terminal
    /// in a process group of its own at their turn never gets them. What can still get them is
    /// anything that reads the terminal inside the shell's own process group while bracketed
    /// paste is on (a zle widget's program such as a fuzzy finder, incremental search, a
    /// completion menu, `vared`, a continuation prompt, `setopt no_monitor`, `exec`), and a line
    /// he typed ahead of the prompt; in every one the text arrives without a line break, and
    /// nothing runs until his Enter. Not his typing. A placement whose turn comes more than
    /// `PLACE_WITHIN` after it was asked is refused then, so it never lands long after his click.
    /// Blocks until that answer, at most `PLACE_ANSWER`, with no lock held; `Ok(false)` when it
    /// was refused, or when the answer did not come in time. Then a placement whose turn has not
    /// come is refused when it comes, past its deadline; one whose write was already under way
    /// still lands, at the prompt that was checked and with no line break.
    pub fn place(&self, raw: &str) -> Result<bool, &'static str> {
        let bytes = terminal::paste(raw)?;
        if !matches!(self.kind, Kind::Terminal) {
            return Ok(false);
        }
        let (placed, answer) = mpsc::channel();
        let queued = {
            let pty = lock(&self.pty);
            pty.as_ref().is_some_and(|p| {
                p.input
                    .send(Typed::Place(bytes, Instant::now(), placed))
                    .is_ok()
            })
        };
        Ok(queued && answer.recv_timeout(PLACE_ANSWER) == Ok(true))
    }

    pub fn pid(&self) -> Option<u32> {
        lock(&self.pty).as_ref().map(|p| p.pid)
    }

    pub fn is_open(&self) -> bool {
        lock(&self.pty).is_some()
    }

    /// Cuts a column terminal off for good, before its hang-up (`terminal::hang_up`): from now on
    /// the write thread writes nothing to it, at each item's turn (keys dropped, a placement
    /// answered false), and no size reaches it. What is being written at that instant still
    /// lands. Only for a column terminal, which never gets a second process.
    pub fn cut_off(&self) {
        self.cut.store(true, Ordering::Release);
    }

    /// Hangs up the process (SIGHUP); its exit arrives through `on_exit`. The PTY stays until
    /// then (`exited`).
    pub fn kill(&self) {
        if let Some(pty) = lock(&self.pty).as_mut() {
            let _ = pty.killer.kill();
        }
    }

    /// The process `pid` exited: drops the PTY if it is still this session's. False for the exit
    /// of an earlier process of the same session. Only the wait thread calls it, once the process
    /// is gone, and it is where a PTY goes: dropping it closes the key queue, and the write thread
    /// then drops its writer, which (`portable-pty`) writes a line feed and EOF into the PTY, an
    /// Enter to a shell still at its prompt. A new process (`start`) over a live one would drop it
    /// too, so a column terminal never gets a second process.
    pub fn exited(&self, pid: u32) -> bool {
        {
            let mut pty = lock(&self.pty);
            if pty.as_ref().map(|p| p.pid) != Some(pid) {
                return false;
            }
            *pty = None;
        }
        // A closed row stays for days: its last bytes go now (review of #87). The screen's lock
        // after the PTY's is let go, as everywhere the screen's is taken first.
        lock(&self.screen).recent.clear();
        true
    }

    /// The last title the program wrote.
    pub fn title(&self) -> Option<String> {
        lock(&self.screen).parser.callbacks().last.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_keeps_the_last_title() {
        let s = Session::new("k".into(), Kind::Session);
        assert_eq!(s.title(), None);
        s.output("\x1b]0;\u{2733} argos-titulo-teste\x07ola".as_bytes());
        s.output(b"\x1b]2;\xe2\x97\x90 forja-x\x07");
        assert_eq!(s.title().as_deref(), Some("\u{25d0} forja-x"));
        assert!(lock(&s.screen).parser.screen().contents().contains("ola"));
    }

    /// What a hung-up full-screen program leaves on: it never gets to say goodbye.
    const HUNG_UP: &[u8] = b"\x1b[?1049h\x1b[?1000h\x1b[?1006h";

    fn run_next_process(s: &Arc<Session>) {
        let argv = ["/usr/bin/true".to_string()];
        s.start(&argv, "/", &BTreeMap::new(), |_| {}).unwrap();
    }

    #[test]
    fn a_session_whose_program_ended_keeps_none_of_its_bytes() {
        // Review of #87: a closed row stays in the sessions for 7 days, and its last bytes with it.
        let s = Session::new("k".into(), Kind::Session);
        let argv = ["/bin/sleep".to_string(), "30".to_string()];
        let pid = s.start(&argv, "/", &BTreeMap::new(), |_| {}).unwrap();
        s.output(b"bytes-crus");
        assert!(!s.recent().1.is_empty());
        assert!(s.exited(pid));
        assert!(s.recent().1.is_empty());
        // SAFETY: a plain signal to the sleep this test started.
        unsafe { libc::kill(pid as i32, libc::SIGKILL) };
    }

    #[test]
    fn a_new_process_does_not_inherit_the_alternate_screen() {
        let s = Session::new("k".into(), Kind::Session);
        s.output(HUNG_UP);
        run_next_process(&s);
        let held = lock(&s.screen);
        assert!(!held.parser.screen().alternate_screen());
        assert_eq!(
            held.parser.screen().mouse_protocol_mode(),
            vt100::MouseProtocolMode::None
        );
    }

    #[test]
    fn the_output_of_a_new_process_goes_into_the_history() {
        let s = Session::new("k".into(), Kind::Session);
        s.output(HUNG_UP);
        run_next_process(&s);
        let lines: String = (1..=30).map(|n| format!("l{n:02}\r\n")).collect();
        s.output(lines.as_bytes());
        assert!(lock(&s.screen).parser.screen().scrollback_len() > 0);
    }

    #[test]
    fn the_window_leaves_the_alternate_screen_with_the_session() {
        let s = Session::new("k".into(), Kind::Session);
        s.output(HUNG_UP);
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let client = Arc::new(Client::new(tx));
        assert!(s.attach(&client, 100, 40));
        let _ = sent_screen(&mut rx);
        run_next_process(&s);
        let line = rx.try_recv().expect("the window was told");
        let Ok(Message::Output { data, .. }) = serde_json::from_str(&line) else {
            panic!("not output: {line}");
        };
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data)
            .unwrap();
        assert!(bytes.windows(8).any(|w| w == b"\x1b[?1049l"));
    }

    #[test]
    fn a_process_that_left_by_itself_keeps_the_cursor_where_it_was() {
        let s = Session::new("k".into(), Kind::Session);
        s.output(b"ola\r\nmundo");
        let before = lock(&s.screen).parser.screen().cursor_position();
        run_next_process(&s);
        assert_eq!(lock(&s.screen).parser.screen().cursor_position(), before);
    }

    #[test]
    fn sizes_are_kept_sane() {
        let (rows, cols) = clamp(0, 0);
        assert_eq!((rows.get(), cols.get()), (1, 1));
        let (rows, cols) = clamp(u16::MAX, u16::MAX);
        assert_eq!((rows.get(), cols.get()), (MAX_ROWS, MAX_COLS));
    }

    /// The bytes of the screen a window was sent.
    fn sent_screen(rx: &mut tokio::sync::mpsc::Receiver<Arc<str>>) -> Vec<u8> {
        let line = rx.try_recv().expect("the screen was queued");
        let Ok(Message::Screen { key, data }) = serde_json::from_str(&line) else {
            panic!("not a screen: {line}");
        };
        assert_eq!(key, "k");
        base64::engine::general_purpose::STANDARD
            .decode(data)
            .unwrap()
    }

    /// A window's terminal of `rows × cols`, fresh, after it wrote `bytes`.
    fn window(bytes: &[u8], rows: u16, cols: u16) -> vt100::Parser {
        let (rows, cols) = clamp(cols, rows);
        let mut term = vt100::Parser::new(rows, cols, 10_000);
        term.process(bytes);
        term
    }

    /// Every line a terminal holds, its history first, without the blank ones.
    fn every_line(term: &vt100::Parser) -> Vec<String> {
        let mut text = String::new();
        let mut state = vt100::capture::BasicFormattedCaptureState::default();
        term.screen()
            .write_contents_formatted_basic(
                &mut text,
                vt100::capture::BasicFormattedCaptureRange::Full(&mut state),
            )
            .unwrap();
        let plain: String = vt100::capture::basic_formatted_to_plain(&text).collect();
        plain
            .lines()
            .map(str::trim_end)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect()
    }

    #[test]
    fn attach_sends_the_screen_at_the_new_size() {
        let s = Session::new("k".into(), Kind::Session);
        let lines: String = (1..=30).map(|n| format!("l{n:02}-fim\r\n")).collect();
        s.output(lines.as_bytes());
        // 24 rows: the first lines went up into the scrollback.
        assert!(
            !lock(&s.screen)
                .parser
                .screen()
                .contents()
                .contains("l01-fim")
        );
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let client = Arc::new(Client::new(tx));
        assert!(s.attach(&client, 100, 40));
        // 40 rows bring them back down, so the screen sent was taken after the resize: a window
        // of 40 rows shows them.
        let term = window(&sent_screen(&mut rx), 40, 100);
        let shown = term.screen().contents();
        assert!(shown.contains("l01-fim"), "{shown}");
        assert_eq!(lock(&s.screen).subscribers.len(), 1);
        // A second attach of the same window sends the screen again and subscribes it once.
        assert!(s.attach(&client, 100, 40));
        assert_eq!(lock(&s.screen).subscribers.len(), 1);
    }

    #[test]
    fn attach_with_no_size_reads_without_resizing() {
        let s = Session::new("k".into(), Kind::Session);
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let open_window = Arc::new(Client::new(tx));
        assert!(s.attach(&open_window, 120, 40));
        sent_screen(&mut rx);
        s.output(b"linha-da-janela\r\n");
        // A second client that only reads (a script on the socket) says no size: the session
        // keeps the open window's, so that window never draws over itself.
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let reader = Arc::new(Client::new(tx));
        assert!(s.attach(&reader, 0, 0));
        assert_eq!(clamp(120, 40), lock(&s.screen).parser.screen().size());
        let term = window(&sent_screen(&mut rx), 40, 120);
        assert_eq!(
            term.screen().contents(),
            lock(&s.screen).parser.screen().contents()
        );
        assert_eq!(lock(&s.screen).subscribers.len(), 2);
        // A resize with a zero in it changes nothing either.
        s.resize(0, 7);
        s.resize(90, 0);
        assert_eq!(clamp(120, 40), lock(&s.screen).parser.screen().size());
    }

    #[test]
    fn a_session_keeps_two_hundred_lines_and_the_shell_two_thousand() {
        let feed = |s: &Session| {
            for n in 0..3000 {
                s.output(format!("linha {n}\r\n").as_bytes());
            }
        };
        let session = Session::new("k".into(), Kind::Session);
        feed(&session);
        let kept = lock(&session.screen).parser.screen().scrollback_len();
        assert_eq!(kept, 200);
        let shell = Session::new("t".into(), Kind::Terminal);
        feed(&shell);
        let kept = lock(&shell.screen).parser.screen().scrollback_len();
        assert_eq!(kept, 2000);
    }

    #[test]
    fn attach_sends_the_history_above_the_screen() {
        let s = Session::new("k".into(), Kind::Session);
        let lines: Vec<String> = (1..=100).map(|n| format!("l{n:03}-fim")).collect();
        for line in &lines {
            s.output(format!("\x1b[1m{line}\x1b[m\r\n").as_bytes());
        }
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let client = Arc::new(Client::new(tx));
        assert!(s.attach(&client, 80, 24));
        let term = window(&sent_screen(&mut rx), 24, 80);
        // The window shows the kept screen, and above it every line that went up, once and in
        // order.
        assert_eq!(
            term.screen().contents(),
            lock(&s.screen).parser.screen().contents()
        );
        assert_eq!(term.screen().scrollback_len(), 77);
        assert_eq!(every_line(&term), lines);
        // With its colors.
        let mut term = term;
        term.screen_mut().set_scrollback(77);
        assert!(term.screen().cell(0, 0).unwrap().bold());
    }

    #[test]
    fn the_box_is_known_empty_only_after_enter_ctrl_c_or_erasing_it_all() {
        let typed = |keys: &[&[u8]], waiting: bool| {
            keys.iter().fold(Draft::EMPTY, |d, k| d.typed(k, waiting))
        };
        assert!(typed(&[], false).is_empty());
        assert!(!typed(&[b"r", b"a"], false).is_empty());
        assert!(!typed(&[b"rascunho", b"\x7f"], false).is_empty());
        // `ç` is one character, two bytes.
        assert!(typed(&[b"r", "ç".as_bytes(), b"\x7f", b"\x7f"], false).is_empty());
        assert!(typed(&[b"rascunho", b"\r"], false).is_empty());
        assert!(typed(&[b"ras", b"\x03"], false).is_empty());
        // Focus going and coming changes nothing.
        assert!(typed(&[b"\x1b[I", b"\x1b[O"], false).is_empty());
        assert!(!typed(&[b"r", b"\x1b[O\x1b[I"], false).is_empty());
        // `\` and Enter make a new line in the box.
        assert!(!typed(&[b"linha\\", b"\r"], false).is_empty());
        // A key whose effect cannot be told: unknown, which Backspace does not undo and Enter does.
        for key in [
            &b"\x1b[A"[..],
            b"\x1b[D",
            b"\t",
            b"\x1b",
            b"\x15",
            b"\x1b[200~texto\x1b[201~",
            b"duas\rlinhas",
        ] {
            let d = typed(&[key], false);
            assert!(!d.is_empty(), "{key:?}");
            assert!(!d.typed(b"\x7f", false).is_empty(), "{key:?}");
            assert!(d.typed(b"\r", false).is_empty(), "{key:?}");
        }
        // While a question or a permission waits on him, Enter and Ctrl+C answer it.
        let draft = typed(&[b"rascunho"], false);
        assert!(!draft.typed(b"\r", true).typed(b"\x03", true).is_empty());
        assert!(typed(&[b"\r"], true).is_empty());
    }

    /// xterm answers what Claude Code asks it when it opens (`ESC[c`, who the terminal is) through
    /// the same data as the keys: counted as typing, they made the box unknown, and a session
    /// opened or resumed could not be renamed until he sent it something (bug of 06/11).
    #[test]
    fn the_terminals_own_answers_leave_the_box_as_it_was() {
        let typed = |keys: &[&[u8]]| keys.iter().fold(Draft::EMPTY, |d, k| d.typed(k, false));
        // Every answer xterm.js 6 sends by itself: who it is, the state of a device, where the
        // cursor is, a mode, the window's size, a setting and a color.
        let answers: [&[u8]; 14] = [
            b"\x1b[?1;2c",
            b"\x1b[?6c",
            b"\x1b[>0;276;0c",
            b"\x1b[0n",
            b"\x1b[12;40R",
            b"\x1b[?12;40R",
            b"\x1b[?2026;2$y",
            b"\x1b[4;1$y",
            b"\x1b[8;30;110t",
            b"\x1b[4;600;800t",
            b"\x1b[6;22;10t",
            b"\x1bP1$r0m\x1b\\",
            b"\x1b]11;rgb:2a2a/2828/2525\x1b\\",
            b"\x1b]10;rgb:d4d4/cdcd/bebe\x07",
        ];
        for answer in answers {
            assert!(typed(&[answer]).is_empty(), "{answer:?}");
            // A draft keeps its count: two characters, the answer, two Backspaces.
            assert!(
                typed(&[b"ra", answer, b"\x7f", b"\x7f"]).is_empty(),
                "{answer:?}"
            );
            assert!(!typed(&[b"ra", answer, b"\x7f"]).is_empty(), "{answer:?}");
            // `\` before it still makes Enter a new line.
            assert!(
                !typed(&[b"linha\\", answer, b"\r"]).is_empty(),
                "{answer:?}"
            );
        }
        // An answer and a key in one write: the key counts.
        let joined = typed(&[b"\x1b[?1;2cr"]);
        assert!(!joined.is_empty());
        assert!(joined.typed(b"\x7f", false).is_empty());
        // The start of one, with no end, is a key (Option+Shift+P, Option+]): unknown.
        for key in [&b"\x1bP"[..], b"\x1b]", b"\x1b]11;rgb:2a2a"] {
            let d = typed(&[key]);
            assert!(!d.is_empty(), "{key:?}");
            assert!(!d.typed(b"\x7f", false).is_empty(), "{key:?}");
        }
    }

    /// The kind of a line a window was sent, and the bytes it carries.
    fn sent(rx: &mut tokio::sync::mpsc::Receiver<Arc<str>>) -> (String, Vec<u8>) {
        let line = rx.try_recv().expect("a line was queued");
        let message: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(message["key"], "k");
        let data = base64::engine::general_purpose::STANDARD
            .decode(message["data"].as_str().unwrap())
            .unwrap();
        (message["kind"].as_str().unwrap().to_string(), data)
    }

    #[test]
    fn a_terminal_speaks_under_the_terminals_kinds() {
        for (kind, screen, output) in [
            (Kind::Session, "screen", "output"),
            (Kind::Terminal, "terminal_screen", "terminal_output"),
        ] {
            let s = Session::new("k".into(), kind);
            s.output(b"pasta-inventada % ");
            let (tx, mut rx) = tokio::sync::mpsc::channel(8);
            let client = Arc::new(Client::new(tx));
            assert!(s.attach(&client, 100, 40));
            let (sent_kind, bytes) = sent(&mut rx);
            assert_eq!(sent_kind, screen, "{kind:?}");
            let shown = window(&bytes, 40, 100).screen().contents();
            assert!(shown.contains("pasta-inventada %"), "{kind:?}: {shown}");
            s.output(b"ls-inventado");
            let (sent_kind, bytes) = sent(&mut rx);
            assert_eq!(sent_kind, output, "{kind:?}");
            assert_eq!(bytes, b"ls-inventado", "{kind:?}");
        }
    }

    #[test]
    fn bracketed_paste_is_what_the_program_last_turned() {
        let s = Session::new("k".into(), Kind::Terminal);
        assert!(!s.bracketed());
        s.output(b"\x1b[?2004hpasta-inventada % ");
        assert!(s.bracketed());
        s.output(b"\x1b[?2004l\r\n");
        assert!(!s.bracketed());
    }

    #[test]
    fn nothing_is_placed_in_a_terminal_with_no_process() {
        let s = Session::new("k".into(), Kind::Terminal);
        s.output(b"\x1b[?2004hpasta-inventada % ");
        assert!(s.busy());
        assert_eq!(s.place("ls-inventado"), Ok(false));
        assert_eq!(s.last_input(), None);
    }

    /// Whether the kept screen comes to show `text` within 5 s.
    fn comes_to_show(s: &Session, text: &str) -> bool {
        comes_true(|| lock(&s.screen).parser.screen().contents().contains(text))
    }

    /// Whether `now` comes to be true within 5 s.
    fn comes_true(now: impl Fn() -> bool) -> bool {
        (0..100).any(|_| {
            let true_now = now();
            if !true_now {
                thread::sleep(Duration::from_millis(50));
            }
            true_now
        })
    }

    fn shows(s: &Session, text: &str) -> bool {
        lock(&s.screen).parser.screen().contents().contains(text)
    }

    /// The paste marks as the PTY echoes them to `cat` (`ECHOCTL`, on by default on both systems:
    /// Esc as `^[`).
    const ECHOED_START: &str = "^[[200~";
    const ECHOED_END: &str = "^[[201~";

    /// Whether the kept screen comes to show `text` once the echoed paste marks are taken out.
    fn comes_to_show_pasted(s: &Session, text: &str) -> bool {
        comes_true(|| {
            lock(&s.screen)
                .parser
                .screen()
                .contents()
                .replace(ECHOED_START, "")
                .replace(ECHOED_END, "")
                .contains(text)
        })
    }

    /// `cat` in a new PTY: it leads the PTY's foreground, as a shell does at its prompt, and the
    /// PTY echoes what it is given. The screen is told by hand when bracketed paste turns.
    fn cat(kind: Kind) -> Arc<Session> {
        let s = Session::new("k".into(), kind);
        s.start(&["/bin/cat".to_string()], "/", &BTreeMap::new(), |_| {})
            .unwrap();
        s
    }

    /// A rule of Claude Code's input box.
    const BOX_RULE: &str = "──────────────────────────────";

    /// Claude Code's input box holding `row` after its mark, as recorded on 18/11/2026: the
    /// suggestion faint (`ESC[2m`), the spaces between its words cursor moves.
    fn draw_box(s: &Session, row: &str) {
        s.output(
            format!("\r\n{BOX_RULE}\r\n\x1b[m❯\u{a0}{row}\x1b[m\r\n{BOX_RULE}\r\n  rodapé\r\n")
                .as_bytes(),
        );
    }

    /// His last key as long ago as the screen needs to have drawn it.
    fn settle(s: &Session) {
        lock(&s.pty).as_mut().unwrap().last_key = Some(Instant::now() - SCREEN_SETTLED);
    }

    #[test]
    fn a_box_that_shows_only_the_suggestion_takes_a_command_once_his_keys_settle() {
        let s = cat(Kind::Session);
        // An arrow: the count of his keys no longer knows what the box holds.
        s.write(b"\x1b[A".to_vec(), false, 1);
        assert!(comes_to_show(&s, "^[[A"));
        draw_box(&s, "\x1b[2mpode\x1b[Cseguir");
        // His key of a moment ago may not be drawn yet: the count still decides.
        assert!(!s.box_empty());
        assert!(!s.type_command("/rename outro"));
        settle(&s);
        assert!(s.box_empty());
        assert!(s.type_command("/rename outro"));
        assert!(comes_to_show(&s, "/rename outro"));
    }

    #[test]
    fn letters_he_is_known_to_have_typed_take_no_command_over_a_late_frame() {
        // Review of #84: the count knows his letters; a frame of Claude Code that is late (the Mac
        // in swap) still shows only the suggestion. The command would join his letters.
        let s = cat(Kind::Session);
        s.write(b"ab".to_vec(), false, 1);
        assert!(comes_to_show(&s, "ab"));
        draw_box(&s, "\x1b[2mpode\x1b[Cseguir");
        settle(&s);
        assert!(!s.box_empty());
        assert!(!s.type_command("/rename outro"));
    }

    #[test]
    fn a_frame_drawn_before_his_last_key_does_not_decide() {
        let s = cat(Kind::Session);
        s.write(b"\x1b[A".to_vec(), false, 1);
        assert!(comes_to_show(&s, "^[[A"));
        draw_box(&s, "\x1b[2mpode\x1b[Cseguir");
        settle(&s);
        // The last thing drawn came before his key: the screen may not show what the key did.
        let key = lock(&s.pty).as_ref().unwrap().last_key.unwrap();
        lock(&s.screen).last_output = Some(key - Duration::from_millis(10));
        assert!(!s.box_empty());
    }

    #[test]
    fn keys_that_went_to_a_question_leave_the_box_to_the_screen() {
        // He picks an option with a digit while a permission waits: the key goes to it, not to
        // the box, which comes back as Claude Code left it.
        let s = cat(Kind::Session);
        s.write(b"1".to_vec(), true, 1);
        assert!(comes_to_show(&s, "1"));
        draw_box(&s, "\x1b[2mpode\x1b[Cseguir");
        settle(&s);
        assert!(s.box_empty());
    }

    #[test]
    fn a_box_that_shows_his_text_takes_no_command() {
        let s = cat(Kind::Session);
        s.write(b"\x1b[A".to_vec(), false, 1);
        assert!(comes_to_show(&s, "^[[A"));
        draw_box(&s, "rascunho\x1b[2m\x1b[Ce\x1b[Cmais");
        settle(&s);
        assert!(!s.box_empty());
        assert!(!s.type_command("/exit"));
        // No box at the end of the screen (a question drawn in its place): the count decides.
        s.output(b"\x1b[2J\x1b[H Do you want to proceed?\r\n \xe2\x9d\xaf 1. Yes\r\n");
        assert!(!s.box_empty());
    }

    #[test]
    fn a_placement_waits_for_the_prompt_and_lands_behind_the_keys() {
        let s = cat(Kind::Terminal);
        assert!(!s.busy());
        // Without bracketed paste the shell is not reading a line that takes a paste.
        assert_eq!(s.place("recusado"), Ok(false));
        // Prompt 1.
        s.output(b"\x1b[?2004h");
        // A text the rule refuses never reaches the queue, at the prompt or not.
        assert_eq!(s.place("duas\nlinhas"), Err(terminal::MANY_LINES));
        assert_eq!(s.place("colado-"), Ok(true));
        // What reached the PTY is the text between the paste marks.
        assert!(comes_to_show(
            &s,
            &format!("{ECHOED_START}colado-{ECHOED_END}")
        ));
        // Not his typing.
        assert_eq!(s.last_input(), None);
        assert!(s.box_empty());
        // Typing with no Enter leaves the prompt as it was.
        s.write(b"tecla-".to_vec(), false, 7);
        assert_eq!(s.place("depois"), Ok(true));
        assert!(comes_to_show_pasted(&s, "colado-tecla-depois"));
        // His Enter, which the shell has not answered yet: bracketed paste is still on and the
        // foreground is still the shell's, and still nothing is placed until a new prompt.
        s.write(b"\r".to_vec(), false, 8);
        assert_eq!(s.place("cedo"), Ok(false));
        assert!(s.bracketed());
        assert!(!s.busy());
        // Prompt 2: the line taken, then the next prompt.
        s.output(b"\x1b[?2004l");
        s.output(b"\x1b[?2004h");
        assert_eq!(s.place("novo-"), Ok(true));
        s.write(b"\r".to_vec(), false, 9);
        assert_eq!(s.place("cedo"), Ok(false));
        // Prompt 3, read in one piece with the end of the line before it.
        s.output(b"\x1b[?2004l\r\n\x1b[?2004h");
        assert_eq!(s.place("outro"), Ok(true));
        assert!(comes_to_show(&s, "outro"));
        assert!(!shows(&s, "recusado"));
        assert!(!shows(&s, "cedo"));
        assert!(!shows(&s, "duas"));
        assert_eq!(s.last_input(), Some(9));
        s.kill();
    }

    #[test]
    fn a_placement_that_waits_past_its_deadline_is_refused_and_never_lands() {
        let s = cat(Kind::Terminal);
        s.output(b"\x1b[?2004h");
        // The write thread held up longer than a placement may wait, as behind keys that a
        // program which does not read keeps in the PTY's input.
        let held = PLACE_ANSWER + Duration::from_secs(1);
        let queued = lock(&s.pty)
            .as_ref()
            .is_some_and(|p| p.input.send(Typed::Pause(held)).is_ok());
        assert!(queued);
        let asked = Instant::now();
        assert_eq!(s.place("tardio"), Ok(false));
        // It stopped waiting past its deadline, and before the write thread came to it.
        let waited = asked.elapsed();
        assert!(waited >= PLACE_WITHIN && waited < held, "{waited:?}");
        // Its turn comes after its deadline: nothing is written. What was typed after it lands.
        s.write(b"marca".to_vec(), false, 7);
        assert!(comes_to_show(&s, "marca"));
        assert!(!shows(&s, "tardio"));
        s.kill();
    }

    /// `cat` in a new PTY that ignores the hang-up, as a shell does after `trap '' HUP`: it
    /// outlives the hang-up, and the PTY echoes whatever still reaches it.
    fn cat_that_ignores_the_hang_up() -> Arc<Session> {
        let s = Session::new("k".into(), Kind::Terminal);
        let argv = ["/bin/sh", "-c", "trap '' HUP; exec /bin/cat"].map(String::from);
        s.start(&argv, "/", &BTreeMap::new(), |_| {}).unwrap();
        s
    }

    #[test]
    fn nothing_reaches_a_terminal_hung_up_with_its_row() {
        let s = cat_that_ignores_the_hang_up();
        s.output(b"\x1b[?2004h");
        // Before the hang-up, a key reaches it.
        s.write(b"antes-".to_vec(), false, 1);
        assert!(comes_to_show(&s, "antes-"));
        // The write thread held up, and behind it a key and a placement: what passed the row's
        // check just before the row left.
        let held = Duration::from_millis(1500);
        let queued = lock(&s.pty)
            .as_ref()
            .is_some_and(|p| p.input.send(Typed::Pause(held)).is_ok());
        assert!(queued);
        s.write(b"tecla-tardia".to_vec(), false, 2);
        let placing = {
            let s = Arc::clone(&s);
            thread::spawn(move || s.place("colado-tardio"))
        };
        thread::sleep(Duration::from_millis(100));
        // Its row leaves the rail: the hang-up, which this shell ignores.
        let terminals = std::collections::HashMap::from([("k".to_string(), Arc::clone(&s))]);
        crate::terminal::hang_up(&terminals, "k");
        // A size that passed the row's check too.
        let size = lock(&s.screen).parser.screen().size();
        s.resize(50, 10);
        assert_eq!(lock(&s.screen).parser.screen().size(), size);
        // The placement is refused when its turn comes, and nothing of the two reached the shell.
        assert_eq!(placing.join().unwrap(), Ok(false));
        thread::sleep(Duration::from_millis(300));
        assert!(!shows(&s, "tecla-tardia"));
        assert!(!shows(&s, "colado-tardio"));
        assert!(s.is_open(), "the shell that ignores the hang-up is gone");
        if let Some(pid) = s.pid() {
            // SAFETY: this test's own `cat`, which ignores the hang-up; nothing else ends it.
            unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
        }
    }

    #[test]
    fn nothing_is_placed_while_a_command_leads_the_terminal() {
        let s = Session::new("k".into(), Kind::Terminal);
        // `-m` gives `sleep` a process group of its own in the foreground, as an interactive
        // shell does for a command of his; `; :` keeps the shell from becoming `sleep`. `dash` by
        // name: the `sh` of macOS is a bash that, not interactive, keeps `sleep` in its own group.
        let argv = ["/bin/dash", "-m", "-c", "/bin/sleep 5; :"].map(String::from);
        s.start(&argv, "/", &BTreeMap::new(), |_| {}).unwrap();
        assert!(comes_true(|| s.busy()), "sleep never led the terminal");
        s.output(b"\x1b[?2004h");
        assert_eq!(s.place("durante"), Ok(false));
        s.write(b"marca".to_vec(), false, 7);
        assert!(comes_to_show(&s, "marca"));
        assert!(!shows(&s, "durante"));
        s.kill();
    }

    #[test]
    fn a_new_process_is_not_at_the_prompt_of_the_one_before() {
        // A shell killed at its prompt never turns bracketed paste off.
        let s = Session::new("k".into(), Kind::Terminal);
        run_next_process(&s);
        s.output(b"\x1b[?2004hpasta-inventada % ");
        run_next_process(&s);
        assert!(!s.bracketed());
    }

    #[test]
    fn nothing_is_placed_into_a_session_of_the_rail() {
        let s = cat(Kind::Session);
        s.output(b"\x1b[?2004h");
        assert_eq!(s.place("desviado"), Ok(false));
        s.write(b"marca".to_vec(), false, 7);
        assert!(comes_to_show(&s, "marca"));
        assert!(!shows(&s, "desviado"));
        s.kill();
    }

    /// The screen a window gets back when it attaches again, from the recorded Claude Code of
    /// `record_claude.rs`: the window's piece tests read it beside the live bytes (spec 2026-11-04,
    /// "Guarda"). Ignored: `make record-claude` runs it after the recording.
    #[test]
    #[ignore = "writes a fixture; `make record-claude`"]
    fn write_pieces_replay() {
        write_replays(&["pieces", "pieces-leitura"]);
    }

    /// The same for the recording of a callout inside a list item (`record_claude_list_callout`),
    /// apart, so the replays above are not written again.
    #[test]
    #[ignore = "writes a fixture; `make record-claude`"]
    fn write_list_callout_replay() {
        write_replays(&["list-callout"]);
    }

    /// The recorded Claude Code asking a permission, then drawing on after the Enter that grants
    /// it, or after the Esc that refuses it (`record_claude_permission`): at work with its input
    /// box only once it is granted (defect of 16/11).
    #[test]
    fn claude_code_works_with_its_input_box_only_once_a_permission_is_granted() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/claude");
        let drawn = |names: &[&str]| {
            let s = Session::new("k".into(), Kind::Session);
            s.resize(110, 30);
            for name in names {
                s.output(&std::fs::read(dir.join(name)).unwrap());
            }
            s.rows()
        };
        let asked = drawn(&["permission-asked.live.bin"]);
        assert!(!argos_core::input_box::working(&asked), "{asked:#?}");
        let granted = drawn(&["permission-asked.live.bin", "permission-granted.live.bin"]);
        assert!(argos_core::input_box::working(&granted), "{granted:#?}");
        let refused = drawn(&["permission-refused.live.bin"]);
        assert!(!argos_core::input_box::working(&refused), "{refused:#?}");
    }

    /// For each name, `<name>.replay.bin` from `<name>.live.bin`.
    fn write_replays(names: &[&str]) {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/claude");
        for name in names {
            let live = std::fs::read(dir.join(format!("{name}.live.bin")))
                .expect("record it first: make record-claude");
            let (rows, cols) = clamp(110, 30);
            let mut parser = vt100::Parser::new_with_callbacks(
                rows,
                cols,
                argos_core::history::SESSION_LINES,
                Title::default(),
            );
            parser.process(&live);
            std::fs::write(
                dir.join(format!("{name}.replay.bin")),
                redraw(parser.screen()),
            )
            .unwrap();
        }
    }
}
