//! The drain before a restart (`argosd drain`), on the argosd binary's code: every open session
//! closes a few at a time, its column terminal with it; a row that does not leave is left to the
//! bootout; a pause refuses it; each row keeps its front; and nothing opens while it runs.

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use argos_core::drain::{CLOSE_WAIT_MS, FROM_INSIDE, MAX_CLOSING};
use argos_core::proto::{FrontView, Message, Request};
use argos_core::registry::Registry;
use support::{
    Opts, TIMEOUT, TestClient, TestDaemon, alive, cli, comes_true_within, mcp_inside, mcp_result,
    now_ms, reply_error, resume_everything, sent_to_background, stop_calls, view, write_janus,
};

/// The real zsh: it gives its place to the command it runs, as with Claude Code, so a hang-up
/// reaches the stand-in itself.
fn zsh() -> Opts {
    Opts {
        zsh: true,
        ..Opts::default()
    }
}

fn home(d: &TestDaemon) -> PathBuf {
    d.paths.home.clone()
}

/// A session whose hang-up takes 1 s, marked in `marks`.
fn slow_row(c: &mut TestClient, name: &str, cwd: &str, marks: &Path) -> String {
    let (key, _) = c.start_session(name, cwd);
    c.input(&key, &format!("hup {}\r", marks.display()));
    c.wait_text(&key, "hup-set");
    key
}

fn marks(file: &Path) -> Vec<String> {
    fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// The most hang-ups pending at once, by the order of the marks.
fn most_at_once(marks: &[String]) -> usize {
    let (mut now, mut most) = (0usize, 0usize);
    for m in marks {
        if m.starts_with("hup ") {
            now += 1;
            most = most.max(now);
        } else if m.starts_with("out ") {
            now = now.saturating_sub(1);
        }
    }
    most
}

#[test]
fn drain_closes_every_row_four_at_a_time() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let file = d.work().join("marcas.log");
    let keys: Vec<String> = (0..10)
        .map(|i| slow_row(&mut c, &format!("dreno-{i}"), &d.work_str(), &file))
        .collect();
    let (code, said) = cli(&home(&d), &["drain"]);
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("fechadas 10 de 10 em "), "{said}");
    // Every row closed, and still on the rail, with "retomar".
    let rail = TestClient::current(&d.socket());
    for key in &keys {
        let v = view(&rail, key);
        assert!(!v.open && v.closed_at.is_some(), "{key}");
    }
    let marks = marks(&file);
    assert_eq!(marks.iter().filter(|m| m.starts_with("out ")).count(), 10);
    assert_eq!(most_at_once(&marks), MAX_CLOSING, "{marks:?}");
}

#[test]
fn drain_closes_column_terminals_too() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let (key, _) = c.start_session("com-terminal", &d.work_str());
    c.terminal_open(&key, 80, 24);
    let shell = c.shell_pid(&key);
    let (code, said) = cli(&home(&d), &["drain"]);
    assert_eq!(code, Some(0), "{said}");
    assert!(
        comes_true_within(TIMEOUT, || !alive(shell)),
        "the column terminal outlived the drain"
    );
}

#[test]
fn drain_refuses_while_paused() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let (key, pid) = c.start_session("pausada", &d.work_str());
    // A pause on disk, as the window's pause leaves it.
    fs::write(home(&d).join("paused.json"), "{}").unwrap();
    let (code, said) = cli(&home(&d), &["drain"]);
    assert_eq!(code, Some(1), "{said}");
    assert_eq!(
        said.trim(),
        "As sessões estão pausadas. Retome antes de reiniciar o processo de fundo."
    );
    std::thread::sleep(Duration::from_millis(500));
    assert!(alive(pid));
    assert!(view(&TestClient::current(&d.socket()), &key).open);
    fs::remove_file(home(&d).join("paused.json")).unwrap();
}

#[test]
fn drain_moves_on_from_a_row_that_does_not_exit() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let (deaf, deaf_pid) = c.start_session("surda", &d.work_str());
    c.input(&deaf, "deaf\r");
    c.wait_text(&deaf, "deaf-set");
    let file = d.work().join("marcas.log");
    slow_row(&mut c, "escuta", &d.work_str(), &file);
    let started = Instant::now();
    let (code, said) = cli(&home(&d), &["drain"]);
    let took = started.elapsed();
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("fechadas 1 de 2 em "), "{said}");
    // It waited for the deaf one its whole wait, and not much more.
    let wait = Duration::from_millis(CLOSE_WAIT_MS as u64);
    assert!(
        took >= wait && took < wait + Duration::from_secs(4),
        "{took:?}"
    );
    assert!(alive(deaf_pid), "the deaf row is the bootout's");
    let _ = std::process::Command::new("/bin/kill")
        .args(["-9", &deaf_pid.to_string()])
        .status();
}

const MINE: &str =
    "Feito.\n\n> **Estado:** andando · frente: Memória da janela · próximo: medir · prova: rodei\n";

fn fronts(c: &mut TestClient) -> Vec<FrontView> {
    let id = c.send(Request::Fronts {});
    let got = match c.next_matching(
        |m| matches!(m, Message::Fronts { .. }),
        Duration::from_secs(10),
    ) {
        Message::Fronts { fronts } => fronts,
        _ => unreachable!(),
    };
    let reply = c.next_matching(
        |m| matches!(m, Message::Reply { id: i, .. } if *i == id),
        Duration::from_secs(10),
    );
    assert_eq!(reply_error(&reply), None);
    got
}

#[test]
fn drain_keeps_every_front() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let (key, _) = c.start_session("dona", &d.work_str());
    let path = home(&d).join("turno.md");
    fs::write(&path, MINE).unwrap();
    c.input(
        &key,
        &format!(
            "turn {} {} {key} c-inventada {}\r",
            env!("CARGO_BIN_EXE_argosd"),
            home(&d).display(),
            path.display()
        ),
    );
    c.wait_text(&key, "turn-exit:0");
    assert_eq!(fronts(&mut c).len(), 1);
    let (code, said) = cli(&home(&d), &["drain"]);
    assert_eq!(code, Some(0), "{said}");
    assert!(!view(&TestClient::current(&d.socket()), &key).open);
    // The row did not finish its front: it is still the row's, as after a restart.
    let owned = fronts(&mut c);
    assert_eq!(owned.len(), 1, "{owned:?}");
    assert_eq!(owned[0].key, key);
}

#[test]
fn nothing_reopens_during_a_drain() {
    // Three closed rows with a conversation each, for a "Retomar todas" in the middle.
    let mut before = Registry::default();
    for i in 0..3 {
        let name = format!("fechada-{i}");
        before
            .add(name.clone(), &name, "{root}/work", 10 + i as i64)
            .unwrap();
        before.link(&name, &format!("{i:08x}-1b3d-4f6e-9a8c-2d4b6f8e0a17"));
    }
    let d = TestDaemon::start(Opts {
        sessions_json: Some(before.to_json()),
        waves_settle_ms: Some(100),
        ..zsh()
    });
    let mut c = d.client();
    // A row that does not leave keeps the drain running for its whole wait.
    let (deaf, deaf_pid) = c.start_session("surda", &d.work_str());
    c.input(&deaf, "deaf\r");
    c.wait_text(&deaf, "deaf-set");
    let h = home(&d);
    let drain = std::thread::spawn(move || cli(&h, &["drain"]));
    let closed = |d: &TestDaemon| {
        TestClient::current(&d.socket())
            .iter()
            .filter(|v| v.name.starts_with("fechada-"))
            .all(|v| !v.open)
    };
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(reply_error(&resume_everything(&mut c)), None);
    assert!(
        !comes_true_within(Duration::from_millis(1_500), || !closed(&d)),
        "a row opened during the drain"
    );
    let (code, said) = drain.join().unwrap();
    assert_eq!(code, Some(0), "{said}");
    // The bootout comes right after: still nothing opens.
    assert!(
        !comes_true_within(Duration::from_secs(1), || !closed(&d)),
        "a row opened between the drain and the bootout"
    );
    let _ = std::process::Command::new("/bin/kill")
        .args(["-9", &deaf_pid.to_string()])
        .status();
}

/// A row that ignores its hang-up: it holds a slot of the drain for `CLOSE_WAIT_MS`.
fn deaf_row(c: &mut TestClient, name: &str, cwd: &str) -> u32 {
    let (key, pid) = c.start_session(name, cwd);
    c.input(&key, "deaf\r");
    c.wait_text(&key, "deaf-set");
    pid
}

fn kill(pid: u32) {
    let _ = std::process::Command::new("/bin/kill")
        .args(["-9", &pid.to_string()])
        .status();
}

#[test]
fn a_drain_from_inside_a_session_closes_nothing() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let (other, other_pid) = c.start_session("outra", &d.work_str());
    let (key, pid) = c.start_session("pede", &d.work_str());
    for (n, command) in ["drain", "bare-drain"].iter().enumerate() {
        let file = d.work().join(format!("dreno-{n}.txt"));
        c.input(
            &key,
            &format!(
                "{command} {} {} {}\r",
                env!("CARGO_BIN_EXE_argosd"),
                home(&d).display(),
                file.display()
            ),
        );
        c.wait_text(&key, "drain-exit:1");
        // With the marks the command refuses; without them, argosd does, by the ancestors.
        let said = fs::read_to_string(&file).unwrap();
        assert_eq!(said.trim(), FROM_INSIDE, "{command}");
    }
    std::thread::sleep(Duration::from_millis(500));
    let rail = TestClient::current(&d.socket());
    assert!(view(&rail, &other).open && view(&rail, &key).open);
    assert!(alive(other_pid) && alive(pid));
    // Nothing holds the openings either: the drain never began.
    let (code, said) = cli(&home(&d), &["drain"]);
    assert_eq!(code, Some(0), "{said}");
}

#[test]
fn a_drain_from_a_column_terminal_closes_nothing() {
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let (key, pid) = c.start_session("com-terminal", &d.work_str());
    c.terminal_open(&key, 80, 24);
    let file = d.work().join("dreno.txt");
    c.terminal_input(
        &key,
        &format!(
            "env -u ARGOS_SESSION -u ARGOS_TERMINAL ARGOS_HOME={} {} drain > {} 2>&1; echo saiu-$?\r",
            home(&d).display(),
            env!("CARGO_BIN_EXE_argosd"),
            file.display()
        ),
    );
    c.wait_shell(&key, "saiu-1");
    assert_eq!(fs::read_to_string(&file).unwrap().trim(), FROM_INSIDE);
    assert!(alive(pid));
    assert!(view(&TestClient::current(&d.socket()), &key).open);
}

const CENTRAL_ID: &str = "c4d2e1f0-1b3d-4f6e-9a8c-2d4b6f8e0a17";

/// When his day starts, `secs` from now (seconds after local midnight).
fn morning_in(secs: i64) -> i64 {
    let offset = argosd::utc_offset(now_ms() as i64 / 1000);
    (now_ms() as i64 / 1000 + offset + secs).rem_euclid(86_400)
}

#[test]
fn the_new_day_waits_for_the_drain() {
    let d = TestDaemon::start(Opts {
        central: true,
        table: Some("padrao\tworkspace\n".into()),
        central_morning: Some(morning_in(2)),
        ..zsh()
    });
    let mut c = d.client();
    let rail = c.next_sessions(|s| s.iter().any(|v| v.central && v.open && v.pid.is_some()));
    let central = rail.iter().find(|v| v.central).unwrap();
    let (key, pid) = (central.key.clone(), central.pid.unwrap());
    // Four rows that do not leave hold the drain's slots for its whole wait, the central last.
    let deaf: Vec<u32> = (0..MAX_CLOSING)
        .map(|i| deaf_row(&mut c, &format!("surda-{i}"), &d.work_str()))
        .collect();
    let h = home(&d);
    let drain = std::thread::spawn(move || cli(&h, &["drain"]));
    std::thread::sleep(Duration::from_millis(600));
    // The central, born before a morning already past, now rests: the new day would renew it.
    write_janus(
        &d.paths.janus_dir,
        CENTRAL_ID,
        "waiting",
        Some("finished"),
        pid,
    );
    // Past the morning, with the drain still holding the central: no new one is born.
    let renewed = |d: &TestDaemon| {
        TestClient::current(&d.socket())
            .iter()
            .any(|v| v.key == key && v.pid.is_some_and(|p| p != pid))
    };
    assert!(
        !comes_true_within(Duration::from_secs(5), || renewed(&d)),
        "the new day renewed the central during the drain"
    );
    let (code, said) = drain.join().unwrap();
    assert_eq!(code, Some(0), "{said}");
    assert!(
        !comes_true_within(Duration::from_secs(1), || renewed(&d)),
        "the new day renewed the central between the drain and the bootout"
    );
    deaf.into_iter().for_each(kill);
}

const SLEEPER_ID: &str = "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17";

const HOLDS: &str =
    "Feito.\n\n> **Estado:** andando · frente: Remetente · próximo: mandar · prova: rodei\n";

#[test]
fn a_message_does_not_wake_a_row_during_the_drain() {
    let d = TestDaemon::start(Opts {
        sleep_after_secs: Some(1),
        waves_settle_ms: Some(200),
        ..zsh()
    });
    let mut c = d.client();
    // A row at rest falls asleep.
    let (sleeper, sleeper_pid) = c.start_session("dorme", &d.work_str());
    write_janus(
        &d.paths.janus_dir,
        SLEEPER_ID,
        "waiting",
        Some("finished"),
        sleeper_pid,
    );
    // Asleep, and not even in the queue of the waves: the wake for mail waits too.
    let asleep = |d: &TestDaemon| {
        let rail = TestClient::current(&d.socket());
        let v = view(&rail, &sleeper);
        !v.open && v.asleep && !v.queued
    };
    assert!(comes_true_within(Duration::from_secs(10), || asleep(&d)));
    // The sender holds a front, so the drain closes it after the four that do not leave.
    let (sender, _) = c.start_session("remetente", &d.work_str());
    let path = home(&d).join("turno.md");
    fs::write(&path, HOLDS).unwrap();
    c.input(
        &sender,
        &format!(
            "turn {} {} {sender} c-inventada {}\r",
            env!("CARGO_BIN_EXE_argosd"),
            home(&d).display(),
            path.display()
        ),
    );
    c.wait_text(&sender, "turn-exit:0");
    let deaf: Vec<u32> = (0..MAX_CLOSING)
        .map(|i| deaf_row(&mut c, &format!("surda-{i}"), &d.work_str()))
        .collect();
    let h = home(&d);
    let drain = std::thread::spawn(move || cli(&h, &["drain"]));
    std::thread::sleep(Duration::from_millis(600));
    let call = mcp_inside(
        &d,
        &mut c,
        &sender,
        "argos_send",
        serde_json::json!({"session": "dorme", "text": "um recado inventado"}),
        None,
    );
    let (answer, error) = mcp_result(&call, Duration::from_secs(10));
    assert!(!error, "{answer}");
    assert!(
        !comes_true_within(Duration::from_secs(2), || !asleep(&d)),
        "a message woke a row during the drain"
    );
    let (code, said) = drain.join().unwrap();
    assert_eq!(code, Some(0), "{said}");
    assert!(
        !comes_true_within(Duration::from_secs(1), || !asleep(&d)),
        "a message woke a row between the drain and the bootout"
    );
    deaf.into_iter().for_each(kill);
}

#[test]
fn a_drain_from_a_marked_shell_is_refused_before_it_reaches_argosd() {
    // No argosd here: the command itself refuses, by the marks alone.
    let empty = std::env::temp_dir().join(format!("argos-dreno-{}", std::process::id()));
    fs::create_dir_all(&empty).unwrap();
    for mark in ["ARGOS_SESSION", "ARGOS_TERMINAL"] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_argosd"))
            .arg("drain")
            .env_clear()
            .env("HOME", &empty)
            .env("ARGOS_HOME", &empty)
            .env(mark, "k1")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{mark}");
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), FROM_INSIDE);
    }
    let _ = fs::remove_dir_all(&empty);
}

#[test]
fn drain_stops_the_background_worker_of_a_row_before_closing_it() {
    // 30/11, 15:20: the hang-up closed only the window of a row whose conversation ran in Claude
    // Code's background, and the worker outlived the restart. Mutation: no stop in the drain ->
    // no `claude stop` call.
    const OLD: &str = "3c1d9e20-7a4b-4c5d-8e6f-1a2b3c4d5e6f";
    const NEW: &str = "9e8d7c6b-5a49-4382-a716-0f1e2d3c4b5a";
    let d = TestDaemon::start(zsh());
    let mut c = d.client();
    let (key, pid) = c.start_session("no-fundo", &d.work_str());
    let (other, _) = c.start_session("sem-fundo", &d.work_str());
    write_janus(&d.paths.janus_dir, OLD, "working", None, pid);
    c.next_sessions_within(Duration::from_secs(2), |s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(OLD))
    });
    let mut worker = sent_to_background(&d, &key, OLD, NEW);
    // The stop takes 2 s: the drain answers only after it, or the bootout would kill it midway.
    fs::write(d.paths.user_home.join("stop-lento"), "2").unwrap();
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(NEW))
    });
    let (code, said) = cli(&home(&d), &["drain"]);
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("fechadas 2 de 2 em "), "{said}");
    // Stopped once, by its short id, and only that row's: the drain waited for the stop.
    let calls = stop_calls(&d);
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert!(
        calls[0].starts_with(&format!("{}|", &NEW[..8])),
        "{calls:?}"
    );
    let rail = TestClient::current(&d.socket());
    assert!(!view(&rail, &key).open && !view(&rail, &other).open);
    worker.kill().unwrap();
    worker.wait().unwrap();
}
