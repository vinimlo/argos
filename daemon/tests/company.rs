//! The company in argosd: the perfis' structure read when asked, the posts sessions hang on, and
//! the map with the state lines.

mod support;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use argos_core::company::{CompanyView, Line};
use argos_core::janus::Activity;
use argos_core::proto::{self, ClientLine, Message, PROTOCOL_VERSION, RawEvent, Request};
use support::{Opts, TestClient, TestDaemon, cli, left_behind, reply_error, write_janus};

/// A program that is not the window: `nc` on the socket, so its peer is not this test program.
struct Stranger {
    child: Child,
    stdin: ChildStdin,
    rx: mpsc::Receiver<String>,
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
        let mut s = Stranger { child, stdin, rx };
        s.send(
            1,
            Request::Hello {
                version: PROTOCOL_VERSION,
            },
        );
        assert_eq!(reply_error(&s.reply(1)), None);
        s
    }

    fn send(&mut self, id: u64, request: Request) {
        self.stdin
            .write_all(proto::encode(&ClientLine { id, request }).as_bytes())
            .unwrap();
    }

    fn reply(&mut self, id: u64) -> Message {
        loop {
            let line = self
                .rx
                .recv_timeout(Duration::from_secs(10))
                .expect("a reply");
            if let Ok(m @ Message::Reply { id: i, .. }) = serde_json::from_str::<Message>(&line)
                && i == id
            {
                return m;
            }
        }
    }
}

impl Drop for Stranger {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

const PROFILE: &str = "perfil-teste";

const COMPANY: &str = r#"{
  "perfil-teste": {
    "setores": [
      {"id": "loja", "rotulo": "A loja", "pastas": ["/r/loja"],
       "postos": [{"nome": "loja-chefe", "cargo": "chefe"}, {"nome": "loja-codigo", "cargo": "codigo"}]}
    ],
    "servicos": [{"nome": "balcao-teste", "rotulo": "balcão"}],
    "cargos": {"chefe": {"modelo": "x"}}
  }
}"#;

/// An invented conversation, for the state record of a session.
const CONVERSATION: &str = "7c1e5a90-3b2d-4e8f-a6c4-9d0b1f2e3a45";

fn daemon() -> TestDaemon {
    let d = TestDaemon::start(Opts {
        table: Some(format!("{PROFILE}\t{{root}}/work\npadrao\t{PROFILE}\n")),
        ..Opts::default()
    });
    let dir = d.dir.path().join(".config/perfis");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("empresa.json"), COMPANY).unwrap();
    d
}

fn company(
    c: &mut TestClient,
) -> (
    Option<CompanyView>,
    std::collections::BTreeMap<String, Line>,
) {
    let id = c.send(Request::Company {
        profile: PROFILE.into(),
    });
    let got = match c.next_matching(
        |m| matches!(m, Message::Company { .. }),
        Duration::from_secs(10),
    ) {
        Message::Company { company, lines, .. } => (company, lines),
        _ => unreachable!(),
    };
    let reply = c.next_matching(
        |m| matches!(m, Message::Reply { id: i, .. } if *i == id),
        Duration::from_secs(10),
    );
    assert_eq!(reply_error(&reply), None);
    got
}

fn hang(c: &mut TestClient, key: &str, by: &str) {
    let reply = c.request(Request::CompanyHang {
        key: key.into(),
        by: by.into(),
    });
    assert_eq!(reply_error(&reply), None);
}

#[test]
fn the_map_has_the_posts_the_occupant_and_the_tasks_a_task_of_a_task_included() {
    let d = daemon();
    let mut c = d.client();
    let holder = c.create("loja-codigo", &d.work_str());
    let task = c.create("tarefa-um", &d.work_str());
    let sub = c.create("tarefa-dois", &d.work_str());
    let loose = c.create("solta", &d.work_str());
    hang(&mut c, &task, &holder);
    hang(&mut c, &sub, &task);
    hang(&mut c, &loose, &loose);
    let (view, _) = company(&mut c);
    let view = view.expect("the profile has a company");
    let post = &view.sectors[0].posts[1];
    assert_eq!(post.holder.as_deref(), Some(holder.as_str()));
    assert_eq!(post.tasks, [task.clone(), sub.clone()]);
    assert_eq!(view.sectors[0].posts[0].holder, None);
    assert_eq!(view.sectors[0].to_hire, 1);
    assert_eq!(view.bench, [loose]);
}

#[test]
fn a_profile_without_a_company_has_none() {
    let d = daemon();
    let mut c = d.client();
    let id = c.send(Request::Company {
        profile: "outro".into(),
    });
    match c.next_matching(
        |m| matches!(m, Message::Company { .. }),
        Duration::from_secs(10),
    ) {
        Message::Company { company, .. } => assert_eq!(company, None),
        _ => unreachable!(),
    }
    c.next_matching(
        |m| matches!(m, Message::Reply { id: i, .. } if *i == id),
        Duration::from_secs(10),
    );
}

#[test]
fn only_the_window_hangs_a_session_on_a_post_and_only_on_one_that_exists() {
    let d = daemon();
    let mut c = d.client();
    let key = c.create("tarefa-um", &d.work_str());
    let mut s = Stranger::connect(&d.socket());
    s.send(
        2,
        Request::CompanyAssign {
            key: key.clone(),
            post: Some("loja-codigo".into()),
            nonce: String::new(),
            by: None,
        },
    );
    assert_eq!(
        reply_error(&s.reply(2)).as_deref(),
        Some("Só a janela do Argos mexe nos postos da empresa.")
    );
    let unknown = c.request(Request::CompanyAssign {
        key: key.clone(),
        post: Some("nao-existe".into()),
        nonce: String::new(),
        by: None,
    });
    assert_eq!(
        reply_error(&unknown).as_deref(),
        Some("Esse posto não existe na empresa deste perfil.")
    );
    let ok = c.request(Request::CompanyAssign {
        key: key.clone(),
        post: Some("loja-codigo".into()),
        nonce: String::new(),
        by: None,
    });
    assert_eq!(reply_error(&ok), None);
    let (view, _) = company(&mut c);
    assert_eq!(view.unwrap().sectors[0].posts[1].tasks, [key]);
}

#[test]
fn hanging_a_session_closes_and_resizes_nothing_and_the_post_survives_a_restart() {
    let mut d = daemon();
    let mut c = d.client();
    let (key, _) = c.start_session("tarefa-um", &d.work_str());
    let resizes = |c: &mut TestClient, key: &str| {
        c.send(Request::Raw { key: key.into() });
        match c.next_matching(
            |m| matches!(m, Message::Raw { .. }),
            Duration::from_secs(10),
        ) {
            Message::Raw { events, .. } => events
                .iter()
                .filter(|e| matches!(e, RawEvent::Resize { .. }))
                .count(),
            _ => unreachable!(),
        }
    };
    let before = resizes(&mut c, &key);
    let ok = c.request(Request::CompanyAssign {
        key: key.clone(),
        post: Some("loja-codigo".into()),
        nonce: String::new(),
        by: None,
    });
    assert_eq!(reply_error(&ok), None);
    assert_eq!(resizes(&mut c, &key), before);
    let still = c.next_sessions(|s| s.iter().any(|v| v.key == key));
    assert!(still.iter().find(|v| v.key == key).unwrap().open);
    drop(c);
    d.restart();
    let mut c = d.client();
    let (view, _) = company(&mut c);
    assert_eq!(
        view.unwrap().sectors[0].posts[1].tasks,
        Vec::<String>::new(),
        "a closed task is not on the map"
    );
    let on_disk = fs::read_to_string(d.paths.home.join("sessions.json")).unwrap();
    assert!(on_disk.contains("\"post\":\"loja-codigo\""), "{on_disk}");
}

#[test]
fn the_state_line_of_a_turn_comes_with_the_map() {
    let d = daemon();
    let mut c = d.client();
    let (key, _) = c.start_session("loja-codigo", &d.work_str());
    let file = d.paths.home.join("turno.md");
    fs::write(
        &file,
        "Feito.\n\n> **Estado:** esperando · frente: a vitrine · próximo: o ok dele · espera: ele · prova: vi\n",
    )
    .unwrap();
    c.input(
        &key,
        &format!(
            "turn {} {} {key} c-inventada {}\r",
            env!("CARGO_BIN_EXE_argosd"),
            d.paths.home.display(),
            file.display()
        ),
    );
    c.wait_text(&key, "turn-exit:0");
    let (view, lines) = company(&mut c);
    let line = lines.get(&key).expect("the turn's state line");
    assert_eq!(
        (
            line.word.as_str(),
            line.front.as_deref(),
            line.wait.as_deref()
        ),
        ("esperando", Some("a vitrine"), Some("ele"))
    );
    assert_eq!(view.unwrap().waiting, [key]);
}

#[test]
fn a_session_at_a_question_with_no_line_is_not_stuck_and_one_that_fell_is() {
    let d = daemon();
    let mut c = d.client();
    let (key, pid) = c.start_session("loja-codigo", &d.work_str());
    let waits_for = |c: &mut TestClient, why: &str| {
        write_janus(&d.paths.janus_dir, CONVERSATION, "waiting", Some(why), pid);
        c.next_sessions(|s| {
            s.iter().any(|v| {
                v.key == key
                    && v.activity == Some(Activity::Waiting)
                    && v.reason.as_deref() == Some(why)
            })
        });
    };
    waits_for(&mut c, "question");
    assert!(company(&mut c).0.unwrap().stuck.is_empty());
    // The same state with another reason: the turn ended in a failure, and it never said a line.
    waits_for(&mut c, "failed");
    assert_eq!(company(&mut c).0.unwrap().stuck, [key]);
}

#[test]
fn a_session_just_born_that_rests_with_no_line_is_not_stuck() {
    // Seen after the restart of 25/11 at 11:33: the sessions the Retomar todas brought back rested
    // with no line yet (the lines live in memory), and the map drew all of them as stuck. A session
    // gets two hours from its birth (`company::stuck_alone`).
    let d = daemon();
    let mut c = d.client();
    let (key, pid) = c.start_session("loja-codigo", &d.work_str());
    // it rests after its first turn
    write_janus(
        &d.paths.janus_dir,
        CONVERSATION,
        "waiting",
        Some("finished"),
        pid,
    );
    c.next_sessions(|s| {
        s.iter()
            .any(|v| v.key == key && v.activity == Some(Activity::Idle))
    });
    // Mutation: the birth not handed to the map -> stuck is [key].
    assert!(company(&mut c).0.unwrap().stuck.is_empty());
}

fn send_turn(d: &TestDaemon, c: &mut TestClient, key: &str, text: &str) {
    let file = d.paths.home.join("turno.md");
    fs::write(&file, text).unwrap();
    c.input(
        key,
        &format!(
            "turn {} {} {key} c-inventada {}\r",
            env!("CARGO_BIN_EXE_argosd"),
            d.paths.home.display(),
            file.display()
        ),
    );
    c.wait_text(key, "turn-exit:0");
}

#[test]
fn the_effective_line_outlives_the_ten_saved_answers() {
    let d = daemon();
    let mut c = d.client();
    let (key, _) = c.start_session("loja-codigo", &d.work_str());
    send_turn(
        &d,
        &mut c,
        &key,
        "> **Estado:** feito · frente: a vitrine · prova: vi",
    );
    let original = company(&mut c).1[&key].clone();
    for _ in 0..10 {
        send_turn(&d, &mut c, &key, "> **Estado:** igual");
    }
    let (view, lines) = company(&mut c);
    assert_eq!(lines.get(&key), Some(&original));
    let view = view.unwrap();
    assert!(view.stuck.is_empty());
    assert_eq!(view.done, [key]);
}

#[test]
fn the_map_reads_the_footer_beyond_the_saved_answer_prefix() {
    let d = daemon();
    let mut c = d.client();
    let (key, _) = c.start_session("loja-codigo", &d.work_str());
    let text = format!(
        "{}\n\n> **Estado:** esperando · frente: a vitrine · próximo: o ok · espera: ele",
        "x".repeat(32 * 1024)
    );
    send_turn(&d, &mut c, &key, &text);
    let (view, lines) = company(&mut c);
    assert_eq!(
        lines.get(&key).and_then(|l| l.next.as_deref()),
        Some("o ok")
    );
    assert_eq!(view.unwrap().waiting, [key]);
}

#[test]
fn a_session_already_on_a_post_is_not_moved_by_who_opens_nothing() {
    let d = daemon();
    let mut c = d.client();
    let holder = c.create("loja-codigo", &d.work_str());
    let chief = c.create("loja-chefe", &d.work_str());
    let task = c.create("tarefa-um", &d.work_str());
    hang(&mut c, &task, &holder);
    hang(&mut c, &task, &chief);
    let (view, _) = company(&mut c);
    let view = view.unwrap();
    assert_eq!(view.sectors[0].posts[1].tasks, [task]);
    assert_eq!(view.sectors[0].posts[0].tasks, Vec::<String>::new());
}

/// A second conversation, the one a session's window sent into Claude Code's background.
const FORKED: &str = "2d4f6a8c-0e1b-4d3f-9a5c-7e9b1d3f5a70";

/// Calls `tool` of `argosd mcp` from inside the session `key`, as Claude Code does there: the
/// text of the answer and whether it is an error.
fn tool_inside(
    d: &TestDaemon,
    c: &mut TestClient,
    key: &str,
    tool: &str,
    args: serde_json::Value,
) -> (String, bool) {
    let call = support::mcp_inside(d, c, key, tool, args, None);
    support::mcp_result(&call, Duration::from_secs(10))
}

fn assign(session: &str, post: Option<&str>) -> serde_json::Value {
    match post {
        Some(post) => serde_json::json!({"session": session, "post": post}),
        None => serde_json::json!({"session": session}),
    }
}

#[test]
fn a_chief_hangs_and_releases_from_inside_itself_only_within_its_sector() {
    let d = daemon();
    let mut c = d.client();
    let (chief, _) = c.start_session("loja-chefe", &d.work_str());
    let task = c.create("tarefa-um", &d.work_str());
    let (text, error) = tool_inside(
        &d,
        &mut c,
        &chief,
        "argos_company_assign",
        assign("tarefa-um", Some("loja-codigo")),
    );
    assert_eq!(
        (text.as_str(), error),
        ("Pendurada: tarefa-um no posto loja-codigo.", false)
    );
    let (view, _) = company(&mut c);
    assert_eq!(
        view.unwrap().sectors[0].posts[1].tasks,
        std::slice::from_ref(&task)
    );
    let (text, _) = tool_inside(&d, &mut c, &chief, "argos_company", serde_json::json!({}));
    assert!(
        text.starts_with("Setor A loja (loja), desligado:"),
        "{text}"
    );
    assert!(
        text.contains("- posto loja-codigo (codigo): a contratar; tarefas: tarefa-um"),
        "{text}"
    );
    let (text, error) = tool_inside(
        &d,
        &mut c,
        &chief,
        "argos_company_assign",
        assign("tarefa-um", Some("balcao-teste")),
    );
    assert_eq!(
        (text.as_str(), error),
        ("Um chefe só mexe nos postos do setor dele: loja.", true)
    );
    let (text, error) = tool_inside(
        &d,
        &mut c,
        &chief,
        "argos_company_assign",
        assign("tarefa-um", None),
    );
    assert_eq!(
        (text.as_str(), error),
        ("Solta para a bancada: tarefa-um.", false)
    );
    let (view, _) = company(&mut c);
    assert!(view.unwrap().bench.contains(&task));
}

#[test]
fn a_session_that_holds_no_chief_post_only_reads_the_company() {
    let d = daemon();
    let mut c = d.client();
    let (other, _) = c.start_session("tarefa-dois", &d.work_str());
    c.create("tarefa-um", &d.work_str());
    let (text, error) = tool_inside(
        &d,
        &mut c,
        &other,
        "argos_company_assign",
        assign("tarefa-um", Some("loja-codigo")),
    );
    assert_eq!(
        (text.as_str(), error),
        (
            "Só a central e o chefe do setor mudam a empresa deste perfil.",
            true
        )
    );
    let (text, error) = tool_inside(&d, &mut c, &other, "argos_company", serde_json::json!({}));
    assert!(!error, "{text}");
    let (view, _) = company(&mut c);
    assert!(view.unwrap().sectors[0].posts[1].tasks.is_empty());
}

#[test]
fn the_central_hangs_a_session_on_a_service_from_inside_itself() {
    let d = TestDaemon::start(Opts {
        central: true,
        table: Some(format!("{PROFILE}\t{{root}}/work\npadrao\t{PROFILE}\n")),
        company_json: Some(COMPANY.into()),
        ..Opts::default()
    });
    let mut c = d.client();
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.central && v.open));
    let central = sessions.iter().find(|v| v.central).unwrap().key.clone();
    // The process opened the central, not this client: its screen comes with an attach.
    c.attach(&central, 80, 24);
    let task = c.create("tarefa-um", &d.work_str());
    let (text, error) = tool_inside(
        &d,
        &mut c,
        &central,
        "argos_company_assign",
        assign("tarefa-um", Some("balcao-teste")),
    );
    assert_eq!(
        (text.as_str(), error),
        ("Pendurada: tarefa-um no posto balcao-teste.", false)
    );
    let (view, _) = company(&mut c);
    assert_eq!(view.unwrap().services[0].tasks, [task]);
}

#[test]
fn a_request_that_says_it_comes_from_a_session_but_comes_from_outside_it_is_refused() {
    let d = daemon();
    let mut c = d.client();
    let (chief, _) = c.start_session("loja-chefe", &d.work_str());
    let key = c.create("tarefa-um", &d.work_str());
    let asked = |by: &str| Request::CompanyAssign {
        key: key.clone(),
        post: Some("loja-codigo".into()),
        nonce: String::new(),
        by: Some(by.into()),
    };
    // The window too: a request with `by` speaks for that session, not for the window.
    for by in [chief.as_str(), "nao-existe"] {
        assert_eq!(
            reply_error(&c.request(asked(by))).as_deref(),
            Some("Só uma sessão do Argos muda a empresa, e de dentro dela.")
        );
    }
    let mut s = Stranger::connect(&d.socket());
    s.send(2, asked(&chief));
    assert_eq!(
        reply_error(&s.reply(2)).as_deref(),
        Some("Só uma sessão do Argos muda a empresa, e de dentro dela.")
    );
    let (view, _) = company(&mut c);
    assert!(view.unwrap().sectors[0].posts[1].tasks.is_empty());
}

#[test]
fn a_chief_whose_conversation_went_to_the_background_is_refused_even_from_inside_its_tree() {
    // Claude Code may start its background daemon as a child of the session that sent the
    // conversation there (defect of 18/11), so the worker, and a server it starts, run inside the
    // row's own process tree. The row then follows a conversation it no longer runs: its company
    // requests are refused like any from outside, with the worker inside the tree or not.
    let d = TestDaemon::start(Opts {
        table: Some(format!(
            "{PROFILE}\t{{root}}/work\nclaude\t{PROFILE}\t{{root}}/.claude-x\npadrao\t{PROFILE}\n"
        )),
        company_json: Some(COMPANY.into()),
        ..Opts::default()
    });
    let mut c = d.client();
    let (chief, pid) = c.start_session("loja-chefe", &d.work_str());
    write_janus(&d.paths.janus_dir, CONVERSATION, "working", None, pid);
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter()
            .any(|v| v.key == chief && v.claude_session_id.as_deref() == Some(CONVERSATION))
    });
    c.create("tarefa-um", &d.work_str());
    // The worker: a child of the session's own process, as the daemon's would be.
    c.input(&chief, "inner\r");
    c.wait_text(&chief, "inner:");
    let screen = String::from_utf8_lossy(&c.attach(&chief, 0, 0)).into_owned();
    let worker: u32 = screen
        .split("inner:")
        .nth(1)
        .and_then(|rest| rest.split(|ch: char| !ch.is_ascii_digit()).next())
        .and_then(|n| n.parse().ok())
        .expect("the inner pid");
    let home = d.paths.user_home.join(".claude-x");
    fs::create_dir_all(home.join("daemon")).unwrap();
    let roster = serde_json::json!({"proto": 1, "workers": {"w1": {
        "sessionId": FORKED, "replPid": worker, "cwd": d.work_str(),
        "dispatch": {"sessionId": FORKED, "source": "slash",
                     "launch": {"mode": "resume", "fork": true,
                                "sessionId": format!("{}/projects/p/{CONVERSATION}.jsonl", home.display())}},
    }}});
    fs::write(home.join("daemon/roster.json"), roster.to_string()).unwrap();
    let (mut spare, mut record) = left_behind(&chief, FORKED);
    spare.kill().unwrap();
    spare.wait().unwrap();
    record["pid"] = serde_json::json!(worker);
    record["cwd"] = serde_json::json!(d.work_str());
    record["updated_at"] = serde_json::json!("2026-10-28T22:00:00Z");
    fs::write(
        d.paths.janus_dir.join(format!("claude-code-{FORKED}.json")),
        record.to_string(),
    )
    .unwrap();
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter().any(|v| v.key == chief && v.forked)
    });
    let (text, error) = tool_inside(
        &d,
        &mut c,
        &chief,
        "argos_company_assign",
        assign("tarefa-um", Some("loja-codigo")),
    );
    assert_eq!(
        (text.as_str(), error),
        (
            "Só uma sessão do Argos muda a empresa, e de dentro dela.",
            true
        )
    );
    let (view, _) = company(&mut c);
    assert!(view.unwrap().sectors[0].posts[1].tasks.is_empty());
}

#[test]
fn a_call_from_under_a_background_worker_inside_a_chiefs_tree_is_refused() {
    // Claude Code's background daemon may be born inside a session (defect of 18/11) and run
    // there a worker for another row's conversation, with the ARGOS_SESSION of the session that
    // started it: the row is not forked, and the worker's call would speak for it (review of
    // #129). Any roster worker between the caller and the session makes the call not the
    // session's.
    let d = TestDaemon::start(Opts {
        table: Some(format!(
            "{PROFILE}\t{{root}}/work\nclaude\t{PROFILE}\t{{root}}/.claude-x\npadrao\t{PROFILE}\n"
        )),
        company_json: Some(COMPANY.into()),
        ..Opts::default()
    });
    let mut c = d.client();
    let (chief, _) = c.start_session("loja-chefe", &d.work_str());
    c.create("tarefa-um", &d.work_str());
    let gate = d.paths.home.join("gate");
    let call = support::mcp_inside(
        &d,
        &mut c,
        &chief,
        "argos_company_assign",
        assign("tarefa-um", Some("loja-codigo")),
        Some(&gate),
    );
    let worker = support::mcp_pid(&mut c, &chief, &call);
    let home = d.paths.user_home.join(".claude-x");
    fs::create_dir_all(home.join("daemon")).unwrap();
    let roster = serde_json::json!({"proto": 1, "workers": {"w1": {
        "sessionId": FORKED, "replPid": worker, "cwd": d.work_str(),
        "dispatch": {"sessionId": FORKED, "source": "slash",
                     "launch": {"mode": "resume", "fork": true,
                                "sessionId": format!("{}/projects/p/{CONVERSATION}.jsonl", home.display())}},
    }}});
    fs::write(home.join("daemon/roster.json"), roster.to_string()).unwrap();
    fs::write(&gate, "").unwrap();
    let (text, error) = support::mcp_result(&call, Duration::from_secs(10));
    assert_eq!(
        (text.as_str(), error),
        (
            "Só uma sessão do Argos muda a empresa, e de dentro dela.",
            true
        )
    );
    assert!(
        !TestClient::current(&d.socket())
            .iter()
            .any(|v| v.key == chief && v.forked)
    );
    let (view, _) = company(&mut c);
    assert!(view.unwrap().sectors[0].posts[1].tasks.is_empty());
}

#[test]
fn only_the_window_opens_a_row_with_a_posts_name() {
    // A row with a post's name is its occupant, and a cargo's is reborn every morning with the
    // cargo's model: from any Bash, `argosd open <post>` would hire with no ok of his (review of
    // #129). The window's "a contratar" still opens it, and argosd's own Ligar never comes this way.
    let refused = "O nome loja-codigo é de um posto da empresa: o ocupante de um posto abre com o ok dele, pela janela do Argos.";
    let d = daemon();
    let mut c = d.client();
    let mut s = Stranger::connect(&d.socket());
    s.send(
        2,
        Request::Create {
            name: "loja-codigo".into(),
            cwd: d.work_str(),
            resume: None,
            prompt: None,
            folders: vec![],
            nonce: String::new(),
            auto_title: false,
        },
    );
    assert_eq!(reply_error(&s.reply(2)).as_deref(), Some(refused));
    let (code, out) = cli(&d.paths.home, &["open", "balcao-teste", &d.work_str()]);
    assert_eq!(code, Some(1), "{out}");
    assert_eq!(
        out.trim(),
        "O nome balcao-teste é de um posto da empresa: o ocupante de um posto abre com o ok dele, pela janela do Argos."
    );
    assert!(
        !TestClient::current(&d.socket())
            .iter()
            .any(|v| v.name == "loja-codigo" || v.name == "balcao-teste")
    );
    let (code, out) = cli(&d.paths.home, &["open", "tarefa-um", &d.work_str()]);
    assert_eq!(code, Some(0), "{out}");
    let holder = c.create("loja-codigo", &d.work_str());
    let (view, _) = company(&mut c);
    assert_eq!(
        view.unwrap().sectors[0].posts[1].holder.as_deref(),
        Some(holder.as_str())
    );
}

#[test]
fn a_posts_name_is_refused_in_a_folder_of_another_profile_too() {
    // The name is one on the whole rail: a row named after a post of this profile's company,
    // opened in another profile's folder, would still be the one Ligar and the morning find
    // (security review of #130).
    let d = TestDaemon::start(Opts {
        table: Some(format!(
            "{PROFILE}\t{{root}}/work\noutro\t{{root}}/oficina\npadrao\t{PROFILE}\n"
        )),
        company_json: Some(COMPANY.into()),
        ..Opts::default()
    });
    let oficina = d.dir.path().join("oficina").display().to_string();
    let (code, out) = cli(&d.paths.home, &["open", "loja-chefe", &oficina]);
    assert_eq!(code, Some(1), "{out}");
    assert_eq!(
        out.trim(),
        "O nome loja-chefe é de um posto da empresa: o ocupante de um posto abre com o ok dele, pela janela do Argos."
    );
    assert!(
        !TestClient::current(&d.socket())
            .iter()
            .any(|v| v.name == "loja-chefe")
    );
}

#[test]
fn while_the_company_file_does_not_read_the_last_good_one_still_names_the_posts() {
    // A row made with a post's name while the file is broken would be the occupant once it reads
    // again, reborn in the morning (review of #130): argosd keeps the last file that read well,
    // from its start on.
    let d = TestDaemon::start(Opts {
        table: Some(format!("{PROFILE}\t{{root}}/work\npadrao\t{PROFILE}\n")),
        company_json: Some(COMPANY.into()),
        ..Opts::default()
    });
    // One create while the file reads well: argosd has read it by then, whether or not the read
    // at its start ran before this test went on (the socket is bound before it; review of #130).
    let (code, out) = cli(&d.paths.home, &["open", "tarefa-antes", &d.work_str()]);
    assert_eq!(code, Some(0), "{out}");
    let file = d.dir.path().join(".config/perfis/empresa.json");
    fs::write(&file, "{ meio escrito").unwrap();
    let (code, out) = cli(&d.paths.home, &["open", "loja-codigo", &d.work_str()]);
    assert_eq!(code, Some(1), "{out}");
    assert_eq!(
        out.trim(),
        "O nome loja-codigo é de um posto da empresa: o ocupante de um posto abre com o ok dele, pela janela do Argos."
    );
    let (code, out) = cli(&d.paths.home, &["open", "tarefa-um", &d.work_str()]);
    assert_eq!(code, Some(0), "{out}");
}

#[test]
fn the_read_at_argosds_start_names_the_posts_before_any_create() {
    // The seed of the last good read (`posts_text` in `serve`): a file broken before the first
    // create still has its posts named (the note of the review of #133). Any reply proves the
    // seed ran: argosd reads the file before it accepts its first connection.
    let d = TestDaemon::start(Opts {
        table: Some(format!("{PROFILE}\t{{root}}/work\npadrao\t{PROFILE}\n")),
        company_json: Some(COMPANY.into()),
        ..Opts::default()
    });
    let rail = TestClient::current(&d.socket());
    assert!(rail.iter().all(|v| v.name != "loja-codigo"));
    let file = d.dir.path().join(".config/perfis/empresa.json");
    fs::write(&file, "{ meio escrito").unwrap();
    let (code, out) = cli(&d.paths.home, &["open", "loja-codigo", &d.work_str()]);
    assert_eq!(code, Some(1), "{out}");
    assert_eq!(
        out.trim(),
        "O nome loja-codigo é de um posto da empresa: o ocupante de um posto abre com o ok dele, pela janela do Argos."
    );
}

#[test]
fn a_post_added_to_the_company_file_counts_as_soon_as_the_file_reads() {
    // The last good file is kept only while the file does not read: a new post in a file that
    // reads is a post from the next create on (review of #130).
    let d = TestDaemon::start(Opts {
        table: Some(format!("{PROFILE}\t{{root}}/work\npadrao\t{PROFILE}\n")),
        company_json: Some(COMPANY.into()),
        ..Opts::default()
    });
    let file = d.dir.path().join(".config/perfis/empresa.json");
    let grown = COMPANY.replace(
        r#"{"nome": "loja-codigo", "cargo": "codigo"}"#,
        r#"{"nome": "loja-codigo", "cargo": "codigo"}, {"nome": "loja-novo", "cargo": "codigo"}"#,
    );
    assert_ne!(grown, COMPANY);
    fs::write(&file, grown).unwrap();
    let (code, out) = cli(&d.paths.home, &["open", "loja-novo", &d.work_str()]);
    assert_eq!(code, Some(1), "{out}");
    assert!(
        out.contains("O nome loja-novo é de um posto da empresa"),
        "{out}"
    );
}
