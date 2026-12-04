//! Idle sessions sleep, on the argosd binary's code, with a one-second rest in place of three
//! hours.

mod support;

use std::fs;
use std::time::Duration;

use argos_core::janus::Activity;
use argos_core::proto::Request;
use argos_core::registry::Registry;
use argos_core::sleep::NOT_ASLEEP;
use support::{
    Opts, TIMEOUT, TestClient, TestDaemon, comes_true_within, reply_error, resume_everything, view,
    write_janus,
};

const ID: &str = "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17";
const ID2: &str = "0b5c1a1e-2f3d-4e5f-8a9b-0c1d2e3f4a5b";

fn registry_on_disk(d: &TestDaemon) -> Registry {
    Registry::from_json(&fs::read_to_string(d.paths.home.join("sessions.json")).unwrap()).unwrap()
}

fn wait_activity(c: &mut TestClient, key: &str, activity: Activity) {
    c.next_sessions(|s| {
        s.iter()
            .any(|v| v.key == key && v.activity == Some(activity))
    });
}

fn start() -> TestDaemon {
    start_after(1)
}

fn start_after(secs: i64) -> TestDaemon {
    TestDaemon::start(Opts {
        sleep_after_secs: Some(secs),
        ..Opts::default()
    })
}

/// A session at rest, as Janus says it.
fn idle(d: &TestDaemon, c: &mut TestClient, name: &str, id: &str) -> String {
    let (key, pid) = c.start_session(name, &d.work_str());
    write_janus(&d.paths.janus_dir, id, "waiting", Some("finished"), pid);
    wait_activity(c, &key, Activity::Idle);
    key
}

/// A session that asks, awake and with no Janus state, so it never sleeps; attached by `c`.
fn awake(d: &TestDaemon, c: &mut TestClient) -> String {
    let (key, _) = c.start_session("quem-pede", &d.work_str());
    c.attach(&key, 0, 0);
    key
}

/// `argos_wake(session)` from inside the session `by`: the answer and whether it is an error.
fn wake(d: &TestDaemon, c: &mut TestClient, by: &str, session: &str) -> (String, bool) {
    let call = support::mcp_inside(
        d,
        c,
        by,
        "argos_wake",
        serde_json::json!({"session": session}),
        None,
    );
    support::mcp_result(&call, Duration::from_secs(10))
}

fn asleep(d: &TestDaemon, key: &str) -> bool {
    let rail = TestClient::current(&d.socket());
    let v = view(&rail, key);
    !v.open && v.asleep
}

#[test]
fn a_row_at_rest_sleeps_and_keeps_its_place_and_conversation() {
    let d = start();
    let mut c = d.client();
    let key = idle(&d, &mut c, "parada", ID);
    c.wait_text(&key, "/exit");
    assert!(comes_true_within(TIMEOUT, || asleep(&d, &key)));
    let on_disk = registry_on_disk(&d);
    let r = on_disk.get(&key).expect("it stays on the rail");
    assert!(r.asleep && r.closed_at.is_some());
    assert_eq!(r.claude_session_id.as_deref(), Some(ID));
}

#[test]
fn argos_wake_brings_it_back_with_the_same_conversation() {
    let d = start();
    let mut c = d.client();
    let key = idle(&d, &mut c, "parada", ID);
    assert!(comes_true_within(TIMEOUT, || asleep(&d, &key)));
    let by = awake(&d, &mut c);
    let (answer, error) = wake(&d, &mut c, &by, "parada");
    assert!(!error, "{answer}");
    c.next_sessions_within(Duration::from_secs(5), |s| {
        s.iter().any(|v| v.key == key && v.open && !v.asleep)
    });
    c.attach(&key, 0, 0);
    c.wait_text(&key, &format!("args:--resume {ID} -n parada"));
}

#[test]
fn argos_wake_goes_past_the_awake_cap() {
    // 03/12: the posts and centrals, which never sleep, held the 20 awake for good and every
    // wake waited behind them. His decision: a single row woken goes past the awake; a
    // "Retomar todas" keeps the cap (`an_offer_answered_once_answers_no_second_request` holds
    // its rows with the cap at 0).
    let d = TestDaemon::start(Opts {
        sleep_after_secs: Some(1),
        waves_awake_max: Some(0),
        ..Opts::default()
    });
    let mut c = d.client();
    let key = idle(&d, &mut c, "parada", ID);
    assert!(comes_true_within(TIMEOUT, || asleep(&d, &key)));
    let by = awake(&d, &mut c);
    let (answer, error) = wake(&d, &mut c, &by, "parada");
    assert!(!error, "{answer}");
    c.next_sessions_within(Duration::from_secs(5), |s| {
        s.iter().any(|v| v.key == key && v.open && !v.asleep)
    });
}

#[test]
fn argos_wake_refuses_a_row_awake() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    idle(&d, &mut c, "acordada", ID);
    let by = awake(&d, &mut c);
    assert_eq!(
        wake(&d, &mut c, &by, "acordada"),
        (NOT_ASLEEP.to_string(), true)
    );
}

#[test]
fn a_row_whose_last_line_waits_on_him_stays_awake_and_the_bit_is_on_disk() {
    // Three seconds, so the turn arrives before the rest is over.
    let d = start_after(3);
    let mut c = d.client();
    let key = idle(&d, &mut c, "espera", ID);
    let file = d.paths.home.join("turno.md");
    fs::write(
        &file,
        "Feito.\n\n> **Estado:** esperando · frente: f · próximo: x · espera: ele · segue: nada, plano acabou · prova: vi\n",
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
    let waiting = d.paths.home.join("waiting.json");
    assert!(comes_true_within(TIMEOUT, || {
        fs::read_to_string(&waiting).is_ok_and(|t| t.contains(&key))
    }));
    assert!(!fs::read_to_string(&waiting).unwrap().contains("espera"));
    // Well past the rest: it does not sleep.
    std::thread::sleep(Duration::from_millis(4500));
    assert!(view(&TestClient::current(&d.socket()), &key).open);
}

/// `verb` is `turn` (the whole turn) or `part` (a message the turn wrote before a tool), from
/// inside the session, as the plugin sends them.
fn say(d: &TestDaemon, c: &mut TestClient, key: &str, verb: &str, text: &str) {
    let file = d.paths.home.join(format!("{verb}.md"));
    fs::write(&file, text).unwrap();
    c.input(
        key,
        &format!(
            "{verb} {} {} {key} c-inventada {}\r",
            env!("CARGO_BIN_EXE_argosd"),
            d.paths.home.display(),
            file.display()
        ),
    );
    c.wait_text(key, &format!("{verb}-exit:0"));
}

const WAITS: &str = "Feito.\n\n> **Estado:** esperando · frente: f · próximo: x · espera: ele · segue: nada, plano acabou · prova: vi\n";
const FREE: &str = "Feito.\n\n> **Estado:** livre\n";

#[test]
fn a_part_that_waits_on_him_writes_no_wait() {
    let d = start_after(3);
    let mut c = d.client();
    let key = idle(&d, &mut c, "espera", ID);
    say(&d, &mut c, &key, "part", WAITS);
    let waiting = d.paths.home.join("waiting.json");
    // The bit is written before the reply, so it would be on disk by now.
    assert!(!fs::read_to_string(&waiting).is_ok_and(|t| t.contains(&key)));
}

#[test]
fn a_free_part_does_not_undo_the_final_s_wait_on_him() {
    let d = start_after(3);
    let mut c = d.client();
    let key = idle(&d, &mut c, "espera", ID);
    say(&d, &mut c, &key, "turn", WAITS);
    let waiting = d.paths.home.join("waiting.json");
    assert!(comes_true_within(TIMEOUT, || {
        fs::read_to_string(&waiting).is_ok_and(|t| t.contains(&key))
    }));
    say(&d, &mut c, &key, "part", FREE);
    assert!(fs::read_to_string(&waiting).unwrap().contains(&key));
}

#[test]
fn retomar_todas_leaves_a_sleeping_row_asleep() {
    let d = start();
    let mut c = d.client();
    let key = idle(&d, &mut c, "parada", ID);
    assert!(comes_true_within(TIMEOUT, || asleep(&d, &key)));
    assert_eq!(reply_error(&resume_everything(&mut c)), None);
    std::thread::sleep(Duration::from_millis(500));
    assert!(asleep(&d, &key));
}

#[test]
fn a_sleeping_row_taken_off_the_rail_forgets_it_waited() {
    let d = start();
    let mut c = d.client();
    let other = idle(&d, &mut c, "outra", ID2);
    assert!(comes_true_within(TIMEOUT, || asleep(&d, &other)));
    let reply = c.request(Request::Dismiss {
        key: other.clone(),
        force: false,
    });
    assert_eq!(reply_error(&reply), None);
    assert!(
        TestClient::current(&d.socket())
            .iter()
            .all(|v| v.key != other)
    );
    assert!(registry_on_disk(&d).get(&other).is_none());
}

#[test]
fn with_the_company_file_unreadable_nobody_sleeps() {
    // Review of #145: not knowing who holds a post, nobody sleeps.
    let d = TestDaemon::start(Opts {
        sleep_after_secs: Some(1),
        company_json: Some("não é json".into()),
        ..Opts::default()
    });
    let mut c = d.client();
    let key = idle(&d, &mut c, "parada", ID);
    std::thread::sleep(Duration::from_millis(3500));
    assert!(view(&TestClient::current(&d.socket()), &key).open);
}

#[test]
fn a_row_he_types_in_after_its_exit_is_not_killed() {
    let d = start();
    let mut c = d.client();
    let (key, pid) = c.start_session("teimosa", &d.work_str());
    c.attach(&key, 0, 0);
    // A Claude Code that does not close on `/exit`.
    // The text and its Enter apart, so the box is known empty after it.
    c.input(&key, "stubborn");
    c.input(&key, "\r");
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("finished"), pid);
    wait_activity(&mut c, &key, Activity::Idle);
    c.wait_text(&key, "exit-ignored");
    // His key, before the ten seconds: he is back.
    c.input(&key, "x");
    std::thread::sleep(Duration::from_secs(
        argos_core::sleep::EXIT_WITHIN as u64 + 2,
    ));
    let rail = TestClient::current(&d.socket());
    let v = view(&rail, &key);
    assert!(v.open && !v.asleep);
}
