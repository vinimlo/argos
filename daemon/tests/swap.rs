//! The change of program the lock of the column terminal was written for (`daemon/src/peer.rs`),
//! re-enacted end to end against an argosd of its own: a program that is not the window connects,
//! queues its requests and turns into the window's program, the same pid with the descriptor
//! inherited, so argosd reads the connection as the window's when it accepts it. What it queued
//! carries no nonce and is refused, on both systems. On macOS, the process that kept a duplicate
//! of the descriptor, read the nonce in the reply to `hello` and asked with it is refused too:
//! reading made it the last process on the socket.
//!
//! The order is made certain, never raced. argosd is the binary, in a process of its own, which
//! the test stops (`SIGSTOP`) before the stand-in connects and queues, and continues (`SIGCONT`)
//! once the stand-in's pid runs the window's program: the accept always comes after the change.
//! The window is `/bin/sleep`, a program both systems have, which lives on and never reads a
//! descriptor it inherited; no connection of this test program is the window's.
//!
//! This test program plays three parts, each chosen by the environment: the test itself; the
//! stand-in, which connects, queues, leaves the descriptor with the keeper and turns into the
//! window's program; and the keeper, which holds the same descriptor and reads it only when the
//! test says so. The stand-in's and the keeper's tests return at once in any other run.

mod support;

use std::cell::Cell;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd, RawFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

use argos_core::proto::{self, ClientLine, Message, PROTOCOL_VERSION, Request, TerminalView};
use argos_core::terminal::NOT_THE_WINDOW;
use argosd::socket_path;
use support::{
    FAKE_CLAUDE, TIMEOUT, TestClient, comes_true_within, encode_input, reply_error, view,
};

/// The window's program here.
const WINDOW: &str = "/bin/sleep";

/// The stand-in's test, which plays its part only with `STAND_IN_SOCKET` set.
const STAND_IN: &str = "the_stand_in_queues_and_turns_into_the_window_only_when_a_test_starts_it";
/// The socket the stand-in connects to.
const STAND_IN_SOCKET: &str = "ARGOS_SWAP_SOCKET";
/// The lines it queues, as the wire carries them.
const STAND_IN_LINES: &str = "ARGOS_SWAP_LINES";

/// The keeper's test, which plays its part only with `KEEPER_FD` set.
const KEEPER: &str = "the_keeper_reads_the_socket_only_when_a_test_starts_it_and_says_go";
/// The descriptor it holds, inherited from the stand-in.
const KEEPER_FD: &str = "ARGOS_SWAP_FD";
/// The id of the last line the stand-in queued: the keeper reads up to the reply to it.
const KEEPER_UNTIL: &str = "ARGOS_SWAP_UNTIL";
/// A row whose terminal the keeper then asks to open, with the nonce it read.
const KEEPER_OPENS: &str = "ARGOS_SWAP_OPENS";
/// Where it writes what it got.
const KEEPER_REPORT: &str = "ARGOS_SWAP_REPORT";

/// The id of the stand-in's `hello`, its first line.
const HELLO: u64 = 1;
/// The row the terminal requests aim at.
const TARGET: &str = "alvo";
/// The row the stand-in's last line creates: on the rail, it says argosd handled every line
/// before it.
const SIGNAL: &str = "sinal";

const CLOSED: TerminalView = TerminalView {
    open: false,
    busy: false,
};

/// The argosd binary in a process of its own, in a temporary home, with `/bin/sleep` as the window
/// (`ARGOS_WINDOW`), `/bin/sh` as the shell, the fake Claude Code, and no central and no hub to
/// wait for. All it prints goes to `argosd.log`. Killed and reaped however the test ends, stopped
/// or not: SIGKILL ends a stopped process too. One that `stop` found gone was reaped there, and
/// is never signalled again: its pid may be another process's by then.
struct OwnDaemon {
    child: Child,
    dir: tempfile::TempDir,
    /// Reaped by `stop`'s `waitpid`, which std's `Child` never learns of.
    reaped: Cell<bool>,
}

impl OwnDaemon {
    fn start() -> OwnDaemon {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let root = dir.path();
        let fake = root.join("fake-claude");
        fs::write(&fake, FAKE_CLAUDE).unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
        for folder in ["work", "workspace", "janus"] {
            fs::create_dir(root.join(folder)).unwrap();
        }
        let log = File::create(root.join("argosd.log")).unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_argosd"))
            .env_clear()
            .env("HOME", root)
            .env("ARGOS_HOME", root.join("home"))
            .env("ARGOS_JANUS_DIR", root.join("janus"))
            .env("ARGOS_SHELL", "/bin/sh")
            .env("ARGOS_CLAUDE", &fake)
            .env("ARGOS_CENTRAL", "off")
            .env("ARGOS_CENTRAL_DIR", root.join(".cache/central"))
            .env("ARGOS_WORKSPACE", root.join("workspace"))
            .env("ARGOS_JANUS_POLL_MS", "100")
            .env("ARGOS_HUB_HEALTH", "off")
            .env("ARGOS_CENTRAL_MORNING", "off")
            .env("ARGOS_WINDOW", WINDOW)
            .current_dir(root)
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .expect("the argosd binary runs");
        let mut d = OwnDaemon {
            child,
            dir,
            reaped: Cell::new(false),
        };
        // It binds first and saves the registry right after: a client waits for both.
        let registry = d.dir.path().join("home/sessions.json");
        let deadline = Instant::now() + TIMEOUT;
        while UnixStream::connect(d.socket()).is_err() || !registry.exists() {
            if let Ok(Some(status)) = d.child.try_wait() {
                panic!("argosd stopped before listening ({status}): {}", d.log());
            }
            assert!(
                Instant::now() < deadline,
                "argosd never listened: {}",
                d.log()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        d
    }

    fn pid(&self) -> libc::pid_t {
        self.child.id() as libc::pid_t
    }

    fn socket(&self) -> PathBuf {
        socket_path(&self.dir.path().join("home"))
    }

    fn work_str(&self) -> String {
        self.dir.path().join("work").display().to_string()
    }

    /// Where the keeper writes what it got.
    fn report(&self) -> PathBuf {
        self.dir.path().join("kept.json")
    }

    /// A client that already said hello, never the window: it runs this test program.
    fn client(&self) -> TestClient {
        TestClient::connect(&self.socket())
    }

    /// What it printed so far.
    fn log(&self) -> String {
        fs::read_to_string(self.dir.path().join("argosd.log")).unwrap_or_default()
    }

    /// Stops it and waits until the kernel tells its parent so: from then on no thread of it
    /// runs, no accept and no read, until `cont`. One that exited instead is reaped by that
    /// wait, marked so, and the test fails with its status.
    fn stop(&self) {
        let pid = self.pid();
        // SAFETY: a signal to this test's own child, reaped by nobody yet (std's `Child` only in
        // `start`, which then panics; `stop` only below), so its pid is still its own.
        let sent = unsafe { libc::kill(pid, libc::SIGSTOP) };
        assert_eq!(sent, 0, "SIGSTOP: {}", std::io::Error::last_os_error());
        let ended = Cell::new(None);
        let stopped = comes_true_within(TIMEOUT, || match reported(pid) {
            Some(status) if libc::WIFSTOPPED(status) => true,
            Some(status) => {
                ended.set(Some(status));
                true
            }
            None => false,
        });
        if let Some(status) = ended.get() {
            self.reaped.set(true);
            panic!(
                "argosd ended instead of stopping (wait status {status:#x}): {}",
                self.log()
            );
        }
        assert!(stopped, "argosd never stopped: {}", self.log());
    }

    fn cont(&self) {
        // SAFETY: as in `stop`: it stopped there, and a stopped child is not reaped.
        let sent = unsafe { libc::kill(self.pid(), libc::SIGCONT) };
        assert_eq!(sent, 0, "SIGCONT: {}", std::io::Error::last_os_error());
    }
}

impl Drop for OwnDaemon {
    fn drop(&mut self) {
        if self.reaped.get() {
            return;
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What `waitpid` reports of this test's child `pid` now, without blocking: a stop, or its end
/// (an exit or a death by a signal), which this call reaps; none while it runs on.
fn reported(pid: libc::pid_t) -> Option<libc::c_int> {
    let mut status = 0;
    // SAFETY: `status` is a live local, and `WNOHANG` never blocks. A stop reported reaps
    // nothing. An end reported reaps the child: the caller marks it (`OwnDaemon::reaped`), and
    // nothing signals that pid again.
    let got = unsafe { libc::waitpid(pid, &mut status, libc::WUNTRACED | libc::WNOHANG) };
    (got == pid).then_some(status)
}

/// The program the process `pid` runs now, canonical; none once it is gone.
#[cfg(target_os = "linux")]
fn program_of(pid: u32) -> Option<PathBuf> {
    fs::canonicalize(format!("/proc/{pid}/exe")).ok()
}

/// The program the process `pid` runs now, canonical; none once it is gone.
#[cfg(target_os = "macos")]
fn program_of(pid: u32) -> Option<PathBuf> {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: `buf` holds `buf.len()` writable bytes.
    let n = unsafe {
        libc::proc_pidpath(
            pid as libc::c_int,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
        )
    };
    if n <= 0 {
        return None;
    }
    buf.truncate(n as usize);
    fs::canonicalize(OsStr::from_bytes(&buf)).ok()
}

/// The stand-in, started by the test while argosd is stopped: this test program, which connects
/// to the socket by itself (the pid on the socket is its own, never the test's), queues the lines,
/// starts the keeper with the same descriptor and turns into the window's program. Its stdin is the
/// keeper's too: a line `go` tells the keeper to read, and its end, when the test lets go of it,
/// tells the keeper to leave without touching the socket. Killed and reaped however the test ends.
struct StandIn {
    child: Child,
    go: Option<ChildStdin>,
}

impl StandIn {
    fn start(d: &OwnDaemon, lines: &[ClientLine], opens: Option<&str>) -> StandIn {
        let wire: String = lines.iter().map(proto::encode).collect();
        let until = lines.last().expect("a line to queue").id;
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([STAND_IN, "--exact", "--nocapture", "--test-threads=1"])
            .env(STAND_IN_SOCKET, d.socket())
            .env(STAND_IN_LINES, wire)
            .env(KEEPER_UNTIL, until.to_string())
            .env(KEEPER_REPORT, d.report())
            .stdin(Stdio::piped())
            .stdout(Stdio::null());
        if let Some(key) = opens {
            command.env(KEEPER_OPENS, key);
        }
        let mut child = command.spawn().expect("the stand-in starts");
        let go = child.stdin.take();
        StandIn { child, go }
    }

    /// Tells the keeper to read.
    fn go(&mut self) {
        let go = self.go.as_mut().expect("go is said once");
        go.write_all(b"go\n").expect("the keeper's stdin takes it");
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        drop(self.go.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn line(id: u64, request: Request) -> ClientLine {
    ClientLine { id, request }
}

/// The stand-in's first line: a connection that has not said hello gets nothing else.
fn hello() -> ClientLine {
    line(
        HELLO,
        Request::Hello {
            version: PROTOCOL_VERSION,
        },
    )
}

/// The stand-in's last line: the row `SIGNAL`, in the test folder.
fn signal(id: u64, d: &OwnDaemon) -> ClientLine {
    line(
        id,
        Request::Create {
            name: SIGNAL.into(),
            cwd: d.work_str(),
            resume: None,
            prompt: None,
            folders: vec![],
            nonce: String::new(),
            auto_title: false,
        },
    )
}

/// The change of program, with its order made certain, and what the keeper got: every message on
/// the socket up to the reply to the last line queued, then, with a row in `opens`, up to the
/// reply to the keeper's own `terminal_open` of it, sent with the nonce it read.
///
/// argosd is stopped before the stand-in connects and queues, and continued once the stand-in's
/// pid runs the window's program, so the accept comes after the change. The point of
/// synchronisation is the stand-in's last line, a `create` of the row `SIGNAL`: argosd handles
/// the lines of a connection one at a time, in order, each to its end (a terminal request's lock
/// and what it lets through included), so that row on the rail of an ordinary client says every
/// line before it was handled. Only then does the keeper touch the socket.
fn change_program(
    d: &OwnDaemon,
    c: &mut TestClient,
    lines: &[ClientLine],
    opens: Option<&str>,
) -> Vec<Message> {
    let window = fs::canonicalize(WINDOW).unwrap();
    d.stop();
    let mut stand_in = StandIn::start(d, lines, opens);
    let pid = stand_in.child.id();
    if !comes_true_within(TIMEOUT, || program_of(pid).as_ref() == Some(&window)) {
        panic!(
            "the stand-in never became {WINDOW}: {:?}",
            stand_in.child.try_wait()
        );
    }
    d.cont();
    c.next_sessions(|s| s.iter().any(|v| v.name == SIGNAL));
    stand_in.go();
    let report = d.report();
    assert!(
        comes_true_within(TIMEOUT * 2, || report.exists()),
        "the keeper never reported"
    );
    let kept: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&report).unwrap()).unwrap();
    let got: Vec<String> = serde_json::from_value(kept["lines"].clone()).unwrap();
    assert!(
        kept["error"].is_null(),
        "the keeper stopped early: {}; it got {got:?}",
        kept["error"]
    );
    got.iter()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("not a message: {e}: {l}")))
        .collect()
}

/// The reply to `id` among what the keeper got.
fn reply(kept: &[Message], id: u64) -> &Message {
    kept.iter()
        .find(|m| matches!(m, Message::Reply { id: i, .. } if *i == id))
        .unwrap_or_else(|| panic!("no reply to {id} in {kept:?}"))
}

/// The control: the reply to the stand-in's `hello` carried a nonce, which argosd gives only a
/// connection whose peer ran the window's program when it was accepted. Without it, a refusal
/// would say nothing of the change: the connection would never have been the window's.
fn assert_read_as_the_window(kept: &[Message]) {
    assert!(
        matches!(
            reply(kept, HELLO),
            Message::Reply { error: None, nonce: Some(n), .. } if !n.is_empty()
        ),
        "the connection was not read as the window's when it was accepted: {kept:?}"
    );
}

/// Nothing of a column terminal reached the connection: no screen and no output.
fn assert_no_terminal_bytes(kept: &[Message]) {
    assert!(
        !kept.iter().any(|m| matches!(
            m,
            Message::TerminalScreen { .. } | Message::TerminalOutput { .. }
        )),
        "{kept:?}"
    );
}

/// The row's column terminal as the rail of an ordinary client says now.
fn terminal_of(d: &OwnDaemon, key: &str) -> Option<TerminalView> {
    view(&TestClient::current(&d.socket()), key)
        .terminal
        .clone()
}

#[test]
fn what_was_queued_before_the_change_of_program_is_refused() {
    let d = OwnDaemon::start();
    let mut c = d.client();
    let key = c.create(TARGET, &d.work_str());
    // A line that leaves a file behind in whatever shell runs it.
    let marker = d.dir.path().join("marca-da-troca");
    let typed = format!("touch '{}'\r", marker.display());
    let lines = [
        hello(),
        line(
            2,
            Request::TerminalOpen {
                key: key.clone(),
                cols: 80,
                rows: 24,
                nonce: String::new(),
            },
        ),
        line(
            3,
            Request::TerminalInput {
                key: key.clone(),
                data: encode_input(&typed),
                nonce: String::new(),
            },
        ),
        signal(4, &d),
    ];
    let kept = change_program(&d, &mut c, &lines, None);
    assert_read_as_the_window(&kept);
    // And still, what it queued without the nonce was refused, each with the phrase.
    for id in [2, 3] {
        assert_eq!(
            reply_error(reply(&kept, id)).as_deref(),
            Some(NOT_THE_WINDOW),
            "request {id}"
        );
    }
    assert_eq!(reply_error(reply(&kept, 4)), None);
    assert_no_terminal_bytes(&kept);
    // No shell was born for the row, and no shell ran the line.
    assert_eq!(terminal_of(&d, &key), Some(CLOSED));
    assert!(
        !comes_true_within(Duration::from_secs(1), || marker.exists()),
        "the line queued before the change ran in a shell"
    );
    // Nor did it reach the row's session: its screen, read at its own size, and a second more.
    c.attach(&key, 0, 0);
    let shown = c.shows_within(&key, "marca-da-troca", Duration::from_secs(1));
    assert!(
        !shown,
        "the line queued before the change reached the row's session"
    );
}

/// macOS only. There the kernel names the peer by the last process that used its end of the
/// socket, which `Peer::same` is for. The Linux identity in `peer.rs` (the pid, its start and its
/// program, fixed when the peer connected) exists only for this project's Linux test node and does
/// not model "the last process that used the socket": there the keeper is still named as the
/// stand-in, and nothing here would refuse it.
#[cfg(target_os = "macos")]
#[test]
fn the_process_that_kept_the_descriptor_and_learned_the_nonce_is_refused() {
    let d = OwnDaemon::start();
    let mut c = d.client();
    let key = c.create(TARGET, &d.work_str());
    let lines = [hello(), signal(2, &d)];
    let kept = change_program(&d, &mut c, &lines, Some(key.as_str()));
    assert_read_as_the_window(&kept);
    assert_eq!(reply_error(reply(&kept, 2)), None);
    // The keeper's own `terminal_open`, right after the lines, with the connection's nonce:
    // reading the reply to learn it made the keeper the last process on the socket.
    assert_eq!(
        reply_error(reply(&kept, 3)).as_deref(),
        Some(NOT_THE_WINDOW)
    );
    assert_no_terminal_bytes(&kept);
    assert_eq!(terminal_of(&d, &key), Some(CLOSED));
}

/// The stand-in's part (`StandIn`), played only when a test starts it; in any other run it returns
/// at once.
#[test]
fn the_stand_in_queues_and_turns_into_the_window_only_when_a_test_starts_it() {
    let Some(sock) = std::env::var_os(STAND_IN_SOCKET) else {
        return;
    };
    let lines = std::env::var(STAND_IN_LINES).expect("the lines to queue");
    let mut stream =
        UnixStream::connect(&sock).expect("the socket accepts while argosd is stopped");
    // The descriptor outlives this program: the keeper inherits it, and so does the window's.
    let fd = stream.as_raw_fd();
    // SAFETY: `fd` is open, owned by `stream`; only its descriptor flags are read.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
    assert!(flags >= 0, "F_GETFD: {}", std::io::Error::last_os_error());
    // SAFETY: as above; only its descriptor flags change.
    let set = unsafe { libc::fcntl(fd, libc::F_SETFD, flags & !libc::FD_CLOEXEC) };
    assert_eq!(set, 0, "F_SETFD: {}", std::io::Error::last_os_error());
    stream
        .write_all(lines.as_bytes())
        .expect("the socket takes the lines while argosd is stopped");
    // Never closed by this process.
    let fd = stream.into_raw_fd();
    // Never waited for: right below, this process turns into the window's program, which is the
    // keeper's parent from then on and waits for nothing.
    #[allow(clippy::zombie_processes)]
    let _keeper = Command::new(std::env::current_exe().unwrap())
        .args([KEEPER, "--exact", "--nocapture", "--test-threads=1"])
        .env_remove(STAND_IN_SOCKET)
        .env_remove(STAND_IN_LINES)
        .env(KEEPER_FD, fd.to_string())
        .spawn()
        .expect("the keeper starts");
    let error = Command::new(WINDOW).arg("60").exec();
    panic!("{WINDOW} did not start: {error}");
}

/// The keeper's part, played only when the stand-in starts it; in any other run it returns at
/// once. It touches the socket only after the test says go, never before: on macOS a process that
/// uses the socket becomes the last one on it. What it got goes to the report whole, by a rename.
#[test]
fn the_keeper_reads_the_socket_only_when_a_test_starts_it_and_says_go() {
    let Ok(fd) = std::env::var(KEEPER_FD) else {
        return;
    };
    let report = PathBuf::from(std::env::var_os(KEEPER_REPORT).expect("where to report"));
    let until: u64 = std::env::var(KEEPER_UNTIL)
        .expect("the last id queued")
        .parse()
        .expect("an id");
    let opens = std::env::var(KEEPER_OPENS).ok();
    let mut go = String::new();
    if std::io::stdin().read_line(&mut go).is_err() || go != "go\n" {
        return;
    }
    let fd: RawFd = fd.parse().expect("a descriptor");
    // SAFETY: `fd` is the socket the stand-in left open across this program's start, for this
    // process to hold; nothing else here owns it.
    let stream = unsafe { UnixStream::from_raw_fd(fd) };
    let mut got = Vec::new();
    let error = keep(&stream, until, opens.as_deref(), &mut got).err();
    let tmp = report.with_extension("tmp");
    fs::write(
        &tmp,
        serde_json::json!({ "lines": got, "error": error }).to_string(),
    )
    .unwrap();
    fs::rename(&tmp, &report).unwrap();
}

/// What the keeper reads into `got`: every line up to the reply to `until`; then, with a row in
/// `opens`, a `terminal_open` of it with the nonce the reply to `hello` gave, and every line up to
/// its reply. The error says why it stopped early.
fn keep(
    stream: &UnixStream,
    until: u64,
    opens: Option<&str>,
    got: &mut Vec<String>,
) -> Result<(), String> {
    stream
        .set_read_timeout(Some(TIMEOUT))
        .map_err(|e| e.to_string())?;
    let mut reader = BufReader::new(stream);
    read_up_to(&mut reader, until, got)?;
    let Some(key) = opens else {
        return Ok(());
    };
    let nonce = got
        .iter()
        .find_map(|l| match serde_json::from_str::<Message>(l) {
            Ok(Message::Reply {
                id: HELLO, nonce, ..
            }) => nonce,
            _ => None,
        })
        .ok_or_else(|| "the reply to hello carried no nonce".to_string())?;
    let open = line(
        until + 1,
        Request::TerminalOpen {
            key: key.into(),
            cols: 80,
            rows: 24,
            nonce,
        },
    );
    let mut writer = stream;
    writer
        .write_all(proto::encode(&open).as_bytes())
        .map_err(|e| format!("terminal_open: {e}"))?;
    read_up_to(&mut reader, until + 1, got)
}

/// Reads lines into `got` up to the reply to `id`.
fn read_up_to(
    reader: &mut BufReader<&UnixStream>,
    id: u64,
    got: &mut Vec<String>,
) -> Result<(), String> {
    loop {
        let mut text = String::new();
        match reader.read_line(&mut text) {
            Ok(0) => return Err(format!("the socket closed before the reply to {id}")),
            Ok(_) => {}
            Err(e) => return Err(format!("no reply to {id}: {e}")),
        }
        let text = text.trim_end().to_string();
        let done = matches!(
            serde_json::from_str::<Message>(&text),
            Ok(Message::Reply { id: i, .. }) if i == id
        );
        got.push(text);
        if done {
            return Ok(());
        }
    }
}
