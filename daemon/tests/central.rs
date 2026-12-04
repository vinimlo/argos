//! The central inside argos: opened at start unless the iTerm central lives, never back by
//! itself after it falls, and opened on request.

mod support;

use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::time::Duration;

use argos_core::proto::Request;
use argos_core::registry::Registry;
use support::{
    Opts, PROMPT_READY, TIMEOUT, TestClient, TestDaemon, alive, cli, comes_true_within,
    left_behind, now_ms, reply_error, reply_key, resume_everything, resume_profile_everything,
    stop_calls, view, write_janus, write_janus_with,
};

const ITERM_OPEN: &str = "A central do iTerm está aberta; feche-a antes.";
const CENTRAL_ELSEWHERE: &str = "A central de antes segue aberta fora do argos; feche-a lá antes.";
const CENTRAL_ARGS: &str = "args:-n central --allowedTools SendMessage";
const ID: &str = "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17";

const NO_TABLE: &str =
    "Sem a tabela de perfis (~/.config/perfis/raizes.tsv), nenhuma central abre.";

/// The central on, with a perfis table of one profile, as the shell needs to open anything.
fn central_on() -> Opts {
    Opts {
        central: true,
        table: Some("padrao\tworkspace\n".into()),
        ..Opts::default()
    }
}

/// Two profiles: the default and one made up, `oficina` (spec perfis §13), at `{root}/oficina`.
fn two_profiles() -> Opts {
    Opts {
        table: Some("oficina\t{root}/oficina\npadrao\tworkspace\n".into()),
        ..central_on()
    }
}

/// The profiles whose central is open, in the rail's order.
fn open_centrals(sessions: &[argos_core::proto::SessionView]) -> Vec<String> {
    sessions
        .iter()
        .filter(|v| v.central && v.open)
        .map(|v| v.profile.clone())
        .collect()
}

/// The key of a profile's central.
fn central_of(sessions: &[argos_core::proto::SessionView], profile: &str) -> String {
    sessions
        .iter()
        .find(|v| v.central && v.profile == profile)
        .unwrap_or_else(|| panic!("no central of {profile} in {sessions:?}"))
        .key
        .clone()
}

/// A port on loopback that nobody answers on yet.
fn silent_port() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}

/// A hub that came up: every request gets a 200, on a thread for the rest of the test.
fn hub_answers(addr: SocketAddr) {
    let hub = TcpListener::bind(addr).unwrap();
    std::thread::spawn(move || {
        for mut stream in hub.incoming().flatten() {
            let _ = stream.read(&mut [0; 1024]);
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
    });
}

fn alive_now() -> String {
    format!("{{\"at\":{},\"ended\":false}}", now_ms())
}

/// The central opened at start: attached, its fake running and beating. Its key and pid.
fn central_up(d: &TestDaemon, c: &mut TestClient) -> (String, u32) {
    let sessions = c.next_sessions(|_| true);
    let key = central_key(&sessions);
    let pid = view(&sessions, &key).pid.expect("the central's process");
    c.attach(&key, 100, 30);
    c.wait_text(&key, CENTRAL_ARGS);
    let beat = fs::read_to_string(d.paths.central_dir.join("alive")).unwrap();
    assert!(beat.contains("\"ended\":false"), "{beat}");
    (key, pid)
}

/// The central's key, from a list where it must be.
fn central_key(sessions: &[argos_core::proto::SessionView]) -> String {
    sessions
        .iter()
        .find(|v| v.central)
        .unwrap_or_else(|| panic!("no central in {sessions:?}"))
        .key
        .clone()
}

#[test]
fn the_central_waits_for_the_hub_and_opens_when_it_answers() {
    let addr = silent_port();
    let d = TestDaemon::start(Opts {
        hub: Some(format!("http://{addr}/health")),
        hub_wait_secs: 60,
        ..central_on()
    });
    let mut c = d.client();
    let sessions = c.next_sessions(|_| true);
    let key = central_key(&sessions);
    assert!(
        view(&sessions, &key).open,
        "its line is on the rail while it waits"
    );
    c.attach(&key, 100, 30);
    c.wait_text(&key, "Esperando o hub de MCP");
    assert!(
        !d.paths.workspace.join("env.txt").exists(),
        "claude began before the hub"
    );
    hub_answers(addr);
    c.wait_text(&key, CENTRAL_ARGS);
}

#[test]
fn a_dead_hub_never_leaves_him_without_a_central() {
    let d = TestDaemon::start(Opts {
        hub: Some(format!("http://{}/health", silent_port())),
        hub_wait_secs: 1,
        ..central_on()
    });
    let mut c = d.client();
    let sessions = c.next_sessions(|_| true);
    let key = central_key(&sessions);
    c.attach(&key, 100, 30);
    c.wait_text(&key, CENTRAL_ARGS);
}

#[test]
fn only_a_central_waits_for_the_hub() {
    let d = TestDaemon::start(Opts {
        hub: Some(format!("http://{}/health", silent_port())),
        hub_wait_secs: 60,
        ..Opts::default()
    });
    let mut c = d.client();
    let key = c.create("teste-um", &d.work_str());
    c.attach(&key, 100, 30);
    c.wait_text(&key, "args:");
}

#[test]
fn central_opens_at_start_with_its_env() {
    let d = TestDaemon::start(central_on());
    let mut c = d.client();
    let sessions = c.next_sessions(|_| true);
    let key = central_key(&sessions);
    let v = view(&sessions, &key);
    assert_eq!(
        (v.number, v.name.as_str(), v.central, v.open),
        (1, "central", true, true)
    );
    assert_eq!(v.cwd, d.paths.workspace.display().to_string());
    c.attach(&key, 100, 30);
    c.wait_text(&key, CENTRAL_ARGS);
    let env = fs::read_to_string(d.paths.workspace.join("env.txt")).unwrap();
    assert!(env.lines().any(|l| l == "CLAUDE_CENTRAL=1"), "{env}");
    assert!(
        !env.lines()
            .any(|l| l.starts_with("CLAUDE_CODE_CHILD_SESSION=")),
        "{env}"
    );
}

#[test]
fn central_not_opened_while_iterm_central_alive() {
    let d = TestDaemon::start(Opts {
        central_alive: Some(alive_now()),
        ..central_on()
    });
    let mut c = d.client();
    assert!(c.next_sessions(|_| true).is_empty());
    std::thread::sleep(Duration::from_millis(300));
    assert!(TestClient::current(&d.socket()).is_empty());
    assert!(!d.paths.workspace.join("env.txt").exists());
}

#[test]
fn central_opens_when_the_iterm_heartbeat_is_old_or_ended() {
    for heartbeat in [
        format!("{{\"at\":{},\"ended\":false}}", now_ms() - 91_000),
        format!("{{\"at\":{},\"ended\":true}}", now_ms()),
        "not json".to_string(),
    ] {
        let d = TestDaemon::start(Opts {
            central_alive: Some(heartbeat.clone()),
            ..central_on()
        });
        let sessions = d.client().next_sessions(|_| true);
        let key = central_key(&sessions);
        assert!(view(&sessions, &key).open, "{heartbeat}");
    }
}

#[test]
fn central_fall_stays_closed() {
    let d = TestDaemon::start(central_on());
    let mut c = d.client();
    let key = central_key(&c.next_sessions(|_| true));
    c.attach(&key, 100, 30);
    c.wait_text(&key, CENTRAL_ARGS);
    c.input(&key, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == key && !v.open));
    std::thread::sleep(Duration::from_secs(1));
    let sessions = TestClient::current(&d.socket());
    let v = view(&sessions, &key);
    assert_eq!((v.open, v.pid), (false, None));
    // It never leaves the rail either.
    let dismiss = c.request(Request::Dismiss {
        key: key.clone(),
        force: false,
    });
    assert_eq!(
        reply_error(&dismiss).as_deref(),
        Some("A central não sai do trilho.")
    );
}

#[test]
fn open_central_refuses_while_iterm_central_alive() {
    let d = TestDaemon::start(Opts {
        central_alive: Some(alive_now()),
        ..central_on()
    });
    let mut c = d.client();
    let reply = c.request(Request::OpenCentral { profile: None });
    assert_eq!(reply_error(&reply).as_deref(), Some(ITERM_OPEN));
    assert_eq!(
        cli(&d.paths.home, &["open-central"]),
        (Some(1), format!("{ITERM_OPEN}\n"))
    );
    assert!(TestClient::current(&d.socket()).is_empty());
    // The iTerm central closed: now it opens here, number 1, with its command.
    fs::write(
        d.paths.central_dir.join("alive"),
        format!("{{\"at\":{},\"ended\":true}}", now_ms()),
    )
    .unwrap();
    assert_eq!(
        cli(&d.paths.home, &["open-central"]),
        (Some(0), String::new())
    );
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.central && v.open));
    let key = central_key(&sessions);
    assert_eq!(view(&sessions, &key).number, 1);
    c.attach(&key, 100, 30);
    c.wait_text(&key, CENTRAL_ARGS);
    // Open already: asking again changes nothing.
    let again = c.request(Request::OpenCentral { profile: None });
    assert_eq!(reply_error(&again), None);
}

#[test]
fn open_central_reopens_a_fallen_central() {
    let d = TestDaemon::start(central_on());
    let mut c = d.client();
    // It fell without saying it ended: its heartbeat is still fresh, and it is its own.
    let (key, _) = central_up(&d, &mut c);
    c.input(&key, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == key && !v.open));
    let reply = c.request(Request::OpenCentral { profile: None });
    assert_eq!(reply_error(&reply), None);
    c.wait_text(&key, CENTRAL_ARGS);
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.key == key && v.open));
    assert_eq!(view(&sessions, &key).number, 1);
}

#[test]
fn open_central_is_refused_when_the_central_is_off() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let reply = c.request(Request::OpenCentral { profile: None });
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some("Este processo de fundo não abre a central (ARGOS_CENTRAL=off).")
    );
    assert!(TestClient::current(&d.socket()).is_empty());
}

#[test]
fn central_opens_at_start_over_the_heartbeat_its_last_life_left() {
    // The earlier argosd stopped with its central open (a restart, a crash): the fresh heartbeat
    // is that central's, which died with it.
    let mut before = Registry::default();
    before.ensure_central("antes".into(), "{root}/workspace", 10, |r| r.central);
    let d = TestDaemon::start(Opts {
        sessions_json: Some(before.to_json()),
        central_alive: Some(format!("{{\"at\":{},\"ended\":false}}", now_ms() - 2_000)),
        ..central_on()
    });
    let v = view(&d.client().next_sessions(|_| true), "antes").clone();
    assert!(v.central && v.open, "{v:?}");
    // Its central had fallen long before: the fresh heartbeat is the iTerm one's.
    let mut fell = Registry::default();
    fell.ensure_central("antes".into(), "{root}/workspace", 10, |r| r.central);
    fell.close("antes", 20);
    let d = TestDaemon::start(Opts {
        sessions_json: Some(fell.to_json()),
        central_alive: Some(alive_now()),
        ..central_on()
    });
    assert!(!view(&d.client().next_sessions(|_| true), "antes").open);
    assert!(!d.paths.workspace.join("env.txt").exists());
}

#[test]
fn a_central_of_argos_alive_outside_it_holds_the_line_until_it_closes() {
    // The restart of 08/11: the central's Claude Code had moved into Claude Code's own background
    // process (its remote control), which outlived argosd, and it beat into the same file.
    let mut before = Registry::default();
    before.ensure_central("antes".into(), "{root}/workspace", 10, |r| r.central);
    let (mut old, record) = left_behind("antes", ID);
    let d = TestDaemon::start(Opts {
        sessions_json: Some(before.to_json()),
        central_alive: Some(format!("{{\"at\":{},\"ended\":false}}", now_ms() - 2_000)),
        janus: vec![record],
        ..central_on()
    });
    let mut c = d.client();
    assert!(!view(&c.next_sessions(|_| true), "antes").open);
    // It beats on, after the restart: the beat is not argos's.
    std::thread::sleep(Duration::from_millis(1_100));
    fs::write(d.paths.central_dir.join("alive"), alive_now()).unwrap();
    let reply = c.request(Request::OpenCentral { profile: None });
    assert_eq!(reply_error(&reply).as_deref(), Some(CENTRAL_ELSEWHERE));
    std::thread::sleep(Duration::from_millis(400));
    assert!(!view(&TestClient::current(&d.socket()), "antes").open);
    assert!(!d.paths.workspace.join("env.txt").exists());
    // No roster ties it: it may be open in a terminal of his, and argos never stops it.
    assert!(stop_calls(&d).is_empty());
    // It closed, its process dead without saying it ended: the new central opens by itself, and
    // the beat the old one left is the line's own.
    old.kill().unwrap();
    old.wait().unwrap();
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter().any(|v| v.key == "antes" && v.open)
    });
    c.attach("antes", 100, 30);
    c.wait_text("antes", CENTRAL_ARGS);
}

const OLD: &str = "3c1d9e20-7a4b-4c5d-8e6f-1a2b3c4d5e6f";

#[test]
fn a_central_whose_own_conversation_runs_in_a_background_worker_stops_it_and_opens() {
    // 30/11, 15:20: at 12:17 a slash command sent the central's conversation into Claude Code's
    // background; the restart closed the window, the worker lived on, and the new central waited
    // for it with no end. Mutation: `hold` always `Wait` -> nothing is stopped and the central
    // never opens.
    let mut before = Registry::default();
    before.ensure_central("antes".into(), "{root}/workspace", 10, |r| r.central);
    before.link("antes", ID);
    let (mut worker, mut record) = left_behind("antes", ID);
    record["cwd"] = serde_json::json!("{root}/workspace");
    // The worker runs the central's conversation, a fork of the one the window had.
    let roster = serde_json::json!({"proto": 1, "workers": {&ID[..8]: {
        "sessionId": ID, "replPid": worker.id(), "cwd": "{root}/workspace",
        "dispatch": {"sessionId": ID, "source": "slash",
                     "launch": {"mode": "resume", "fork": true, "sessionId": OLD}},
    }}});
    let d = TestDaemon::start(Opts {
        sessions_json: Some(before.to_json()),
        // It beat as a central until now: the beat is the line's own.
        central_alive: Some(format!("{{\"at\":{},\"ended\":false}}", now_ms() - 2_000)),
        janus: vec![record],
        table: Some("claude\tpadrao\t{root}/.claude-x\npadrao\tworkspace\n".into()),
        files: vec![(".claude-x/daemon/roster.json", roster.to_string())],
        ..central_on()
    });
    let mut c = d.client();
    assert!(comes_true_within(Duration::from_secs(5), || {
        !stop_calls(&d).is_empty()
    }));
    let calls = stop_calls(&d);
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert!(calls[0].starts_with(&format!("{}|", &ID[..8])), "{calls:?}");
    assert!(!view(&TestClient::current(&d.socket()), "antes").open);
    // His "open the central" in the meantime hears what holds it, with no window to close.
    let reply = c.request(Request::OpenCentral { profile: None });
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some(
            "A central de antes seguia no fundo do Claude Code; o argos a está parando e abre a nova assim que ela sair."
        )
    );
    // His "retomar" on the central marks it arriving; the stop is not asked again.
    let reply = c.request(Request::Resume {
        key: "antes".into(),
    });
    assert_eq!(reply_error(&reply), None);
    // A stop is asked once, not at every look nor at each request.
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(stop_calls(&d).len(), 1);
    // `claude stop` ended it: the central opens, on that conversation, as his "retomar" asked.
    worker.kill().unwrap();
    worker.wait().unwrap();
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter().any(|v| v.key == "antes" && v.open)
    });
    c.attach("antes", 100, 30);
    c.wait_text("antes", &format!("args:--resume {ID} -n central"));
}

/// The central of `before`'s registry, with its conversation `ID` in a worker (a fork of `OLD`),
/// plus what `extra` adds to the roster's workers and the Janus records; the Opts to start with.
fn central_in_background(
    before: &Registry,
    worker: &std::process::Child,
    extra: Vec<(String, serde_json::Value, serde_json::Value)>,
) -> Opts {
    let (mut spare, mut record) = left_behind("antes", ID);
    spare.kill().unwrap();
    spare.wait().unwrap();
    record["pid"] = serde_json::json!(worker.id());
    record["cwd"] = serde_json::json!("{root}/workspace");
    let mut workers = serde_json::Map::new();
    workers.insert(
        ID[..8].to_string(),
        serde_json::json!({
            "sessionId": ID, "replPid": worker.id(), "cwd": "{root}/workspace",
            "dispatch": {"sessionId": ID, "source": "slash",
                         "launch": {"mode": "resume", "fork": true, "sessionId": OLD}},
        }),
    );
    let mut janus = vec![record];
    for (short, w, rec) in extra {
        workers.insert(short, w);
        janus.push(rec);
    }
    let roster = serde_json::json!({"proto": 1, "workers": workers});
    Opts {
        sessions_json: Some(before.to_json()),
        central_alive: Some(format!("{{\"at\":{},\"ended\":false}}", now_ms() - 2_000)),
        janus,
        table: Some("claude\tpadrao\t{root}/.claude-x\npadrao\tworkspace\n".into()),
        files: vec![(".claude-x/daemon/roster.json", roster.to_string())],
        ..central_on()
    }
}

fn sleeper() -> std::process::Child {
    std::process::Command::new("/bin/sleep")
        .arg("30")
        .spawn()
        .unwrap()
}

#[test]
fn another_line_s_worker_named_after_the_central_does_not_hold_it() {
    // The topology of 30/11: the central started Claude Code's daemon, so the spares carry its
    // `ARGOS_SESSION`. Another line sent its conversation there too: that worker names the
    // central, and is the other line's. The central stops only its own worker and opens with the
    // other one alive. Mutation: no discount of the other line's worker -> the central waits.
    const OTHER: &str = "7d6c5b4a-3928-4170-8f6e-5d4c3b2a1908";
    const OTHER_FORK: &str = "4e3d2c1b-0a9f-4e8d-b7c6-a5b4c3d2e1f0";
    let mut before = Registry::default();
    before.ensure_central("antes".into(), "{root}/workspace", 10, |r| r.central);
    before.link("antes", ID);
    // Closed now: a row closed past the retention would leave the rail at start.
    let now = (now_ms() / 1000) as i64;
    before
        .add("outra".into(), "outra", "{root}/work", now)
        .unwrap();
    before.link("outra", OTHER);
    before.close("outra", now);
    let mut own = sleeper();
    let mut theirs = sleeper();
    let (mut spare, mut rec) = left_behind("antes", OTHER_FORK);
    spare.kill().unwrap();
    spare.wait().unwrap();
    rec["pid"] = serde_json::json!(theirs.id());
    rec["cwd"] = serde_json::json!("{root}/work");
    let w = serde_json::json!({
        "sessionId": OTHER_FORK, "replPid": theirs.id(), "cwd": "{root}/work",
        "dispatch": {"sessionId": OTHER_FORK, "source": "slash",
                     "launch": {"mode": "resume", "fork": true, "sessionId": OTHER}},
    });
    let d = TestDaemon::start(central_in_background(
        &before,
        &own,
        vec![(OTHER_FORK[..8].to_string(), w, rec)],
    ));
    let mut c = d.client();
    assert!(comes_true_within(Duration::from_secs(5), || {
        !stop_calls(&d).is_empty()
    }));
    std::thread::sleep(Duration::from_millis(500));
    let calls = stop_calls(&d);
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert!(calls[0].starts_with(&format!("{}|", &ID[..8])), "{calls:?}");
    own.kill().unwrap();
    own.wait().unwrap();
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter().any(|v| v.key == "antes" && v.open)
    });
    assert!(
        alive(theirs.id()),
        "the other line's worker is never stopped"
    );
    theirs.kill().unwrap();
    theirs.wait().unwrap();
}

#[test]
fn a_stop_that_keeps_failing_is_given_up_and_named_for_him() {
    // A `claude stop` that fails three times in a row is not asked a fourth time, and the central
    // no longer says argos is stopping it: it names the `claude stop` for him. Mutation: no limit
    // of tries -> a fourth call; no give-up reply -> "o argos a está parando".
    let mut before = Registry::default();
    before.ensure_central("antes".into(), "{root}/workspace", 10, |r| r.central);
    before.link("antes", ID);
    let mut worker = sleeper();
    let mut opts = central_in_background(&before, &worker, Vec::new());
    opts.files.push(("stop-falha", String::new()));
    let d = TestDaemon::start(opts);
    let mut c = d.client();
    // Three tries, 3 s apart.
    assert!(comes_true_within(Duration::from_secs(12), || {
        stop_calls(&d).len() >= 3
    }));
    std::thread::sleep(Duration::from_millis(4_000));
    assert_eq!(stop_calls(&d).len(), 3, "{:?}", stop_calls(&d));
    let reply = c.request(Request::OpenCentral { profile: None });
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some(
            "A central de antes segue no fundo do Claude Code, e o argos não conseguiu pará-la; pare-a com `claude stop f2a9c4e7`."
        )
    );
    assert!(!view(&TestClient::current(&d.socket()), "antes").open);
    // He stops it himself: the central opens.
    worker.kill().unwrap();
    worker.wait().unwrap();
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter().any(|v| v.key == "antes" && v.open)
    });
}

#[test]
fn a_central_of_argos_alive_outside_it_holds_the_new_morning_too() {
    // The morning of 09/11: argos's own central gave way, and the one alive outside kept beating.
    let d = TestDaemon::start(Opts {
        central_morning: Some(morning_in(2)),
        ..central_on()
    });
    let mut c = d.client();
    let (key, pid) = central_up(&d, &mut c);
    let (mut old, record) = left_behind(&key, "c3b1e8d2-5a4f-4e6b-8c7d-9f0a1b2c3d4e");
    fs::write(
        d.paths
            .janus_dir
            .join("claude-code-c3b1e8d2-5a4f-4e6b-8c7d-9f0a1b2c3d4e.json"),
        record.to_string(),
    )
    .unwrap();
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("finished"), pid);
    c.next_sessions_within(Duration::from_secs(10), |s| {
        s.iter().any(|v| v.key == key && !v.open)
    });
    std::thread::sleep(Duration::from_millis(600));
    assert!(!view(&TestClient::current(&d.socket()), &key).open);
    old.kill().unwrap();
    old.wait().unwrap();
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter()
            .any(|v| v.key == key && v.open && v.pid.is_some_and(|p| p != pid))
    });
}

#[test]
fn a_central_ended_while_working_opens_again() {
    let d = TestDaemon::start(central_on());
    let mut c = d.client();
    let (key, _) = central_up(&d, &mut c);
    // Not at rest (no Janus record yet): End hangs it up, and it says nothing of having ended.
    let end = c.request(Request::End {
        key: key.clone(),
        force: false,
    });
    assert_eq!(reply_error(&end), None);
    c.next_sessions(|s| s.iter().any(|v| v.key == key && !v.open));
    let reply = c.request(Request::OpenCentral { profile: None });
    assert_eq!(reply_error(&reply), None);
    c.wait_text(&key, CENTRAL_ARGS);
}

#[test]
fn the_fallen_central_resumes_over_its_own_heartbeat() {
    let d = TestDaemon::start(central_on());
    let mut c = d.client();
    let (key, pid) = central_up(&d, &mut c);
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("finished"), pid);
    c.next_sessions(|s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(ID))
    });
    c.input(&key, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == key && !v.open));
    let reply = c.request(Request::Resume { key: key.clone() });
    assert_eq!(reply_error(&reply), None);
    c.wait_text(
        &key,
        &format!("args:--resume {ID} -n central --allowedTools SendMessage"),
    );
}

#[test]
fn an_iterm_central_opened_after_ours_fell_is_respected() {
    let d = TestDaemon::start(central_on());
    let mut c = d.client();
    let (key, pid) = central_up(&d, &mut c);
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("finished"), pid);
    c.next_sessions(|s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(ID))
    });
    c.input(&key, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == key && !v.open));
    // Past the second it closed in, a heartbeat is no longer its own.
    std::thread::sleep(Duration::from_millis(1_100));
    fs::write(d.paths.central_dir.join("alive"), alive_now()).unwrap();
    for request in [
        Request::OpenCentral { profile: None },
        Request::Resume { key: key.clone() },
    ] {
        let reply = c.request(request);
        assert_eq!(reply_error(&reply).as_deref(), Some(ITERM_OPEN));
    }
    assert_eq!(reply_error(&resume_everything(&mut c)), None);
    assert!(!view(&TestClient::current(&d.socket()), &key).open);
}

#[test]
fn a_central_opens_in_every_profile() {
    let d = TestDaemon::start(two_profiles());
    let mut c = d.client();
    let sessions = c.next_sessions(|s| open_centrals(s).len() == 2);
    let mut found: Vec<_> = sessions
        .iter()
        .filter(|v| v.central)
        .map(|v| (v.profile.clone(), v.cwd.clone(), v.name.clone(), v.number))
        .collect();
    found.sort();
    let at = |folder: &str| d.dir.path().join(folder).display().to_string();
    assert_eq!(
        found,
        [
            ("oficina".into(), at("oficina"), "central".into(), 1),
            ("workspace".into(), at("workspace"), "central".into(), 1),
        ]
    );
}

#[test]
fn the_old_heartbeat_holds_only_the_default_central() {
    let d = TestDaemon::start(Opts {
        central_alive: Some(alive_now()),
        ..two_profiles()
    });
    let mut c = d.client();
    c.next_sessions(|s| open_centrals(s) == ["oficina"]);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        open_centrals(&TestClient::current(&d.socket())),
        ["oficina"]
    );
}

#[test]
fn a_beat_of_a_profile_holds_only_its_central() {
    let d = TestDaemon::start(Opts {
        profile_alive: Some(("oficina", alive_now())),
        ..two_profiles()
    });
    let mut c = d.client();
    c.next_sessions(|s| open_centrals(s) == ["workspace"]);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        open_centrals(&TestClient::current(&d.socket())),
        ["workspace"]
    );
}

#[test]
fn open_central_takes_the_profile() {
    let d = TestDaemon::start(Opts {
        profile_alive: Some(("oficina", alive_now())),
        ..two_profiles()
    });
    let mut c = d.client();
    c.next_sessions(|s| open_centrals(s) == ["workspace"]);
    fs::remove_file(d.paths.central_dir.join("oficina/alive")).unwrap();
    let (code, out) = cli(&d.paths.home, &["open-central", "oficina"]);
    assert_eq!(code, Some(0), "{out}");
    c.next_sessions(|s| open_centrals(s).len() == 2);
}

#[test]
fn with_no_table_no_central_opens() {
    let d = TestDaemon::start(Opts {
        central: true,
        ..Opts::default()
    });
    let mut c = d.client();
    c.start_session("sem-tabela", &d.work_str());
    assert!(open_centrals(&TestClient::current(&d.socket())).is_empty());
    let reply = c.request(Request::OpenCentral { profile: None });
    assert_eq!(reply_error(&reply).as_deref(), Some(NO_TABLE));
}

#[test]
fn a_central_of_a_removed_profile_never_counts_as_the_default() {
    let d = TestDaemon::start(two_profiles());
    let mut c = d.client();
    let sessions = c.next_sessions(|s| open_centrals(s).len() == 2);
    let (mine, other) = (
        central_of(&sessions, "workspace"),
        central_of(&sessions, "oficina"),
    );
    c.attach(&other, 100, 30);
    c.wait_text(&other, CENTRAL_ARGS);
    c.input(&other, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == other && !v.open));
    fs::write(
        d.dir.path().join(".config/perfis/raizes.tsv"),
        "padrao\tworkspace\n",
    )
    .unwrap();
    let reply = c.request(Request::OpenCentral { profile: None });
    assert_eq!(reply_key(&reply).as_deref(), Some(mine.as_str()));
    // Closed and its profile gone: the watch takes it off the rail (review I1).
    c.next_sessions(|s| s.iter().all(|v| v.key != other));
}

#[test]
fn a_central_whose_profile_left_is_never_resumed() {
    // Review I1: a central whose profile left the table falls under the default by its folder;
    // resumed, it would be a second central of the default. It is refused, and leaves the rail.
    let d = TestDaemon::start(two_profiles());
    let mut c = d.client();
    let sessions = c.next_sessions(|s| open_centrals(s).len() == 2);
    let other = central_of(&sessions, "oficina");
    let pid = view(&sessions, &other).pid.expect("its process");
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("finished"), pid);
    c.next_sessions(|s| view(s, &other).claude_session_id.as_deref() == Some(ID));
    rewrite_table(&d, "padrao\tworkspace\n");
    let refused = resume_profile_everything(&mut c, "workspace");
    assert_eq!(reply_error(&refused), None);
    c.attach(&other, 100, 30);
    c.wait_text(&other, CENTRAL_ARGS);
    c.input(&other, "/exit\r");
    c.next_sessions(|s| s.iter().all(|v| v.key != other));
    assert_eq!(
        open_centrals(&TestClient::current(&d.socket())),
        ["workspace"]
    );
}

/// Writes the perfis table of this home again; `{root}` is the temporary home.
fn rewrite_table(d: &TestDaemon, table: &str) {
    let text = table.replace("{root}", &d.dir.path().display().to_string());
    fs::write(d.dir.path().join(".config/perfis/raizes.tsv"), text).unwrap();
}

#[test]
fn a_central_whose_profile_left_takes_its_terminal_even_while_it_runs() {
    let d = TestDaemon::start(Opts {
        zsh: true,
        ..two_profiles()
    });
    let mut c = d.client();
    let sessions = c.next_sessions(|s| open_centrals(s).len() == 2);
    let other = central_of(&sessions, "oficina");
    c.terminal_open(&other, 120, 30);
    c.wait_shell(&other, PROMPT_READY);
    let shell = c.shell_pid(&other);
    c.terminal_input(&other, "sleep 30\r");
    assert!(
        comes_true_within(TIMEOUT, || d.terminal_runs(&other)),
        "sleep never led the terminal"
    );
    c.attach(&other, 100, 30);
    c.wait_text(&other, CENTRAL_ARGS);
    c.input(&other, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == other && !v.open));
    rewrite_table(&d, "padrao\tworkspace\n");
    // Its row is hidden in the window, so nobody could see or stop what its terminal runs: the
    // row leaves all the same, and its shell with it.
    assert!(
        comes_true_within(TIMEOUT, || !d.on_rail(&other)),
        "the row stayed while its terminal ran a command"
    );
    assert!(
        comes_true_within(TIMEOUT, || !alive(shell)),
        "the shell outlived its row"
    );
}

#[test]
fn a_profile_added_to_the_table_gets_its_central() {
    let d = TestDaemon::start(central_on());
    let mut c = d.client();
    c.next_sessions(|s| open_centrals(s) == ["workspace"]);
    rewrite_table(&d, "oficina\t{root}/oficina\npadrao\tworkspace\n");
    c.next_sessions(|s| open_centrals(s).len() == 2);
}

#[test]
fn a_fallen_central_is_not_reopened_by_the_table() {
    let d = TestDaemon::start(two_profiles());
    let mut c = d.client();
    let sessions = c.next_sessions(|s| open_centrals(s).len() == 2);
    let fallen = central_of(&sessions, "oficina");
    c.attach(&fallen, 100, 30);
    c.wait_text(&fallen, CENTRAL_ARGS);
    c.input(&fallen, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == fallen && !v.open));
    fs::create_dir(d.dir.path().join("terceira")).unwrap();
    rewrite_table(
        &d,
        "oficina\t{root}/oficina\nterceira\t{root}/terceira\npadrao\tworkspace\n",
    );
    let sessions = c.next_sessions(|s| open_centrals(s).contains(&"terceira".to_string()));
    assert!(!view(&sessions, &fallen).open);
}

#[test]
fn a_missing_root_is_tried_once_per_table() {
    let d = TestDaemon::start(central_on());
    let mut c = d.client();
    c.next_sessions(|s| open_centrals(s) == ["workspace"]);
    rewrite_table(&d, "sumida\t{root}/sumida\npadrao\tworkspace\n");
    std::thread::sleep(Duration::from_millis(600));
    // Tried and failed; the folder showing up later does not make the watch try again.
    fs::create_dir(d.dir.path().join("sumida")).unwrap();
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(
        open_centrals(&TestClient::current(&d.socket())),
        ["workspace"]
    );
    // A new table is a new try.
    rewrite_table(
        &d,
        "sumida\t{root}/sumida\noficina\t{root}/oficina\npadrao\tworkspace\n",
    );
    c.next_sessions(|s| open_centrals(s).len() == 3);
}

#[test]
fn a_table_removed_leaves_the_centrals_open_and_opens_none() {
    // Review M5: the table removed while argosd runs, with the central on.
    let d = TestDaemon::start(two_profiles());
    let mut c = d.client();
    c.next_sessions(|s| open_centrals(s).len() == 2);
    fs::remove_file(d.dir.path().join(".config/perfis/raizes.tsv")).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(open_centrals(&TestClient::current(&d.socket())).len(), 2);
    let reply = c.request(Request::OpenCentral {
        profile: Some("oficina".into()),
    });
    assert_eq!(reply_error(&reply).as_deref(), Some(NO_TABLE));
}

#[test]
fn a_central_with_no_written_role_does_not_open_and_says_why() {
    // Review M8: the role file moved, every central would exit at birth with nothing said.
    let d = TestDaemon::start(Opts {
        no_role: true,
        ..central_on()
    });
    let mut c = d.client();
    c.start_session("sem-papel", &d.work_str());
    assert!(open_centrals(&TestClient::current(&d.socket())).is_empty());
    let reply = c.request(Request::OpenCentral { profile: None });
    let role = d
        .dir
        .path()
        .join("workspace/infra/perfis/base/papeis/central.md");
    assert_eq!(
        reply_error(&reply),
        Some(format!(
            "O papel da central não está em {}.",
            role.display()
        ))
    );
}

/// Local time minus UTC now, in seconds, as `date` says.
fn utc_offset() -> i64 {
    let out = std::process::Command::new("date")
        .arg("+%z")
        .output()
        .unwrap();
    let z = String::from_utf8(out.stdout).unwrap();
    let z = z.trim();
    let sign = if z.starts_with('-') { -1 } else { 1 };
    sign * (z[1..3].parse::<i64>().unwrap() * 3600 + z[3..5].parse::<i64>().unwrap() * 60)
}

/// A morning `secs` from now, in seconds after local midnight: a central born now is yesterday's
/// once it passes.
fn morning_in(secs: i64) -> i64 {
    (now_ms() as i64 / 1000 + utc_offset() + secs).rem_euclid(86_400)
}

#[test]
fn a_central_born_before_the_morning_gives_way_to_a_new_one_once_it_rests() {
    let d = TestDaemon::start(Opts {
        central_morning: Some(morning_in(2)),
        ..central_on()
    });
    let mut c = d.client();
    let (key, pid) = central_up(&d, &mut c);
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("finished"), pid);
    let sessions = c.next_sessions_within(Duration::from_secs(10), |s| {
        s.iter()
            .any(|v| v.key == key && v.open && v.pid.is_some_and(|p| p != pid))
    });
    let new = view(&sessions, &key);
    assert!(new.central && new.number == 1, "{new:?}");
    let argv = fs::read(d.paths.workspace.join("argv-central.bin")).unwrap();
    assert!(
        !String::from_utf8_lossy(&argv).contains("--resume"),
        "the new central is a new conversation"
    );
    assert_eq!(
        sessions.iter().filter(|v| v.central).count(),
        1,
        "{sessions:?}"
    );
}

#[test]
fn a_central_he_just_typed_into_waits_for_the_quiet() {
    let d = TestDaemon::start(Opts {
        central_morning: Some(morning_in(1)),
        ..central_on()
    });
    let mut c = d.client();
    let (key, pid) = central_up(&d, &mut c);
    c.input(&key, "oi");
    c.input(&key, "\r");
    c.wait_text(&key, "eco:oi");
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("finished"), pid);
    std::thread::sleep(Duration::from_secs(3));
    let now = TestClient::current(&d.socket());
    let central = view(&now, &key);
    assert!(central.open && central.pid == Some(pid), "{central:?}");
}

/// Now in UTC, as Janus writes a time.
fn utc_now() -> String {
    let out = std::process::Command::new("date")
        .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

#[test]
fn a_central_whose_turn_just_ended_waits_for_the_quiet_though_no_key_came() {
    // Mutation: the rest counted from his last key alone -> a turn from his phone (remote
    // control, outside the terminal) ends and the central gets `/exit` at once (bug of 08/11).
    let d = TestDaemon::start(Opts {
        central_morning: Some(morning_in(1)),
        ..central_on()
    });
    let mut c = d.client();
    let (key, pid) = central_up(&d, &mut c);
    // The turn ended just now, and no key went through the terminal.
    let ended = utc_now();
    write_janus_with(
        &d.paths.janus_dir,
        ID,
        "waiting",
        Some("finished"),
        pid,
        serde_json::Value::Null,
        &ended,
    );
    std::thread::sleep(Duration::from_secs(3));
    let now = TestClient::current(&d.socket());
    let central = view(&now, &key);
    assert!(central.open && central.pid == Some(pid), "{central:?}");
    assert_eq!(central.last_input_at, None);
}

/// The Argos's table with one profile, `casa`, rooted at the workspace, whose central's role is
/// `role` (slice 3 part C).
fn argos_table_with_role(d: &TestDaemon, role: &str) {
    fs::write(
        d.paths.home.join("profiles.json"),
        format!(
            r#"{{"padrao":"casa","perfis":[{{"id":"casa","pastas":["{}"],"claude":"{}/.claude","papel_central":"{role}","dono":"perfis"}}]}}"#,
            d.paths.workspace.display(),
            d.paths.user_home.display()
        ),
    )
    .unwrap();
}

#[test]
fn a_central_is_born_with_its_profiles_own_role() {
    let d = TestDaemon::start(Opts {
        table: None,
        ..central_on()
    });
    let role = d.paths.user_home.join("papeis/central da casa.md");
    fs::create_dir_all(role.parent().unwrap()).unwrap();
    fs::write(&role, "Outro papel.\n").unwrap();
    argos_table_with_role(&d, &role.display().to_string());
    let mut c = d.client();
    let reply = c.request(Request::OpenCentral { profile: None });
    assert_eq!(reply_error(&reply), None);
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.central && v.open));
    let key = central_key(&sessions);
    c.attach(&key, 100, 30);
    c.wait_text(&key, CENTRAL_ARGS);
    let argv = fs::read(d.paths.workspace.join("argv-central.bin")).unwrap();
    let argv: Vec<String> = argv
        .split(|b| *b == 0)
        .filter(|a| !a.is_empty())
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    // Mutation: the role of today -> `.../infra/perfis/base/papeis/central.md`.
    let at = argv
        .iter()
        .position(|a| a == "--append-system-prompt-file")
        .unwrap();
    assert_eq!(argv[at + 1], role.display().to_string(), "{argv:?}");
}

#[test]
fn a_central_whose_own_role_is_missing_does_not_open() {
    let d = TestDaemon::start(Opts {
        table: None,
        ..central_on()
    });
    let role = d.paths.user_home.join("papeis/sumiu.md");
    argos_table_with_role(&d, &role.display().to_string());
    let mut c = d.client();
    let reply = c.request(Request::OpenCentral { profile: None });
    assert_eq!(
        reply_error(&reply),
        Some(format!(
            "O papel da central não está em {}.",
            role.display()
        ))
    );
}

#[test]
fn a_resumed_central_keeps_its_profiles_own_role() {
    // Review of #115: the resume path names the role too.
    let d = TestDaemon::start(Opts {
        table: None,
        ..central_on()
    });
    let role = d.paths.user_home.join("papeis/central da casa.md");
    fs::create_dir_all(role.parent().unwrap()).unwrap();
    fs::write(&role, "Outro papel.\n").unwrap();
    argos_table_with_role(&d, &role.display().to_string());
    let mut c = d.client();
    assert_eq!(
        reply_error(&c.request(Request::OpenCentral { profile: None })),
        None
    );
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.central && v.pid.is_some()));
    let key = central_key(&sessions);
    let pid = view(&sessions, &key).pid.unwrap();
    c.attach(&key, 100, 30);
    c.wait_text(&key, CENTRAL_ARGS);
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("finished"), pid);
    c.next_sessions(|s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(ID))
    });
    c.input(&key, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == key && !v.open));
    assert_eq!(
        reply_error(&c.request(Request::Resume { key: key.clone() })),
        None
    );
    c.wait_text(&key, &format!("args:--resume {ID} -n central"));
    let argv = fs::read(d.paths.workspace.join("argv-central.bin")).unwrap();
    let argv: Vec<String> = argv
        .split(|b| *b == 0)
        .filter(|a| !a.is_empty())
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    assert_eq!(argv[..2], ["--resume", ID], "{argv:?}");
    // Mutation: `role: None` on the resume -> today's role.
    let at = argv
        .iter()
        .position(|a| a == "--append-system-prompt-file")
        .unwrap();
    assert_eq!(argv[at + 1], role.display().to_string(), "{argv:?}");
}

#[test]
fn a_profile_with_no_role_of_its_own_takes_the_built_in_one() {
    // Slice 3 part C: a profile of the Argos's table without `papel_central` (one made in the
    // window, or on a Mac with no perfis) gets the role argosd carries; his, from the perfis files
    // or naming his file, keep theirs.
    let d = TestDaemon::start(Opts {
        table: None,
        no_role: true,
        ..central_on()
    });
    fs::write(
        d.paths.home.join("profiles.json"),
        format!(
            r#"{{"padrao":"casa","perfis":[{{"id":"casa","pastas":["{}"],"claude":"{}/.claude","dono":"argos"}}]}}"#,
            d.paths.workspace.display(),
            d.paths.user_home.display()
        ),
    )
    .unwrap();
    let mut c = d.client();
    assert_eq!(
        reply_error(&c.request(Request::OpenCentral { profile: None })),
        None
    );
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.central && v.open));
    let key = central_key(&sessions);
    c.attach(&key, 100, 30);
    c.wait_text(&key, CENTRAL_ARGS);
    let argv = fs::read(d.paths.workspace.join("argv-central.bin")).unwrap();
    let argv: Vec<String> = argv
        .split(|b| *b == 0)
        .filter(|a| !a.is_empty())
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    let at = argv
        .iter()
        .position(|a| a == "--append-system-prompt-file")
        .unwrap();
    // Mutation: today's role -> a file the home does not have (`no_role`), and no central.
    let built_in = d.paths.home.join("central.md");
    assert_eq!(argv[at + 1], built_in.display().to_string(), "{argv:?}");
    assert_eq!(
        fs::read_to_string(&built_in).unwrap(),
        include_str!("../assets/central.md")
    );
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        fs::metadata(&built_in).unwrap().permissions().mode() & 0o777,
        0o600
    );
}
