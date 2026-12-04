//! "Retomar todas" in waves, on the argosd binary's code. The fake Claude Code writes no Janus
//! record, so a resumed session counts as starting for `waves_settle_ms`; the memory gate is off in
//! tests.

mod support;

use std::time::Duration;

use argos_core::proto::Request;
use argos_core::registry::Registry;
use argos_core::waves::{MAX_STARTING, OLDER_CHANGED};
use support::{
    Opts, TIMEOUT, TestClient, TestDaemon, comes_true_within, older_of, reply_error,
    resume_everything, view,
};

/// Made-up conversation ids, one per row.
fn conversation(n: usize) -> String {
    format!("{n:08x}-1b3d-4f6e-9a8c-2d4b6f8e0a17")
}

/// `n` rows (`onda-0`, `onda-1`…), each with a conversation, in the work folder: closed by him an
/// hour ago, or, with `open`, open when the last argosd died (the restart closes them).
fn rows(n: usize, open: bool) -> (String, Vec<String>) {
    let hour_ago = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        - 3_600;
    let mut before = Registry::default();
    let mut names = Vec::new();
    for i in 0..n {
        let name = format!("onda-{i}");
        before
            .add(name.clone(), &name, "{root}/work", 10 + i as i64)
            .unwrap();
        before.link(&name, &conversation(i));
        if !open {
            before.close(&name, hour_ago);
        }
        names.push(name);
    }
    (before.to_json(), names)
}

fn start(rows: usize, settle: Option<i64>) -> (TestDaemon, Vec<String>) {
    start_with(rows, settle, None)
}

fn start_with(
    n: usize,
    settle: Option<i64>,
    awake_max: Option<usize>,
) -> (TestDaemon, Vec<String>) {
    start_rows(n, false, settle, awake_max)
}

fn start_rows(
    n: usize,
    open: bool,
    settle: Option<i64>,
    awake_max: Option<usize>,
) -> (TestDaemon, Vec<String>) {
    let (json, names) = rows(n, open);
    let d = TestDaemon::start(Opts {
        sessions_json: Some(json),
        waves_settle_ms: settle,
        waves_awake_max: awake_max,
        ..Opts::default()
    });
    (d, names)
}

fn open_count(d: &TestDaemon) -> usize {
    TestClient::current(&d.socket())
        .iter()
        .filter(|v| v.open)
        .count()
}

#[test]
fn resume_all_never_starts_more_than_three_at_once() {
    let (d, names) = start(7, Some(1_000));
    let mut c = d.client();
    assert_eq!(reply_error(&resume_everything(&mut c)), None);
    // The first wave starts before the answer; the rest wait in the queue.
    let now = TestClient::current(&d.socket());
    assert_eq!(now.iter().filter(|v| v.open).count(), MAX_STARTING);
    assert_eq!(now.iter().filter(|v| v.queued).count(), 7 - MAX_STARTING);
    assert!(now.iter().all(|v| !(v.open && v.queued)));
    // Never more than three a second after: the next wave waits for the first to settle.
    std::thread::sleep(Duration::from_millis(500));
    assert!(open_count(&d) <= MAX_STARTING);
    // All seven come back, in three waves.
    c.next_sessions_within(Duration::from_secs(10), |s| {
        s.iter().filter(|v| v.open).count() == 7 && s.iter().all(|v| !v.queued)
    });
    // Open in the list comes before the fake Claude Code writes its arguments: wait for each.
    for name in &names {
        let argv = d.work().join(format!("argv-{name}.bin"));
        assert!(comes_true_within(TIMEOUT, || argv.exists()), "{name}");
    }
}

#[test]
fn resume_of_a_queued_row_opens_it_at_once() {
    // With the real 30 s, the queue holds for the whole test: only his click moves a row.
    let (d, _) = start(5, None);
    let mut c = d.client();
    assert_eq!(reply_error(&resume_everything(&mut c)), None);
    let queued: Vec<String> = TestClient::current(&d.socket())
        .iter()
        .filter(|v| v.queued)
        .map(|v| v.key.clone())
        .collect();
    assert_eq!(queued.len(), 2);
    let clicked = queued[1].clone();
    let reply = c.request(Request::Resume {
        key: clicked.clone(),
    });
    assert_eq!(reply_error(&reply), None);
    let now = TestClient::current(&d.socket());
    let v = view(&now, &clicked);
    assert!(v.open && !v.queued);
    assert!(view(&now, &queued[0]).queued);
}

#[test]
fn a_row_taken_off_the_rail_while_queued_never_opens() {
    let (d, _) = start(4, Some(1_000));
    let mut c = d.client();
    assert_eq!(reply_error(&resume_everything(&mut c)), None);
    let gone = TestClient::current(&d.socket())
        .into_iter()
        .find(|v| v.queued)
        .expect("the fourth row waits");
    let reply = c.request(Request::Dismiss {
        key: gone.key.clone(),
        force: false,
    });
    assert_eq!(reply_error(&reply), None);
    std::thread::sleep(Duration::from_millis(2500));
    let now = TestClient::current(&d.socket());
    assert!(now.iter().all(|v| v.key != gone.key));
    assert_eq!(now.iter().filter(|v| v.open).count(), 3);
    assert!(!d.work().join(format!("argv-{}.bin", gone.name)).exists());
}

#[test]
fn queued_rows_say_so_in_the_list_in_the_rail_order() {
    let (d, names) = start(4, None);
    let mut c = d.client();
    assert_eq!(reply_error(&resume_everything(&mut c)), None);
    let now = TestClient::current(&d.socket());
    // Same kind and no known life: the rail's order, so the last row is the one that waits.
    let queued: Vec<&str> = now
        .iter()
        .filter(|v| v.queued)
        .map(|v| v.name.as_str())
        .collect();
    assert_eq!(queued, [names[3].as_str()]);
    let v = view(&now, &names[3]);
    assert!(!v.open && v.closed_at.is_some());
}

#[test]
fn past_the_awake_ceiling_a_row_sleeps_in_the_queue() {
    // The design's 20 awake, made 4 here: the fifth and sixth stay "na fila" once four are up,
    // however long they settle.
    let (d, _) = start_with(6, Some(300), Some(4));
    let mut c = d.client();
    assert_eq!(reply_error(&resume_everything(&mut c)), None);
    c.next_sessions_within(Duration::from_secs(10), |s| {
        s.iter().filter(|v| v.open).count() == 4
    });
    std::thread::sleep(Duration::from_millis(1_500));
    let now = TestClient::current(&d.socket());
    assert_eq!(now.iter().filter(|v| v.open).count(), 4, "{now:?}");
    assert_eq!(now.iter().filter(|v| v.queued).count(), 2, "{now:?}");
}

#[test]
fn the_rows_a_restart_closed_come_back_past_the_awake_ceiling() {
    // 01/12: after the 15:53 restart, 31 of his rows waited 141 min behind the 20 awake. The rows
    // open when the last argosd died come back past the ceiling (made 4 here), three at a time.
    let (d, _) = start_rows(6, true, Some(300), Some(4));
    let mut c = d.client();
    assert_eq!(
        reply_error(&c.request(Request::ResumeAll { older: None })),
        None
    );
    c.next_sessions_within(Duration::from_secs(10), |s| {
        s.iter().filter(|v| v.open).count() == 6
    });
    let now = TestClient::current(&d.socket());
    assert_eq!(now.iter().filter(|v| v.queued).count(), 0, "{now:?}");
}

/// `back` rows open when the last argosd died (`back-0`…) and `old` rows closed an hour before
/// it (`antiga-0`…), each with a conversation, in the work folder.
fn back_and_old(back: usize, old: usize) -> String {
    let hour_ago = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        - 3_600;
    let mut before = Registry::default();
    for i in 0..back + old {
        let name = if i < back {
            format!("back-{i}")
        } else {
            format!("antiga-{}", i - back)
        };
        before
            .add(name.clone(), &name, "{root}/work", 10 + i as i64)
            .unwrap();
        before.link(&name, &conversation(i));
        if i >= back {
            before.close(&name, hour_ago);
        }
    }
    before.to_json()
}

fn start_back_and_old(back: usize, old: usize) -> TestDaemon {
    TestDaemon::start(Opts {
        sessions_json: Some(back_and_old(back, old)),
        waves_settle_ms: Some(300),
        ..Opts::default()
    })
}

/// Past a wave's settling: which rows are open now.
fn open_after_settling(d: &TestDaemon) -> Vec<String> {
    std::thread::sleep(Duration::from_millis(900));
    let now = TestClient::current(&d.socket());
    assert!(now.iter().all(|v| !v.queued), "{now:?}");
    let mut open: Vec<String> = now
        .iter()
        .filter(|v| v.open)
        .map(|v| v.name.clone())
        .collect();
    open.sort();
    open
}

#[test]
fn resume_all_brings_only_the_rows_of_the_last_restart_and_says_how_many_older_stay() {
    // 01/12, 23:04: his Retomar todas put 31 rows of older restarts into the queue with the ones
    // the last restart closed. Those older ones come only with a second request that answers the
    // first one's offer.
    let d = start_back_and_old(2, 3);
    let mut c = d.client();
    let reply = c.request(Request::ResumeAll { older: None });
    assert_eq!(reply_error(&reply), None);
    let (left, offer) = older_of(&reply);
    assert_eq!(left, Some(3));
    let offer = offer.expect("the offer that brings them");
    c.next_sessions_within(Duration::from_secs(10), |s| {
        s.iter()
            .filter(|v| v.name.starts_with("back-"))
            .all(|v| v.open)
    });
    assert_eq!(open_after_settling(&d), ["back-0", "back-1"]);
    let all = c.request(Request::ResumeAll { older: Some(offer) });
    assert_eq!(reply_error(&all), None);
    assert_eq!(older_of(&all), (None, None));
    c.next_sessions_within(Duration::from_secs(10), |s| {
        s.iter().filter(|v| v.open).count() == 5
    });
}

#[test]
fn a_note_of_before_a_restart_brings_nothing() {
    // Review of #282: the note of 23:04 stays on the rail through the 05:29 restart, and the
    // first Retomar todas of the morning answered it and brought the 31 again.
    let mut d = start_back_and_old(0, 3);
    let reply = d.client().request(Request::ResumeAll { older: None });
    let (left, offer) = older_of(&reply);
    assert_eq!(left, Some(3));
    let offer = offer.expect("the offer");
    d.restart();
    let mut c = d.client();
    let late = c.request(Request::ResumeAll { older: Some(offer) });
    assert_eq!(reply_error(&late).as_deref(), Some(OLDER_CHANGED));
    assert!(open_after_settling(&d).is_empty());
}

#[test]
fn a_note_whose_rows_changed_brings_nothing_and_a_new_one_says_them() {
    // Review of #282: the note said 2; then a row of this life closed, and the click brought 3.
    let d = start_back_and_old(1, 2);
    // Claude Code wrote each conversation down, as it does after a first message: a row of this
    // life whose conversation no account has is no row a Retomar todas brings.
    let projects = d.paths.user_home.join(".claude/projects/-work");
    std::fs::create_dir_all(&projects).unwrap();
    for i in 0..3 {
        std::fs::write(projects.join(format!("{}.jsonl", conversation(i))), "{}\n").unwrap();
    }
    let mut c = d.client();
    let reply = c.request(Request::ResumeProfile {
        profile: TestClient::current(&d.socket())[0].profile.clone(),
        older: None,
    });
    let profile = TestClient::current(&d.socket())[0].profile.clone();
    let (left, offer) = older_of(&reply);
    assert_eq!(left, Some(2));
    let back = c
        .next_sessions_within(Duration::from_secs(10), |s| {
            s.iter().any(|v| v.name == "back-0" && v.open)
        })
        .into_iter()
        .find(|v| v.name == "back-0")
        .unwrap()
        .key;
    c.input(&back, "/exit\r");
    // Closed on the rail, not only in a list sent before it opened.
    assert!(comes_true_within(TIMEOUT, || {
        TestClient::current(&d.socket())
            .iter()
            .any(|v| v.key == back && !v.open && v.closed_at.is_some())
    }));
    let stale = c.request(Request::ResumeProfile {
        profile: profile.clone(),
        older: offer,
    });
    assert_eq!(reply_error(&stale).as_deref(), Some(OLDER_CHANGED));
    assert!(open_after_settling(&d).is_empty());
    // The next click shows the rows as they are now, and its offer brings exactly those.
    let again = c.request(Request::ResumeProfile {
        profile: profile.clone(),
        older: None,
    });
    let (left, offer) = older_of(&again);
    assert_eq!(left, Some(3));
    let all = c.request(Request::ResumeProfile {
        profile,
        older: offer,
    });
    assert_eq!(reply_error(&all), None);
    c.next_sessions_within(Duration::from_secs(10), |s| {
        s.iter().filter(|v| v.open).count() == 3
    });
}

#[test]
fn an_offer_of_one_profile_does_not_answer_the_other() {
    let d = start_back_and_old(0, 2);
    let mut c = d.client();
    let (_, offer) = older_of(&c.request(Request::ResumeAll { older: None }));
    let profile = TestClient::current(&d.socket())[0].profile.clone();
    let other = c.request(Request::ResumeProfile {
        profile,
        older: offer,
    });
    assert_eq!(reply_error(&other).as_deref(), Some(OLDER_CHANGED));
    assert!(open_after_settling(&d).is_empty());
}

#[test]
fn a_message_for_a_row_waiting_on_the_awake_takes_it_past_them() {
    // His decision of 03/12: a "Retomar todas" keeps the cap of 20 awake, but a message for one
    // of its rows calls that row, and it goes past the cap; the other rows keep waiting.
    let d = TestDaemon::start(Opts {
        sessions_json: Some(back_and_old(0, 2)),
        waves_settle_ms: Some(300),
        waves_awake_max: Some(0),
        ..Opts::default()
    });
    let mut c = d.client();
    let (_, offer) = older_of(&c.request(Request::ResumeAll { older: None }));
    assert_eq!(
        reply_error(&c.request(Request::ResumeAll { older: offer })),
        None
    );
    assert!(comes_true_within(TIMEOUT, || {
        TestClient::current(&d.socket())
            .iter()
            .filter(|v| v.queued && !v.open)
            .count()
            == 2
    }));
    let (by, _) = c.start_session("remetente", &d.work_str());
    c.attach(&by, 0, 0);
    let call = support::mcp_inside(
        &d,
        &mut c,
        &by,
        "argos_send",
        serde_json::json!({"session": "antiga-0", "text": "acorda para isto"}),
        None,
    );
    let (answer, error) = support::mcp_result(&call, Duration::from_secs(10));
    assert!(!error, "{answer}");
    assert!(comes_true_within(TIMEOUT, || {
        view(&TestClient::current(&d.socket()), "antiga-0").open
    }));
    let other = view(&TestClient::current(&d.socket()), "antiga-1").clone();
    assert!(other.queued && !other.open, "the other row still waits");
}

#[test]
fn an_offer_answered_once_answers_no_second_request() {
    // Review of #282: argosd kept the offer after its answer, so a second answer with the same
    // id (a click again, another client) brought the rows again while they waited in the queue,
    // still closed. The awake held at 0 keeps them there.
    let d = TestDaemon::start(Opts {
        sessions_json: Some(back_and_old(0, 3)),
        waves_settle_ms: Some(300),
        waves_awake_max: Some(0),
        ..Opts::default()
    });
    let mut c = d.client();
    let (left, offer) = older_of(&c.request(Request::ResumeAll { older: None }));
    assert_eq!(left, Some(3));
    let first = c.request(Request::ResumeAll {
        older: offer.clone(),
    });
    assert_eq!(reply_error(&first), None);
    assert!(comes_true_within(TIMEOUT, || {
        TestClient::current(&d.socket())
            .iter()
            .filter(|v| v.queued && !v.open)
            .count()
            == 3
    }));
    let again = c.request(Request::ResumeAll { older: offer });
    assert_eq!(reply_error(&again).as_deref(), Some(OLDER_CHANGED));
}
