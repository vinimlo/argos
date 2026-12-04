//! The background process behind its socket: the PTYs, their screens and the registry.

mod support;

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::Path;

use argos_core::janus::Activity;
use argos_core::name::NameError;
use argos_core::proto::{self, ClientLine, Message, PROTOCOL_VERSION, Request};
use argos_core::registry::{Record, Registry};
use support::{Opts, TIMEOUT, TestClient, TestDaemon, reply_error, reply_key};
use tokio::sync::watch;

fn mode(p: &Path) -> u32 {
    fs::metadata(p).unwrap().permissions().mode() & 0o777
}

fn registry_on_disk(d: &TestDaemon) -> Registry {
    Registry::from_json(&fs::read_to_string(d.paths.home.join("sessions.json")).unwrap()).unwrap()
}

#[test]
fn socket_and_home_are_private() {
    let d = TestDaemon::start(Opts::default());
    assert_eq!(mode(&d.paths.home), 0o700);
    assert_eq!(mode(&d.socket()), 0o600);
    assert_eq!(mode(&d.paths.home.join("sessions.json")), 0o600);
}

#[test]
fn second_daemon_refuses_to_start() {
    let d = TestDaemon::start(Opts::default());
    let (_stop, rx) = watch::channel(false);
    let err = argosd::run(d.paths.clone(), rx).expect_err("a second daemon must not serve");
    assert_eq!(err.to_string(), "argosd já está rodando");
    // The first one goes on serving, on the same socket.
    let mut c = d.client();
    let key = c.create("teste-um", &d.work_str());
    c.attach(&key, 100, 30);
}

#[test]
fn create_spawns_and_output_reaches_attached_client() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let reply = c.request(Request::Create {
        name: "teste-um".into(),
        cwd: d.work_str(),
        resume: None,
        prompt: None,
        folders: vec![],
        nonce: String::new(),
        auto_title: false,
    });
    assert_eq!(reply_error(&reply), None);
    let key = reply_key(&reply).expect("the reply carries the new key");
    c.attach(&key, 100, 30);
    c.wait_text(&key, "-n teste-um");
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.key == key));
    let v = sessions.iter().find(|v| v.key == key).unwrap();
    assert_eq!(
        (v.number, v.name.as_str(), v.open, v.activity),
        (2, "teste-um", true, Some(Activity::Starting))
    );
    assert!(v.pid.is_some());
    assert_eq!(v.closed_at, None);
}

#[test]
fn session_env_is_clean() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let key = c.create("teste-um", &d.work_str());
    c.attach(&key, 100, 30);
    c.wait_text(&key, "args:");
    let env = fs::read_to_string(d.work().join("env.txt")).unwrap();
    let lines: Vec<&str> = env.lines().collect();
    assert!(
        !lines
            .iter()
            .any(|l| l.starts_with("CLAUDE_CODE_CHILD_SESSION=")),
        "{env}"
    );
    assert!(lines.contains(&"TERM=xterm-256color"), "{env}");
    assert!(lines.contains(&"COLORTERM=truecolor"), "{env}");
    assert!(
        lines.contains(&format!("ARGOS_SESSION={key}").as_str()),
        "{env}"
    );
    // Nor anything of the process that runs argosd (cargo sets these for the test binary).
    for (k, _) in std::env::vars().filter(|(k, _)| k.starts_with("CARGO")) {
        assert!(
            !lines.iter().any(|l| l.starts_with(&format!("{k}="))),
            "{k} leaked: {env}"
        );
    }
}

#[test]
fn input_reaches_the_program() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let key = c.create("teste-um", &d.work_str());
    c.attach(&key, 100, 30);
    c.wait_text(&key, "args:");
    c.input(&key, "ola\r");
    c.wait_text(&key, "eco:ola");
}

#[test]
fn attach_resizes_before_screen() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let key = c.create("teste-um", &d.work_str());
    c.attach(&key, 120, 40);
    c.wait_text(&key, "args:");
    c.input(&key, "size\r");
    c.wait_text(&key, "40 120");
}

#[test]
fn screen_redraws_after_reattach() {
    let d = TestDaemon::start(Opts::default());
    let key = {
        let mut a = d.client();
        let key = a.create("teste-um", &d.work_str());
        a.attach(&key, 100, 30);
        a.wait_text(&key, "args:");
        a.input(&key, "antes\r");
        a.wait_text(&key, "eco:antes");
        key
    };
    let mut b = d.client();
    let screen = String::from_utf8_lossy(&b.attach(&key, 100, 30)).into_owned();
    assert!(screen.contains("eco:antes"), "{screen:?}");
}

#[test]
fn two_clients_both_receive_output() {
    let d = TestDaemon::start(Opts::default());
    let mut a = d.client();
    let key = a.create("teste-um", &d.work_str());
    a.attach(&key, 100, 30);
    let mut b = d.client();
    b.attach(&key, 100, 30);
    a.input(&key, "dois\r");
    a.wait_text(&key, "eco:dois");
    b.wait_text(&key, "eco:dois");
}

#[test]
fn slow_client_does_not_stall_session() {
    let d = TestDaemon::start(Opts::default());
    let mut fast = d.client();
    let key = fast.create("teste-um", &d.work_str());

    // The slow one attaches, reads up to the reply to its attach, and never reads again.
    let mut slow = UnixStream::connect(d.socket()).unwrap();
    for (id, request) in [
        (
            1,
            Request::Hello {
                version: PROTOCOL_VERSION,
            },
        ),
        (
            2,
            Request::Attach {
                key: key.clone(),
                cols: 100,
                rows: 30,
            },
        ),
    ] {
        slow.write_all(proto::encode(&ClientLine { id, request }).as_bytes())
            .unwrap();
    }
    slow.set_read_timeout(Some(TIMEOUT)).unwrap();
    let mut slow = BufReader::new(slow);
    loop {
        let mut line = String::new();
        assert!(slow.read_line(&mut line).unwrap() > 0, "closed too early");
        if let Ok(Message::Reply { id: 2, error, .. }) = serde_json::from_str(&line) {
            assert_eq!(error, None);
            break;
        }
    }

    fast.attach(&key, 100, 30);
    fast.wait_text(&key, "args:");
    fast.input(&key, "flood\r");
    // The flood's length depends on the machine. The echo after it is the proof: still 5 s.
    fast.wait_text_within(&key, "flood-done", std::time::Duration::from_secs(60));
    fast.input(&key, "depois\r");
    fast.wait_text(&key, "eco:depois");

    // What was left in the slow one's socket drains, and then the connection is over.
    let mut rest = Vec::new();
    slow.read_to_end(&mut rest)
        .expect("the daemon closed the slow client's connection");
}

#[test]
fn exit_marks_closed_and_persists() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let key = c.create("teste-um", &d.work_str());
    c.attach(&key, 100, 30);
    c.wait_text(&key, "args:");
    c.input(&key, "/exit\r");
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.key == key && !v.open));
    let v = sessions.iter().find(|v| v.key == key).unwrap();
    assert!(v.closed_at.is_some());
    assert_eq!((v.activity, v.pid), (None, None));
    assert!(registry_on_disk(&d).get(&key).unwrap().closed_at.is_some());
    // A session that closed in this life still has its screen.
    let screen = String::from_utf8_lossy(&c.attach(&key, 100, 30)).into_owned();
    assert!(screen.contains("args:--session-id "), "{screen:?}");
    assert!(screen.contains(" -n teste-um"), "{screen:?}");
}

#[test]
fn restart_marks_open_sessions_closed() {
    let before = Registry {
        records: vec![Record {
            key: "velha".into(),
            number: 2,
            name: "velha".into(),
            cwd: "/w".into(),
            central: false,
            claude_session_id: Some("f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17".into()),
            created_at: 10,
            closed_at: None,
            arriving: false,
            folders: vec![],
            post: None,
            asleep: false,
            opened_by: None,
            paused: false,
            back: false,
            title: None,
            auto_title: false,
        }],
    };
    let d = TestDaemon::start(Opts {
        sessions_json: Some(before.to_json()),
        ..Opts::default()
    });
    let mut c = d.client();
    let sessions = c.next_sessions(|s| !s.is_empty());
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].key, "velha");
    assert!(!sessions[0].open);
    assert!(sessions[0].closed_at.is_some());
    assert!(
        registry_on_disk(&d)
            .get("velha")
            .unwrap()
            .closed_at
            .is_some()
    );
    // Its screen died with the process that had it.
    let reply = c.request(Request::Attach {
        key: "velha".into(),
        cols: 100,
        rows: 30,
    });
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some("A tela dessa sessão não ficou guardada.")
    );
}

#[test]
fn unreadable_registry_is_kept_aside() {
    let d = TestDaemon::start(Opts {
        sessions_json: Some("{not json".into()),
        ..Opts::default()
    });
    let mut c = d.client();
    c.next_sessions(|s| s.is_empty());
    let aside: Vec<_> = fs::read_dir(&d.paths.home)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("sessions.json.bad-")
        })
        .collect();
    assert_eq!(aside.len(), 1);
    assert_eq!(fs::read_to_string(aside[0].path()).unwrap(), "{not json");
    assert!(registry_on_disk(&d).records.is_empty());
}

#[test]
fn create_refuses_taken_name() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    c.create("teste-um", &d.work_str());
    let reply = c.request(Request::Create {
        name: "teste-um".into(),
        cwd: d.work_str(),
        resume: None,
        prompt: None,
        folders: vec![],
        nonce: String::new(),
        auto_title: false,
    });
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some("Já existe uma sessão com esse nome.")
    );
}

#[test]
fn create_refuses_bad_name() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let reply = c.request(Request::Create {
        name: "Teste".into(),
        cwd: d.work_str(),
        resume: None,
        prompt: None,
        folders: vec![],
        nonce: String::new(),
        auto_title: false,
    });
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some(NameError::Rule.message())
    );
    assert_eq!(reply_key(&reply), None);
    // Nothing was born: no record, and the fake never ran in the folder.
    assert!(registry_on_disk(&d).records.is_empty());
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(!d.work().join("env.txt").exists());
}

#[test]
fn hello_with_other_version_is_refused() {
    let d = TestDaemon::start(Opts::default());
    // 1 is v0's: a v0 window or command never talks to this one, nor this one's to a v0 process.
    for version in [1, PROTOCOL_VERSION + 1] {
        let mut c = TestClient::connect_quiet(&d.socket());
        let reply = c.request(Request::Hello { version });
        assert_eq!(
            reply_error(&reply).as_deref(),
            Some("O processo de fundo é de outra versão: rode make restart-daemon."),
            "version {version}"
        );
    }
}

#[test]
fn show_goes_to_every_window_and_says_when_there_is_none() {
    let d = TestDaemon::start(Opts::default());
    let mut asker = d.client();
    let key = asker.create("teste-um", &d.work_str());
    let reply = asker.request(Request::Show { key: key.clone() });
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some("Nenhuma janela do argos está aberta.")
    );
    let mut one = d.client();
    let mut two = d.client();
    let reply = asker.request(Request::Show {
        key: format!("argos:{key}"),
    });
    assert_eq!(reply_error(&reply), None);
    for w in [&mut one, &mut two] {
        let got = w.next_matching(|m| matches!(m, Message::Show { .. }), TIMEOUT);
        assert_eq!(got, Message::Show { key: key.clone() });
    }
    let reply = asker.request(Request::Show {
        key: "nenhuma".into(),
    });
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some("Essa sessão não existe mais.")
    );
}

#[test]
fn show_with_a_window_open_also_brings_the_app_forward() {
    // An app in the background may not take the focus by itself (macOS 14 activation is
    // cooperative): the command opens it through LaunchServices once the window took the show.
    use std::time::Duration;
    let d = TestDaemon::start(Opts::default());
    let (code, out) = support::cli(&d.paths.home, &["open", "teste-um", &d.work_str()]);
    assert_eq!(code, Some(0), "{out}");
    let key = out.trim().to_string();
    let mut window = d.client();
    let mut opened = 0;
    let code = argosd::cli::show_with(&d.paths.home, &key, || opened += 1, Duration::from_secs(1));
    assert_eq!(code, std::process::ExitCode::SUCCESS);
    assert_eq!(
        window.next_matching(|m| matches!(m, Message::Show { .. }), TIMEOUT),
        Message::Show { key }
    );
    assert_eq!(opened, 1);
    window.close();
}

#[test]
fn show_with_opens_the_app_once_and_waits_for_a_window() {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    let d = TestDaemon::start(Opts::default());
    // Made by the command, which leaves no window behind.
    let (code, out) = support::cli(&d.paths.home, &["open", "teste-um", &d.work_str()]);
    assert_eq!(code, Some(0), "{out}");
    let key = out.trim().to_string();
    let window: Arc<Mutex<Option<TestClient>>> = Arc::new(Mutex::new(None));
    let opened = Arc::new(Mutex::new(0));
    let sock = d.socket();
    let (w, o) = (Arc::clone(&window), Arc::clone(&opened));
    let code = argosd::cli::show_with(
        &d.paths.home,
        &key,
        move || {
            *o.lock().unwrap() += 1;
            *w.lock().unwrap() = Some(TestClient::connect(&sock));
        },
        Duration::from_secs(5),
    );
    assert_eq!(code, std::process::ExitCode::SUCCESS);
    assert_eq!(*opened.lock().unwrap(), 1);
    let got = window
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .next_matching(|m| matches!(m, Message::Show { .. }), TIMEOUT);
    assert_eq!(got, Message::Show { key: key.clone() });
    window.lock().unwrap().take().unwrap().close();
    // The daemon lets a window go when it reads the end of its connection.
    std::thread::sleep(Duration::from_millis(300));
    let code = argosd::cli::show_with(&d.paths.home, &key, || {}, Duration::from_millis(300));
    assert_eq!(code, std::process::ExitCode::from(1));
}

#[test]
fn a_new_session_is_born_with_the_conversation_id_on_the_rail() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = c.start_session("nasce", &d.work_str());
    let sessions = TestClient::current(&d.socket());
    let id = support::view(&sessions, &key)
        .claude_session_id
        .clone()
        .expect("the rail knows the conversation from birth");
    let argv = d.argv("nasce");
    let at = argv.iter().position(|a| a == "--session-id").unwrap();
    assert_eq!(argv[at + 1], id);
    // Mutation: an id not written to the file -> a restart forgets it, and "retomar" never shows.
    assert!(
        registry_on_disk(&d)
            .get(&key)
            .unwrap()
            .claude_session_id
            .is_some()
    );
}
