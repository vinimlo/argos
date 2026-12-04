//! The window's side of the socket: against a fake background process listening on a Unix socket
//! in a temporary folder, and once against the real one.
//! Unix only: the Windows pipe has its own tests (`daemon/tests/windows.rs`).
#![cfg(unix)]

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use argos_core::name::NameError;
use argos_core::proto::{self, ClientLine, Message, PROTOCOL_VERSION, Request, VERSION_MISMATCH};
use argos_core::terminal::NOT_THE_WINDOW;
use argos_lib::client::{Client, supervise_with};
use argos_lib::duckos::duckos_up;
use serde_json::{Value, json};

/// How long any expected message may take.
const TIMEOUT: Duration = Duration::from_secs(5);

/// The socket's place in a folder made private as argosd makes its home (`0700`): the window
/// connects to no socket in a folder somebody else can enter.
fn sock_in(dir: &tempfile::TempDir) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    dir.path().join("argosd.sock")
}

/// One window connected to the fake background process.
struct Peer {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Peer {
    /// The next window to connect, within `TIMEOUT`.
    fn accept(listener: &UnixListener) -> Peer {
        Peer::accept_within(listener, TIMEOUT).expect("no window connected within 5 s")
    }

    fn accept_within(listener: &UnixListener, within: Duration) -> Option<Peer> {
        listener.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + within;
        let stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => return None,
                Err(e) => panic!("accept: {e}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(TIMEOUT)).unwrap();
        Some(Peer {
            reader: BufReader::new(stream.try_clone().unwrap()),
            writer: stream,
        })
    }

    fn line(&mut self) -> ClientLine {
        let mut text = String::new();
        self.reader.read_line(&mut text).expect("a request line");
        proto::decode_client(&text).unwrap_or_else(|e| panic!("{e}: {text:?}"))
    }

    fn say(&mut self, message: &Message) {
        self.writer
            .write_all(proto::encode(message).as_bytes())
            .unwrap();
    }

    /// Reads the window's `Hello`, which must be of this version, and answers it.
    fn greet(&mut self, error: Option<&str>) {
        self.greet_with(error, None);
    }

    /// The same, giving the connection's nonce, as argosd does to the window.
    fn greet_with(&mut self, error: Option<&str>, nonce: Option<&str>) {
        let line = self.line();
        assert_eq!(
            line.request,
            Request::Hello {
                version: PROTOCOL_VERSION
            }
        );
        self.say(&Message::Reply {
            id: line.id,
            error: error.map(str::to_string),
            key: None,
            mail_left: None,
            mail_lost: None,
            older_left: None,
            older_offer: None,
            nonce: nonce.map(str::to_string),
        });
    }
}

/// The nonce a column terminal request carries; none for any other request.
fn nonce_of(request: &Request) -> Option<&str> {
    match request {
        Request::TerminalOpen { nonce, .. }
        | Request::TerminalInput { nonce, .. }
        | Request::TerminalResize { nonce, .. }
        | Request::TerminalPlace { nonce, .. } => Some(nonce.as_str()),
        _ => None,
    }
}

fn next(rx: &mpsc::Receiver<Value>) -> Value {
    rx.recv_timeout(TIMEOUT).expect("an event within 5 s")
}

/// The events of a supervisor, and how many times it tried to start the background process.
fn supervised(
    sock: &Path,
) -> (
    argos_lib::client::Supervisor,
    mpsc::Receiver<Value>,
    Arc<AtomicUsize>,
) {
    let (tx, rx) = mpsc::channel();
    let kicks = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&kicks);
    let supervisor = supervise_with(
        sock.to_path_buf(),
        move |v| {
            let _ = tx.send(v);
        },
        move || {
            counted.fetch_add(1, Ordering::SeqCst);
        },
    );
    (supervisor, rx, kicks)
}

#[test]
fn client_matches_replies_by_id() {
    let dir = tempfile::tempdir().unwrap();
    let sock = sock_in(&dir);
    let listener = UnixListener::bind(&sock).unwrap();
    let server = thread::spawn(move || {
        let mut peer = Peer::accept(&listener);
        let first = peer.line();
        let second = peer.line();
        // The second one is answered first, each with the key it asked about.
        for line in [second, first] {
            let Request::Resume { key } = line.request else {
                panic!("{:?}", line.request)
            };
            peer.say(&Message::Reply {
                id: line.id,
                error: None,
                key: Some(key),
                mail_left: None,
                mail_lost: None,
                older_left: None,
                older_offer: None,
                nonce: None,
            });
        }
        peer
    });
    let (client, _events) = Client::connect(&sock).unwrap();
    let client = Arc::new(client);
    let asks: Vec<_> = ["um", "dois"]
        .into_iter()
        .map(|key| {
            let client = Arc::clone(&client);
            thread::spawn(move || {
                let reply = client.request(Request::Resume { key: key.into() });
                (key, reply)
            })
        })
        .collect();
    for ask in asks {
        let (key, reply) = ask.join().unwrap();
        match reply {
            Ok(Message::Reply {
                error: None,
                key: Some(got),
                ..
            }) => assert_eq!(got, key),
            other => panic!("{key}: {other:?}"),
        }
    }
    drop(server.join().unwrap());
}

#[test]
fn client_delivers_events_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let sock = sock_in(&dir);
    let listener = UnixListener::bind(&sock).unwrap();
    let output = |data: &str| Message::Output {
        key: "k".into(),
        data: data.into(),
    };
    let sent = vec![
        Message::Sessions {
            sessions: vec![],
            outside: vec![],
            profiles: vec![],
            groups: vec![],
        },
        output("YQ=="),
        output("Yg=="),
    ];
    let wire = sent.clone();
    let server = thread::spawn(move || {
        let mut peer = Peer::accept(&listener);
        peer.say(&wire[0]);
        // A reply nobody waits for is not an event.
        peer.say(&Message::Reply {
            id: 99,
            error: None,
            key: None,
            mail_left: None,
            mail_lost: None,
            older_left: None,
            older_offer: None,
            nonce: None,
        });
        peer.say(&wire[1]);
        peer.say(&wire[2]);
        peer
    });
    let (_client, events) = Client::connect(&sock).unwrap();
    for expected in sent {
        assert_eq!(events.recv_timeout(TIMEOUT).unwrap(), expected);
    }
    drop(server.join().unwrap());
    assert!(
        events.recv_timeout(TIMEOUT).is_err(),
        "the events end with the connection"
    );
}

#[test]
fn a_queue_list_with_a_class_or_a_reason_of_a_newer_argosd_reaches_the_page_whole() {
    // The window drops a line that does not read as a `Message`: a class or a reason it does not
    // know yet must not lose the whole list, and the page gets it as "other", which it leaves out.
    let dir = tempfile::tempdir().unwrap();
    let sock = sock_in(&dir);
    let listener = UnixListener::bind(&sock).unwrap();
    let server = thread::spawn(move || {
        let mut peer = Peer::accept(&listener);
        peer.writer
            .write_all(
                concat!(
                    r#"{"kind":"queue","classes":["#,
                    r#"{"class":"lemnos","slots":4,"held":[],"waiting":[],"why":"remota"},"#,
                    r#"{"class":"fundo","slots":1,"held":[],"waiting":[]}]}"#,
                    "\n"
                )
                .as_bytes(),
            )
            .unwrap();
        peer
    });
    let (_client, events) = Client::connect(&sock).unwrap();
    let message = events
        .recv_timeout(TIMEOUT)
        .expect("the queue list reaches the window");
    let Message::Queue { classes, bare } = &message else {
        panic!("not the queue: {message:?}");
    };
    assert_eq!(classes.len(), 2);
    assert_eq!(bare, &None);
    let page = serde_json::to_value(&message).expect("messages serialize");
    assert_eq!(page["classes"][0]["class"], "other");
    assert_eq!(page["classes"][0]["why"], "other");
    assert_eq!(page["classes"][0]["slots"], 4);
    assert_eq!(page["classes"][1]["class"], "fundo");
    drop(server.join().unwrap());
}

#[test]
fn a_window_that_takes_no_events_stops_reading_the_socket() {
    let dir = tempfile::tempdir().unwrap();
    let sock = sock_in(&dir);
    let listener = UnixListener::bind(&sock).unwrap();
    let server = thread::spawn(move || {
        let mut peer = Peer::accept(&listener);
        peer.writer
            .set_write_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let line = proto::encode(&Message::Output {
            key: "k".into(),
            data: "eA==".into(),
        });
        // Far more than the window may hold (8 MB): with nobody taking its events, a write stalls,
        // as argosd's queue for a window that falls behind fills and lets it go.
        (0..200_000).any(|_| peer.writer.write_all(line.as_bytes()).is_err())
    });
    let (_client, _events) = Client::connect(&sock).unwrap();
    assert!(
        server.join().unwrap(),
        "the window kept reading the socket with nobody taking its events"
    );
}

#[test]
fn a_write_that_fails_ends_the_connection() {
    let dir = tempfile::tempdir().unwrap();
    let sock = sock_in(&dir);
    let listener = UnixListener::bind(&sock).unwrap();
    let (stop, stopped) = mpsc::channel::<()>();
    let (ready, is_ready) = mpsc::channel::<()>();
    let server = thread::spawn(move || {
        // It never reads, and keeps the connection open: the window's reader stays up, and its
        // writes wait on a full socket until they time out (10 s), maybe halfway through a line.
        let _peer = Peer::accept(&listener);
        ready.send(()).unwrap();
        let _ = stopped.recv_timeout(6 * TIMEOUT);
    });
    let (client, events) = Client::connect(&sock).unwrap();
    is_ready.recv_timeout(TIMEOUT).unwrap();
    let key = || Request::Input {
        key: "k".into(),
        data: "eA==".repeat(16 << 10),
    };
    let mut failed = false;
    for _ in 0..100 {
        if client.send(key()).is_err() {
            failed = true;
            break;
        }
    }
    assert!(failed, "the writes never failed");
    // A write that failed may have left part of a line on the socket, so the stream's lines can
    // no longer be told apart: the connection ends, and the supervisor connects anew.
    assert_eq!(
        events.recv_timeout(TIMEOUT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
    stop.send(()).unwrap();
    server.join().unwrap();
}

#[test]
fn a_request_fails_at_once_when_the_connection_ends() {
    let dir = tempfile::tempdir().unwrap();
    let sock = sock_in(&dir);
    let listener = UnixListener::bind(&sock).unwrap();
    let server = thread::spawn(move || {
        let mut peer = Peer::accept(&listener);
        peer.line();
        // Gone without an answer.
    });
    let (client, _events) = Client::connect(&sock).unwrap();
    let started = Instant::now();
    let reply = client.request(Request::ResumeAll { older: None });
    assert_eq!(
        reply.err().as_deref(),
        Some("O processo de fundo fechou a conexão.")
    );
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    server.join().unwrap();
    assert!(client.request(Request::ResumeAll { older: None }).is_err());
}

#[test]
fn a_show_message_reaches_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let sock = sock_in(&dir);
    let listener = UnixListener::bind(&sock).unwrap();
    let server = thread::spawn(move || {
        let mut peer = Peer::accept(&listener);
        peer.greet(None);
        peer.say(&Message::Show { key: "k".into() });
        peer
    });
    let (_supervisor, events, _kicks) = supervised(&sock);
    assert_eq!(next(&events), json!({"kind": "connected"}));
    assert_eq!(next(&events), json!({"kind": "show", "key": "k"}));
    drop(server.join().unwrap());
}

#[test]
fn the_column_terminal_requests_carry_the_nonce_of_the_hello_and_nothing_hands_it_on() {
    const NONCE: &str = "3f6b2d9e-8a41-4c7e-b5d0-1e2f3a4b5c6d";
    let dir = tempfile::tempdir().unwrap();
    let sock = sock_in(&dir);
    let listener = UnixListener::bind(&sock).unwrap();
    let server = thread::spawn(move || {
        let mut peer = Peer::accept(&listener);
        peer.greet_with(None, Some(NONCE));
        // The four of the column terminal, then a hello the page sends by `request`: each as it
        // came, the ones that wait answered (the hello's with the nonce, as argosd answers).
        let mut got = Vec::new();
        for _ in 0..5 {
            let line = peer.line();
            let nonce = match line.request {
                Request::Hello { .. } => Some(NONCE.to_string()),
                _ => None,
            };
            if matches!(
                line.request,
                Request::Hello { .. }
                    | Request::TerminalOpen { .. }
                    | Request::TerminalPlace { .. }
            ) {
                peer.say(&Message::Reply {
                    id: line.id,
                    error: None,
                    key: Some("k".into()),
                    mail_left: None,
                    mail_lost: None,
                    older_left: None,
                    older_offer: None,
                    nonce,
                });
            }
            got.push(line.request);
        }
        (peer, got)
    });
    let (supervisor, events, _kicks) = supervised(&sock);
    assert_eq!(next(&events), json!({"kind": "connected"}));
    let client = supervisor.client().expect("connected");
    // Whatever nonce the page put in, the one of the connection goes.
    let opened = client
        .request(Request::TerminalOpen {
            key: "k".into(),
            cols: 80,
            rows: 24,
            nonce: String::new(),
        })
        .unwrap();
    client
        .send(Request::TerminalInput {
            key: "k".into(),
            data: "bHM=".into(),
            nonce: "inventado".into(),
        })
        .unwrap();
    client
        .send(Request::TerminalResize {
            key: "k".into(),
            cols: 90,
            rows: 30,
            nonce: String::new(),
        })
        .unwrap();
    let placed = client
        .request(Request::TerminalPlace {
            key: "k".into(),
            text: "ls".into(),
            nonce: String::new(),
        })
        .unwrap();
    let hello = client
        .request(Request::Hello {
            version: PROTOCOL_VERSION,
        })
        .unwrap();
    let (peer, got) = server.join().unwrap();
    let carried: Vec<Option<&str>> = got[..4].iter().map(nonce_of).collect();
    assert_eq!(carried, [Some(NONCE); 4]);
    // No reply handed back carries it, the page's hello's either (argosd answered it with the
    // nonce), and no event does.
    for reply in [&opened, &placed, &hello] {
        let text = serde_json::to_string(reply).unwrap();
        assert!(!text.contains(NONCE), "{text}");
        assert!(!text.contains("nonce"), "{text}");
    }
    drop(peer);
    drop(supervisor);
    for event in events.try_iter() {
        assert!(!event.to_string().contains(NONCE), "{event}");
    }
}

#[test]
fn with_no_nonce_from_the_hello_the_column_terminal_hears_argosd_s_refusal() {
    // An argosd from before the column terminal, or one that does not read this connection as
    // the window: its hello gives no nonce, and none is invented.
    let dir = tempfile::tempdir().unwrap();
    let sock = sock_in(&dir);
    let listener = UnixListener::bind(&sock).unwrap();
    let server = thread::spawn(move || {
        let mut peer = Peer::accept(&listener);
        peer.greet(None);
        let line = peer.line();
        peer.say(&Message::Reply {
            id: line.id,
            error: Some(NOT_THE_WINDOW.into()),
            key: None,
            mail_left: None,
            mail_lost: None,
            older_left: None,
            older_offer: None,
            nonce: None,
        });
        (peer, line.request)
    });
    let (supervisor, events, _kicks) = supervised(&sock);
    assert_eq!(next(&events), json!({"kind": "connected"}));
    let client = supervisor.client().expect("connected");
    let reply = client
        .request(Request::TerminalOpen {
            key: "k".into(),
            cols: 80,
            rows: 24,
            nonce: "da-pagina".into(),
        })
        .unwrap();
    let Message::Reply { error, .. } = reply else {
        panic!("{reply:?}")
    };
    assert_eq!(error.as_deref(), Some(NOT_THE_WINDOW));
    let (peer, asked) = server.join().unwrap();
    assert_eq!(nonce_of(&asked), Some(""));
    drop(peer);
}

#[test]
fn after_a_reconnect_the_column_terminal_requests_carry_the_new_connection_s_nonce() {
    const OLD: &str = "6c0e1a2b-3d4f-4a5b-8c6d-7e8f9a0b1c2d";
    const NEW: &str = "d4e5f6a7-b8c9-4d0e-9f1a-2b3c4d5e6f70";
    let open = || Request::TerminalOpen {
        key: "k".into(),
        cols: 80,
        rows: 24,
        nonce: String::new(),
    };
    let opened = |id: u64| Message::Reply {
        id,
        error: None,
        key: Some("k".into()),
        mail_left: None,
        mail_lost: None,
        older_left: None,
        older_offer: None,
        nonce: None,
    };
    let dir = tempfile::tempdir().unwrap();
    let sock = sock_in(&dir);
    let listener = UnixListener::bind(&sock).unwrap();
    let (hang_up, hung_up) = mpsc::channel::<()>();
    let first = thread::spawn(move || {
        let mut peer = Peer::accept(&listener);
        peer.greet_with(None, Some(OLD));
        let line = peer.line();
        peer.say(&opened(line.id));
        hung_up.recv().unwrap();
        line.request
    });
    let (supervisor, events, _kicks) = supervised(&sock);
    assert_eq!(next(&events), json!({"kind": "connected"}));
    let before = supervisor.client().expect("connected");
    before.request(open()).unwrap();
    hang_up.send(()).unwrap();
    assert_eq!(nonce_of(&first.join().unwrap()), Some(OLD));
    assert_eq!(next(&events), json!({"kind": "disconnected"}));

    // argosd again, with a new nonce for the new connection.
    std::fs::remove_file(&sock).unwrap();
    let listener = UnixListener::bind(&sock).unwrap();
    let second = thread::spawn(move || {
        let mut peer = Peer::accept(&listener);
        peer.greet_with(None, Some(NEW));
        let line = peer.line();
        peer.say(&opened(line.id));
        (peer, line.request)
    });
    assert_eq!(next(&events), json!({"kind": "connected"}));
    let after = supervisor.client().expect("connected again");
    after.request(open()).unwrap();
    let (peer, asked) = second.join().unwrap();
    assert_eq!(nonce_of(&asked), Some(NEW));
    drop(peer);
}

#[test]
fn supervisor_reconnects_after_server_restart() {
    let dir = tempfile::tempdir().unwrap();
    let sock = sock_in(&dir);
    let listener = UnixListener::bind(&sock).unwrap();
    let (hang_up, hung_up) = mpsc::channel::<()>();
    let first = thread::spawn(move || {
        let mut peer = Peer::accept(&listener);
        peer.greet(None);
        peer.say(&Message::Sessions {
            sessions: vec![],
            outside: vec![],
            profiles: vec![],
            groups: vec![],
        });
        hung_up.recv().unwrap();
        drop(peer);
        drop(listener);
    });
    let (supervisor, events, _kicks) = supervised(&sock);
    assert_eq!(next(&events), json!({"kind": "connected"}));
    assert_eq!(
        next(&events),
        json!({"kind": "sessions", "sessions": [], "outside": [], "profiles": []})
    );
    assert!(supervisor.client().is_some());

    hang_up.send(()).unwrap();
    first.join().unwrap();
    assert_eq!(next(&events), json!({"kind": "disconnected"}));
    assert!(supervisor.client().is_none());

    std::fs::remove_file(&sock).unwrap();
    let listener = UnixListener::bind(&sock).unwrap();
    let second = thread::spawn(move || {
        let mut peer = Peer::accept(&listener);
        peer.greet(None);
        peer
    });
    assert_eq!(next(&events), json!({"kind": "connected"}));
    let peer = second.join().unwrap();
    assert!(supervisor.client().is_some());
    drop(peer);
}

#[test]
fn supervisor_starts_the_daemon_once_and_says_once_it_is_away() {
    let dir = tempfile::tempdir().unwrap();
    let sock = sock_in(&dir);
    let (supervisor, events, kicks) = supervised(&sock);
    assert_eq!(next(&events), json!({"kind": "disconnected"}));
    // Three tries, one second apart: one kick and one word.
    thread::sleep(Duration::from_millis(2500));
    assert_eq!(kicks.load(Ordering::SeqCst), 1);
    assert!(events.try_recv().is_err(), "said it more than once");
    assert!(supervisor.client().is_none());

    let listener = UnixListener::bind(&sock).unwrap();
    let server = thread::spawn(move || {
        let mut peer = Peer::accept(&listener);
        peer.greet(None);
        peer
    });
    assert_eq!(next(&events), json!({"kind": "connected"}));
    drop(server.join().unwrap());
    assert_eq!(kicks.load(Ordering::SeqCst), 1);
}

#[test]
fn supervisor_says_why_the_daemon_refused_it() {
    let dir = tempfile::tempdir().unwrap();
    let sock = sock_in(&dir);
    let listener = UnixListener::bind(&sock).unwrap();
    let server = thread::spawn(move || {
        // Another version: every hello is refused, and the window keeps trying, until it is gone.
        let mut refused = 0;
        while let Some(mut peer) = Peer::accept_within(&listener, Duration::from_secs(2)) {
            peer.greet(Some(VERSION_MISMATCH));
            refused += 1;
        }
        refused
    });
    let (supervisor, events, kicks) = supervised(&sock);
    assert_eq!(
        next(&events),
        json!({"kind": "disconnected", "error": VERSION_MISMATCH})
    );
    thread::sleep(Duration::from_millis(1500));
    assert!(events.try_recv().is_err(), "said it more than once");
    assert!(supervisor.client().is_none());
    assert_eq!(kicks.load(Ordering::SeqCst), 0, "a daemon is there");
    drop(supervisor);
    assert!(server.join().unwrap() >= 2, "the window kept trying");
}

/// The real background process in a temporary folder, with no central.
struct RealDaemon {
    _dir: tempfile::TempDir,
    sock: PathBuf,
    stop: tokio::sync::watch::Sender<bool>,
    thread: Option<thread::JoinHandle<io::Result<()>>>,
}

impl RealDaemon {
    fn start() -> RealDaemon {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let home = root.join("home");
        let inherited: BTreeMap<String, String> =
            [("HOME".to_string(), root.display().to_string())].into();
        let paths = argosd::Paths {
            home: home.clone(),
            janus_dir: root.join("janus"),
            state_dir: root.join("state"),
            shell: "/bin/sh".into(),
            claude: "/usr/bin/true".into(),
            central: false,
            central_dir: root.join("central"),
            workspace: root.clone(),
            user_home: root.clone(),
            janus_poll_ms: 100,
            janus_opening_secs: 120,
            hub_health: None,
            hub_wait_secs: 0,
            central_morning: None,
            confirm_secs: argos_core::confirm::CONFIRM_SECS,
            // The test process plays the window.
            window: std::env::current_exe().unwrap(),
            remote: None,
            plugin_dir: root.join("plugin-dir"),
            waves_memory: false,
            waves_settle_ms: argos_core::waves::SETTLE_MAX_MS,
            waves_awake_max: argos_core::queue::AWAKE_MAX,
            sleep_after_secs: None,
            mail_wake_again_secs: 600,
            inherited,
        };
        let (stop, shutdown) = tokio::sync::watch::channel(false);
        let thread = thread::spawn(move || argosd::run(paths, shutdown));
        let sock = argosd::socket_path(&home);
        let deadline = Instant::now() + TIMEOUT;
        while UnixStream::connect(&sock).is_err() {
            assert!(Instant::now() < deadline, "argosd did not start");
            thread::sleep(Duration::from_millis(20));
        }
        RealDaemon {
            _dir: dir,
            sock,
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for RealDaemon {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[test]
fn the_window_speaks_to_the_real_daemon() {
    let daemon = RealDaemon::start();
    let (supervisor, events, kicks) = supervised(&daemon.sock);
    assert_eq!(next(&events), json!({"kind": "connected"}));
    // The window, and only it, hears argosd's build before the first list (Mac installer plan).
    assert_eq!(
        next(&events),
        json!({"kind": "build", "build": argos_core::install::this_build()})
    );
    // Then the pause, which only the window shows: none holds in a new home, and every Unix
    // system can pause.
    assert_eq!(
        next(&events),
        json!({"kind": "pause", "since": null, "available": cfg!(unix)})
    );
    assert_eq!(
        next(&events),
        // A home with no perfis table: no profile, which the rail says (spec perfis §11).
        json!({"kind": "sessions", "sessions": [], "outside": [], "profiles": []})
    );
    let client = supervisor.client().expect("connected");
    let reply = client
        .request(Request::Create {
            name: "Teste".into(),
            cwd: "/".into(),
            resume: None,
            prompt: None,
            folders: vec![],
            nonce: String::new(),
            auto_title: false,
        })
        .unwrap();
    let Message::Reply { error, key, .. } = reply else {
        panic!("{reply:?}")
    };
    assert_eq!(error.as_deref(), Some(NameError::Rule.message()));
    assert_eq!(key, None);
    // Fire and forget: no reply, and the connection stays.
    client
        .send(Request::Resize {
            key: "nada".into(),
            cols: 80,
            rows: 24,
        })
        .unwrap();
    assert!(client.request(Request::ResumeAll { older: None }).is_ok());
    assert_eq!(kicks.load(Ordering::SeqCst), 0);
    drop(supervisor);
    drop(daemon);
}

/// A port nothing listens on.
fn free_port() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap()
}

#[test]
fn duckos_up_false_when_nothing_listens() {
    let addr = free_port();
    let started = Instant::now();
    assert!(!duckos_up(addr, Duration::from_secs(1)));
    assert!(
        started.elapsed() <= Duration::from_millis(1200),
        "{:?}",
        started.elapsed()
    );
}

/// A server that answers one request with `status` and hands back the request line.
fn answer_once(status: &'static str) -> (SocketAddr, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(TIMEOUT)).unwrap();
        let mut request = Vec::new();
        let mut buf = [0u8; 512];
        while !request.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = stream.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            request.extend_from_slice(&buf[..n]);
        }
        let reply =
            format!("HTTP/1.1 {status}\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
        stream.write_all(reply.as_bytes()).unwrap();
        let text = String::from_utf8_lossy(&request).to_string();
        text.lines().next().unwrap_or_default().to_string()
    });
    (addr, server)
}

#[test]
fn duckos_up_reads_the_health_answer() {
    let (addr, server) = answer_once("200 OK");
    assert!(duckos_up(addr, Duration::from_secs(1)));
    assert_eq!(server.join().unwrap(), "GET /health HTTP/1.1");

    let (addr, server) = answer_once("503 Service Unavailable");
    assert!(!duckos_up(addr, Duration::from_secs(1)));
    server.join().unwrap();
}

#[test]
fn duckos_up_false_when_the_server_says_nothing() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let started = Instant::now();
    assert!(!duckos_up(addr, Duration::from_millis(500)));
    assert!(
        started.elapsed() <= Duration::from_millis(800),
        "{:?}",
        started.elapsed()
    );
    drop(listener);
}

#[test]
fn a_socket_in_a_folder_others_can_enter_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let sock = sock_in(&dir);
    let _listener = UnixListener::bind(&sock).unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    let err = Client::connect(&sock)
        .err()
        .expect("connected through a folder others can enter");
    assert_eq!(err.kind(), ErrorKind::PermissionDenied);
}
