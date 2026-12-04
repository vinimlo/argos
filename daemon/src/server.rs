//! The socket: one task per window, the requests, and the list of sessions sent after every
//! change.

use crate::platform::Conn;
use std::collections::BTreeSet;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::pending_store::settled_word;
use argos_core::janus::{Activity, JanusRecord, outside_view, without_record};
use argos_core::launch::{
    Launch, PROMPT_MAX, PROMPT_TOO_LONG, RESUME_WITH_PROMPT, extra_folders, foreign_folder,
    real_folders,
};
#[cfg(unix)]
use argos_core::launch::{after_hub, claude_command_in, session_env, shell_argv};
use argos_core::pending::Pending;
use argos_core::profile::ProfileTable;
use argos_core::profile::{labels, prepared};
use argos_core::proto::{
    self, ClientLine, Message, NO_SCREEN, OutsideView, PROTOCOL_VERSION, RawEvent, Request,
    SessionView, VERSION_MISMATCH,
};
use argos_core::reading::Reading;
use argos_core::registry::{Registry, RegistryError};
use base64::Engine;
use tokio::io::AsyncWrite;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, BufWriter};
use tokio::sync::{Notify, mpsc, watch};

use crate::janus_watch;
use crate::paths::{Paths, socket_path};
use crate::peer::{Origin, Peer};
use crate::pending_store;
use crate::session::{Kind, Session, lock};
use crate::store;
use crate::terminal::{self, Credentials, Window};
use crate::transport;

/// Messages a window may have waiting; past that it is closed, never waited for.
pub const CLIENT_QUEUE: usize = 1024;
/// A request line longer than this closes the connection.
const MAX_LINE: usize = 8 << 20;
/// Lines written to a window before a flush.
const WRITE_BATCH: usize = 256;
/// How often closed sessions past the retention leave the rail.
const EXPIRE_EVERY: Duration = Duration::from_secs(3600);
/// How long a shutdown waits for the hung-up sessions to exit.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);

pub(crate) const BAD_REQUEST: &str = "O processo de fundo não entendeu o pedido.";

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// The real path of a folder that is there, with `..` and links resolved; None otherwise.
pub(crate) fn real_dir(path: &str) -> Option<String> {
    fs::canonicalize(path)
        .ok()
        .filter(|p| p.is_dir())
        .and_then(|p| p.to_str().map(str::to_string))
}

/// Makes `home` private (`0700`), refuses when another argosd answers on the socket, and binds a
/// fresh socket with `0600`.
pub fn bind(home: &Path) -> io::Result<transport::StdListener> {
    fs::create_dir_all(home)?;
    crate::platform::set_mode(home, 0o700)?;
    transport::bind(&socket_path(home))
}

/// A window connected to the socket.
pub struct Client {
    pub id: u64,
    tx: mpsc::Sender<Arc<str>>,
    greeted: AtomicBool,
    kill: Notify,
    /// The window, when the process on the other end ran the window's program when it connected
    /// (`Peer::of`), with this connection's nonce, which each of its column terminal requests
    /// carries and only the reply to its own `hello` tells: only the window speaks to a column
    /// terminal.
    pub(crate) window: Option<Window>,
    /// The process on the other end when the connection was accepted, for any client: a finished
    /// turn is taken only from a process inside its session (`pending_turn`).
    pub(crate) origin: Option<Origin>,
    /// The window said it shows his confirmations (`confirm_listen`).
    pub(crate) listens: AtomicBool,
}

impl Client {
    /// A client that is not the window.
    pub(crate) fn new(tx: mpsc::Sender<Arc<str>>) -> Client {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Client {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            tx,
            greeted: AtomicBool::new(false),
            kill: Notify::new(),
            window: None,
            origin: None,
            listens: AtomicBool::new(false),
        }
    }

    /// The client of a connection whose peer was read when it was accepted: the window's gets a
    /// nonce of its own (`Window::new`).
    pub(crate) fn of(tx: mpsc::Sender<Arc<str>>, peer: Option<Peer>) -> Client {
        Client {
            window: peer.map(Window::new),
            ..Client::new(tx)
        }
    }

    /// Queues one line without waiting. A full queue closes the window's connection; false when
    /// the window is gone either way.
    pub fn push(&self, line: Arc<str>) -> bool {
        match self.tx.try_send(line) {
            Ok(()) => true,
            Err(mpsc::error::TrySendError::Full(_)) => {
                self.kill.notify_one();
                false
            }
            Err(mpsc::error::TrySendError::Closed(_)) => false,
        }
    }

    pub(crate) fn reply(&self, id: u64, result: Result<Option<String>, String>) {
        let (error, key) = match result {
            Ok(key) => (None, key),
            Err(e) => (Some(e), None),
        };
        self.push(
            proto::encode(&Message::Reply {
                id,
                error,
                key,
                mail_left: None,
                mail_lost: None,
                older_left: None,
                older_offer: None,
                nonce: None,
            })
            .into(),
        );
    }
}

pub(crate) struct Inner {
    pub(crate) registry: Registry,
    /// Sessions with a screen in this life of the process, open or closed.
    pub(crate) sessions: HashMap<String, Arc<Session>>,
    /// The column terminal of each row whose shell is alive, by the row's key. Their processes
    /// are no session's: they never enter `children()`.
    pub(crate) terminals: HashMap<String, Arc<Session>>,
    /// Windows that said hello; each gets the sessions after every change.
    pub(crate) clients: Vec<Arc<Client>>,
    /// What each open session is doing, when known.
    pub(crate) activity: HashMap<String, (Activity, Option<String>)>,
    /// Whether each open session's newest Janus record is its start's (`opened`): its start hooks,
    /// the mnemo opening among them, may still run, so it still counts as starting (`waves`).
    pub(crate) opened: HashMap<String, bool>,
    /// When each open session entered its state, in Unix seconds, as Janus wrote it.
    pub(crate) since: HashMap<String, i64>,
    /// Whether this Mac has the Janus folder. With none, a session with no record is of unknown
    /// state at once; with it, opening only in its first `janus_opening_secs` (`no_record`).
    /// Until the first look, it has.
    pub(crate) janus: bool,
    /// The name each open session's title last showed (at birth, the name it was given): only a
    /// title that shows another name is a rename made inside the session.
    pub(crate) title_seen: HashMap<String, String>,
    /// The conversations alive outside argos (iTerm, the Claude app), by id: the newest Janus
    /// record of each.
    pub(crate) outside: HashMap<String, JanusRecord>,
    /// The perfis table the centrals were last opened for, and the profiles already tried with
    /// it: a profile whose central would not open is tried again only with a new table.
    pub(crate) central_table: Option<ProfileTable>,
    pub(crate) central_tried: BTreeSet<String>,
    /// When each session's process was started in this life (Unix seconds): a central born before
    /// the morning gives way to a new one.
    pub(crate) born: HashMap<String, i64>,
    /// The centrals told `/exit` for a new day, with when: once closed, each opens again, new.
    pub(crate) renewing: HashMap<String, i64>,
    /// The chiefs told to close, with where each is (`chiefs::Closing`).
    pub(crate) closing: HashMap<String, crate::chiefs::Closing>,
    /// The profiles whose central waits for one of argos alive outside it: it opens once that
    /// one is gone.
    pub(crate) central_waiting: BTreeSet<String>,
    /// Up to when (milliseconds) a central's line had its Claude Code alive outside argos, by
    /// key: the beats until then were that one's, the line's own.
    pub(crate) left_until: HashMap<String, i64>,
    /// The open sessions whose window is attached to a conversation it sent into Claude Code's
    /// background, as the last look at Janus found: an `/exit` there only detaches the window.
    pub(crate) forked: HashSet<String>,
    /// The conversations sent into Claude Code's background that its roster tied, as the last
    /// look at Janus found (`argos_core::background::Fork`).
    pub(crate) forks: Vec<argos_core::background::Fork>,
    /// The stops argos asked of background workers (`claude stop`), by conversation
    /// (`worker_stop::Tries`).
    pub(crate) stopping: HashMap<String, crate::worker_stop::Tries>,
    /// Argos's own requests (`pending.json`), and whether the file may be written: not when it
    /// was there and could not be read, so what it holds is never lost.
    pub(crate) pending: Pending,
    pub(crate) pending_writable: bool,
    /// The local day the fold was last pruned (`Pending::prune`).
    pub(crate) fold_pruned: Option<i64>,
    /// Each row's recent answers and effective state, from accepted turns, in memory only.
    pub(crate) answers: HashMap<String, pending_store::RowTurns>,
    /// Who owns each front (`fronts.json`), and whether the file may be written.
    pub(crate) fronts: argos_core::front::Fronts,
    pub(crate) fronts_writable: bool,
    /// The groups of the rail (`groups.json`), and whether the file may be written.
    pub(crate) groups: argos_core::groups::Groups,
    pub(crate) groups_writable: bool,
    /// The board of the fronts (`board.json`), and whether the file may be written.
    pub(crate) board: argos_core::board::Board,
    pub(crate) board_writable: bool,
    /// The last perfis company file that read well, for the posts' names (`posts_text`).
    pub(crate) company_good: Option<String>,
    /// His confirmations on screen, a session's and the phone's (`confirm_store`).
    pub(crate) confirm: crate::confirm_store::Confirms,
    /// His phone's keys, challenges and count of asks (`remote_store`).
    pub(crate) remote: crate::remote_store::Remote,
    /// The rows of a "Retomar todas" still waiting to start (`waves`).
    pub(crate) waves: crate::waves::Waves,
    /// Who waits on each ticket of the job classes of the work queue (`jobs`).
    pub(crate) jobs: crate::jobs::Jobs,
    /// Who waits on him, and the rows going to sleep (`sleep`).
    pub(crate) sleep: crate::sleep::Sleep,
    /// The messages waiting for sleeping rows (`mail_store`).
    pub(crate) mail: crate::mail_store::Mail,
    /// The Argos's watcher: its books and each row's last line (`watch_store`).
    pub(crate) watch: crate::watch_store::Watch,
    /// The talks between profiles: the book and what waits to be typed (`talk_store`).
    pub(crate) talks: crate::talk_store::Talks,
    /// What argosd found of each closed row's conversation id (`transcript`, 69838f03).
    pub(crate) conversations: HashMap<String, argos_core::conversation::Known>,
    /// Where each account takes his Pendências from, as its settings last said (`pending_source`).
    pub(crate) pending_sources: crate::pending_source::Sources,
    /// The book of his asks and what keeps it (`asks_live`).
    pub(crate) asks: crate::asks_live::Asks,
    /// The pause that holds, and its file (`pause`).
    pub(crate) pause: crate::pause::Pause,
    /// The drain before a restart, once one started (`drain`).
    pub(crate) drain: Option<crate::drain::DrainState>,
}

/// A `show` with no window to choose the session in.
pub const NO_WINDOW: &str = "Nenhuma janela do argos está aberta.";

/// A resume of a conversation that is open outside argos: a conversation lives in one place.
pub const OPEN_OUTSIDE: &str =
    "Essa conversa está aberta fora do argos; feche-a lá antes de retomar.";

pub struct Daemon {
    pub(crate) paths: Paths,
    pub(crate) me: Weak<Daemon>,
    pub(crate) inner: Mutex<Inner>,
    /// The files of the old pages (`pages_store`): its own lock, taken after `inner` and never
    /// before it, so a file's IO never holds the rail.
    pub(crate) pages: Mutex<crate::pages_store::Pages>,
}

pub async fn serve(
    paths: Paths,
    listener: transport::StdListener,
    registry: Registry,
    mail: crate::mail_store::Mail,
    mut shutdown: watch::Receiver<bool>,
) -> io::Result<()> {
    let mut listener = transport::listen(listener)?;
    let (pending, pending_writable) = pending_store::load(&paths.home, now());
    let (fronts, fronts_writable) = crate::front_store::load(&paths.home, now());
    let (groups, groups_writable) = crate::groups_store::load(&paths.home, now());
    let (board, board_writable) = crate::board_store::load(&paths.home, now());
    let sleep = crate::sleep::Sleep::load(&paths.home, now());
    let remote = crate::remote_store::Remote::load(&paths.home, now());
    let asks = crate::asks_live::Asks::load(&paths.home, now());
    let pause = crate::pause::load(&paths.home, now());
    let watch = crate::watch_store::Watch::load(&paths.home, now());
    let talks = crate::talk_store::Talks::load(&paths.home, now());
    let daemon = Arc::new_cyclic(|me| Daemon {
        paths,
        me: me.clone(),
        pages: Mutex::default(),
        inner: Mutex::new(Inner {
            registry,
            sessions: HashMap::new(),
            terminals: HashMap::new(),
            clients: Vec::new(),
            activity: HashMap::new(),
            opened: HashMap::new(),
            since: HashMap::new(),
            janus: true,
            title_seen: HashMap::new(),
            outside: HashMap::new(),
            central_table: None,
            central_tried: BTreeSet::new(),
            born: HashMap::new(),
            renewing: HashMap::new(),
            closing: HashMap::new(),
            central_waiting: BTreeSet::new(),
            left_until: HashMap::new(),
            forked: HashSet::new(),
            forks: Vec::new(),
            stopping: HashMap::new(),
            pending,
            pending_writable,
            fold_pruned: None,
            answers: HashMap::new(),
            fronts,
            fronts_writable,
            groups,
            groups_writable,
            board,
            board_writable,
            company_good: None,
            confirm: Default::default(),
            remote,
            waves: Default::default(),
            jobs: Default::default(),
            sleep,
            mail,
            watch,
            talks,
            conversations: HashMap::new(),
            pending_sources: Default::default(),
            asks,
            pause,
            drain: None,
        }),
    });
    // One look at the Janus files before anything opens: a Claude Code of the last life still
    // alive (shutting down, or moved into Claude Code's own background process) is outside.
    // The posts' names from the start: a company file broken later still keeps them.
    daemon.posts_text();
    // A pause on disk first: what it stopped is continued, and what it closed stays closed.
    daemon.pause_at_start();
    daemon.take_bare();
    let first = {
        let d = Arc::clone(&daemon);
        tokio::task::spawn_blocking(move || {
            let mut watch = janus_watch::Watch::default();
            watch.look(&d);
            watch
        })
        .await
        .unwrap_or_default()
    };
    if daemon.paths.central {
        daemon.central_at_start();
    }
    // A sector left on opens its chief again (slice 3.5, part E).
    daemon.open_powered_chiefs();
    let watch = tokio::spawn(janus_watch::run(Arc::clone(&daemon), first));
    let mut expire =
        tokio::time::interval_at(tokio::time::Instant::now() + EXPIRE_EVERY, EXPIRE_EVERY);
    // A slot whose job died comes back, and a ticket held for memory is looked at again, every
    // `argos_core::queue::REAP_EVERY_MS`.
    let mut reap = tokio::time::interval(Duration::from_millis(
        argos_core::queue::REAP_EVERY_MS as u64,
    ));
    loop {
        tokio::select! {
            accepted = transport::accept(&mut listener) => match accepted {
                Ok(stream) => {
                    tokio::spawn(connection(Arc::clone(&daemon), stream));
                }
                Err(e) => {
                    eprintln!("argosd: o socket não aceitou ({e})");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            },
            _ = expire.tick() => daemon.expire(),
            _ = reap.tick() => {
                let d = Arc::clone(&daemon);
                // It reads process starts: off the loop that accepts.
                tokio::task::spawn_blocking(move || d.reap_jobs());
            }
            () = stopped(&mut shutdown) => break,
        }
    }
    drop(listener);
    watch.abort();
    transport::unbind(&socket_path(&daemon.paths.home));
    daemon.stop_all().await;
    Ok(())
}

/// Resolves when the flag turns true; never, if nobody can turn it any more.
async fn stopped(rx: &mut watch::Receiver<bool>) {
    loop {
        if *rx.borrow_and_update() {
            return;
        }
        if rx.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

async fn connection(daemon: Arc<Daemon>, stream: transport::Stream) {
    // Who is on the other end, read once, before any byte of the connection is: what that end
    // turns into later never makes the connection the window's (`peer.rs`).
    let peer = Peer::of(&stream, &daemon.paths.window);
    let origin = Origin::of(&stream);
    // A pipe's handle, kept as a number: the two halves below own the pipe for as long as this
    // function runs, so the handle a request is checked on is always this connection's.
    #[cfg(windows)]
    let handle = std::os::windows::io::AsRawHandle::as_raw_handle(&stream) as usize;
    #[cfg(unix)]
    let (rd, wr) = stream.into_split();
    #[cfg(windows)]
    let (rd, wr) = tokio::io::split(stream);
    let (tx, rx) = mpsc::channel(CLIENT_QUEUE);
    let client = Arc::new(Client {
        origin,
        ..Client::of(tx, peer)
    });
    let reading = async {
        let mut reader = BufReader::new(rd);
        let mut line = Vec::new();
        loop {
            line.clear();
            match (&mut reader)
                .take(MAX_LINE as u64)
                .read_until(b'\n', &mut line)
                .await
            {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            if line.len() >= MAX_LINE && line.last() != Some(&b'\n') {
                return;
            }
            // The read half lives as long as this loop, so the descriptor a request is checked
            // on is always this connection's.
            #[cfg(unix)]
            let conn = {
                let stream: &tokio::net::UnixStream = reader.get_ref().as_ref();
                std::os::fd::AsFd::as_fd(stream)
            };
            // SAFETY: the pipe is owned by `rd` and `wr`, which outlive this loop.
            #[cfg(windows)]
            let conn = unsafe {
                std::os::windows::io::BorrowedHandle::borrow_raw(handle as *mut std::ffi::c_void)
            };
            daemon.handle(&client, conn, &line);
        }
    };
    tokio::select! {
        () = reading => {}
        () = write_loop(wr, rx) => {}
        () = client.kill.notified() => {}
    }
    daemon.forget(&client);
}

async fn write_loop(wr: impl AsyncWrite + Unpin, mut rx: mpsc::Receiver<Arc<str>>) {
    let mut out = BufWriter::with_capacity(64 * 1024, wr);
    while let Some(line) = rx.recv().await {
        if out.write_all(line.as_bytes()).await.is_err() {
            return;
        }
        for _ in 0..WRITE_BATCH {
            let Ok(line) = rx.try_recv() else { break };
            if out.write_all(line.as_bytes()).await.is_err() {
                return;
            }
        }
        if out.flush().await.is_err() {
            return;
        }
    }
}

/// The id of a line that did not decode, to say so to the window.
fn id_of(text: &str) -> Option<u64> {
    serde_json::from_str::<serde_json::Value>(text)
        .ok()?
        .get("id")?
        .as_u64()
}

impl Daemon {
    /// The reply to a "Retomar todas": with the count of the older rows it left out, when there
    /// is one.
    fn reply_resume_all(
        &self,
        client: &Client,
        id: u64,
        profile: Option<&str>,
        older: Option<&str>,
    ) {
        let (left, offer) = match self.resume_all(profile, older) {
            Ok(said) => said,
            Err(e) => return client.reply(id, Err(e)),
        };
        client.push(
            proto::encode(&Message::Reply {
                id,
                error: None,
                key: None,
                mail_left: None,
                mail_lost: None,
                older_left: (left > 0).then_some(left),
                older_offer: offer,
                nonce: None,
            })
            .into(),
        );
    }

    /// One request line of `client`, which came on the connection `fd` names.
    fn handle(&self, client: &Arc<Client>, fd: Conn<'_>, line: &[u8]) {
        let Ok(text) = std::str::from_utf8(line) else {
            return;
        };
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let ClientLine { id, request } = match proto::decode_client(text) {
            Ok(line) => line,
            Err(_) => {
                if let Some(id) = id_of(text) {
                    client.reply(id, Err(BAD_REQUEST.into()));
                }
                return;
            }
        };
        match request {
            Request::Hello { version } => self.hello(client, id, version),
            _ if !client.greeted.load(Ordering::Acquire) => {
                client.reply(id, Err(VERSION_MISMATCH.into()));
            }
            Request::Create {
                name,
                cwd,
                resume,
                prompt,
                folders,
                nonce,
                auto_title,
            } => {
                let asked = Credentials { fd, nonce: &nonce };
                // A new session one session asks for waits its turn in the `sessao` class; its
                // birth marks it in the book (`waves::born_now`).
                let mut queued = false;
                let result = self.may_take_name(client, asked, &name).and_then(|()| {
                    // Only the window asks for a title from the first message, and it never waits.
                    if resume.is_none()
                        && !auto_title
                        && let Some(reply) =
                            self.open_queued(client, &name, &cwd, &folders, prompt.as_deref())
                    {
                        queued = true;
                        return reply;
                    }
                    self.create(
                        &name,
                        &cwd,
                        resume.as_deref(),
                        prompt.as_deref(),
                        &folders,
                        auto_title,
                    )
                    .map(Some)
                });
                // A row a program opened with a prompt: that prompt is not his (livro).
                if let (Ok(Some(key)), Some(prompt)) = (&result, &prompt)
                    && !queued
                    && terminal::the_window(client, asked).is_err()
                {
                    self.asks_opened(key, prompt);
                }
                client.reply(id, result);
            }
            Request::Attach { key, cols, rows } => {
                let result = self.attach(client, &key, cols, rows);
                client.reply(id, result.map(|()| Some(key)));
            }
            Request::Input { key, data } => self.input(&key, &data),
            Request::Resize { key, cols, rows } => {
                if let Some(session) = self.session(&key) {
                    session.resize(cols, rows);
                }
            }
            Request::Resume { key } => {
                let result = self.resume(&key);
                client.reply(id, result.map(|()| Some(key)));
            }
            Request::ResumeAll { older } => {
                self.reply_resume_all(client, id, None, older.as_deref())
            }
            Request::Wake { key, by } => {
                client.reply(id, self.wake(client, fd, &key, &by).map(|()| None));
            }
            Request::Unqueue { key, by } => {
                client.reply(id, self.unqueue(client, fd, &key, &by).map(|()| None));
            }
            Request::Send {
                to,
                by,
                text,
                due,
                his,
            } => {
                let result = match due {
                    None => self.send(client, fd, &to, &by, &text),
                    Some(due) => self.remind(client, fd, &to, &by, &text, due, his),
                };
                client.reply(id, result.map(|()| None));
            }
            Request::ResumeProfile { profile, older } => {
                self.reply_resume_all(client, id, Some(&profile), older.as_deref());
            }
            Request::Rename { key, name } => {
                let result = self.rename(&key, &name);
                client.reply(id, result.map(|()| Some(key)));
            }
            Request::End { key, force } => {
                let result = self.end(&key, force);
                client.reply(id, result.map(|()| Some(key)));
            }
            Request::Dismiss { key, force } => match self.dismiss(&key, force) {
                Ok((n, lost)) => {
                    client.push(
                        proto::encode(&Message::Reply {
                            id,
                            key: Some(key),
                            error: None,
                            mail_left: Some(n),
                            mail_lost: (!lost.is_empty()).then_some(lost),
                            older_left: None,
                            older_offer: None,
                            nonce: None,
                        })
                        .into(),
                    );
                }
                Err(e) => client.reply(id, Err(e)),
            },
            Request::OpenCentral { profile } => {
                client.reply(id, self.open_central(profile.as_deref()).map(Some))
            }
            Request::Show { key } => client.reply(id, self.show(client, &key).map(Some)),
            Request::Reorder { key, before } => {
                let result = self.reorder(&key, before.as_deref());
                client.reply(id, result.map(|()| Some(key)));
            }
            // The column terminal's: each refuses a client that is not the window first, by what
            // the request shows (`terminal::the_window`).
            Request::TerminalOpen {
                key,
                cols,
                rows,
                nonce,
            } => {
                let asked = Credentials { fd, nonce: &nonce };
                self.terminal_open(client, asked, id, key, cols, rows);
            }
            Request::TerminalInput { key, data, nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                if let Err(e) = self.terminal_input(client, asked, &key, &data) {
                    client.reply(id, Err(e));
                }
            }
            Request::TerminalResize {
                key,
                cols,
                rows,
                nonce,
            } => {
                let asked = Credentials { fd, nonce: &nonce };
                if let Err(e) = self.terminal_resize(client, asked, &key, cols, rows) {
                    client.reply(id, Err(e));
                }
            }
            Request::TerminalPlace { key, text, nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                self.terminal_place(client, asked, id, key, text);
            }
            Request::Command { key, text } => {
                let result = self.command(&key, &text);
                client.reply(id, result.map(|()| Some(key)));
            }
            // Argos's own requests: the three that change what he sees are the window's alone,
            // with the column terminal's lock first (`terminal::the_window`).
            Request::PendingSeen { seen, nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                client.reply(id, self.pending_seen(client, asked, seen).map(|()| None));
            }
            Request::PendingRemove { item, nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                client.reply(id, self.pending_remove(client, asked, &item).map(|()| None));
            }
            Request::PendingSeparate { item, nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                client.reply(
                    id,
                    self.pending_separate(client, asked, &item).map(|()| None),
                );
            }
            Request::PendingRestore { item, nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                client.reply(
                    id,
                    self.pending_restore(client, asked, &item).map(|()| None),
                );
            }
            Request::PendingList { key } => {
                self.pending_list(client, &key);
                client.reply(id, Ok(None));
            }
            Request::PendingCheck { item, note, by } => {
                let settled = self.pending_check(&item, &note, by.as_deref());
                client.reply(id, settled.map(|s| Some(settled_word(s).to_string())));
            }
            Request::PendingProve {
                item,
                confirmed,
                contradicted,
            } => {
                client.reply(
                    id,
                    self.pending_prove(&item, &confirmed, &contradicted)
                        .map(|()| None),
                );
            }
            Request::PendingClear { items, nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                client.reply(id, self.pending_clear(client, asked, &items).map(|()| None));
            }
            Request::Turn {
                key,
                conversation,
                text,
                elsewhere,
            } => {
                let result =
                    self.pending_turn(client, fd, &key, &conversation, &text, elsewhere, false);
                if result.is_ok() {
                    self.asks_turn(&conversation, &text);
                }
                client.reply(id, result.map(|()| None));
            }
            Request::TurnPart {
                key,
                conversation,
                text,
                elsewhere,
            } => {
                let result =
                    self.pending_turn(client, fd, &key, &conversation, &text, elsewhere, true);
                client.reply(id, result.map(|()| None));
            }
            Request::Ask {
                key,
                conversation,
                text,
            } => {
                let result = self.asks_ask(client, fd, &key, &conversation, &text);
                client.reply(id, result.map(|()| None));
            }
            Request::Asks { profile, nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                let result = self.asks_volta(client, asked, profile.as_deref());
                client.reply(id, result.map(|()| None));
            }
            Request::Today { profile, nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                let result = self.today(client, asked, profile.as_deref());
                client.reply(id, result.map(|()| None));
            }
            Request::TodaySeen { profile, nonce, at } => {
                let asked = Credentials { fd, nonce: &nonce };
                let result = self.today_seen(client, asked, profile.as_deref(), at);
                client.reply(id, result.map(|()| None));
            }
            Request::TodayKeep { item, nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                client.reply(id, self.today_keep(client, asked, &item).map(|()| None));
            }
            Request::Turns { key } => {
                self.answers(client, &key);
                client.reply(id, Ok(None));
            }
            Request::Pages { key, before, nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                let result = self.pages(client, asked, &key, before);
                client.reply(id, result.map(|()| None));
            }
            Request::Raw { key } => {
                let result = self.raw(client, &key);
                client.reply(id, result.map(|()| None));
            }
            Request::Fronts {} => {
                self.fronts_list(client);
                client.reply(id, Ok(None));
            }
            Request::Vaga {
                class,
                key,
                his,
                label,
            } => self.vaga(client, id, &class, key, his, label),
            Request::VagaStarted { ticket, pid } => {
                let result = self.vaga_started(client, ticket, pid);
                client.reply(id, result.map(|()| None));
            }
            Request::VagaDone { ticket } => {
                let result = self.vaga_done(client, ticket);
                client.reply(id, result.map(|()| None));
            }
            Request::Queue {} => {
                self.queue_list(client);
                client.reply(id, Ok(None));
            }
            Request::Company { profile } => {
                let result = self.company(client, &profile);
                client.reply(id, result.map(|()| None));
            }
            Request::BoardSet { by, sector, fronts } => {
                let result = self.board_set(client, fd, &by, &sector, &fronts);
                client.reply(id, result.map(Some));
            }
            Request::Board { profile, open } => {
                let result = self.board(client, &profile, open.as_deref());
                client.reply(id, result.map(|()| None));
            }
            Request::CompanyAssign {
                key,
                post,
                nonce,
                by,
            } => {
                let asked = Credentials { fd, nonce: &nonce };
                let result = self.company_assign(client, asked, &key, post, by.as_deref());
                client.reply(id, result.map(|()| None));
            }
            Request::ProfileCreate {
                profile,
                rotulo,
                pastas,
                conta,
                nonce,
            } => {
                let asked = Credentials { fd, nonce: &nonce };
                let result =
                    self.profile_create(client, asked, &profile, rotulo, &pastas, conta.as_deref());
                client.reply(id, result.map(|()| None));
            }
            Request::GroupCreate {
                profile,
                label,
                folder,
                folders,
                nonce,
            } => {
                let asked = Credentials { fd, nonce: &nonce };
                let result = self.group_create(client, asked, &profile, &label, &folder, &folders);
                client.reply(id, result.map(|()| None));
            }
            Request::GroupEdit {
                group,
                label,
                folders,
                nonce,
            } => {
                let asked = Credentials { fd, nonce: &nonce };
                let result = self.group_edit(client, asked, &group, &label, &folders);
                client.reply(id, result.map(|()| None));
            }
            Request::GroupRemove { group, nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                client.reply(id, self.group_remove(client, asked, &group).map(|()| None));
            }
            Request::CompanyPower {
                profile,
                sector,
                on,
                nonce,
            } => {
                let asked = Credentials { fd, nonce: &nonce };
                let result = self.company_power(client, asked, &profile, &sector, on);
                client.reply(id, result.map(|()| None));
            }
            Request::ConfirmListen { nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                client.reply(id, self.confirm_listen(client, asked).map(|()| None));
            }
            Request::CompanyAsk { by, ask, reason } => {
                self.company_ask(client, fd, id, &by, ask, &reason);
            }
            Request::ConfirmAnswer { ask, yes, nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                let result = self.confirm_answer(client, asked, ask, yes);
                client.reply(id, result.map(|()| None));
            }
            Request::RemoteKeyChallenge {} => self.remote_key_challenge(client, id),
            Request::RemoteKeyOffer {
                challenge,
                credential,
                spki,
                client_data,
                label,
            } => self.remote_key_offer(
                client,
                id,
                &challenge,
                &credential,
                &spki,
                &client_data,
                &label,
            ),
            Request::RemoteKeyRemove { credential, nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                let result = self.remote_key_remove(client, asked, &credential);
                client.reply(id, result.map(|()| None));
            }
            Request::RemoteKeys {} => self.remote_keys(client, id),
            Request::CompanyAskRemote { profile, ask } => {
                self.company_ask_remote(client, id, &profile, ask);
            }
            Request::ConfirmAnswerRemote {
                ask,
                yes,
                assertion,
            } => {
                let result = self.confirm_answer_remote(ask, yes, assertion);
                client.reply(id, result.map(|()| None));
            }
            Request::CompanyHang { key, by } => {
                self.asks_opened_by(&key, &by);
                client.reply(id, self.company_hang(&key, &by).map(|()| None));
            }
            // The pause's: the window's alone, with the column terminal's lock first.
            Request::Pause { nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                client.reply(id, self.pause(client, asked).map(|_| None));
            }
            Request::PauseResume { nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                client.reply(id, self.pause_resume(client, asked).map(|_| None));
            }
            Request::PauseResumeOne { key, nonce } => {
                let asked = Credentials { fd, nonce: &nonce };
                let result = self.pause_resume_one(client, asked, &key);
                client.reply(id, result.map(|_| Some(key)));
            }
            Request::Talk { by, call } => {
                let result = self.talk(client, fd, &by, call);
                client.reply(id, result.map(Some));
            }
            // Up to a minute: on a thread of its own, so the connection's other lines go on.
            Request::Drain {} => {
                let Some(me) = self.me.upgrade() else {
                    return;
                };
                let client = Arc::clone(client);
                let origin = client.origin.as_ref().map(|o| o.pid());
                std::thread::spawn(move || {
                    let result = me.drain(origin);
                    client.reply(id, result.map(Some));
                });
            }
        }
    }

    fn hello(&self, client: &Arc<Client>, id: u64, version: u32) {
        if version != PROTOCOL_VERSION {
            client.reply(id, Err(VERSION_MISMATCH.into()));
            return;
        }
        let mut inner = lock(&self.inner);
        // The window's connection learns its nonce here, and nowhere else.
        let nonce = client.window.as_ref().map(|w| w.nonce().to_string());
        client.push(
            proto::encode(&Message::Reply {
                id,
                error: None,
                key: None,
                mail_left: None,
                mail_lost: None,
                older_left: None,
                older_offer: None,
                nonce,
            })
            .into(),
        );
        // Only the window learns the build: a packaged window compares it with its own, and
        // every other client keeps the lines it always had.
        if client.window.is_some() {
            client.push(
                proto::encode(&Message::Build {
                    build: argos_core::install::this_build(),
                })
                .into(),
            );
            // And the pause, which only the window shows and acts on.
            client.push(self.pause_line(&inner, None));
        }
        if !client.greeted.swap(true, Ordering::AcqRel) {
            inner.clients.push(Arc::clone(client));
        }
        client.push(self.sessions_line(&inner));
    }

    fn session(&self, key: &str) -> Option<Arc<Session>> {
        lock(&self.inner).sessions.get(key).cloned()
    }

    /// The folders a new session in `cwd` works in beyond its own, as its record keeps them, or the
    /// refusal. By their real path, the table's roots too: a dotted path or a link into another
    /// profile's root is read as that profile, and the record keeps where each one really is.
    pub(crate) fn checked_folders(
        &self,
        cwd: &str,
        folders: &[String],
    ) -> Result<Vec<String>, String> {
        let folders = real_folders(cwd, &extra_folders(cwd, folders)?, real_dir)?;
        let table = self.profile_table().map(|t| t.resolved(real_dir));
        let own = real_dir(cwd).unwrap_or_else(|| cwd.to_string());
        if let Some(refusal) = foreign_folder(table.as_ref(), &own, &folders) {
            return Err(refusal);
        }
        Ok(folders)
    }

    /// A new session: the name by the registry's rules, then the process, in `cwd`. Born with a
    /// first prompt (the clock's reminder), or resuming a conversation: linked at birth, and,
    /// while that conversation is open outside argos, kept closed and arriving instead of opened.
    pub(crate) fn create(
        &self,
        name: &str,
        cwd: &str,
        resume: Option<&str>,
        prompt: Option<&str>,
        folders: &[String],
        auto_title: bool,
    ) -> Result<String, String> {
        if resume.is_some() && prompt.is_some() {
            return Err(RESUME_WITH_PROMPT.into());
        }
        if prompt.is_some_and(|p| p.chars().count() > PROMPT_MAX) {
            return Err(PROMPT_TOO_LONG.into());
        }
        let folders = self.checked_folders(cwd, folders)?;
        let key = uuid::Uuid::new_v4().to_string();
        let mut inner = lock(&self.inner);
        inner
            .registry
            .add(key.clone(), name, cwd, now())
            .map_err(|e| e.message().to_string())?;
        if let Some(r) = inner.registry.records.iter_mut().find(|r| r.key == key) {
            r.folders = folders;
        }
        // A resumed conversation already has its title: only one born here waits for one.
        let auto_title = auto_title && resume.is_none();
        if auto_title {
            inner.registry.wait_for_title(&key);
        }
        let folder = Path::new(cwd);
        let started = if !(folder.is_absolute() && folder.is_dir()) {
            Err(format!("A pasta não existe: {cwd}"))
        } else if let Some(id) = resume {
            match inner.registry.link_new(&key, id) {
                Err(e) => Err(e.message().to_string()),
                Ok(()) if inner.outside.contains_key(id) => inner
                    .registry
                    .arrive(&key, id, now())
                    .map_err(|e| e.message().to_string()),
                Ok(()) => self.launch(
                    &mut inner,
                    &key,
                    &Launch::Resume {
                        claude_session_id: id,
                        name,
                        auto_title: false,
                    },
                    cwd,
                    false,
                ),
            }
        } else {
            // The conversation id is chosen here and goes to Claude Code (`--session-id`): the rail
            // has it from birth, so "retomar" never depends on the Janus to learn it.
            let id = uuid::Uuid::new_v4().to_string();
            match inner.registry.link_new(&key, &id) {
                Err(e) => Err(e.message().to_string()),
                Ok(()) => self.launch(
                    &mut inner,
                    &key,
                    &Launch::Born {
                        claude_session_id: &id,
                        name,
                        prompt,
                        auto_title,
                    },
                    cwd,
                    false,
                ),
            }
        };
        if let Err(e) = started {
            inner.registry.records.retain(|r| r.key != key);
            return Err(e);
        }
        if let Some(r) = inner.registry.get(&key) {
            eprintln!("argosd: sessão {} criada ({})", r.number, r.name);
        }
        self.changed(&mut inner);
        Ok(key)
    }

    /// Starts `launch` for the session `key` (already in the registry) in `cwd`: on the screen it
    /// has in this life, or on a new one. Its title starts from the name it is given, which is
    /// the name its title will show. On failure nothing changes.
    pub(crate) fn launch(
        &self,
        inner: &mut Inner,
        key: &str,
        launch: &Launch,
        cwd: &str,
        central: bool,
    ) -> Result<(), String> {
        let session = inner
            .sessions
            .get(key)
            .cloned()
            .unwrap_or_else(|| Session::new(key.to_string(), Kind::Session));
        // A folder that is gone since the session was born stays out of this birth, and the session
        // opens with the others: Claude Code would refuse the whole launch over it.
        let folders: Vec<String> = inner
            .registry
            .get(key)
            .map(|r| {
                r.folders
                    .iter()
                    .filter(|f| Path::new(f).is_dir())
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        self.start(&session, launch, cwd, central, &folders)?;
        inner.born.insert(key.to_string(), now());
        inner.waves.born(key);
        inner.sessions.insert(key.to_string(), session);
        inner.activity.remove(key);
        inner.opened.remove(key);
        inner.forked.remove(key);
        if let Some(r) = inner.registry.get(key) {
            inner.title_seen.insert(key.to_string(), r.name.clone());
        }
        Ok(())
    }

    /// Runs a launch in the session's PTY, by the person's login shell and with the environment
    /// built from scratch.
    fn start(
        &self,
        session: &Arc<Session>,
        launch: &Launch,
        cwd: &str,
        central: bool,
        folders: &[String],
    ) -> Result<u32, String> {
        #[cfg(windows)]
        let (argv, mut env) = {
            let _ = central;
            let mut claude = vec![self.claude_exe()?];
            claude.extend(argos_core::windows::claude_args(launch, folders)?);
            let me = std::env::current_exe()
                .map_err(|e| format!("A sessão não abriu: {e}"))?
                .display()
                .to_string();
            let plugin = self.windows_plugin();
            let env = argos_core::windows::launch_env(
                argos_core::windows::session_env(&self.paths.inherited, &session.key),
                &me,
                &claude,
                plugin.as_ref().map(|(d, m)| (d.as_str(), m.as_str())),
                cfg!(feature = "standalone"),
            );
            (argos_core::windows::launch_argv(&me), env)
        };
        #[cfg(unix)]
        let (argv, mut env) = self.unix_birth(session, launch, cwd, central, folders);
        env.extend(
            self.accounts_of(cwd)
                .vars()
                .into_iter()
                .map(|(k, v)| (k.to_string(), v)),
        );
        // A sector's chief is taught the board of the fronts (the argos-session vocabulary).
        if let Some(sector) = launch.name().and_then(|name| self.chief_sector(cwd, name)) {
            env.insert("ARGOS_CHIEF".into(), sector);
        }
        // Through the accounts proxy when this account has its queue and the proxy answers now;
        // else straight to the account (W2).
        #[cfg(windows)]
        if crate::platform::accounts_folder(&self.paths.home)
            .join("politica.json")
            .is_file()
            && crate::platform::answers_on_loopback(argos_core::windows::PROXY_PORT)
        {
            env = argos_core::windows::with_proxy(env, argos_core::windows::PROXY_PORT);
        }
        let me = self.me.clone();
        let key = session.key.clone();
        session
            .start(&argv, cwd, &env, move |pid| {
                if let Some(daemon) = me.upgrade() {
                    daemon.exited(&key, pid);
                }
            })
            .map_err(|e| format!("A sessão não abriu: {e}"))
    }

    /// Where `argos-session` installs on Windows when the account has no mark of it yet: the
    /// account a session is born with (`CLAUDE_CONFIG_DIR`, else `~/.claude`), by its real path, and
    /// the marketplace the installer put beside argosd.
    #[cfg(windows)]
    fn windows_plugin(&self) -> Option<(String, String)> {
        if !self.paths.plugin_dir.is_dir() {
            return None;
        }
        let account = self
            .paths
            .inherited
            .iter()
            .find(|(k, v)| k.eq_ignore_ascii_case("CLAUDE_CONFIG_DIR") && !v.is_empty())
            .map(|(_, v)| std::path::PathBuf::from(v))
            .unwrap_or_else(|| self.paths.user_home.join(".claude"));
        let account = fs::canonicalize(&account).unwrap_or(account);
        let marks = self.paths.home.join("plugin");
        let marker = marks.join(argos_core::profile::plugin_mark(&account.to_string_lossy()));
        if marker.exists() || fs::create_dir_all(&marks).is_err() {
            return None;
        }
        Some((
            self.paths.plugin_dir.display().to_string(),
            marker.display().to_string(),
        ))
    }

    /// `claude.exe` for a session on Windows: `ARGOS_CLAUDE`, the whole path of an `.exe`, else the
    /// first on the PATH argosd started with or in the native installer's folder
    /// (`argos_core::windows::claude_from`). Looked up at each birth: he may install it after argosd
    /// started.
    #[cfg(windows)]
    fn claude_exe(&self) -> Result<String, String> {
        let path = self
            .paths
            .inherited
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
            .map(|(_, v)| v.as_str())
            .unwrap_or("");
        // The native installer's own folder too: argosd keeps the PATH it started with, and Claude
        // Code may have been installed after it.
        let native = self.paths.user_home.join(".local").join("bin");
        let path = format!("{path};{}", native.display());
        argos_core::windows::claude_from(&self.paths.claude, &path, |p| Path::new(p).is_file())
    }

    /// The login shell's line and the environment of a session on Unix, as argosd built them before
    /// Windows.
    #[cfg(unix)]
    fn unix_birth(
        &self,
        session: &Arc<Session>,
        launch: &Launch,
        cwd: &str,
        central: bool,
        folders: &[String],
    ) -> (Vec<String>, std::collections::BTreeMap<String, String>) {
        let mut command = claude_command_in(launch, &self.paths.claude, folders);
        if central && let Some(health) = &self.paths.hub_health {
            command = after_hub(&command, health, self.paths.hub_wait_secs);
        }
        // A standalone build on Linux has no profile table: the plugin goes to the account a
        // session is born with, as on Windows (`linux_plugin`).
        #[cfg(all(target_os = "linux", feature = "standalone"))]
        let plugin = self.plugin_to_install(cwd).or_else(|| self.linux_plugin());
        #[cfg(not(all(target_os = "linux", feature = "standalone")))]
        let plugin = self.plugin_to_install(cwd);
        if let Some((marketplace, marker)) = plugin {
            command = argos_core::launch::plugin_first(
                &command,
                &self.paths.claude,
                &marketplace,
                &marker,
            );
        }
        // On Linux the shell is the account's, which may not read POSIX quotes (fish): a session
        // goes by a POSIX one (`argos_core::linux::session_shell`). The Mac's is zsh, as before.
        #[cfg(target_os = "linux")]
        let argv = shell_argv(
            argos_core::linux::session_shell(&self.paths.shell),
            &command,
        );
        #[cfg(not(target_os = "linux"))]
        let argv = shell_argv(&self.paths.shell, &command);
        #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
        let mut env = session_env(&self.paths.inherited, central, &session.key);
        // On Linux the session keeps the desktop it was started in (DISPLAY and the others).
        #[cfg(target_os = "linux")]
        argos_core::linux::with_desktop(&mut env, &self.paths.inherited);
        // On Linux the PATH also has Claude Code's native installer folder (`linux::base_path`).
        #[cfg(target_os = "linux")]
        env.insert(
            "PATH".into(),
            argos_core::linux::base_path(&self.paths.user_home),
        );
        (argv, env)
    }

    /// The process of a session exited: it closes, on disk and on every rail.
    fn exited(&self, key: &str, pid: u32) {
        let mut inner = lock(&self.inner);
        let Some(session) = inner.sessions.get(key).cloned() else {
            return;
        };
        if !session.exited(pid) {
            return;
        }
        // A row the pause told `/exit` is closed and paused, a row told `/exit` to sleep is
        // asleep, and a row the drain hung up is closed as a restart leaves it: each keeps its
        // front, since it did not finish it.
        let drained = self.drain_exited(&mut inner, key);
        let paused = self.pause_exited(&mut inner, key);
        let asleep = inner.sleep.exiting(key) && !paused;
        if paused {
            inner.registry.pause_close(key, now());
        } else if asleep {
            inner.registry.sleep(key, now());
        } else {
            inner.registry.close(key, now());
        }
        inner.activity.remove(key);
        inner.forked.remove(key);
        inner.title_seen.remove(key);
        if let Some(r) = inner.registry.get(key).filter(|_| !paused) {
            let word = if asleep { "dormiu" } else { "fechada" };
            eprintln!("argosd: sessão {} {word} ({})", r.number, r.name);
        }
        if !asleep && !paused && !drained {
            self.front_closed(&mut inner, key);
        }
        self.changed(&mut inner);
    }

    fn attach(&self, client: &Arc<Client>, key: &str, cols: u16, rows: u16) -> Result<(), String> {
        let session = {
            let inner = lock(&self.inner);
            match inner.sessions.get(key) {
                Some(session) => Arc::clone(session),
                None if inner.registry.get(key).is_some() => return Err(NO_SCREEN.into()),
                None => return Err(RegistryError::Unknown.message().into()),
            }
        };
        session.attach(client, cols, rows);
        Ok(())
    }

    /// The last bytes an open session's program wrote and its size changes, to `client` only.
    fn raw(&self, client: &Arc<Client>, key: &str) -> Result<(), String> {
        let session = {
            let inner = lock(&self.inner);
            match inner.sessions.get(key) {
                Some(session) => Arc::clone(session),
                None if inner.registry.get(key).is_some() => return Err(NO_SCREEN.into()),
                None => return Err(RegistryError::Unknown.message().into()),
            }
        };
        // A closed row keeps nothing to give (review of #87).
        if !session.is_open() {
            return Err(NO_SCREEN.into());
        }
        let ((cols, rows), pieces) = session.recent();
        let events = pieces
            .into_iter()
            .map(|p| match p {
                crate::recent::Piece::Output(bytes) => {
                    RawEvent::Output(base64::engine::general_purpose::STANDARD.encode(bytes))
                }
                crate::recent::Piece::Resize { cols, rows } => RawEvent::Resize { cols, rows },
            })
            .collect();
        client.push(
            proto::encode(&Message::Raw {
                key: key.to_string(),
                cols,
                rows,
                events,
            })
            .into(),
        );
        Ok(())
    }

    fn input(&self, key: &str, data: &str) {
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data) else {
            return;
        };
        let (session, waiting) = {
            let inner = lock(&self.inner);
            // A frozen row takes no key: read whole on the way back, it would run.
            if inner.is_frozen(key) {
                return;
            }
            let waiting = matches!(inner.activity.get(key), Some((Activity::Waiting, _)));
            (inner.sessions.get(key).cloned(), waiting)
        };
        if let Some(session) = session {
            session.write(bytes, waiting, now());
        }
    }

    /// A window left: off the list of sessions and off every terminal, the column's included.
    fn forget(&self, client: &Client) {
        {
            let mut inner = lock(&self.inner);
            inner.clients.retain(|c| c.id != client.id);
            for session in inner.sessions.values().chain(inner.terminals.values()) {
                session.detach(client.id);
            }
        }
        self.confirm_forget(client);
        self.jobs_forget(client);
    }

    /// Closed sessions past the retention leave the rail, and their screens and column terminals
    /// go with them (each shell hung up, never dropped: `terminal::hang_up`). One whose terminal
    /// runs a command at this instant stays, and is asked again at the next round.
    fn expire(&self) {
        let mut inner = lock(&self.inner);
        let Inner {
            registry,
            sessions,
            terminals,
            mail,
            ..
        } = &mut *inner;
        let before: Vec<(String, Option<String>)> = registry
            .records
            .iter()
            .map(|r| (r.key.clone(), r.claude_session_id.clone()))
            .collect();
        // A row with a message waiting stays past the seven days, as one whose terminal runs a
        // command: its messages never leave unseen (review of #145).
        let t = now();
        let keep = |key: &str| terminal::running(terminals, key) || mail.waits_for(key, t);
        if registry.expire(t, keep) == 0 {
            return;
        }
        sessions.retain(|key, _| registry.get(key).is_some());
        let gone: Vec<(String, Option<String>)> = before
            .into_iter()
            .filter(|(key, _)| registry.get(key).is_none())
            .collect();
        for (key, _) in &gone {
            terminal::hang_up(terminals, key);
        }
        for (key, conversation) in &gone {
            self.sleep_forget(&mut inner, key);
            self.pages_forget(&inner, key, conversation.as_deref());
        }
        self.changed(&mut inner);
    }

    /// The pid of each open session's process, to its key. Never a column terminal's shell: a
    /// Claude Code he starts in it is outside the rail, not the row's.
    pub(crate) fn children(&self) -> HashMap<u32, String> {
        lock(&self.inner)
            .sessions
            .iter()
            .filter_map(|(key, s)| s.pid().map(|pid| (pid, key.clone())))
            .collect()
    }

    /// The open sessions, to read what they show outside the daemon's lock.
    pub(crate) fn open_sessions(&self) -> Vec<(String, Arc<Session>)> {
        lock(&self.inner)
            .sessions
            .iter()
            .filter(|(_, s)| s.is_open())
            .map(|(key, s)| (key.clone(), Arc::clone(s)))
            .collect()
    }

    /// Hangs up every open session and every column terminal's shell, and waits a little for them
    /// to exit. A shell's PTY, and with it the writer whose drop ends a line (`Session::exited`),
    /// goes only once its process is gone, so a command placed at its prompt never runs.
    async fn stop_all(&self) {
        let sessions: Vec<Arc<Session>> = {
            let inner = lock(&self.inner);
            inner
                .sessions
                .values()
                .chain(inner.terminals.values())
                .cloned()
                .collect()
        };
        for session in &sessions {
            session.kill();
        }
        let deadline = Instant::now() + SHUTDOWN_GRACE;
        while sessions.iter().any(|s| s.is_open()) && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// After a change to the registry: the file, then every window's rail.
    pub(crate) fn changed(&self, inner: &mut Inner) {
        if let Err(e) = store::save(&self.paths.home, &inner.registry) {
            eprintln!("argosd: o registro não foi gravado ({e})");
        }
        self.publish(inner);
    }

    /// After a change of state only (nothing to write): every window's rail.
    pub(crate) fn publish(&self, inner: &mut Inner) {
        let line = self.sessions_line(inner);
        inner.clients.retain(|c| c.push(Arc::clone(&line)));
    }

    fn sessions_line(&self, inner: &Inner) -> Arc<str> {
        proto::encode(&Message::Sessions {
            sessions: self.views(inner),
            outside: self.outside_views(inner),
            // No table, no profile: the window says it (spec perfis §11, "Falha à vista").
            profiles: self
                .profile_table()
                .map(|t| {
                    // The table's profiles, then the ones perfis prepared, which no folder opens in.
                    let policy = self.policy();
                    let mut views = t.views(&labels(policy.as_deref()));
                    for v in &mut views {
                        let account = crate::pending_source::account_of(
                            v.account.as_deref(),
                            &self.paths.user_home,
                        );
                        v.pending = inner.pending_sources.of(&account);
                    }
                    views.extend(t.prepared_views(&prepared(policy.as_deref())));
                    views
                })
                .unwrap_or_default(),
            groups: inner.groups.groups.clone(),
        })
        .into()
    }

    /// The sector whose chief `name` is, in the company of `cwd`'s profile, as the perfis file
    /// reads now. Never takes the rail's lock: a session is born under it.
    fn chief_sector(&self, cwd: &str, name: &str) -> Option<String> {
        let text =
            std::fs::read_to_string(self.paths.user_home.join(".config/perfis/empresa.json"))
                .ok()?;
        let table = self.profile_table()?;
        argos_core::company::chief_sector(&text, table.of(cwd), name)
    }

    /// The profile table as it is now: the Argos's own, else the perfis one, which the shell reads
    /// too (`profiles::read`); None when it is missing or broken.
    pub(crate) fn profile_table(&self) -> Option<ProfileTable> {
        crate::profiles::read(&self.paths.home, &self.paths.user_home, now())
            .table
            .and_then(|text| ProfileTable::parse(&text))
    }

    /// The plugin folder and the mark of an account of a window profile's own that has not had
    /// `argos-session` installed by argos yet (slice 3 part D); None for a profile of the perfis,
    /// for the default account or one a profile of the perfis uses (review of #118:
    /// `plugin_account`), once installed in that account, or with no plugin folder (the window
    /// of `make dev`).
    #[cfg(unix)]
    fn plugin_to_install(&self, cwd: &str) -> Option<(String, String)> {
        if !self.paths.plugin_dir.is_dir() {
            return None;
        }
        let json = crate::profiles::argos_text(&self.paths.home)?;
        let table = self.profile_table()?;
        let account = argos_core::profile::plugin_account(
            &json,
            table.of(cwd),
            &self.paths.user_home.to_string_lossy(),
            |path| {
                fs::canonicalize(path)
                    .ok()
                    .map(|p| p.to_string_lossy().into_owned())
            },
        )?;
        let marks = self.paths.home.join("plugin");
        let marker = marks.join(argos_core::profile::plugin_mark(&account));
        if marker.exists() {
            return None;
        }
        use crate::platform::PrivateMode;
        fs::DirBuilder::new()
            .recursive(true)
            .private_mode(0o700)
            .create(&marks)
            .ok()?;
        Some((
            self.paths.plugin_dir.display().to_string(),
            marker.display().to_string(),
        ))
    }

    /// Where `argos-session` installs on Linux when the account has no mark of it yet: the
    /// account a session is born with (`~/.claude`: a session takes no `CLAUDE_CONFIG_DIR` from
    /// argosd), by its real path, and the marketplace the package carries.
    #[cfg(all(target_os = "linux", feature = "standalone"))]
    fn linux_plugin(&self) -> Option<(String, String)> {
        if !self.paths.plugin_dir.is_dir() {
            return None;
        }
        let account = self.paths.user_home.join(".claude");
        let account = fs::canonicalize(&account).unwrap_or(account);
        let marks = self.paths.home.join("plugin");
        let marker = marks.join(argos_core::profile::plugin_mark(&account.to_string_lossy()));
        use crate::platform::PrivateMode;
        if marker.exists()
            || fs::DirBuilder::new()
                .recursive(true)
                .private_mode(0o700)
                .create(&marks)
                .is_err()
        {
            return None;
        }
        Some((
            self.paths.plugin_dir.display().to_string(),
            marker.display().to_string(),
        ))
    }

    /// The accounts a session born in `cwd` takes from argosd: only for a profile made in the
    /// window (`window_accounts`); a profile of the perfis is left to the shell's `claude`.
    pub(crate) fn accounts_of(&self, cwd: &str) -> argos_core::profile::Accounts {
        let Some(json) = crate::profiles::argos_text(&self.paths.home) else {
            return Default::default();
        };
        let Some(table) = self.profile_table() else {
            return Default::default();
        };
        argos_core::profile::window_accounts(
            &json,
            table.of(cwd),
            &self.paths.user_home.to_string_lossy(),
            |path| {
                fs::canonicalize(path)
                    .ok()
                    .map(|p| p.to_string_lossy().into_owned())
            },
        )
    }

    /// The policy as it is now: each profile's word, and the profiles prepared. None when it is
    /// missing; a broken one reads as none of either.
    pub(crate) fn policy(&self) -> Option<String> {
        crate::profiles::read(&self.paths.home, &self.paths.user_home, now()).policy
    }

    /// The sessions alive outside argos, by folder and then id.
    pub(crate) fn outside_views(&self, inner: &Inner) -> Vec<OutsideView> {
        let found = self.profile_table();
        let reading = Reading::of(found.as_ref());
        // With no table the shell opens everything in the default, and so does the rail.
        let table = found.unwrap_or_default();
        let mut views: Vec<OutsideView> = inner
            .outside
            .values()
            .filter_map(|rec| {
                let cwd = rec.cwd.as_deref()?;
                outside_view(rec, reading, table.of(cwd))
            })
            .collect();
        views.sort_by(|a, b| (&a.cwd, &a.claude_session_id).cmp(&(&b.cwd, &b.claude_session_id)));
        views
    }

    /// Every window but the one asking chooses the session and comes to the front. The key may
    /// come as the tab Janus gives a session of argos, `argos:<key>`.
    fn show(&self, asker: &Arc<Client>, key: &str) -> Result<String, String> {
        let key = key.strip_prefix("argos:").unwrap_or(key);
        let inner = lock(&self.inner);
        if inner.registry.get(key).is_none() {
            return Err(RegistryError::Unknown.message().into());
        }
        let line: Arc<str> = proto::encode(&Message::Show { key: key.into() }).into();
        let mut shown = false;
        for c in inner.clients.iter().filter(|c| c.id != asker.id) {
            shown |= c.push(Arc::clone(&line));
        }
        if shown {
            Ok(key.into())
        } else {
            Err(NO_WINDOW.into())
        }
    }

    /// What an open session with no record of its own is doing: opening in the first
    /// `janus_opening_secs` after its process started, on a Mac with the Janus folder; of unknown
    /// state after that, or with no folder (`without_record`).
    pub(crate) fn no_record(&self, inner: &Inner, key: &str) -> Activity {
        let age = inner.born.get(key).map(|born| now() - born);
        without_record(inner.janus, age, self.paths.janus_opening_secs)
    }

    fn views(&self, inner: &Inner) -> Vec<SessionView> {
        let found = self.profile_table();
        let reading = Reading::of(found.as_ref());
        // With no table the shell opens everything in the default, and so does the rail.
        let table = found.unwrap_or_default();
        let rail = crate::pending_store::rail(&inner.registry.records, &table);
        inner
            .registry
            .records
            .iter()
            .map(|r| {
                let open = r.closed_at.is_none();
                let (activity, reason) = if open {
                    let (a, why) = inner
                        .activity
                        .get(&r.key)
                        .cloned()
                        .unwrap_or((self.no_record(inner, &r.key), None));
                    (Some(a), why)
                } else {
                    (None, None)
                };
                SessionView {
                    key: r.key.clone(),
                    number: r.number,
                    name: r.name.clone(),
                    cwd: r.cwd.clone(),
                    central: r.central,
                    open,
                    activity,
                    reason,
                    claude_session_id: r.claude_session_id.clone(),
                    closed_at: r.closed_at,
                    reading,
                    pid: inner.sessions.get(&r.key).and_then(|s| s.pid()),
                    arriving: r.arriving,
                    profile: table.of(&r.cwd).to_string(),
                    last_input_at: inner.sessions.get(&r.key).and_then(|s| s.last_input()),
                    terminal: Some(Self::terminal_view(inner, &r.key)),
                    folders: r.folders.clone(),
                    forked: open && inner.forked.contains(&r.key),
                    pending: inner.pending.count_in(&r.key, rail.rail()) as u32,
                    queued: !open && inner.waves.queued(&r.key),
                    asleep: !open && r.asleep,
                    // Only the letters the row can get: one left over from a background
                    // conversation it left waits for the central, not for it.
                    mail: inner.mail.mailbox.count_ready(
                        &r.key,
                        now(),
                        r.claude_session_id.as_deref(),
                    ) as u32,
                    empty: argos_core::conversation::empty(
                        open,
                        r.claude_session_id.is_some(),
                        r.claude_session_id
                            .as_ref()
                            .and_then(|id| inner.conversations.get(id).copied()),
                    ),
                    paused: inner.paused_as(&r.key, open),
                    group: inner
                        .groups
                        .of(&r.cwd, table.of(&r.cwd))
                        .map(|g| g.id.clone()),
                    title: r.title.clone(),
                }
            })
            .collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::os::fd::AsFd;
    use std::os::unix::net::{UnixListener as StdUnixListener, UnixStream as StdUnixStream};
    use std::path::PathBuf;

    use argos_core::registry::RETENTION_SECS;
    use argos_core::terminal::NOT_THE_WINDOW;

    use super::*;

    /// A daemon on `registry`, with nothing open yet, whose shell is `/bin/sh` and whose home is
    /// `root`.
    pub(crate) fn daemon(root: &Path, registry: Registry) -> Arc<Daemon> {
        daemon_with(root, registry, "/bin/false")
    }

    /// The same, with `claude` as the sessions' program.
    fn daemon_with(root: &Path, registry: Registry, claude: &str) -> Arc<Daemon> {
        let paths = Paths {
            home: root.join("home"),
            state_dir: root.join("state"),
            janus_dir: root.join("janus"),
            shell: "/bin/sh".into(),
            claude: claude.into(),
            central: false,
            central_dir: root.join("central"),
            workspace: root.to_path_buf(),
            user_home: root.to_path_buf(),
            janus_poll_ms: 100,
            janus_opening_secs: argos_core::janus::OPENING_SECS,
            hub_health: None,
            hub_wait_secs: 0,
            central_morning: None,
            confirm_secs: argos_core::confirm::CONFIRM_SECS,
            window: PathBuf::new(),
            remote: None,
            plugin_dir: PathBuf::new(),
            waves_memory: false,
            waves_settle_ms: argos_core::waves::SETTLE_MAX_MS,
            waves_awake_max: argos_core::queue::AWAKE_MAX,
            sleep_after_secs: None,
            mail_wake_again_secs: 600,
            inherited: [("HOME".to_string(), root.display().to_string())].into(),
        };
        fs::create_dir_all(&paths.home).unwrap();
        Arc::new_cyclic(|me| Daemon {
            paths,
            me: me.clone(),
            pages: Mutex::default(),
            inner: Mutex::new(Inner {
                registry,
                sessions: HashMap::new(),
                terminals: HashMap::new(),
                clients: Vec::new(),
                activity: HashMap::new(),
                opened: HashMap::new(),
                since: HashMap::new(),
                janus: true,
                title_seen: HashMap::new(),
                outside: HashMap::new(),
                central_table: None,
                central_tried: BTreeSet::new(),
                born: HashMap::new(),
                renewing: HashMap::new(),
                closing: HashMap::new(),
                central_waiting: BTreeSet::new(),
                left_until: HashMap::new(),
                forked: HashSet::new(),
                forks: Vec::new(),
                stopping: HashMap::new(),
                pending: Pending::default(),
                pending_writable: false,
                fold_pruned: None,
                answers: HashMap::new(),
                fronts: argos_core::front::Fronts::default(),
                fronts_writable: false,
                groups: Default::default(),
                groups_writable: false,
                board: argos_core::board::Board::default(),
                board_writable: false,
                company_good: None,
                confirm: Default::default(),
                remote: Default::default(),
                waves: Default::default(),
                jobs: Default::default(),
                sleep: Default::default(),
                mail: Default::default(),
                watch: Default::default(),
                talks: Default::default(),
                conversations: Default::default(),
                pending_sources: Default::default(),
                asks: Default::default(),
                pause: Default::default(),
                drain: None,
            }),
        })
    }

    fn alive(pid: u32) -> bool {
        // SAFETY: signal 0 sends nothing; it only asks whether the process exists.
        unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
    }

    /// A connection to a socket in `dir`, as argosd accepts one: argosd's end, then the other,
    /// which this test program holds. This program is the window here.
    fn connected(dir: &Path) -> (StdUnixStream, StdUnixStream) {
        let sock = dir.join("janela.sock");
        let listener = StdUnixListener::bind(&sock).unwrap();
        let theirs = StdUnixStream::connect(&sock).unwrap();
        let (ours, _) = listener.accept().unwrap();
        (ours, theirs)
    }

    fn me() -> PathBuf {
        std::env::current_exe().unwrap()
    }

    /// The nonce of a client that is the window.
    fn nonce_of(client: &Client) -> String {
        client
            .window
            .as_ref()
            .expect("this test program is the window here")
            .nonce()
            .to_string()
    }

    /// The replies the client got so far, by id.
    fn replies(rx: &mut mpsc::Receiver<Arc<str>>) -> HashMap<u64, Option<String>> {
        let mut got = HashMap::new();
        while let Ok(line) = rx.try_recv() {
            if let Ok(Message::Reply { id, error, .. }) = serde_json::from_str(line.trim_end()) {
                got.insert(id, error);
            }
        }
        got
    }

    #[test]
    fn a_window_whose_process_is_not_the_one_kept_is_refused_even_with_its_nonce() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let work = root.join("work");
        fs::create_dir(&work).unwrap();
        let mut registry = Registry::default();
        registry
            .add("linha".into(), "linha", &work.display().to_string(), now())
            .unwrap();
        let d = daemon(root, registry);
        let (ours, _theirs) = connected(root);
        let kept = Peer::of(&ours, &me()).expect("this test program is the window here");
        // Kept when it connected as a process the kernel no longer names on this connection.
        let (tx, mut rx) = mpsc::channel(CLIENT_QUEUE);
        let client = Arc::new(Client::of(tx, Some(kept.another_life())));
        let nonce = nonce_of(&client);
        let ask = |id, request| {
            d.handle(
                &client,
                ours.as_fd(),
                proto::encode(&ClientLine { id, request }).as_bytes(),
            )
        };
        ask(
            1,
            Request::Hello {
                version: PROTOCOL_VERSION,
            },
        );
        let key = || "linha".to_string();
        ask(
            2,
            Request::TerminalOpen {
                key: key(),
                cols: 80,
                rows: 24,
                nonce: nonce.clone(),
            },
        );
        ask(
            3,
            Request::TerminalInput {
                key: key(),
                data: base64::engine::general_purpose::STANDARD.encode("echo intruso\r"),
                nonce: nonce.clone(),
            },
        );
        ask(
            4,
            Request::TerminalResize {
                key: key(),
                cols: 50,
                rows: 10,
                nonce: nonce.clone(),
            },
        );
        ask(
            5,
            Request::TerminalPlace {
                key: key(),
                text: "echo estranho".into(),
                nonce: nonce.clone(),
            },
        );
        let got = replies(&mut rx);
        assert_eq!(got.get(&1), Some(&None), "{got:?}");
        for id in 2..=5 {
            assert_eq!(
                got.get(&id),
                Some(&Some(NOT_THE_WINDOW.to_string())),
                "request {id}: {got:?}"
            );
        }
        assert!(lock(&d.inner).terminals.is_empty(), "a shell was born");
    }

    fn comes_true(limit: Duration, now: impl Fn() -> bool) -> bool {
        let deadline = Instant::now() + limit;
        while !now() {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }

    #[test]
    fn a_row_past_retention_stays_while_its_terminal_runs_a_command() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let work = root.join("work");
        fs::create_dir(&work).unwrap();
        let work = work.display().to_string();
        // Closed eight days ago, both: past the retention.
        let long_ago = now() - RETENTION_SECS - 86_400;
        let mut registry = Registry::default();
        for name in ["ocupada", "parada"] {
            registry.add(name.into(), name, &work, long_ago).unwrap();
            registry.close(name, long_ago);
        }
        let d = daemon(root, registry);
        let (tx, _rx) = mpsc::channel(CLIENT_QUEUE);
        let (ours, _theirs) = connected(root);
        let window = Arc::new(Client::of(tx, Peer::of(&ours, &me())));
        let nonce = nonce_of(&window);
        let ask = |id, request| {
            d.handle(
                &window,
                ours.as_fd(),
                proto::encode(&ClientLine { id, request }).as_bytes(),
            )
        };
        let keys = |text: &str| base64::engine::general_purpose::STANDARD.encode(text);
        ask(
            1,
            Request::Hello {
                version: PROTOCOL_VERSION,
            },
        );
        for (id, key) in [(2, "ocupada"), (3, "parada")] {
            ask(
                id,
                Request::TerminalOpen {
                    key: key.into(),
                    cols: 80,
                    rows: 24,
                    nonce: nonce.clone(),
                },
            );
        }
        let shell = |key: &str| {
            lock(&d.inner)
                .terminals
                .get(key)
                .cloned()
                .unwrap_or_else(|| panic!("no shell for {key}"))
        };
        let (busy, idle) = (shell("ocupada"), shell("parada"));
        let (busy_pid, idle_pid) = (busy.pid().unwrap(), idle.pid().unwrap());
        ask(
            4,
            Request::TerminalInput {
                key: "ocupada".into(),
                data: keys("sleep 30\n"),
                nonce: nonce.clone(),
            },
        );
        assert!(
            comes_true(Duration::from_secs(10), || busy.busy()),
            "sleep never led the terminal"
        );
        assert!(!idle.busy());
        d.expire();
        {
            let inner = lock(&d.inner);
            assert!(inner.registry.get("ocupada").is_some(), "the busy row left");
            assert!(
                inner.registry.get("parada").is_none(),
                "the idle row stayed"
            );
        }
        assert!(
            comes_true(Duration::from_secs(5), || !alive(idle_pid)),
            "the shell of the row that left lives on"
        );
        assert!(
            comes_true(Duration::from_secs(5), || !lock(&d.inner)
                .terminals
                .contains_key("parada")),
            "its exit never took it from the map"
        );
        assert!(busy.is_open() && alive(busy_pid));
        // Done: the command, then the shell.
        ask(
            5,
            Request::TerminalInput {
                key: "ocupada".into(),
                data: keys("\x03"),
                nonce,
            },
        );
        busy.kill();
    }

    #[test]
    fn a_pause_with_no_process_table_stops_nothing_and_says_why() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let work = root.join("work");
        fs::create_dir(&work).unwrap();
        // A program that stays, as a Claude Code at work.
        let program = root.join("trabalha");
        fs::write(&program, "#!/bin/sh\nexec sleep 30\n").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let d = daemon_with(root, Registry::default(), &program.display().to_string());
        // The pause's file as argosd loads it at start: none yet, and writable.
        lock(&d.inner).pause = crate::pause::load(&d.paths.home, now());
        let key = d
            .create("ativa", &work.display().to_string(), None, None, &[], false)
            .unwrap();
        let session = lock(&d.inner).sessions.get(&key).cloned().unwrap();
        assert!(comes_true(Duration::from_secs(5), || session
            .pid()
            .is_some()));
        lock(&d.inner)
            .activity
            .insert(key.clone(), (Activity::Working, None));
        let (tx, _rx) = mpsc::channel(CLIENT_QUEUE);
        let (ours, _theirs) = connected(root);
        let window = Arc::new(Client::of(tx, Peer::of(&ours, &me())));
        let nonce = nonce_of(&window);
        let asked = Credentials {
            fd: ours.as_fd(),
            nonce: &nonce,
        };
        // `ps` does not answer, as with the Mac in swap.
        crate::procs::NO_PS.with(|n| n.set(true));
        let got = d.pause(&window, asked);
        crate::procs::NO_PS.with(|n| n.set(false));
        assert_eq!(got, Err(argos_core::pause::NO_PROCESSES.to_string()));
        assert!(lock(&d.inner).pause.state.is_none(), "nothing holds");
        assert!(!d.paths.home.join("paused.json").exists());
        let pid = session.pid().unwrap();
        let out = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        assert!(
            !String::from_utf8_lossy(&out.stdout)
                .trim_start()
                .starts_with('T')
        );
        session.kill();
    }

    #[test]
    fn the_store_replays_the_book_that_interleaved_asks_and_turns_wrote() {
        // Two rows ask and answer at once: the store's file order must be the book's order, so a
        // replay gives the same book (the appends run outside `inner`, in the store's turn).
        let root = tempfile::tempdir().unwrap();
        let mut registry = Registry::default();
        registry.add("k-a".into(), "teste-a", "/w", now()).unwrap();
        registry.add("k-b".into(), "teste-b", "/w", now()).unwrap();
        let d = daemon(root.path(), registry);
        let rows: Vec<_> = [("k-a", "c-a"), ("k-b", "c-b")]
            .into_iter()
            .map(|(key, conversation)| {
                let d = Arc::clone(&d);
                std::thread::spawn(move || {
                    for n in 0..40 {
                        let text = format!("pergunta inventada {n} de {key}");
                        d.asks_keep(key, conversation, &text, now());
                        if n % 3 == 0 {
                            d.asks_turn(conversation, &format!("Resposta inventada {n}."));
                        }
                    }
                })
            })
            .collect();
        for row in rows {
            row.join().unwrap();
        }
        let at = now();
        let offset = crate::central::utc_offset(at);
        let stored =
            crate::asks_store::load(&d.paths.home, crate::asks_store::KEEP_DAYS, at, offset);
        let memory = lock(&d.inner).asks.book.entries.clone();
        assert_eq!(memory.len(), 80);
        assert!(memory.iter().any(|e| e.answer.is_some()));
        assert_eq!(stored.entries, memory);
    }
}
