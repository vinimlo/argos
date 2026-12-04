//! The window's side of the socket: a client that matches each reply to its request, and the
//! supervisor that keeps one connected, saying hello on every connection and trying again every
//! second after it ends.

use argosd::transport::ClientStream as UnixStream;
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::net::Shutdown;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::thread;
use std::time::Duration;

use argos_core::proto::{self, ClientLine, Message, PROTOCOL_VERSION, Request};
use serde_json::{Value, json};

/// How long a request waits for its reply.
pub const REPLY_WITHIN: Duration = Duration::from_secs(10);
/// How long the supervisor waits between two tries.
pub const RETRY_EVERY: Duration = Duration::from_secs(1);
/// Messages the window holds between the socket and the page. Past that it stops reading the
/// socket, so a window that falls behind fills argosd's queue for it and is let go (it reconnects
/// and every terminal attaches again), instead of piling the flood up here.
pub const EVENTS_QUEUE: usize = 1024;
/// The LaunchAgent the supervisor starts when nothing answers on the socket.
pub const LAUNCH_AGENT: &str = "com.melo.argosd";

pub const NO_ANSWER: &str = "O processo de fundo não respondeu.";
pub const CLOSED: &str = "O processo de fundo fechou a conexão.";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The socket is the background process's own only when this account owns it and its folder, and
/// nobody else can enter the folder (argosd makes it `0700`). An `ARGOS_HOME` in a shared place
/// (`/tmp`) must never hand the window, and the keys typed in it, to another account's process.
#[cfg(windows)]
pub fn trusted(_sock: &Path) -> io::Result<()> {
    // A pipe has no folder: argosd creates it as the first of its name, with an ACL of the user's
    // alone, and `argosd::transport::connect` keeps it only when its server runs as this account.
    Ok(())
}

#[cfg(unix)]
pub fn trusted(sock: &Path) -> io::Result<()> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let uid = unsafe { libc::geteuid() };
    let refuse = |what: &Path| {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "A pasta do processo de fundo não é só sua: {}",
                what.display()
            ),
        )
    };
    let folder = sock.parent().ok_or_else(|| refuse(sock))?;
    let meta = std::fs::metadata(folder)?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Err(refuse(folder));
    }
    let meta = std::fs::symlink_metadata(sock)?;
    if !meta.file_type().is_socket() || meta.uid() != uid {
        return Err(refuse(sock));
    }
    Ok(())
}

/// The requests waiting for their replies. Closed once the connection ends: nothing waits again.
#[derive(Default)]
struct Pending {
    closed: bool,
    waiting: HashMap<u64, mpsc::Sender<Message>>,
}

/// One connection to the background process.
pub struct Client {
    writer: Mutex<UnixStream>,
    next_id: AtomicU64,
    pending: Arc<Mutex<Pending>>,
    /// The nonce the reply to this connection's `hello` gave, which every column terminal request
    /// carries (`sealed`). None from an argosd that gives none (one from before the column
    /// terminal, or a connection it does not read as the window): the requests then go with an
    /// empty one, and the page shows argosd's refusal. Never handed on: no reply `request`
    /// returns, no event and no error carries it, and nothing logs it.
    nonce: Mutex<Option<String>>,
}

impl Client {
    /// Connects, and hands back what the background process sends that is not a reply
    /// (`Sessions`, `Screen`, `Output`, and a row shell's `TerminalScreen` and `TerminalOutput`),
    /// in order; the receiver ends with the connection.
    pub fn connect(sock: &Path) -> io::Result<(Client, mpsc::Receiver<Message>)> {
        trusted(sock)?;
        let stream = argosd::transport::connect(sock)?;
        // On Windows a pipe's name can be taken by any program of his: the window talks only to the
        // argosd the installer put beside it.
        #[cfg(windows)]
        if let Some(argosd) = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("argosd.exe")))
            && !stream.served_by(&argosd)
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "O processo de fundo não é o do Argos.",
            ));
        }
        stream.set_write_timeout(Some(REPLY_WITHIN))?;
        let reader = stream.try_clone()?;
        let pending = Arc::new(Mutex::new(Pending::default()));
        let (events, rx) = mpsc::sync_channel(EVENTS_QUEUE);
        let shared = Arc::clone(&pending);
        thread::Builder::new()
            .name("argos-socket".into())
            .spawn(move || read_loop(reader, &shared, &events))?;
        let client = Client {
            writer: Mutex::new(stream),
            next_id: AtomicU64::new(1),
            pending,
            nonce: Mutex::new(None),
        };
        Ok((client, rx))
    }

    /// Sends a request and waits for its reply (matched by id), up to `REPLY_WITHIN`. The reply
    /// comes back with no nonce in it: a `hello`'s is kept here.
    pub fn request(&self, request: Request) -> Result<Message, String> {
        let hello = matches!(request, Request::Hello { .. });
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        {
            let mut pending = lock(&self.pending);
            if pending.closed {
                return Err(CLOSED.into());
            }
            pending.waiting.insert(id, tx);
        }
        if self.write(id, request).is_err() {
            lock(&self.pending).waiting.remove(&id);
            return Err(CLOSED.into());
        }
        match rx.recv_timeout(REPLY_WITHIN) {
            Ok(reply) => Ok(self.kept(hello, reply)),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                lock(&self.pending).waiting.remove(&id);
                Err(NO_ANSWER.into())
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(CLOSED.into()),
        }
    }

    /// Sends a request that gets no reply (`Input`, `Resize`), without waiting.
    pub fn send(&self, request: Request) -> io::Result<()> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.write(id, request)
    }

    /// Ends the connection; the receiver of `connect` ends with it.
    pub fn close(&self) {
        let _ = lock(&self.writer).shutdown(Shutdown::Both);
    }

    /// The reply with its nonce taken out. A `hello`'s that gives one is kept, for the column
    /// terminal's requests; a reply without one leaves the kept one as it is (a page's `hello` of
    /// another version is refused with none, and the window's connection keeps its nonce).
    fn kept(&self, hello: bool, mut reply: Message) -> Message {
        if let Message::Reply { nonce, .. } = &mut reply {
            let given = nonce.take();
            if hello && given.is_some() {
                *lock(&self.nonce) = given;
            }
        }
        reply
    }

    /// A column terminal request with this connection's nonce in place of whatever came with it
    /// (the page never holds one); an empty one with none kept, which argosd refuses. Any other
    /// request goes as it came. Every variant is named, with no catch-all: a new request does not
    /// compile until someone decides whether it carries the nonce.
    fn sealed(&self, mut request: Request) -> Request {
        match &mut request {
            Request::TerminalOpen { nonce, .. }
            | Request::TerminalInput { nonce, .. }
            | Request::TerminalResize { nonce, .. }
            | Request::TerminalPlace { nonce, .. }
            | Request::PendingSeen { nonce, .. }
            | Request::PendingRemove { nonce, .. }
            | Request::PendingRestore { nonce, .. }
            | Request::PendingSeparate { nonce, .. }
            | Request::PendingClear { nonce, .. }
            | Request::CompanyAssign { nonce, .. }
            | Request::CompanyPower { nonce, .. }
            | Request::ConfirmListen { nonce }
            | Request::ConfirmAnswer { nonce, .. }
            | Request::RemoteKeyRemove { nonce, .. }
            | Request::ProfileCreate { nonce, .. }
            | Request::GroupCreate { nonce, .. }
            | Request::GroupEdit { nonce, .. }
            | Request::GroupRemove { nonce, .. }
            | Request::Asks { nonce, .. }
            | Request::Today { nonce, .. }
            | Request::TodaySeen { nonce, .. }
            | Request::TodayKeep { nonce, .. }
            | Request::Pages { nonce, .. }
            | Request::Pause { nonce }
            | Request::PauseResume { nonce }
            | Request::PauseResumeOne { nonce, .. }
            | Request::Create { nonce, .. } => {
                *nonce = lock(&self.nonce).clone().unwrap_or_default();
            }
            Request::Hello { .. }
            | Request::Attach { .. }
            | Request::Input { .. }
            | Request::Resize { .. }
            | Request::Resume { .. }
            | Request::ResumeAll { .. }
            | Request::Wake { .. }
            | Request::Unqueue { .. }
            | Request::Send { .. }
            | Request::ResumeProfile { .. }
            | Request::Rename { .. }
            | Request::End { .. }
            | Request::Dismiss { .. }
            | Request::OpenCentral { .. }
            | Request::Reorder { .. }
            | Request::Show { .. }
            | Request::Command { .. }
            | Request::PendingList { .. }
            | Request::PendingCheck { .. }
            | Request::PendingProve { .. }
            | Request::Turn { .. }
            | Request::TurnPart { .. }
            | Request::Ask { .. }
            | Request::Turns { .. }
            | Request::Raw { .. }
            | Request::Fronts {}
            | Request::Drain {}
            | Request::BoardSet { .. }
            | Request::Board { .. }
            | Request::Company { .. }
            | Request::CompanyHang { .. }
            | Request::CompanyAsk { .. }
            | Request::RemoteKeyChallenge {}
            | Request::RemoteKeyOffer { .. }
            | Request::RemoteKeys {}
            | Request::CompanyAskRemote { .. }
            | Request::ConfirmAnswerRemote { .. }
            | Request::Talk { .. }
            | Request::Vaga { .. }
            | Request::VagaStarted { .. }
            | Request::VagaDone { .. }
            | Request::Queue {} => {}
        }
        request
    }

    /// A write that fails (timed out, or the other side stopped reading) may leave part of a line
    /// on the socket, and the lines after it could no longer be told apart: it ends the
    /// connection, and the supervisor connects anew.
    fn write(&self, id: u64, request: Request) -> io::Result<()> {
        let request = self.sealed(request);
        let line = proto::encode(&ClientLine { id, request });
        let mut writer = lock(&self.writer);
        let written = writer.write_all(line.as_bytes());
        if written.is_err() {
            let _ = writer.shutdown(Shutdown::Both);
        }
        written
    }
}

/// Each line from the background process: a reply to whoever waits for it, anything else to
/// the receiver, waiting while it holds `EVENTS_QUEUE`. At the end of the connection every waiting
/// request fails at once.
fn read_loop(stream: UnixStream, pending: &Mutex<Pending>, events: &mpsc::SyncSender<Message>) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        // A message this window does not know (a newer background process) is skipped.
        let Ok(message) = serde_json::from_str::<Message>(&line) else {
            continue;
        };
        if let Message::Reply { id, .. } = &message {
            if let Some(waiting) = lock(pending).waiting.remove(id) {
                let _ = waiting.send(message);
            }
            continue;
        }
        let _ = events.send(message);
    }
    let mut pending = lock(pending);
    pending.closed = true;
    pending.waiting.clear();
}

struct Shared {
    current: Mutex<Option<Arc<Client>>>,
    stopped: AtomicBool,
}

/// Keeps the window connected to the background process. Dropping it stops it.
pub struct Supervisor {
    shared: Arc<Shared>,
}

impl Supervisor {
    /// The client of the connection in place; `None` between two connections.
    pub fn client(&self) -> Option<Arc<Client>> {
        lock(&self.shared.current).clone()
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::SeqCst);
        if let Some(client) = lock(&self.shared.current).take() {
            client.close();
        }
    }
}

/// Connects to `sock` (the first time nothing answers, it asks launchd to start argosd, once),
/// says `Hello`, emits `{"kind":"connected"}` and then every message as JSON; when the
/// connection ends, `{"kind":"disconnected"}`, and it tries again every second.
pub fn supervise(sock: PathBuf, emit: impl Fn(Value) + Send + 'static) -> Supervisor {
    supervise_with(sock, emit, kickstart)
}

/// `supervise`, with what to do the first time nothing answers on the socket. While it stays
/// away, the window is told once (`disconnected`, with the refusal as `error` when a background
/// process of another version said no to the hello), not at every try.
pub fn supervise_with(
    sock: PathBuf,
    emit: impl Fn(Value) + Send + 'static,
    on_first_failure: impl FnOnce() + Send + 'static,
) -> Supervisor {
    let shared = Arc::new(Shared {
        current: Mutex::new(None),
        stopped: AtomicBool::new(false),
    });
    let mine = Arc::clone(&shared);
    thread::Builder::new()
        .name("argos-supervisor".into())
        .spawn(move || run(&sock, &emit, on_first_failure, &mine))
        .expect("a thread for the supervisor");
    Supervisor { shared }
}

/// What the window was last told about the link, so that an away background process is said once
/// and not at every try.
#[derive(Default)]
struct Told {
    /// `Some(why)` once the window heard `disconnected` (with `why` as its `error`); `None` after
    /// `connected`.
    away: Option<Option<String>>,
}

impl Told {
    fn connected(&mut self, emit: &dyn Fn(Value)) {
        emit(json!({"kind": "connected"}));
        self.away = None;
    }

    fn away(&mut self, emit: &dyn Fn(Value), why: Option<String>) {
        if self.away.as_ref() == Some(&why) {
            return;
        }
        emit(match &why {
            None => json!({"kind": "disconnected"}),
            Some(error) => json!({"kind": "disconnected", "error": error}),
        });
        self.away = Some(why);
    }
}

fn run(sock: &Path, emit: &dyn Fn(Value), on_first_failure: impl FnOnce(), shared: &Shared) {
    let mut on_first_failure = Some(on_first_failure);
    let mut told = Told::default();
    while !shared.stopped.load(Ordering::SeqCst) {
        match Client::connect(sock) {
            Err(_) => {
                if let Some(kick) = on_first_failure.take() {
                    kick();
                }
                told.away(emit, None);
            }
            Ok((client, events)) => {
                let client = Arc::new(client);
                let hello = client.request(Request::Hello {
                    version: PROTOCOL_VERSION,
                });
                match hello {
                    Ok(Message::Reply { error: None, .. }) => {
                        *lock(&shared.current) = Some(Arc::clone(&client));
                        // A drop between the hello and here found no client to close.
                        if shared.stopped.load(Ordering::SeqCst) {
                            client.close();
                            return;
                        }
                        told.connected(emit);
                        for message in events {
                            emit(serde_json::to_value(&message).expect("messages serialize"));
                        }
                        lock(&shared.current).take();
                        if shared.stopped.load(Ordering::SeqCst) {
                            return;
                        }
                        told.away(emit, None);
                    }
                    Ok(Message::Reply {
                        error: Some(refusal),
                        ..
                    }) => {
                        client.close();
                        told.away(emit, Some(refusal));
                    }
                    _ => {
                        client.close();
                        told.away(emit, None);
                    }
                }
            }
        }
        thread::sleep(RETRY_EVERY);
    }
}

/// Asks launchd to start argosd (`launchctl kickstart gui/<uid>/com.melo.argosd`); a job that
/// is running already is left as it is.
#[cfg(target_os = "macos")]
fn kickstart() {
    // SAFETY: getuid has no preconditions and cannot fail.
    let uid = unsafe { libc::getuid() };
    let _ = std::process::Command::new("/bin/launchctl")
        .args(["kickstart", &format!("gui/{uid}/{LAUNCH_AGENT}")])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// The systemd user unit argosd runs as on Linux.
#[cfg(target_os = "linux")]
pub const SYSTEMD_UNIT: &str = "argosd.service";

/// Starts argosd on Linux: by the user's systemd when its unit is there (it keeps argosd out of
/// the window's session, and `start` of a running unit changes nothing); else the argosd the
/// package puts beside this program, in a session of its own (`setsid`), so closing the window or
/// its terminal never takes the sessions with it. Its log goes to `~/.argos/argosd.log`, as the
/// LaunchAgent's does on the Mac. A second argosd refuses by itself while one answers.
#[cfg(target_os = "linux")]
fn kickstart() {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let by_systemd = Command::new("systemctl")
        .args(["--user", "start", SYSTEMD_UNIT])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    // Never an argosd from the AppImage's mount, which goes away with the window.
    if by_systemd || crate::appimage::mounted() {
        return;
    }
    let Some(argosd) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("argosd")))
        .filter(|p| p.is_file())
    else {
        return;
    };
    let log = argosd::Paths::from_env().ok().and_then(|paths| {
        let _ = std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&paths.home);
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(paths.home.join("argosd.log"))
            .ok()
    });
    let mut command = Command::new(&argosd);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log.map_or_else(Stdio::null, Stdio::from));
    // SAFETY: setsid is async-signal-safe and touches nothing of the parent.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    if let Ok(mut child) = command.spawn() {
        // Reaped here while the window lives; after, by whoever adopts it.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

/// Starts argosd on Windows, from beside the window's program, where the installer puts it:
/// detached, in its own process group and out of the window's job when the job lets it, so closing
/// the window never takes the sessions with it. A second one refuses by itself (the pipe is the
/// first of its name), so starting it again while it runs changes nothing.
#[cfg(windows)]
pub fn kickstart() {
    let Some(argosd) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("argosd.exe")))
    else {
        return;
    };
    detached(&mut std::process::Command::new(&argosd));
}

/// Starts `command` detached, with no window and nothing of its output kept, in its own process
/// group and out of the caller's job when the job lets it.
#[cfg(windows)]
pub(crate) fn detached(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let base = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW;
    // A job that does not allow breaking away refuses the flag: then without it.
    if command
        .creation_flags(base | CREATE_BREAKAWAY_FROM_JOB)
        .spawn()
        .is_err()
    {
        let _ = command.creation_flags(base).spawn();
    }
}
