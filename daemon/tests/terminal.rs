//! The column terminal: a shell of his own for each row of the rail, hosted by argosd, that only
//! the window opens, types into, resizes and places a command in, and where a placed command waits
//! at the prompt for his Enter.

mod support;

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use argos_core::janus::Activity;
use argos_core::proto::{self, ClientLine, Message, PROTOCOL_VERSION, Request, TerminalView};
use argos_core::terminal::{BUSY, MANY_LINES, NOT_THE_WINDOW, RUNNING, STARTING};
use argosd::socket_path;
use support::{
    FAKE_CLAUDE, Opts, PROMPT_READY, TIMEOUT, TestClient, TestDaemon, ZSHENV, ZSHRC, alive,
    comes_true_within, encode_input, reply_error, shell_key, view, write_janus,
};

const ID: &str = "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17";
const ID2: &str = "5e8d2c1b-7a4f-4b9e-8c3d-1f2a3b4c5d6e";

const CLOSED: TerminalView = TerminalView {
    open: false,
    busy: false,
};
const AT_REST: TerminalView = TerminalView {
    open: true,
    busy: false,
};
const RUNS: TerminalView = TerminalView {
    open: true,
    busy: true,
};

fn zsh() -> Opts {
    Opts {
        zsh: true,
        ..Opts::default()
    }
}

/// Waits for the next prompt of the row's shell: zsh is reading a line.
fn ready(c: &mut TestClient, key: &str) {
    c.wait_shell(key, PROMPT_READY);
}

/// A row of the rail in the test folder, with its column terminal open at its first prompt.
fn row_with_shell(d: &TestDaemon, c: &mut TestClient) -> String {
    let key = c.create("teste-um", &d.work_str());
    c.terminal_open(&key, 120, 30);
    ready(c, &key);
    key
}

/// The column terminal of `key` as the rail says now.
fn terminal_of(d: &TestDaemon, key: &str) -> Option<TerminalView> {
    view(&TestClient::current(&d.socket()), key)
        .terminal
        .clone()
}

/// What the row's shell shows now, its history included, as a window that opens it now gets it:
/// by a client of its own, which reads at the shell's size, so the test's stream is untouched.
fn screen_now(d: &TestDaemon, key: &str) -> String {
    let mut c = d.client();
    let bytes = c.terminal_open(key, 0, 0);
    c.close();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The visible screen of `screen_now`, as plain text, for a shell of 120 × 30.
fn visible(screen: &str) -> String {
    let size = |n| std::num::NonZeroU16::new(n).unwrap();
    let mut term = vt100::Parser::new(size(30), size(120), 0);
    term.process(screen.as_bytes());
    term.screen().contents()
}

/// The number written right after `mark` on a screen.
fn number_after(screen: &str, mark: &str) -> u32 {
    screen
        .split(mark)
        .nth(1)
        .and_then(|rest| rest.split(|ch: char| !ch.is_ascii_digit()).next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("no number after {mark:?} in {screen:?}"))
}

/// The row's Claude Code exits, as `/exit` closes it: the row stays on the rail, closed.
fn close_row(c: &mut TestClient, key: &str) {
    c.attach(key, 100, 30);
    c.wait_text(key, "args:");
    c.input(key, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == key && !v.open));
}

/// Takes the row off the rail, as "Tirar do trilho" does; the refusal, if any.
fn dismiss(c: &mut TestClient, key: &str, force: bool) -> Option<String> {
    reply_error(&c.request(Request::Dismiss {
        key: key.into(),
        force,
    }))
}

/// A program that is not the window, on the socket: `nc -U`, fed JSON lines.
struct Stranger {
    child: Child,
    stdin: ChildStdin,
    rx: mpsc::Receiver<String>,
    /// Every line it got back, in order.
    lines: Vec<String>,
}

impl Stranger {
    fn connect(sock: &Path) -> Stranger {
        let mut child = Command::new("nc")
            .arg("-U")
            .arg(sock)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("nc on the PATH");
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Stranger {
            child,
            stdin,
            rx,
            lines: Vec::new(),
        }
    }

    fn send(&mut self, id: u64, request: Request) {
        self.stdin
            .write_all(proto::encode(&ClientLine { id, request }).as_bytes())
            .unwrap();
        self.stdin.flush().unwrap();
    }

    /// The reply to `id`, keeping every line that came before it.
    fn reply(&mut self, id: u64) -> Message {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let wait = deadline.saturating_duration_since(Instant::now());
            let line = self
                .rx
                .recv_timeout(wait)
                .unwrap_or_else(|_| panic!("no reply to {id}; it got {:?}", self.lines));
            self.lines.push(line.clone());
            let message: Message = serde_json::from_str(&line).unwrap();
            if matches!(message, Message::Reply { id: i, .. } if i == id) {
                return message;
            }
        }
    }
}

impl Drop for Stranger {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn the_shell_is_born_in_the_rows_folder_with_its_mark_and_not_the_sessions() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let key = row_with_shell(&d, &mut c);
    c.terminal_input(
        &key,
        "echo \"t=$ARGOS_TERMINAL s=${ARGOS_SESSION-nenhuma} d=$(pwd -P)\"\r",
    );
    let folder = fs::canonicalize(d.work()).unwrap();
    c.wait_shell(&key, &format!("t={key} s=nenhuma d={}", folder.display()));
    assert_eq!(terminal_of(&d, &key), Some(AT_REST));
}

#[test]
fn opening_again_brings_the_screen_back() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let key = row_with_shell(&d, &mut c);
    c.terminal_input(&key, "echo volta-$((2*3))\r");
    c.wait_shell(&key, "volta-6");
    // Another window, as after the window reopens: the same shell, with what it showed.
    let mut other = d.client();
    let screen = String::from_utf8_lossy(&other.terminal_open(&key, 120, 30)).into_owned();
    assert!(screen.contains("volta-6"), "{screen}");
    other.terminal_input(&key, "echo de-novo-$((3*3))\r");
    other.wait_shell(&key, "de-novo-9");
    c.wait_shell(&key, "de-novo-9");
}

#[test]
fn a_shell_needs_its_row_and_its_folder() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let unknown = c.request(Request::TerminalOpen {
        key: "chave-inventada".into(),
        cols: 80,
        rows: 24,
        nonce: String::new(),
    });
    assert_eq!(
        reply_error(&unknown).as_deref(),
        Some("Essa sessão não existe mais.")
    );
    let gone = d.dir.path().join("sumida");
    fs::create_dir(&gone).unwrap();
    let key = c.create("teste-um", &gone.display().to_string());
    // Its Claude Code wrote its files there before it answered.
    c.attach(&key, 100, 30);
    c.wait_text(&key, "args:");
    fs::remove_dir_all(&gone).unwrap();
    let reply = c.request(Request::TerminalOpen {
        key: key.clone(),
        cols: 80,
        rows: 24,
        nonce: String::new(),
    });
    assert_eq!(
        reply_error(&reply),
        Some(format!("A pasta não existe mais: {}", gone.display()))
    );
    assert_eq!(terminal_of(&d, &key), Some(CLOSED));
}

#[test]
fn a_placement_while_a_command_runs_is_busy_and_never_arrives() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let key = row_with_shell(&d, &mut c);
    c.terminal_input(&key, "sleep 3\r");
    assert!(
        comes_true_within(TIMEOUT, || terminal_of(&d, &key)
            == Some(TerminalView {
                open: true,
                busy: true
            })),
        "sleep never led the terminal"
    );
    assert_eq!(
        c.terminal_place(&key, "echo nao-chegou").as_deref(),
        Some(BUSY)
    );
    // Typed ahead, it runs once `sleep` is done.
    c.terminal_input(&key, "echo fim-$((2+2))\r");
    c.wait_shell_within(&key, "fim-4", Duration::from_secs(10));
    let shown = screen_now(&d, &key);
    assert!(!shown.contains("nao-chegou"), "{shown}");
}

#[test]
fn a_placed_command_waits_at_the_prompt_and_never_runs() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let key = row_with_shell(&d, &mut c);
    assert_eq!(c.terminal_place(&key, "echo colado-$((1+1))"), None);
    c.wait_shell(&key, "colado-$((1+1))");
    // Ctrl+C drops the line he never sent; the next one he types runs.
    c.terminal_input(&key, "\x03");
    ready(&mut c, &key);
    c.terminal_input(&key, "echo depois-$((2+3))\r");
    c.wait_shell(&key, "depois-5");
    let shown = screen_now(&d, &key);
    assert!(shown.contains("echo colado-$((1+1))"), "{shown}");
    assert!(!shown.contains("colado-2"), "{shown}");
}

#[test]
fn a_command_of_two_lines_is_refused_and_never_arrives() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let key = row_with_shell(&d, &mut c);
    assert_eq!(
        c.terminal_place(&key, "echo primeira\necho segunda")
            .as_deref(),
        Some(MANY_LINES)
    );
    c.terminal_input(&key, "echo marca-$((1+2))\r");
    c.wait_shell(&key, "marca-3");
    let shown = screen_now(&d, &key);
    assert!(!shown.contains("primeira"), "{shown}");
}

#[test]
fn a_shell_just_opened_takes_a_placement_at_its_first_prompt() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let key = c.create("teste-um", &d.work_str());
    // A second before its first prompt: the placement goes right after the open, and waits.
    fs::write(d.dir.path().join("zsh-lento"), "1").unwrap();
    c.terminal_open(&key, 120, 30);
    assert_eq!(c.terminal_place(&key, "echo cedo-$((3+4))"), None);
    c.wait_shell(&key, "cedo-$((3+4))");
    let shown = visible(&screen_now(&d, &key));
    assert!(shown.contains("teste% echo cedo-$((3+4))"), "{shown}");
    assert!(!shown.contains("cedo-7"), "{shown}");
}

#[test]
fn a_shell_that_never_reaches_its_prompt_is_starting() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let key = c.create("teste-um", &d.work_str());
    fs::write(d.dir.path().join("zsh-lento"), "7").unwrap();
    c.terminal_open(&key, 120, 30);
    assert_eq!(
        c.terminal_place(&key, "echo tarde-$((4+5))").as_deref(),
        Some(STARTING)
    );
    c.wait_shell_within(&key, PROMPT_READY, Duration::from_secs(10));
    c.terminal_input(&key, "echo marca-$((1+2))\r");
    c.wait_shell(&key, "marca-3");
    let shown = screen_now(&d, &key);
    assert!(!shown.contains("tarde-"), "{shown}");
}

#[test]
fn exit_typed_ends_the_shell_and_the_next_open_gives_a_new_one() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let key = row_with_shell(&d, &mut c);
    c.terminal_input(&key, "echo antes-$((4+4))\r");
    c.wait_shell(&key, "antes-8");
    // A window that connects with the shell alive, and is then told it closed.
    let mut watcher = d.client();
    let sessions = watcher.next_sessions(|_| true);
    assert_eq!(view(&sessions, &key).terminal, Some(AT_REST));
    c.terminal_input(&key, "exit\r");
    watcher.next_sessions(|s| view(s, &key).terminal == Some(CLOSED));
    let screen = String::from_utf8_lossy(&c.terminal_open(&key, 120, 30)).into_owned();
    assert!(!screen.contains("antes-8"), "{screen}");
    c.terminal_input(&key, "echo nova-$((5+5))\r");
    c.wait_shell(&key, "nova-10");
    assert_eq!(terminal_of(&d, &key), Some(AT_REST));
}

#[test]
fn a_program_that_is_not_the_window_is_refused_and_changes_nothing() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let key = c.create("teste-um", &d.work_str());
    let mut s = Stranger::connect(&d.socket());
    s.send(
        1,
        Request::Hello {
            version: PROTOCOL_VERSION,
        },
    );
    assert_eq!(reply_error(&s.reply(1)), None);
    // No shell is born for it.
    s.send(
        2,
        Request::TerminalOpen {
            key: key.clone(),
            cols: 50,
            rows: 10,
            nonce: String::new(),
        },
    );
    assert_eq!(reply_error(&s.reply(2)).as_deref(), Some(NOT_THE_WINDOW));
    assert_eq!(terminal_of(&d, &key), Some(CLOSED));
    // Nor does it open, type into, resize or place in the window's.
    c.terminal_open(&key, 120, 30);
    ready(&mut c, &key);
    s.send(
        3,
        Request::TerminalOpen {
            key: key.clone(),
            cols: 50,
            rows: 10,
            nonce: String::new(),
        },
    );
    s.send(
        4,
        Request::TerminalInput {
            key: key.clone(),
            data: encode_input("echo intruso-$((3+3))\r"),
            nonce: String::new(),
        },
    );
    s.send(
        5,
        Request::TerminalResize {
            key: key.clone(),
            cols: 50,
            rows: 10,
            nonce: String::new(),
        },
    );
    s.send(
        6,
        Request::TerminalPlace {
            key: key.clone(),
            text: "echo estranho".into(),
            nonce: String::new(),
        },
    );
    for id in 3..=6 {
        assert_eq!(
            reply_error(&s.reply(id)).as_deref(),
            Some(NOT_THE_WINDOW),
            "request {id}"
        );
    }
    // The shell is as the window left it: its size, and nothing typed or placed.
    c.terminal_input(&key, "stty size\r");
    c.wait_shell(&key, "30 120");
    let shown = screen_now(&d, &key);
    assert!(!shown.contains("intruso"), "{shown}");
    assert!(!shown.contains("estranho"), "{shown}");
    // And it never read the shell: nothing of it reached it before this reply.
    s.send(
        7,
        Request::Hello {
            version: PROTOCOL_VERSION,
        },
    );
    s.reply(7);
    assert!(
        s.lines
            .iter()
            .all(|l| !l.contains("\"terminal_screen\"") && !l.contains("\"terminal_output\"")),
        "{:?}",
        s.lines
    );
}

/// A nonce no connection was given.
const INVENTED: &str = "0f1e2d3c-4b5a-4697-8877-665544332211";

/// The four requests of the column terminal for the row `key`, each with `nonce`: an open, a line
/// typed and entered, a size and a placement.
fn the_four(key: &str, nonce: &str) -> [Request; 4] {
    [
        Request::TerminalOpen {
            key: key.into(),
            cols: 50,
            rows: 10,
            nonce: nonce.into(),
        },
        Request::TerminalInput {
            key: key.into(),
            data: encode_input("echo intruso-$((3+3))\r"),
            nonce: nonce.into(),
        },
        Request::TerminalResize {
            key: key.into(),
            cols: 50,
            rows: 10,
            nonce: nonce.into(),
        },
        Request::TerminalPlace {
            key: key.into(),
            text: "echo estranho".into(),
            nonce: nonce.into(),
        },
    ]
}

#[test]
fn a_connection_that_was_not_the_window_when_accepted_gets_no_nonce_and_no_terminal() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let key = c.create("teste-um", &d.work_str());
    let window = c
        .nonce()
        .expect("the window's hello gives it a nonce")
        .to_string();
    let mut s = Stranger::connect(&d.socket());
    s.send(
        1,
        Request::Hello {
            version: PROTOCOL_VERSION,
        },
    );
    // Its hello is answered with no nonce: the reply's line as it always was.
    assert_eq!(
        s.reply(1),
        Message::Reply {
            id: 1,
            error: None,
            key: None,
            mail_left: None,
            mail_lost: None,
            older_left: None,
            older_offer: None,
            nonce: None
        }
    );
    let hello = s.lines.last().unwrap();
    assert!(!hello.contains("nonce"), "{hello}");
    // Whatever nonce it sends: none, an invented one, or the window's own.
    let mut id = 1;
    for (which, nonce) in [
        ("none", ""),
        ("invented", INVENTED),
        ("the window's", window.as_str()),
    ] {
        for request in the_four(&key, nonce) {
            id += 1;
            s.send(id, request);
            assert_eq!(
                reply_error(&s.reply(id)).as_deref(),
                Some(NOT_THE_WINDOW),
                "request {id}, nonce {which}"
            );
        }
    }
    // No shell was born for the row.
    assert_eq!(terminal_of(&d, &key), Some(CLOSED));
    // And the window's nonce never reached it, nor the build, which is the window's alone.
    assert!(s.lines.iter().all(|l| !l.contains(&window)));
    assert!(
        s.lines.iter().all(|l| !l.contains("\"kind\":\"build\"")),
        "{:?}",
        s.lines
    );
}

#[test]
fn the_window_learns_the_build_after_its_hello() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let build = c.next_matching(
        |m| matches!(m, Message::Build { .. }),
        Duration::from_secs(5),
    );
    assert_eq!(
        build,
        Message::Build {
            build: argos_core::install::this_build()
        }
    );
}

#[test]
fn the_window_speaks_to_its_terminal_only_with_the_nonce_of_its_connection() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let key = c.create("teste-um", &d.work_str());
    // Another window, on a connection of its own: another nonce.
    let other_window = d.client();
    let other = other_window
        .nonce()
        .expect("a window's hello gives it a nonce")
        .to_string();
    assert!(c.nonce().is_some_and(|own| own != other));
    let wrong = [
        ("none", ""),
        ("invented", INVENTED),
        ("another connection's", other.as_str()),
    ];
    // Without its own, no shell is born.
    for (which, nonce) in wrong {
        let reply = c.request_as_is(Request::TerminalOpen {
            key: key.clone(),
            cols: 120,
            rows: 30,
            nonce: nonce.into(),
        });
        assert_eq!(
            reply_error(&reply).as_deref(),
            Some(NOT_THE_WINDOW),
            "nonce {which}"
        );
    }
    assert_eq!(terminal_of(&d, &key), Some(CLOSED));
    // With it, the shell opens ...
    c.terminal_open(&key, 120, 30);
    ready(&mut c, &key);
    // ... and without it, nothing is opened, typed, resized or placed.
    for (which, nonce) in wrong {
        for request in the_four(&key, nonce) {
            let reply = c.request_as_is(request);
            assert_eq!(
                reply_error(&reply).as_deref(),
                Some(NOT_THE_WINDOW),
                "nonce {which}"
            );
        }
    }
    // With it, he types and pastes, at the window's size.
    c.terminal_input(&key, "stty size\r");
    c.wait_shell(&key, "30 120");
    ready(&mut c, &key);
    assert_eq!(c.terminal_place(&key, "echo colado-$((1+1))"), None);
    c.wait_shell(&key, "colado-$((1+1))");
    let shown = screen_now(&d, &key);
    assert!(!shown.contains("intruso"), "{shown}");
    assert!(!shown.contains("estranho"), "{shown}");
}

#[test]
fn a_placed_line_never_runs_when_argosd_stops_the_shell() {
    let mut d = TestDaemon::start(zsh());
    let mut c = d.client();
    let key = row_with_shell(&d, &mut c);
    c.terminal_input(&key, "echo \"shell\"\"-pid:$$\"\r");
    c.wait_shell(&key, "shell-pid:");
    ready(&mut c, &key);
    let shell = number_after(&screen_now(&d, &key), "shell-pid:");
    assert_eq!(c.terminal_place(&key, "touch marca-nunca"), None);
    c.wait_shell(&key, "touch marca-nunca");
    let marker = d.work().join("marca-nunca");
    d.shut_down();
    assert!(
        comes_true_within(TIMEOUT, || !alive(shell)),
        "the shell outlived argosd"
    );
    assert!(
        !comes_true_within(Duration::from_secs(1), || marker.exists()),
        "the line placed at the prompt ran"
    );
}

#[test]
fn a_claude_code_opened_in_the_shell_is_outside_and_never_the_rows() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("finished"), pid);
    c.next_sessions(|s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(ID))
    });
    c.terminal_open(&key, 120, 30);
    ready(&mut c, &key);
    // A Claude Code he starts in the shell, played as the other tests play one outside argos: a
    // process of the shell's, with the Janus record it would write.
    // `$!` last: zsh reads `!"` as the end of history expansion and drops it.
    c.terminal_input(&key, "sleep 30 & echo job\"-pid:\"$!\r");
    c.wait_shell(&key, "job-pid:");
    ready(&mut c, &key);
    let inside = number_after(&screen_now(&d, &key), "job-pid:");
    write_janus(&d.paths.janus_dir, ID2, "working", None, inside);
    c.next_outside(|o| o.iter().any(|v| v.claude_session_id == ID2));
    let v = view(&TestClient::current(&d.socket()), &key).clone();
    assert_eq!(
        (v.claude_session_id.as_deref(), v.activity),
        (Some(ID), Some(Activity::Idle))
    );
}

#[test]
fn a_row_whose_terminal_runs_a_command_leaves_only_with_force() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let key = row_with_shell(&d, &mut c);
    let shell = c.shell_pid(&key);
    close_row(&mut c, &key);
    c.terminal_input(&key, "sleep 30\r");
    assert!(
        comes_true_within(TIMEOUT, || terminal_of(&d, &key) == Some(RUNS)),
        "sleep never led the terminal"
    );
    assert_eq!(dismiss(&mut c, &key, false).as_deref(), Some(RUNNING));
    // Nothing changed: the row is on the rail, and its shell still runs the command.
    assert_eq!(terminal_of(&d, &key), Some(RUNS));
    assert!(alive(shell));
    assert_eq!(dismiss(&mut c, &key, true), None);
    assert!(!d.on_rail(&key));
    assert!(
        comes_true_within(TIMEOUT, || !alive(shell)),
        "the shell outlived its row"
    );
}

#[test]
fn a_line_placed_and_not_entered_never_runs_when_its_row_leaves() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let key = row_with_shell(&d, &mut c);
    let shell = c.shell_pid(&key);
    close_row(&mut c, &key);
    assert_eq!(c.terminal_place(&key, "touch marca-nunca"), None);
    c.wait_shell(&key, "touch marca-nunca");
    let marker = d.work().join("marca-nunca");
    assert_eq!(dismiss(&mut c, &key, true), None);
    assert!(
        comes_true_within(TIMEOUT, || !alive(shell)),
        "the shell outlived its row"
    );
    assert!(
        !comes_true_within(Duration::from_secs(1), || marker.exists()),
        "the line placed at the prompt ran"
    );
}

#[test]
fn a_shell_that_ignores_the_hang_up_is_cut_off_from_the_window_when_its_row_leaves() {
    let mut d = TestDaemon::start(zsh());
    let mut c = d.client();
    let key = row_with_shell(&d, &mut c);
    let shell = c.shell_pid(&key);
    close_row(&mut c, &key);
    c.terminal_input(&key, "trap '' HUP\r");
    ready(&mut c, &key);
    // A process of the shell's that writes to its terminal when told to.
    c.terminal_input(
        &key,
        "( until [ -e solta ]; do sleep 0.1; done; echo tarde-$((6*7)); touch saiu ) &|\r",
    );
    ready(&mut c, &key);
    assert_eq!(c.terminal_place(&key, "touch marca-nunca"), None);
    c.wait_shell(&key, "touch marca-nunca");
    assert_eq!(dismiss(&mut c, &key, true), None);
    assert!(!d.on_rail(&key));
    // The hang-up is ignored: the shell outlives its row.
    assert!(
        !comes_true_within(Duration::from_secs(1), || !alive(shell)),
        "the shell that ignores the hang-up is gone"
    );
    // Nothing of it reaches the window any more.
    fs::write(d.work().join("solta"), "").unwrap();
    assert!(
        comes_true_within(TIMEOUT, || d.work().join("saiu").exists()),
        "the process of the shell's never wrote"
    );
    assert!(
        !c.shows_within(&shell_key(&key), "tarde-42", Duration::from_secs(1)),
        "the shell reached the window after its row left"
    );
    // Nor does anything of the window reach it: entered behind the placed line, this would run
    // both.
    c.terminal_input(&key, "; echo depois-$((2+5)) > depois\r");
    let (marker, typed) = (d.work().join("marca-nunca"), d.work().join("depois"));
    assert!(
        !comes_true_within(Duration::from_secs(1), || marker.exists() || typed.exists()),
        "a line typed after the row left ran"
    );
    assert!(
        !c.shows_within(&shell_key(&key), "depois-", Duration::from_millis(200)),
        "what the window typed after the row left reached the shell"
    );
    // Nor once argosd stops.
    d.shut_down();
    assert!(
        !comes_true_within(Duration::from_secs(1), || marker.exists() || typed.exists()),
        "the line placed at the prompt ran"
    );
    // SAFETY: this test's own shell, which ignores the hang-up; nothing else ends it now.
    unsafe { libc::kill(shell as libc::pid_t, libc::SIGKILL) };
}

#[test]
fn a_row_whose_terminal_rests_leaves_unasked_and_takes_it() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let key = row_with_shell(&d, &mut c);
    let shell = c.shell_pid(&key);
    close_row(&mut c, &key);
    assert_eq!(terminal_of(&d, &key), Some(AT_REST));
    assert_eq!(dismiss(&mut c, &key, false), None);
    assert!(!d.on_rail(&key));
    assert!(
        comes_true_within(TIMEOUT, || !alive(shell)),
        "the shell outlived its row"
    );
    // Gone with its row: the window cannot bring it back.
    let reply = c.request(Request::TerminalOpen {
        key: key.clone(),
        cols: 120,
        rows: 30,
        nonce: String::new(),
    });
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some("Essa sessão não existe mais.")
    );
}

#[test]
fn the_terminal_outlives_the_sessions_exit_and_resume() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("finished"), pid);
    c.next_sessions(|s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(ID))
    });
    c.terminal_open(&key, 120, 30);
    ready(&mut c, &key);
    let shell = c.shell_pid(&key);
    c.input(&key, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == key && !v.open));
    assert_eq!(terminal_of(&d, &key), Some(AT_REST));
    let reply = c.request(Request::Resume { key: key.clone() });
    assert_eq!(reply_error(&reply), None);
    c.wait_text(&key, "args:");
    assert!(view(&TestClient::current(&d.socket()), &key).open);
    // The same shell, with the same pid, answers at its prompt.
    assert_eq!(terminal_of(&d, &key), Some(AT_REST));
    assert_eq!(c.shell_pid(&key), shell);
}

#[test]
fn what_a_closed_shell_left_running_never_reaches_the_next_one() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let key = row_with_shell(&d, &mut c);
    // A process of the shell's that outlives it, holding its terminal, and writes when told to.
    c.terminal_input(
        &key,
        "( until [ -e solta ]; do sleep 0.1; done; echo tarde-$((6*7)); touch saiu ) &|\r",
    );
    ready(&mut c, &key);
    let mut watcher = d.client();
    watcher.next_sessions(|_| true);
    c.terminal_input(&key, "exit\r");
    watcher.next_sessions(|s| view(s, &key).terminal == Some(CLOSED));
    c.terminal_open(&key, 120, 30);
    ready(&mut c, &key);
    fs::write(d.work().join("solta"), "").unwrap();
    assert!(
        comes_true_within(TIMEOUT, || d.work().join("saiu").exists()),
        "the process left behind never wrote"
    );
    assert!(
        !c.shows_within(&shell_key(&key), "tarde-42", Duration::from_secs(1)),
        "the shell before reached the window under the new one's key"
    );
}

/// The argosd binary itself, as the LaunchAgent starts it, in a temporary home of its own: no
/// central and no hub to wait for, the real zsh with the test home's startup files, the fake
/// Claude Code, and this test program as the window (`ARGOS_WINDOW`), so the test's connection is
/// the window's. All it prints, stderr (the LaunchAgent's log) and stdout, goes to `argosd.log`.
/// Killed and reaped however the test ends, before its folder goes.
struct RealDaemon {
    child: Child,
    dir: tempfile::TempDir,
}

impl RealDaemon {
    fn start() -> RealDaemon {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let root = dir.path();
        let fake = root.join("fake-claude");
        fs::write(&fake, FAKE_CLAUDE).unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
        for folder in ["work", "workspace", "janus"] {
            fs::create_dir(root.join(folder)).unwrap();
        }
        fs::write(root.join(".zshrc"), ZSHRC).unwrap();
        fs::write(root.join(".zshenv"), ZSHENV).unwrap();
        let log = File::create(root.join("argosd.log")).unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_argosd"))
            .env_clear()
            .env("HOME", root)
            .env("ARGOS_HOME", root.join("home"))
            .env("ARGOS_JANUS_DIR", root.join("janus"))
            .env("ARGOS_SHELL", "/bin/zsh")
            .env("ARGOS_CLAUDE", &fake)
            .env("ARGOS_CENTRAL", "off")
            .env("ARGOS_CENTRAL_DIR", root.join(".cache/central"))
            .env("ARGOS_WORKSPACE", root.join("workspace"))
            .env("ARGOS_JANUS_POLL_MS", "100")
            .env("ARGOS_HUB_HEALTH", "off")
            .env("ARGOS_CENTRAL_MORNING", "off")
            .env("ARGOS_WINDOW", std::env::current_exe().unwrap())
            .current_dir(root)
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .expect("the argosd binary runs");
        let mut d = RealDaemon { child, dir };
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

    fn socket(&self) -> PathBuf {
        socket_path(&self.dir.path().join("home"))
    }

    fn work_str(&self) -> String {
        self.dir.path().join("work").display().to_string()
    }

    /// A client that already said hello: the window, since it runs this program.
    fn client(&self) -> TestClient {
        TestClient::connect(&self.socket())
    }

    /// What it printed so far.
    fn log(&self) -> String {
        fs::read_to_string(self.dir.path().join("argosd.log")).unwrap_or_default()
    }

    /// SIGTERM, what launchd's `bootout` sends, and the wait for the process to exit: false when
    /// it is still there after `limit`.
    fn terminate(&mut self, limit: Duration) -> bool {
        // SAFETY: a signal to this test's own child, not reaped yet, so its pid is still its own.
        unsafe { libc::kill(self.child.id() as libc::pid_t, libc::SIGTERM) };
        let deadline = Instant::now() + limit;
        loop {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for RealDaemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Whether the process `pid` is gone: none left, or one that exited and waits for whoever took it
/// in when argosd went to reap it (a zombie, which `alive` still sees; Linux's `/proc` tells).
fn gone(pid: u32) -> bool {
    !alive(pid)
        || fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
            stat.rsplit_once(')')
                .is_some_and(|(_, rest)| rest.trim_start().starts_with('Z'))
        })
}

#[test]
fn nothing_of_the_shell_reaches_the_log_of_the_real_argosd() {
    let mut d = RealDaemon::start();
    let mut c = d.client();
    let key = c.create("teste-um", &d.work_str());
    c.terminal_open(&key, 120, 30);
    ready(&mut c, &key);
    // A line he types and enters, and what it prints.
    c.terminal_input(&key, "echo marca-digitada-$((20+3))\r");
    c.wait_shell(&key, "marca-digitada-23");
    ready(&mut c, &key);
    // A line placed at the prompt, never entered.
    assert_eq!(c.terminal_place(&key, "echo marca-colada-$((4+4))"), None);
    c.wait_shell(&key, "marca-colada-$((4+4))");
    // The log of its whole life, its stop included.
    assert!(d.terminate(TIMEOUT), "argosd never stopped");
    let log = d.log();
    assert!(
        log.contains(&format!("argosd: terminal {key} aberto")),
        "no event of the terminal in the log: {log}"
    );
    for marker in ["marca-digitada", "marca-colada"] {
        assert!(!log.contains(marker), "{marker} in the log: {log}");
    }
}

#[test]
fn a_placed_line_never_runs_when_the_real_argosd_is_told_to_stop() {
    let mut d = RealDaemon::start();
    let mut c = d.client();
    let key = c.create("teste-um", &d.work_str());
    c.terminal_open(&key, 120, 30);
    ready(&mut c, &key);
    let shell = c.shell_pid(&key);
    let marker = d.dir.path().join("marca-nunca");
    let line = format!("touch {}", marker.display());
    assert_eq!(c.terminal_place(&key, &line), None);
    c.wait_shell(&key, &line);
    // As make restart-daemon and make uninstall stop it, by launchd's bootout.
    assert!(d.terminate(TIMEOUT), "argosd never stopped");
    assert!(
        comes_true_within(TIMEOUT, || gone(shell)),
        "the shell outlived argosd"
    );
    assert!(
        !comes_true_within(Duration::from_secs(1), || marker.exists()),
        "the line placed at the prompt ran"
    );
}
