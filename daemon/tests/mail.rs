//! The messages for a sleeping session, on the argosd binary's code. A row sleeps after one second;
//! the fake Claude Code echoes each line it reads (`eco:`), so the screen shows what was typed into
//! it, and in what order.

mod support;

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use argos_core::janus::Activity;
use argos_core::mail::{AWAKE, CLOSED, Mailbox, NOT_INSIDE};
use argos_core::proto::{self, ClientLine, Message, PROTOCOL_VERSION, Request};
use support::{
    Opts, TIMEOUT, TestClient, TestDaemon, comes_true_within, left_behind, mcp_inside, mcp_result,
    reply_error, view, write_janus, write_janus_with,
};

const ID: &str = "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17";

fn start() -> TestDaemon {
    start_with(Opts::default())
}

fn start_with(opts: Opts) -> TestDaemon {
    TestDaemon::start(Opts {
        sleep_after_secs: Some(1),
        waves_settle_ms: opts.waves_settle_ms.or(Some(200)),
        ..opts
    })
}

fn wait_activity(c: &mut TestClient, key: &str, activity: Activity) {
    c.next_sessions(|s| {
        s.iter()
            .any(|v| v.key == key && v.activity == Some(activity))
    });
}

/// A session at rest in `folder`, asleep after its second.
fn asleep_in(d: &TestDaemon, c: &mut TestClient, folder: &str) -> String {
    let (key, pid) = c.start_session("dorme", folder);
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("finished"), pid);
    wait_activity(c, &key, Activity::Idle);
    assert!(comes_true_within(TIMEOUT, || asleep(d, &key)));
    key
}

fn asleep_row(d: &TestDaemon, c: &mut TestClient) -> String {
    asleep_in(d, c, &d.work_str())
}

fn asleep(d: &TestDaemon, key: &str) -> bool {
    let rail = TestClient::current(&d.socket());
    let v = view(&rail, key);
    !v.open && v.asleep
}

/// A session that sends, awake and with no Janus state, so it never sleeps; attached by `c`.
fn sender(d: &TestDaemon, c: &mut TestClient, name: &str) -> String {
    let (key, _) = c.start_session(name, &d.work_str());
    c.attach(&key, 0, 0);
    key
}

/// `argos_send(to, text)` from inside the session `by`: the answer and whether it is an error.
fn send(d: &TestDaemon, c: &mut TestClient, by: &str, to: &str, text: &str) -> (String, bool) {
    let call = mcp_inside(
        d,
        c,
        by,
        "argos_send",
        serde_json::json!({"session": to, "text": text}),
        None,
    );
    mcp_result(&call, Duration::from_secs(10))
}

fn kept(d: &TestDaemon, c: &mut TestClient, by: &str, to: &str, text: &str) {
    let (answer, error) = send(d, c, by, to, text);
    assert!(!error, "{answer}");
}

/// The woken row rests again, in a new state: Janus writes it as at the end of a turn.
fn rests(d: &TestDaemon, _c: &mut TestClient, key: &str) {
    let pid = || {
        let rail = TestClient::current(&d.socket());
        let v = view(&rail, key);
        v.pid.filter(|_| v.open)
    };
    assert!(comes_true_within(TIMEOUT, || pid().is_some()));
    let pid = pid().unwrap();
    // A new second, so the rest begins after the last message typed.
    std::thread::sleep(Duration::from_millis(1100));
    write_janus_with(
        &d.paths.janus_dir,
        ID,
        "waiting",
        Some("finished"),
        pid,
        serde_json::Value::Null,
        &iso_now(),
    );
}

/// Now as Janus writes it, `YYYY-MM-DDTHH:MM:SSZ` (the civil date from the days since 1970).
fn iso_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

fn waiting(d: &TestDaemon) -> Mailbox {
    fs::read_to_string(d.paths.home.join("mail.json"))
        .map(|t| Mailbox::from_json(&t).unwrap())
        .unwrap_or_default()
}

/// The fake Claude Code's echo of a message it read: once per message typed (the terminal's own
/// echo of the keys shows it a second time, without `eco:`).
fn said(from: &str, text: &str) -> String {
    format!("eco:\u{1b}[200~Recado de {from}, guardado pelo Argos até você voltar: {text}")
}

#[test]
fn two_senders_three_messages_arrive_in_order_once_each() {
    let d = start();
    let mut c = d.client();
    let key = asleep_row(&d, &mut c);
    let a = sender(&d, &mut c, "remetente-a");
    let b = sender(&d, &mut c, "remetente-b");
    kept(&d, &mut c, &a, "dorme", "primeiro");
    kept(&d, &mut c, &b, "dorme", "segundo");
    kept(&d, &mut c, &a, "dorme", "terceiro");
    assert_eq!(waiting(&d).count_for(&key, i64::MAX), 3);
    c.attach(&key, 0, 0);
    for (from, text) in [
        ("remetente-a", "primeiro"),
        ("remetente-b", "segundo"),
        ("remetente-a", "terceiro"),
    ] {
        rests(&d, &mut c, &key);
        c.wait_text(&key, &said(from, text));
    }
    // Each was found after the one before (`wait_text` reads on from the last match): the order.
    assert!(comes_true_within(TIMEOUT, || waiting(&d)
        .count_for(&key, i64::MAX)
        == 0));
    // None comes again, even past another rest.
    rests(&d, &mut c, &key);
    for (from, text) in [
        ("remetente-a", "primeiro"),
        ("remetente-b", "segundo"),
        ("remetente-a", "terceiro"),
    ] {
        assert!(!c.shows_within(&key, &said(from, text), Duration::from_millis(1500)));
    }
}

#[test]
fn a_message_reaches_a_row_that_rests_with_a_command_running_behind_it() {
    let d = start();
    let mut c = d.client();
    let key = asleep_row(&d, &mut c);
    let a = sender(&d, &mut c, "remetente-a");
    kept(&d, &mut c, &a, "dorme", "primeiro");
    kept(&d, &mut c, &a, "dorme", "segundo");
    c.attach(&key, 0, 0);
    // Woken, its turn ends with a command of his left running: the first message goes.
    rests_behind(&d, &key);
    wait_activity(&mut c, &key, Activity::Background);
    c.wait_text(&key, &said("remetente-a", "primeiro"));
    // One a turn: the next turn ends with the command still behind it, and the second goes.
    rests_behind(&d, &key);
    c.wait_text(&key, &said("remetente-a", "segundo"));
    assert!(comes_true_within(TIMEOUT, || waiting(&d)
        .count_for(&key, i64::MAX)
        == 0));
}

/// The row's turn ends with a command of his still running (`background.tasks`), in a new second.
fn rests_behind(d: &TestDaemon, key: &str) {
    let pid = || {
        let rail = TestClient::current(&d.socket());
        let v = view(&rail, key);
        v.pid.filter(|_| v.open)
    };
    assert!(comes_true_within(TIMEOUT, || pid().is_some()));
    let pid = pid().unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    write_janus_with(
        &d.paths.janus_dir,
        ID,
        "waiting",
        Some("finished"),
        pid,
        serde_json::json!({"agents": 0, "tasks": 1}),
        &iso_now(),
    );
}

#[test]
fn a_restart_in_the_middle_neither_loses_nor_repeats() {
    let mut d = start();
    let mut c = d.client();
    let key = asleep_row(&d, &mut c);
    let a = sender(&d, &mut c, "remetente-a");
    for text in ["primeiro", "segundo", "terceiro"] {
        kept(&d, &mut c, &a, "dorme", text);
    }
    c.attach(&key, 0, 0);
    rests(&d, &mut c, &key);
    c.wait_text(&key, &said("remetente-a", "primeiro"));
    assert!(comes_true_within(TIMEOUT, || waiting(&d)
        .count_for(&key, i64::MAX)
        == 2));
    drop(c);
    d.restart();
    assert_eq!(waiting(&d).count_for(&key, i64::MAX), 2);
    let mut c = d.client();
    assert_eq!(
        reply_error(&c.request(Request::Resume { key: key.clone() })),
        None
    );
    c.attach(&key, 0, 0);
    for text in ["segundo", "terceiro"] {
        rests(&d, &mut c, &key);
        c.wait_text(&key, &said("remetente-a", text));
    }
    assert!(comes_true_within(TIMEOUT, || waiting(&d)
        .count_for(&key, i64::MAX)
        == 0));
    // The one typed before the restart never comes again.
    rests(&d, &mut c, &key);
    assert!(!c.shows_within(
        &key,
        &said("remetente-a", "primeiro"),
        Duration::from_millis(1500)
    ));
}

#[test]
fn a_message_that_could_not_be_typed_stays_in_the_queue() {
    let d = start();
    let mut c = d.client();
    let key = asleep_row(&d, &mut c);
    let a = sender(&d, &mut c, "remetente-a");
    kept(&d, &mut c, &a, "dorme", "espera a caixa");
    c.next_sessions_within(Duration::from_secs(5), |s| {
        s.iter().any(|v| v.key == key && v.open)
    });
    c.attach(&key, 0, 0);
    // His draft in the box: nothing is typed over it.
    c.input(&key, "abc");
    rests(&d, &mut c, &key);
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(waiting(&d).count_for(&key, i64::MAX), 1);
    assert!(!c.shows_within(&key, &said("remetente-a", "espera a caixa"), Duration::ZERO));
    // He erases it, key by key: the message goes.
    for _ in 0..3 {
        c.input(&key, "\x7f");
    }
    c.wait_text(&key, &said("remetente-a", "espera a caixa"));
    assert!(comes_true_within(TIMEOUT, || waiting(&d)
        .count_for(&key, i64::MAX)
        == 0));
}

#[test]
fn a_message_for_a_row_awake_or_only_closed_is_refused() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = c.start_session("acordada", &d.work_str());
    let a = sender(&d, &mut c, "remetente-a");
    assert_eq!(send(&d, &mut c, &a, "acordada", "oi"), (AWAKE.into(), true));
    c.input(&key, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == key && !v.open));
    assert_eq!(
        send(&d, &mut c, &a, "acordada", "oi"),
        (CLOSED.into(), true)
    );
    assert_eq!(waiting(&d).count_for(&key, i64::MAX), 0);
}

#[test]
fn a_client_that_is_not_the_session_it_names_is_refused() {
    // Review of #145: any client of the socket typed "Recado de central…" into a sleeping session.
    let d = start();
    let mut c = d.client();
    let key = asleep_row(&d, &mut c);
    let a = sender(&d, &mut c, "remetente-a");
    let sent = c.request(Request::Send {
        to: key.clone(),
        by: a.clone(),
        text: "de fora".into(),
        due: None,
        his: false,
    });
    assert_eq!(reply_error(&sent).as_deref(), Some(NOT_INSIDE));
    let woken = c.request(Request::Wake {
        key: key.clone(),
        by: a.clone(),
    });
    assert_eq!(reply_error(&woken).as_deref(), Some(NOT_INSIDE));
    // `argosd send --by` from outside the session: the argument is not trusted.
    let (code, out, err) = send_cli(&d, "dorme", &a, "de fora");
    assert_eq!((code, out.as_str(), err.trim()), (Some(1), "", NOT_INSIDE));
    assert_eq!(waiting(&d).count_for(&key, i64::MAX), 0);
    std::thread::sleep(Duration::from_millis(500));
    assert!(asleep(&d, &key));
}

#[test]
fn a_message_for_a_row_of_another_profile_is_refused() {
    let d = start_with(Opts {
        table: Some("alfa\t{root}/work\nbeta\t{root}/beta\npadrao\talfa\n".into()),
        ..Opts::default()
    });
    let beta = d.dir.path().join("beta");
    fs::create_dir_all(&beta).unwrap();
    let mut c = d.client();
    let key = asleep_in(&d, &mut c, &beta.display().to_string());
    let a = sender(&d, &mut c, "remetente-a");
    let (answer, error) = send(&d, &mut c, &a, "dorme", "de outro perfil");
    assert!(error, "{answer}");
    let file = d.paths.home.join("recado.txt");
    fs::write(&file, "de outro perfil").unwrap();
    c.input(
        &a,
        &format!(
            "send {} {} {a} dorme {}\r",
            env!("CARGO_BIN_EXE_argosd"),
            d.paths.home.display(),
            file.display()
        ),
    );
    c.wait_text(&a, "send-exit:1");
    assert_eq!(waiting(&d).count_for(&key, i64::MAX), 0);
    assert!(asleep(&d, &key));
}

#[test]
fn a_wake_that_does_not_open_leaves_the_row_asleep_and_the_message_for_the_next() {
    // A wake again two seconds after one that did not open it.
    let d = start_with(Opts {
        mail_wake_again_secs: Some(2),
        ..Opts::default()
    });
    let folder = d.work().join("sub");
    fs::create_dir_all(&folder).unwrap();
    let mut c = d.client();
    let key = asleep_in(&d, &mut c, &folder.display().to_string());
    let a = sender(&d, &mut c, "remetente-a");
    // Its folder went away: the wave cannot open it.
    fs::remove_dir_all(&folder).unwrap();
    kept(&d, &mut c, &a, "dorme", "para depois");
    std::thread::sleep(Duration::from_millis(1500));
    assert!(asleep(&d, &key));
    assert_eq!(waiting(&d).count_for(&key, i64::MAX), 1);
    // The folder is back: the next try opens it by itself, and the message goes, once.
    fs::create_dir_all(&folder).unwrap();
    c.next_sessions_within(Duration::from_secs(10), |s| {
        s.iter().any(|v| v.key == key && v.open)
    });
    c.attach(&key, 0, 0);
    rests(&d, &mut c, &key);
    c.wait_text(&key, &said("remetente-a", "para depois"));
    assert!(comes_true_within(TIMEOUT, || waiting(&d)
        .count_for(&key, i64::MAX)
        == 0));
    rests(&d, &mut c, &key);
    assert!(!c.shows_within(
        &key,
        &said("remetente-a", "para depois"),
        Duration::from_millis(1500)
    ));
}

#[test]
fn a_restart_with_the_row_still_in_the_queue_of_the_waves_delivers_its_message_once() {
    // Review of #145: the queue of the waves lives in memory. A long settle keeps three senders
    // "starting", so the gate is full and the woken row waits in the queue.
    let mut d = start_with(Opts {
        waves_settle_ms: Some(60_000),
        ..Opts::default()
    });
    let mut c = d.client();
    let key = asleep_row(&d, &mut c);
    let a = sender(&d, &mut c, "remetente-a");
    sender(&d, &mut c, "remetente-b");
    sender(&d, &mut c, "remetente-c");
    kept(&d, &mut c, &a, "dorme", "depois do reinicio");
    assert!(comes_true_within(TIMEOUT, || {
        let rail = TestClient::current(&d.socket());
        let v = view(&rail, &key);
        v.queued && !v.open
    }));
    drop(c);
    d.restart();
    assert_eq!(waiting(&d).count_for(&key, i64::MAX), 1);
    let mut c = d.client();
    // Nothing is starting in the new life: it opens by itself, and the message goes, once.
    c.next_sessions_within(Duration::from_secs(10), |s| {
        s.iter().any(|v| v.key == key && v.open)
    });
    c.attach(&key, 0, 0);
    rests(&d, &mut c, &key);
    c.wait_text(&key, &said("remetente-a", "depois do reinicio"));
    assert!(comes_true_within(TIMEOUT, || waiting(&d)
        .count_for(&key, i64::MAX)
        == 0));
    rests(&d, &mut c, &key);
    assert!(!c.shows_within(
        &key,
        &said("remetente-a", "depois do reinicio"),
        Duration::from_millis(1500)
    ));
}

#[test]
fn at_start_a_row_with_a_message_stays_past_the_seven_days_and_a_message_off_the_rail_leaves() {
    // Review of #145: the expiry at start kept no row for its messages.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let old = now - argos_core::registry::RETENTION_SECS - 3600;
    let mut registry = argos_core::registry::Registry::default();
    for (key, name) in [
        ("k-com-recado", "com-recado"),
        ("k-sem-recado", "sem-recado"),
    ] {
        registry.add(key.into(), name, "{root}/work", old).unwrap();
        registry.sleep(key, old);
    }
    let mut mailbox = Mailbox::default();
    mailbox
        .push("k-com-recado", "remetente-a", "ainda vale", old)
        .unwrap();
    mailbox
        .push("k-fora", "remetente-a", "de ninguém", old)
        .unwrap();
    let d = start_with(Opts {
        sessions_json: Some(registry.to_json()),
        mail_json: Some(mailbox.to_json()),
        ..Opts::default()
    });
    let rail = TestClient::current(&d.socket());
    assert!(rail.iter().any(|v| v.key == "k-com-recado"));
    assert!(rail.iter().all(|v| v.key != "k-sem-recado"));
    let kept = waiting(&d);
    assert_eq!(kept.count_for("k-com-recado", i64::MAX), 1);
    assert_eq!(kept.count_for("k-fora", i64::MAX), 0);
}

#[test]
fn dismiss_reports_two_kept_messages_and_removes_only_its_mail() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let mut registry = argos_core::registry::Registry::default();
    let mut mailbox = Mailbox::default();
    for key in ["gone", "stays"] {
        registry.add(key.into(), key, "{root}/work", now).unwrap();
        registry.close(key, now);
        mailbox.push(key, "sender", "first", now).unwrap();
    }
    mailbox.push("gone", "sender", "second", now).unwrap();
    let d = start_with(Opts {
        sessions_json: Some(registry.to_json()),
        mail_json: Some(mailbox.to_json()),
        ..Opts::default()
    });
    let reply = d.client().request(Request::Dismiss {
        key: "gone".into(),
        force: false,
    });
    assert_eq!(reply_error(&reply), None);
    // Kept with no sender's key and no central open: nobody takes them back, and the reply says
    // who sent them (review of #286: they left in silence).
    let reply = serde_json::to_value(reply).unwrap();
    assert_eq!(reply["mail_left"], 0);
    assert_eq!(reply["mail_lost"], serde_json::json!(["sender", "sender"]));
    let remaining = waiting(&d);
    assert_eq!(remaining.count_for("gone", i64::MAX), 0);
    assert_eq!(remaining.count_for("stays", i64::MAX), 1);
}

#[test]
fn argos_end_of_a_row_whose_messages_nobody_takes_back_says_who_sent_them() {
    // Review of #286: the reply's `mail_lost` read as empty in `cli.rs` passed every test, and
    // argos_end and argosd end said nothing of the messages that left with no way back.
    let now = unix_now();
    let mut registry = argos_core::registry::Registry::default();
    registry
        .add("gone".into(), "gone", "{root}/work", now)
        .unwrap();
    registry.close("gone", now);
    let mut mailbox = Mailbox::default();
    for (by, text) in [("remetente-a", "primeiro"), ("remetente-b", "segundo")] {
        mailbox.push("gone", by, text, now).unwrap();
    }
    let d = start_with(Opts {
        sessions_json: Some(registry.to_json()),
        mail_json: Some(mailbox.to_json()),
        ..Opts::default()
    });
    let mut c = d.client();
    let by = sender(&d, &mut c, "quem-tira");
    let call = mcp_inside(
        &d,
        &mut c,
        &by,
        "argos_end",
        serde_json::json!({"session": "gone"}),
        None,
    );
    let (answer, error) = mcp_result(&call, Duration::from_secs(10));
    assert!(!error, "{answer}");
    // Kept with no sender's key and no central in the profile: nobody takes them back.
    assert!(
        answer.ends_with(
            "2 recados de remetente-a e remetente-b saíram sem volta: ninguém no trilho os \
             recebe."
        ),
        "{answer}"
    );
    assert_eq!(waiting(&d).count_for("gone", i64::MAX), 0);
}

/// The letter from Argos that goes back with `text`, for a message `by` sent to `to`, waits for
/// `key`.
fn back_waits_for(d: &TestDaemon, key: &str, by: &str, to: &str, text: &str) -> bool {
    waiting(d).first_for(key, i64::MAX).is_some_and(|l| {
        l.from == "Argos" && l.text == argos_core::mail::returned_off_rail(by, to, text)
    })
}

/// A sleeping row with a message from `remetente`, held closed in the queue of the waves: a long
/// settle keeps four senders "starting", so the gate is full and the wake does not open it, and
/// stays full when a test closes `remetente` and the central (with three, it opened the row
/// before the `Dismiss` that follows, 1 run in 15).
fn held_asleep_with_a_message(d: &TestDaemon, c: &mut TestClient) -> (String, String) {
    held_asleep_with(d, c, "para quem saiu")
}

/// `held_asleep_with_a_message`, with `text` as the message.
fn held_asleep_with(d: &TestDaemon, c: &mut TestClient, text: &str) -> (String, String) {
    let key = asleep_row(d, c);
    let by = sender(d, c, "remetente");
    sender(d, c, "remetente-b");
    sender(d, c, "remetente-c");
    sender(d, c, "remetente-d");
    kept(d, c, &by, "dorme", text);
    assert!(comes_true_within(TIMEOUT, || {
        let v = view(&TestClient::current(&d.socket()), &key).clone();
        v.queued && !v.open
    }));
    (key, by)
}

#[test]
fn a_message_for_a_sleeping_row_taken_off_the_rail_goes_back_to_its_sender() {
    // Taking a sleeping row off the rail (argos_end, his Tirar do trilho) dropped the messages
    // kept for it, and their senders had been told not to send them again.
    let d = start_with(Opts {
        waves_settle_ms: Some(60_000),
        ..Opts::default()
    });
    let mut c = d.client();
    let (key, by) = held_asleep_with_a_message(&d, &mut c);
    let reply = c.request(Request::Dismiss {
        key: key.clone(),
        force: false,
    });
    assert_eq!(reply_error(&reply), None);
    assert_eq!(serde_json::to_value(&reply).unwrap()["mail_left"], 1);
    assert!(back_waits_for(
        &d,
        &by,
        "remetente",
        "dorme",
        "para quem saiu"
    ));
    assert_eq!(waiting(&d).count_for(&key, i64::MAX), 0);
}

#[test]
fn a_message_as_long_as_a_message_may_be_still_goes_back_when_its_row_leaves_the_rail() {
    // A message of MAIL_MAX bytes, of two-byte characters: the frame of its way back would pass
    // the limit, the queue would refuse it, and it would leave with no one to get it (review of
    // #286). It goes back cut to fit, and says so, as a stranded letter does.
    let d = start_with(Opts {
        waves_settle_ms: Some(60_000),
        ..Opts::default()
    });
    let mut c = d.client();
    let long = "é".repeat(argos_core::mail::MAIL_MAX / 2);
    let (key, by) = held_asleep_with(&d, &mut c, &long);
    let reply = c.request(Request::Dismiss {
        key: key.clone(),
        force: false,
    });
    assert_eq!(reply_error(&reply), None);
    let reply = serde_json::to_value(&reply).unwrap();
    assert_eq!(reply["mail_left"], 1);
    assert_eq!(reply["mail_lost"], serde_json::Value::Null);
    let mailbox = waiting(&d);
    let back = mailbox.first_for(&by, i64::MAX).unwrap();
    assert_eq!(back.from, "Argos");
    assert!(back.text.len() <= argos_core::mail::MAIL_MAX);
    assert!(back.text.ends_with(argos_core::mail::RETURNED_CUT));
    assert!(back_waits_for(&d, &by, "remetente", "dorme", &long));
    assert_eq!(waiting(&d).count_for(&key, i64::MAX), 0);
}

/// A central of the profile of the work folder, and rows that sleep after a second.
fn start_with_central_and_sleep() -> (TestDaemon, String) {
    let d = TestDaemon::start(Opts {
        central: true,
        sleep_after_secs: Some(1),
        waves_settle_ms: Some(60_000),
        table: Some(
            "perfil-teste\t{root}/work\nclaude\tperfil-teste\t{root}/.claude-x\npadrao\tperfil-teste\n"
                .into(),
        ),
        ..Opts::default()
    });
    let mut c = d.client();
    c.next_sessions_within(Duration::from_secs(10), |s| {
        s.iter().any(|v| v.central && v.open)
    });
    let central = TestClient::current(&d.socket())
        .into_iter()
        .find(|v| v.central)
        .unwrap()
        .key;
    (d, central)
}

#[test]
fn a_message_whose_sender_left_the_rail_goes_to_the_central_when_its_row_leaves_too() {
    let (d, central) = start_with_central_and_sleep();
    let mut c = d.client();
    let (key, by) = held_asleep_with_a_message(&d, &mut c);
    c.input(&by, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == by && !v.open));
    let gone = c.request(Request::Dismiss {
        key: by.clone(),
        force: false,
    });
    assert_eq!(reply_error(&gone), None);
    // A row that took the sender's name since is no sender of it.
    let (namesake, _) = c.start_session("remetente", &d.work_str());
    let reply = c.request(Request::Dismiss {
        key: key.clone(),
        force: false,
    });
    assert_eq!(reply_error(&reply), None);
    assert_eq!(serde_json::to_value(&reply).unwrap()["mail_left"], 1);
    assert!(back_waits_for(
        &d,
        &central,
        "remetente",
        "dorme",
        "para quem saiu"
    ));
    assert_eq!(waiting(&d).count_for(&namesake, i64::MAX), 0);
}

#[test]
fn a_message_whose_sender_left_waits_for_the_central_closed_for_now_when_its_row_leaves() {
    // The profile's central closed for now (its morning renewal, a wait for the hub), which comes
    // back in its own line: the message goes to its queue and waits for it, as a stranded letter
    // waits for it (#284). Without that, it left with no one to take it.
    let (d, central) = start_with_central_and_sleep();
    let mut c = d.client();
    let (key, by) = held_asleep_with_a_message(&d, &mut c);
    c.input(&by, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == by && !v.open));
    let gone = c.request(Request::Dismiss {
        key: by.clone(),
        force: false,
    });
    assert_eq!(reply_error(&gone), None);
    c.attach(&central, 0, 0);
    c.input(&central, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == central && !v.open));
    let reply = c.request(Request::Dismiss {
        key: key.clone(),
        force: false,
    });
    assert_eq!(reply_error(&reply), None);
    let reply = serde_json::to_value(&reply).unwrap();
    assert_eq!(reply["mail_left"], 1);
    assert_eq!(reply["mail_lost"], serde_json::Value::Null);
    assert!(back_waits_for(
        &d,
        &central,
        "remetente",
        "dorme",
        "para quem saiu"
    ));
    // The central back, in its own line: the message is there for it.
    assert_eq!(
        reply_error(&c.request(Request::OpenCentral { profile: None })),
        None
    );
    assert!(comes_true_within(TIMEOUT, || view(
        &TestClient::current(&d.socket()),
        &central
    )
    .open));
    assert!(back_waits_for(
        &d,
        &central,
        "remetente",
        "dorme",
        "para quem saiu"
    ));
    assert_eq!(waiting(&d).count_for(&key, i64::MAX), 0);
}

#[test]
fn argos_end_of_a_sleeping_row_says_its_messages_went_back() {
    let d = start_with(Opts {
        waves_settle_ms: Some(60_000),
        ..Opts::default()
    });
    let mut c = d.client();
    let (key, by) = held_asleep_with_a_message(&d, &mut c);
    let call = mcp_inside(
        &d,
        &mut c,
        &by,
        "argos_end",
        serde_json::json!({"session": "dorme"}),
        None,
    );
    let (answer, error) = mcp_result(&call, Duration::from_secs(10));
    assert!(!error, "{answer}");
    assert!(
        answer.ends_with("1 recado que esperava por ela foi devolvido."),
        "{answer}"
    );
    assert!(back_waits_for(
        &d,
        &by,
        "remetente",
        "dorme",
        "para quem saiu"
    ));
    assert!(
        TestClient::current(&d.socket())
            .iter()
            .all(|v| v.key != key)
    );
}

/// `argosd send <name> --by <key>` with `text` on standard input, from the test's own process.
fn send_cli(d: &TestDaemon, name: &str, by: &str, text: &str) -> (Option<i32>, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_argosd"))
        .args(["send", name, "--by", by])
        .env_clear()
        .env("HOME", &d.paths.user_home)
        .env("ARGOS_HOME", &d.paths.home)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// `argosd send` from inside the session `by`, as the plugin's hook runs it: the exit code and
/// what it printed.
fn send_inside(
    d: &TestDaemon,
    c: &mut TestClient,
    by: &str,
    name: &str,
    text: &str,
) -> (String, String, String) {
    let file = d.paths.home.join(format!("recado-{by}-{name}.txt"));
    fs::write(&file, text).unwrap();
    c.input(
        by,
        &format!(
            "send {} {} {by} {name} {}\r",
            env!("CARGO_BIN_EXE_argosd"),
            d.paths.home.display(),
            file.display()
        ),
    );
    let done = d.paths.home.join(format!("recado-{by}-{name}.txt.code"));
    assert!(comes_true_within(TIMEOUT, || fs::read_to_string(&done)
        .is_ok_and(|t| t.ends_with('\n'))));
    let read =
        |ext: &str| fs::read_to_string(format!("{}.{ext}", file.display())).unwrap_or_default();
    (read("code").trim().to_string(), read("out"), read("err"))
}

#[test]
fn argosd_send_keeps_a_message_for_a_sleeping_row_and_says_so() {
    let d = start();
    let mut c = d.client();
    let key = asleep_row(&d, &mut c);
    // The sender: another row, awake, whose name on the rail signs the message.
    let by = sender(&d, &mut c, "remetente");
    let (code, out, err) = send_inside(&d, &mut c, &by, "dorme", "linha um\nlinha dois");
    assert_eq!(code, "0", "{err}");
    assert_eq!(out.trim(), argos_core::mail::kept("dorme"));
    let kept = waiting(&d);
    assert_eq!(kept.count_for(&key, i64::MAX), 1);
    let letter = kept.first_for(&key, i64::MAX).unwrap();
    assert_eq!(
        (letter.from.as_str(), letter.text.as_str()),
        ("remetente", "linha um\nlinha dois")
    );
}

#[test]
fn argosd_send_lets_a_message_for_a_row_awake_go_as_a_send_message() {
    let d = start();
    let mut c = d.client();
    let (awake, _) = c.start_session("acordada", &d.work_str());
    let by = sender(&d, &mut c, "remetente");
    let (code, out, err) = send_inside(&d, &mut c, &by, "acordada", "oi");
    assert_eq!(code, "1");
    assert!(out.is_empty());
    assert_eq!(err.trim(), AWAKE);
    assert_eq!(waiting(&d).count_for(&awake, i64::MAX), 0);
}

/// The conversation a row sent into Claude Code's background, and the one it held before.
const HELD: &str = "5b8e2f14-7c3a-4d9e-b1f6-0a2c4e6d8f13";
const FORKED: &str = "9e3c1a57-2f4b-4e8d-a6c0-1d3f5b7e9a24";
/// Another conversation the row runs later.
const OTHER: &str = "6c2a8e4f-0b1d-4f3a-9e5c-7d1b3f5a9c08";

/// A daemon whose perfis table names a Claude Code home, so its roster ties forks; no row
/// sleeps, so a letter not typed is one held, not one waiting for a wake.
fn start_with_roster() -> TestDaemon {
    TestDaemon::start(Opts {
        table: Some(
            "perfil-teste\t{root}/work\nclaude\tperfil-teste\t{root}/.claude-x\npadrao\tperfil-teste\n"
                .into(),
        ),
        ..Opts::default()
    })
}

/// A conversation's box, with the session's name in its top rule, as Claude Code draws a named
/// session attached in the background.
fn conversation_box() -> String {
    format!("⏺ ok\n\n──────────────── fundo (2) ─\n❯ \n{RULE}\n  pasta · main\n")
}

/// A session that sends, at rest, so a letter for it is typed: its key.
fn idle_sender(d: &TestDaemon, c: &mut TestClient, name: &str, id: &str) -> String {
    let (key, pid) = c.start_session(name, &d.work_str());
    c.attach(&key, 0, 0);
    write_janus(&d.paths.janus_dir, id, "waiting", Some("finished"), pid);
    wait_activity(c, &key, Activity::Idle);
    key
}

/// Long enough for several looks at Janus: a letter that could be typed would be by then.
const HELD_FOR: Duration = Duration::from_secs(4);

/// The row `fundo`, whose conversation went into Claude Code's background: a worker the roster
/// ties to it, whose Janus record says `state`. The row's key and the worker, to stop at the end.
fn forked_row(d: &TestDaemon, c: &mut TestClient, state: &str) -> (String, std::process::Child) {
    let (key, pid) = c.start_session("fundo", &d.work_str());
    write_janus(&d.paths.janus_dir, HELD, "working", None, pid);
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(HELD))
    });
    let (worker, mut record) = left_behind(&key, FORKED);
    let home = d.paths.user_home.join(".claude-x");
    fs::create_dir_all(home.join("daemon")).unwrap();
    let roster = serde_json::json!({"proto": 1, "workers": {&FORKED[..8]: {
        "sessionId": FORKED, "replPid": worker.id(), "cwd": d.work_str(),
        "dispatch": {"sessionId": FORKED, "source": "slash",
                     "launch": {"mode": "resume", "fork": true,
                                "sessionId": format!("{}/projects/p/{HELD}.jsonl", home.display())}},
    }}});
    fs::write(home.join("daemon/roster.json"), roster.to_string()).unwrap();
    record["cwd"] = serde_json::json!(d.work_str());
    record["state"] = serde_json::json!(state);
    record["since"] = serde_json::json!(iso_now());
    record["updated_at"] = serde_json::json!(iso_now());
    fs::write(
        d.paths.janus_dir.join(format!("claude-code-{FORKED}.json")),
        record.to_string(),
    )
    .unwrap();
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter().any(|v| v.key == key && v.forked && v.open)
    });
    (key, worker)
}

/// The worker's conversation rests again, in a new second.
fn fork_rests(d: &TestDaemon, worker: u32) {
    std::thread::sleep(Duration::from_millis(1100));
    let (_, mut record) = left_behind("-", FORKED);
    record["cwd"] = serde_json::json!(d.work_str());
    record["pid"] = serde_json::json!(worker);
    record["since"] = serde_json::json!(iso_now());
    record["updated_at"] = serde_json::json!(iso_now());
    fs::write(
        d.paths.janus_dir.join(format!("claude-code-{FORKED}.json")),
        record.to_string(),
    )
    .unwrap();
}

/// Draws the file `name` with `text` on the row's screen, through the fake Claude Code.
fn draw(d: &TestDaemon, c: &mut TestClient, key: &str, name: &str, text: &str) {
    let file = d.paths.home.join(name);
    fs::write(&file, text).unwrap();
    c.input(key, &format!("draw {}\r", file.display()));
}

const RULE: &str = "──────────────────────────────────────────";

#[test]
fn a_message_for_a_row_whose_conversation_went_to_the_background_is_typed_into_its_window() {
    // 01/12, 19:29: a slash command sent the central's conversation into Claude Code's
    // background. Its window kept the name "central" and an inbox no turn reads, so a SendMessage
    // to the name was held there for good. argosd keeps the message instead, and types it into
    // the window, which is attached to the conversation in the background, once the row rests.
    let d = start_with_roster();
    let mut c = d.client();
    let (key, mut worker) = forked_row(&d, &mut c, "working");
    c.attach(&key, 0, 0);
    draw(&d, &mut c, &key, "conversa.txt", &conversation_box());
    c.wait_text(&key, "fundo (2)");

    // The plugin's hook runs `argosd send` for a SendMessage to the row's name: kept, and said so.
    let by = sender(&d, &mut c, "remetente");
    let (code, out, err) = send_inside(&d, &mut c, &by, "fundo", "o lote da volta");
    assert_eq!(code, "0", "{err}");
    assert_eq!(out.trim(), argos_core::mail::kept_forked("fundo"));

    // Typed into the row's window once it rests, once.
    fork_rests(&d, worker.id());
    c.wait_text(&key, &said("remetente", "o lote da volta"));
    assert!(comes_true_within(TIMEOUT, || waiting(&d)
        .count_for(&key, i64::MAX)
        == 0));
    assert!(!c.shows_within(
        &key,
        &said("remetente", "o lote da volta"),
        Duration::from_millis(1500)
    ));
    worker.kill().unwrap();
    worker.wait().unwrap();
}

#[test]
fn nothing_is_typed_while_the_window_shows_claude_codes_agent_view_or_a_screen_it_does_not_know() {
    // The box's words are drawn faint, as Claude Code draws a suggestion: the box reads empty, so
    // only the rules on the screen keep the letter out (drawn plain, they read as his text, and
    // nothing would be typed whatever the rules said).
    // Live on 01/12 (Claude Code 2.1.334): a ← in a window attached to a background session goes
    // to the agent view, whose box looks like a conversation's; a letter typed there became the
    // prompt of a new background session. The key count says the box is empty. Only a box with
    // the session's name in its rule is the conversation: the agent view as it is worded today,
    // and one worded otherwise, hold the letter.
    let d = start_with_roster();
    let mut c = d.client();
    let (key, mut worker) = forked_row(&d, &mut c, "working");
    let by = sender(&d, &mut c, "remetente");
    let (code, _, err) = send_inside(&d, &mut c, &by, "fundo", "para a conversa");
    assert_eq!(code, "0", "{err}");
    c.attach(&key, 0, 0);
    for (file, view, mark) in [
        (
            "agentes.txt",
            format!(
                "   alguma-sessao        stopped   2h\n\n{RULE}\n❯ \x1b[2mdescribe a task for a new \
                 session\x1b[22m\n{RULE}\n  enter to return · space to reply · ctrl+x to remove\n"
            ),
            "space to reply",
        ),
        (
            "outra-versao.txt",
            format!(
                "   alguma-sessao        stopped   2h\n\n{RULE}\n❯ \x1b[2mstart something new\x1b[22m\n\
                 {RULE}\n  press enter to go back\n"
            ),
            "go back",
        ),
        // A named box, but another session's: the window went to it from the agent view.
        (
            "outra-sessao.txt",
            format!("⏺ ok\n\n──────────────── outra-sessao ─\n❯ \n{RULE}\n  pasta · main\n"),
            "outra-sessao",
        ),
    ] {
        draw(&d, &mut c, &key, file, &view);
        c.wait_text(&key, mark);
        fork_rests(&d, worker.id());
        assert!(!c.shows_within(&key, &said("remetente", "para a conversa"), HELD_FOR));
        assert_eq!(waiting(&d).count_for(&key, i64::MAX), 1);
    }
    // Back on the conversation: typed.
    draw(&d, &mut c, &key, "conversa.txt", &conversation_box());
    c.wait_text(&key, "fundo (2)");
    fork_rests(&d, worker.id());
    c.wait_text(&key, &said("remetente", "para a conversa"));
    worker.kill().unwrap();
    worker.wait().unwrap();
}

#[test]
fn a_letter_kept_for_the_background_reaches_the_conversation_the_row_resumed_after_a_restart() {
    // Review of #271, the 23:01 sequence of 01/12: the restart stops the worker, and the row comes
    // back with `--resume <fork id>`, in its own window, no longer forked. The letter kept for
    // that conversation is typed there.
    let d = start_with_roster();
    let mut c = d.client();
    let (key, mut worker) = forked_row(&d, &mut c, "working");
    let by = sender(&d, &mut c, "remetente");
    let (code, _, err) = send_inside(&d, &mut c, &by, "fundo", "para o fundo");
    assert_eq!(code, "0", "{err}");
    // The row's own process now runs that conversation, written before the worker goes: a
    // restart closes the row, and nothing relinks it to its older conversation meanwhile.
    c.attach(&key, 0, 0);
    let pid = view(&TestClient::current(&d.socket()), &key).pid.unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    write_janus_with(
        &d.paths.janus_dir,
        FORKED,
        "waiting",
        Some("finished"),
        pid,
        serde_json::Value::Null,
        &iso_now(),
    );
    fs::remove_file(d.paths.janus_dir.join(format!("claude-code-{HELD}.json"))).unwrap();
    worker.kill().unwrap();
    worker.wait().unwrap();
    c.next_sessions_within(Duration::from_secs(5), |s| {
        s.iter()
            .any(|v| v.key == key && !v.forked && v.claude_session_id.as_deref() == Some(FORKED))
    });
    c.wait_text(&key, &said("remetente", "para o fundo"));
    assert!(comes_true_within(TIMEOUT, || waiting(&d)
        .count_for(&key, i64::MAX)
        == 0));
}

#[test]
fn a_letter_for_a_conversation_the_row_left_goes_back_to_its_sender() {
    // The row runs another conversation now: the letter can never reach its own. It leaves the
    // queue, pins nothing, and goes back to the sender, who was told not to send it again.
    let d = start_with_roster();
    let mut c = d.client();
    let (key, mut worker) = forked_row(&d, &mut c, "working");
    let by = idle_sender(&d, &mut c, "remetente", ID);
    let (code, _, err) = send_inside(&d, &mut c, &by, "fundo", "para o fundo");
    assert_eq!(code, "0", "{err}");
    worker.kill().unwrap();
    worker.wait().unwrap();
    fs::remove_file(d.paths.janus_dir.join(format!("claude-code-{FORKED}.json"))).unwrap();
    c.attach(&key, 0, 0);
    let pid = view(&TestClient::current(&d.socket()), &key).pid.unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    write_janus_with(
        &d.paths.janus_dir,
        OTHER,
        "waiting",
        Some("finished"),
        pid,
        serde_json::Value::Null,
        &iso_now(),
    );
    assert!(comes_true_within(TIMEOUT, || waiting(&d)
        .count_for(&key, i64::MAX)
        == 0));
    // The sender's box, empty, at the end of its screen: the key count lost track with the send.
    draw(
        &d,
        &mut c,
        &by,
        "caixa.txt",
        &format!("\n{RULE}\n❯ \n{RULE}\n  pasta · main\n"),
    );
    c.wait_text(
        &by,
        &format!(
            "eco:\u{1b}[200~Recado de Argos, guardado pelo Argos até você voltar: {}",
            argos_core::mail::returned("remetente", "fundo", "para o fundo")
        ),
    );
    assert!(!c.shows_within(&key, &said("remetente", "para o fundo"), HELD_FOR));
    // The row is awake in its own window: the next SendMessage reaches it as one (the files of
    // the first send go first, so their exit code is not read again).
    for ext in ["code", "out", "err"] {
        let _ = fs::remove_file(d.paths.home.join(format!("recado-{by}-fundo.txt.{ext}")));
    }
    let (code, _, err) = send_inside(&d, &mut c, &by, "fundo", "depois");
    assert_eq!(code, "1");
    assert_eq!(err.trim(), AWAKE);
}

/// As `start_with_roster`, with the profile's central open: its key.
fn start_with_central() -> (TestDaemon, String) {
    central_daemon(None)
}

/// As `start_with_central`, with rows that rest sleeping after `sleep_after_secs`.
fn central_daemon(sleep_after_secs: Option<i64>) -> (TestDaemon, String) {
    let d = TestDaemon::start(Opts {
        central: true,
        sleep_after_secs,
        table: Some(
            "perfil-teste\t{root}/work\nclaude\tperfil-teste\t{root}/.claude-x\npadrao\tperfil-teste\n"
                .into(),
        ),
        ..Opts::default()
    });
    let mut c = d.client();
    c.next_sessions_within(Duration::from_secs(10), |s| {
        s.iter().any(|v| v.central && v.open)
    });
    let central = TestClient::current(&d.socket())
        .into_iter()
        .find(|v| v.central)
        .unwrap()
        .key;
    (d, central)
}

/// The row runs another conversation now: its letters for the background are stranded.
fn row_moves_on(d: &TestDaemon, c: &mut TestClient, key: &str, mut worker: std::process::Child) {
    worker.kill().unwrap();
    worker.wait().unwrap();
    fs::remove_file(d.paths.janus_dir.join(format!("claude-code-{FORKED}.json"))).unwrap();
    c.attach(key, 0, 0);
    let pid = view(&TestClient::current(&d.socket()), key).pid.unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    write_janus_with(
        &d.paths.janus_dir,
        OTHER,
        "waiting",
        Some("finished"),
        pid,
        serde_json::Value::Null,
        &iso_now(),
    );
}

/// Whether the letter from Argos that goes back with "para o fundo" waits for `key`.
fn returned_waits_for(d: &TestDaemon, key: &str) -> bool {
    waiting(d).first_for(key, i64::MAX).is_some_and(|l| {
        l.from == "Argos"
            && l.text == argos_core::mail::returned("remetente", "fundo", "para o fundo")
    })
}

#[test]
fn a_returned_letter_never_reaches_a_row_that_took_the_senders_name() {
    // The sender left the rail, and another row took its name, maybe in a client's folder: the
    // letter goes back by the sender's key, so the central hears it, not the namesake.
    let (d, central) = start_with_central();
    let mut c = d.client();
    let (key, worker) = forked_row(&d, &mut c, "working");
    let by = sender(&d, &mut c, "remetente");
    let (code, _, err) = send_inside(&d, &mut c, &by, "fundo", "para o fundo");
    assert_eq!(code, "0", "{err}");
    c.input(&by, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == by && !v.open));
    let reply = c.request(Request::Dismiss {
        key: by.clone(),
        force: false,
    });
    assert_eq!(reply_error(&reply), None);
    let (namesake, _) = c.start_session("remetente", &d.work_str());
    row_moves_on(&d, &mut c, &key, worker);
    assert!(comes_true_within(TIMEOUT, || returned_waits_for(
        &d, &central
    )));
    assert_eq!(waiting(&d).count_for(&namesake, i64::MAX), 0);
    assert_eq!(waiting(&d).count_for(&key, i64::MAX), 0);
}

#[test]
fn a_returned_letter_waits_while_the_sender_and_the_central_are_both_closed() {
    // The sender closed by him, and the profile's central closed for now (its morning renewal, a
    // wait for the hub, or closed for the night): the letter stays in the queue, and goes to the
    // central when it is back. It is not the row's to read, so the row sleeps meanwhile as any
    // row at rest, and nothing wakes it for it.
    let (d, central) = central_daemon(Some(1));
    let mut c = d.client();
    let (key, worker) = forked_row(&d, &mut c, "working");
    let by = sender(&d, &mut c, "remetente");
    let (code, _, err) = send_inside(&d, &mut c, &by, "fundo", "para o fundo");
    assert_eq!(code, "0", "{err}");
    c.input(&by, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == by && !v.open && !v.asleep));
    c.attach(&central, 0, 0);
    c.input(&central, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == central && !v.open));
    row_moves_on(&d, &mut c, &key, worker);
    // The row runs the other conversation now, and the Janus tick that saw it looked at its mail.
    assert!(comes_true_within(TIMEOUT, || {
        view(&TestClient::current(&d.socket()), &key)
            .claude_session_id
            .as_deref()
            == Some(OTHER)
    }));
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(waiting(&d).count_for(&key, i64::MAX), 1);
    assert!(!returned_waits_for(&d, &central));
    // The letter is no longer the row's: the list (and argos_unqueue, which reads it) counts none.
    assert_eq!(view(&TestClient::current(&d.socket()), &key).mail, 0);
    assert!(comes_true_within(TIMEOUT, || view(
        &TestClient::current(&d.socket()),
        &key
    )
    .asleep));
    std::thread::sleep(Duration::from_millis(1500));
    assert!(view(&TestClient::current(&d.socket()), &key).asleep);
    assert_eq!(waiting(&d).count_for(&key, i64::MAX), 1);
    // The central back: the letter goes to it, once.
    assert_eq!(
        reply_error(&c.request(Request::OpenCentral { profile: None })),
        None
    );
    assert!(comes_true_within(TIMEOUT, || returned_waits_for(
        &d, &central
    )));
    assert_eq!(waiting(&d).count_for(&key, i64::MAX), 0);
    assert_eq!(waiting(&d).count_for(&by, i64::MAX), 0);
    assert_eq!(waiting(&d).count_for(&central, i64::MAX), 1);
    assert!(view(&TestClient::current(&d.socket()), &key).asleep);
}

#[test]
fn a_returned_letter_for_a_sender_closed_and_not_asleep_goes_to_the_central() {
    // Closed by him, not asleep: nothing would wake it to read the letter.
    let (d, central) = start_with_central();
    let mut c = d.client();
    let (key, worker) = forked_row(&d, &mut c, "working");
    let by = sender(&d, &mut c, "remetente");
    let (code, _, err) = send_inside(&d, &mut c, &by, "fundo", "para o fundo");
    assert_eq!(code, "0", "{err}");
    c.input(&by, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == by && !v.open && !v.asleep));
    row_moves_on(&d, &mut c, &key, worker);
    assert!(comes_true_within(TIMEOUT, || returned_waits_for(
        &d, &central
    )));
    assert_eq!(waiting(&d).count_for(&by, i64::MAX), 0);
}

#[test]
fn a_returned_letter_as_long_as_a_letter_may_be_still_goes_back() {
    // A letter of MAIL_MAX bytes, of two-byte characters: its frame on the way back would pass the
    // limit, and it left the queue with no one to get it. It goes back cut to fit, and says so.
    let (d, central) = start_with_central();
    let mut c = d.client();
    let (key, worker) = forked_row(&d, &mut c, "working");
    let by = sender(&d, &mut c, "remetente");
    let long = "é".repeat(argos_core::mail::MAIL_MAX / 2);
    let (code, _, err) = send_inside(&d, &mut c, &by, "fundo", &long);
    assert_eq!(code, "0", "{err}");
    c.input(&by, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == by && !v.open && !v.asleep));
    row_moves_on(&d, &mut c, &key, worker);
    assert!(comes_true_within(TIMEOUT, || waiting(&d)
        .first_for(&central, i64::MAX)
        .is_some_and(|l| l.from == "Argos")));
    // What went back, read for itself: the frame, then the start of the text, cut on a character
    // and said, all within a letter.
    let back = waiting(&d)
        .first_for(&central, i64::MAX)
        .unwrap()
        .text
        .clone();
    let mail_max = argos_core::mail::MAIL_MAX;
    assert!(back.len() <= mail_max, "{} bytes", back.len());
    assert!(back.len() > mail_max - 4, "cut more than one character");
    let kept = back
        .strip_prefix(argos_core::mail::returned("remetente", "fundo", "").as_str())
        .and_then(|b| b.strip_suffix(argos_core::mail::RETURNED_CUT))
        .expect("the frame, then the notice of the cut");
    assert!(!kept.is_empty() && long.starts_with(kept));
    assert_eq!(waiting(&d).count_for(&key, i64::MAX), 0);
}

#[test]
fn a_command_waits_while_a_forked_row_shows_a_box_that_does_not_name_it() {
    // The named box is asked of everything argos types into a forked row, in one place: the
    // `command` op too, with a view whose words the phrase guard does not know.
    let d = start_with_roster();
    let mut c = d.client();
    let (key, mut worker) = forked_row(&d, &mut c, "working");
    c.attach(&key, 0, 0);
    draw(
        &d,
        &mut c,
        &key,
        "outra-versao.txt",
        &format!(
            "   alguma-sessao   stopped   2h\n\n{RULE}\n❯ \x1b[2mstart something new\x1b[22m\n\
             {RULE}\n  press enter to go back\n"
        ),
    );
    c.wait_text(&key, "go back");
    fork_rests(&d, worker.id());
    wait_activity(&mut c, &key, Activity::Idle);
    std::thread::sleep(Duration::from_millis(1200));
    let command = |c: &mut TestClient| {
        reply_error(&c.request(Request::Command {
            key: key.clone(),
            text: "/effort high".into(),
        }))
    };
    assert_eq!(command(&mut c).as_deref(), Some(argos_core::command::DRAFT));
    draw(&d, &mut c, &key, "conversa.txt", &conversation_box());
    c.wait_text(&key, "fundo (2)");
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(command(&mut c), None);
    c.wait_text(&key, "eco:/effort high");
    worker.kill().unwrap();
    worker.wait().unwrap();
}

// ── The reminder at its time: a closed row, or one gone from the rail, gets a new session ──

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// The fake Claude Code's first prompt of the session named `name`, once it was born.
fn born_prompt(d: &TestDaemon, c: &mut TestClient, name: &str) -> String {
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.name == name && v.open));
    let key = sessions
        .iter()
        .find(|v| v.name == name)
        .unwrap()
        .key
        .clone();
    c.attach(&key, 0, 0);
    c.wait_text(&key, "args:");
    d.argv_born(name).last().cloned().unwrap_or_default()
}

#[test]
fn a_reminder_due_for_a_closed_row_opens_a_new_session_in_its_folder() {
    let now = unix_now();
    let mut registry = argos_core::registry::Registry::default();
    registry
        .add("k-fechada".into(), "obra", "{root}/work", now - 600)
        .unwrap();
    registry.close("k-fechada", now - 300);
    let mut mailbox = Mailbox::default();
    mailbox
        .remind(
            "k-fechada",
            "central",
            "rodar a suíte",
            now - 100,
            now - 5,
            "{root}/work",
        )
        .unwrap();
    let d = start_with(Opts {
        sessions_json: Some(registry.to_json()),
        mail_json: Some(mailbox.to_json()),
        ..Opts::default()
    });
    let mut c = d.client();
    assert_eq!(
        born_prompt(&d, &mut c, "obra-2"),
        "Lembrete de central, guardado pelo Argos para agora: rodar a suíte"
    );
    let rail = TestClient::current(&d.socket());
    let new = rail.iter().find(|v| v.name == "obra-2").unwrap();
    assert_eq!(new.cwd, d.work_str());
    assert!(support::comes_true_within(Duration::from_secs(5), || {
        waiting(&d).is_empty()
    }));
}

#[test]
fn a_reminder_whose_row_left_the_rail_opens_in_the_nearest_folder_that_is_there() {
    let now = unix_now();
    let mut mailbox = Mailbox::default();
    mailbox
        .remind(
            "k-fora",
            "central",
            "conferir o deploy",
            now - 100,
            now - 5,
            "{root}/work/sumiu",
        )
        .unwrap();
    let d = start_with(Opts {
        mail_json: Some(mailbox.to_json()),
        ..Opts::default()
    });
    let mut c = d.client();
    assert_eq!(
        born_prompt(&d, &mut c, "work"),
        "Lembrete de central, guardado pelo Argos para agora: conferir o deploy"
    );
    let rail = TestClient::current(&d.socket());
    assert_eq!(
        rail.iter().find(|v| v.name == "work").unwrap().cwd,
        d.work_str()
    );
    assert!(support::comes_true_within(Duration::from_secs(5), || {
        waiting(&d).is_empty()
    }));
}

#[test]
fn a_reminder_before_its_time_opens_nothing_and_stays() {
    let now = unix_now();
    let mut registry = argos_core::registry::Registry::default();
    registry
        .add("k-fechada".into(), "obra", "{root}/work", now - 600)
        .unwrap();
    registry.close("k-fechada", now - 300);
    let mut mailbox = Mailbox::default();
    mailbox
        .remind(
            "k-fechada",
            "central",
            "amanhã",
            now - 100,
            now + 3600,
            "{root}/work",
        )
        .unwrap();
    let d = start_with(Opts {
        sessions_json: Some(registry.to_json()),
        mail_json: Some(mailbox.to_json()),
        ..Opts::default()
    });
    std::thread::sleep(Duration::from_millis(800));
    let rail = TestClient::current(&d.socket());
    assert_eq!(rail.len(), 1, "{rail:?}");
    assert_eq!(waiting(&d).count_for("k-fechada", i64::MAX), 1);
}

// ── argos_remind: a session sets a reminder for itself, or for a row of its profile ──

/// `argos_remind` from inside the session `by`: the answer and whether it is an error.
fn remind(d: &TestDaemon, c: &mut TestClient, by: &str, args: serde_json::Value) -> (String, bool) {
    let call = mcp_inside(d, c, by, "argos_remind", args, None);
    mcp_result(&call, Duration::from_secs(10))
}

#[test]
fn argos_remind_keeps_a_reminder_for_the_session_with_its_time_and_folder() {
    let d = start();
    let mut c = d.client();
    let by = sender(&d, &mut c, "obra");
    let before = unix_now();
    let (answer, error) = remind(
        &d,
        &mut c,
        &by,
        serde_json::json!({"at": "00:00", "text": "rodar a suíte"}),
    );
    assert!(!error, "{answer}");
    assert!(
        answer.starts_with("Marcado: o Argos entrega o lembrete a obra em "),
        "{answer}"
    );
    assert!(answer.contains(" às 00:00."), "{answer}");
    let kept = waiting(&d);
    let letter = kept.reminders_due(i64::MAX)[0].clone();
    assert_eq!(
        (
            letter.to.as_str(),
            letter.from.as_str(),
            letter.text.as_str()
        ),
        (by.as_str(), "obra", "rodar a suíte")
    );
    // The folder kept is the real one (on macOS the temporary folder is under `/var`, a link to
    // `/private/var`).
    let real = fs::canonicalize(d.work()).unwrap().display().to_string();
    assert_eq!(letter.folder.as_deref(), Some(real.as_str()));
    let due = letter.due.unwrap();
    assert!(
        due > before && due <= before + 86_400 + 60,
        "{due} {before}"
    );
    // Not due yet: nothing typed, the row stays as it was.
    assert!(kept.first_for(&by, before).is_none());
}

#[test]
fn argos_remind_of_his_is_his_request_with_its_time_and_the_session_is_reminded_too() {
    let d = start();
    let mut c = d.client();
    let by = sender(&d, &mut c, "obra");
    let (answer, error) = remind(
        &d,
        &mut c,
        &by,
        serde_json::json!({"at": "00:00", "text": "testar o app no notebook", "dele": true}),
    );
    assert!(!error, "{answer}");
    assert!(answer.contains("no Hoje dele"), "{answer}");
    let open = c.pending_of(&by);
    assert_eq!(open.len(), 1, "{open:?}");
    assert_eq!(open[0].title, "testar o app no notebook");
    assert!(open[0].due.is_some_and(|due| due > unix_now()), "{open:?}");
    // The session's own reminder is kept as before.
    assert_eq!(waiting(&d).count_for(&by, i64::MAX), 1);
    // Without dele, nothing of his.
    let (_, error) = remind(
        &d,
        &mut c,
        &by,
        serde_json::json!({"at": "00:00", "text": "rodar a suíte"}),
    );
    assert!(!error);
    assert_eq!(c.pending_of(&by).len(), 1);
}

#[test]
fn argos_remind_refuses_a_time_it_cannot_read_and_keeps_nothing() {
    let d = start();
    let mut c = d.client();
    let by = sender(&d, &mut c, "obra");
    let (answer, error) = remind(
        &d,
        &mut c,
        &by,
        serde_json::json!({"at": "amanhã", "text": "rodar a suíte"}),
    );
    assert!(error);
    assert_eq!(answer, argos_core::mail::WHEN);
    assert!(waiting(&d).is_empty());
}

#[test]
fn a_reminder_sent_over_the_socket_from_outside_the_session_is_refused() {
    let d = start();
    let mut c = d.client();
    let by = sender(&d, &mut c, "obra");
    let sent = c.request(Request::Send {
        to: by.clone(),
        by: by.clone(),
        text: "de fora".into(),
        due: Some(unix_now() + 600),
        his: false,
    });
    assert_eq!(reply_error(&sent).as_deref(), Some(NOT_INSIDE));
    assert!(waiting(&d).is_empty());
}

// ── review of #249: proofs ──

#[test]
fn review249_a_reminder_for_tomorrow_does_not_make_an_awake_row_take_a_message() {
    let d = start();
    let mut c = d.client();
    let awake = sender(&d, &mut c, "acordada");
    let (answer, error) = remind(
        &d,
        &mut c,
        &awake,
        serde_json::json!({"at": "00:00", "text": "amanhã"}),
    );
    assert!(!error, "{answer}");
    let by = sender(&d, &mut c, "remetente");
    let (code, out, err) = send_inside(&d, &mut c, &by, "acordada", "oi");
    assert_eq!((code.as_str(), err.trim()), ("1", AWAKE), "{out}");
}

#[test]
fn review249_a_reminder_too_long_to_open_a_session_is_refused_when_set() {
    let d = start();
    let mut c = d.client();
    let by = sender(&d, &mut c, "obra");
    let long = "x".repeat(argos_core::launch::PROMPT_MAX + 1);
    let (answer, error) = remind(
        &d,
        &mut c,
        &by,
        serde_json::json!({"at": "00:00", "text": long}),
    );
    assert!(error, "accepted: {}", &answer[..answer.len().min(120)]);
    assert_eq!(answer, argos_core::mail::TOO_LONG_TO_OPEN);
    assert!(waiting(&d).is_empty());
}

#[test]
fn review249_a_row_whose_folder_links_into_a_client_takes_no_reminder_from_outside() {
    let d = start();
    let mut c = d.client();
    let root = d.paths.user_home.clone();
    let real = root.join("workspace/negocios/clientes/acme-inventada");
    fs::create_dir_all(&real).unwrap();
    let link = root.join("atalho");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    // Baseline: the same row in the client's real folder is refused.
    let (inside, _) = c.start_session("cliente", &real.display().to_string());
    let by = sender(&d, &mut c, "fora");
    let (answer, error) = remind(
        &d,
        &mut c,
        &by,
        serde_json::json!({"at": "00:00", "text": "x", "session": "cliente"}),
    );
    assert!(
        error && answer == argos_core::mail::CROSSES,
        "baseline: {answer}"
    );
    let _ = inside;
    // Through the link: the same client's folder, so the same refusal.
    c.start_session("atalho", &link.display().to_string());
    let (answer, error) = remind(
        &d,
        &mut c,
        &by,
        serde_json::json!({"at": "00:00", "text": "x", "session": "atalho"}),
    );
    assert!(error, "accepted through the link: {answer}");
}

#[test]
fn a_reminder_for_tomorrow_keeps_no_row_on_the_rail_past_its_days() {
    // A message keeps a closed row on the rail past the seven days; a reminder not due does not:
    // the row goes, and the reminder stays, to open a new session at its time.
    let now = unix_now();
    let old = now - 8 * 86_400;
    let mut registry = argos_core::registry::Registry::default();
    registry
        .add("k-velha".into(), "velha", "{root}/work", old)
        .unwrap();
    registry.close("k-velha", old);
    let mut mailbox = Mailbox::default();
    mailbox
        .remind(
            "k-velha",
            "central",
            "amanhã",
            now - 100,
            now + 86_400,
            "{root}/work",
        )
        .unwrap();
    let d = start_with(Opts {
        sessions_json: Some(registry.to_json()),
        mail_json: Some(mailbox.to_json()),
        ..Opts::default()
    });
    let rail = TestClient::current(&d.socket());
    assert!(rail.iter().all(|v| v.key != "k-velha"), "{rail:?}");
    assert_eq!(waiting(&d).reminders_due(i64::MAX).len(), 1);
}

#[test]
fn reminders_due_together_open_one_session_at_a_time() {
    // After the Mac was off, every reminder came due at once: each Janus tick opens one, never
    // all of them in the same instant.
    let now = unix_now();
    let mut registry = argos_core::registry::Registry::default();
    let mut mailbox = Mailbox::default();
    for (key, name) in [("k-a", "obra-a"), ("k-b", "obra-b"), ("k-c", "obra-c")] {
        registry
            .add(key.into(), name, "{root}/work", now - 600)
            .unwrap();
        registry.close(key, now - 300);
        mailbox
            .remind(key, "central", "na hora", now - 100, now - 5, "{root}/work")
            .unwrap();
    }
    let d = start_with(Opts {
        sessions_json: Some(registry.to_json()),
        mail_json: Some(mailbox.to_json()),
        ..Opts::default()
    });
    let opened = || {
        TestClient::current(&d.socket())
            .iter()
            .filter(|v| v.open && v.name.ends_with("-2"))
            .count()
    };
    let deadline = std::time::Instant::now() + TIMEOUT;
    let mut seen = 0;
    while seen < 3 {
        assert!(std::time::Instant::now() < deadline, "only {seen} opened");
        let now = opened();
        assert!(now <= seen + 1, "{now} opened at once, after {seen}");
        seen = now;
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_reminder_never_opens_through_a_link_out_of_its_client() {
    // The client's folder is a link to a folder of no client: the climb from its gone subfolder
    // stops there, nothing opens, and the reminder leaves.
    let mut d = start();
    let root = d.paths.user_home.clone();
    let out = root.join("fora");
    fs::create_dir_all(&out).unwrap();
    let clients = root.join("workspace/negocios/clientes");
    fs::create_dir_all(&clients).unwrap();
    std::os::unix::fs::symlink(&out, clients.join("acme-inventada")).unwrap();
    let now = unix_now();
    let mut mailbox = Mailbox::default();
    let folder = clients.join("acme-inventada/sumiu").display().to_string();
    mailbox
        .remind(
            "k-fora",
            "central",
            "no cliente",
            now - 100,
            now - 5,
            &folder,
        )
        .unwrap();
    d.restart_with(|home| fs::write(home.join("mail.json"), mailbox.to_json()).unwrap());
    assert!(comes_true_within(TIMEOUT, || waiting(&d).is_empty()));
    let rail = TestClient::current(&d.socket());
    assert!(rail.is_empty(), "{rail:?}");
}

#[test]
fn a_reminder_for_a_row_opened_through_a_link_keeps_the_real_folder() {
    // Both in the same client, one through a link: allowed, and the folder kept is where the
    // link leads, so at its time the new session opens in the client's folder, not beside the link.
    let d = start();
    let mut c = d.client();
    let root = d.paths.user_home.clone();
    let real = root.join("workspace/negocios/clientes/acme-inventada");
    fs::create_dir_all(&real).unwrap();
    let link = root.join("atalho");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let (by, _) = c.start_session("cliente", &real.display().to_string());
    c.attach(&by, 0, 0);
    c.start_session("atalho", &link.display().to_string());
    let (answer, error) = remind(
        &d,
        &mut c,
        &by,
        serde_json::json!({"at": "00:00", "text": "x", "session": "atalho"}),
    );
    assert!(!error, "{answer}");
    let kept = waiting(&d);
    let letter = kept.reminders_due(i64::MAX)[0].clone();
    let real = fs::canonicalize(&real).unwrap().display().to_string();
    assert_eq!(letter.folder.as_deref(), Some(real.as_str()));
}

#[test]
fn a_reminder_not_due_is_not_in_the_lists_count_of_messages() {
    let d = start();
    let mut c = d.client();
    let by = sender(&d, &mut c, "obra");
    let (answer, error) = remind(
        &d,
        &mut c,
        &by,
        serde_json::json!({"at": "00:00", "text": "amanhã"}),
    );
    assert!(!error, "{answer}");
    assert_eq!(waiting(&d).reminders_due(i64::MAX).len(), 1);
    let rail = TestClient::current(&d.socket());
    assert_eq!(view(&rail, &by).mail, 0);
}

/// `argos_unqueue(session)` from inside the session `by`: the answer and whether it is an error.
fn unqueue(d: &TestDaemon, c: &mut TestClient, by: &str, session: &str) -> (String, bool) {
    let call = mcp_inside(
        d,
        c,
        by,
        "argos_unqueue",
        serde_json::json!({"session": session}),
        None,
    );
    mcp_result(&call, Duration::from_secs(10))
}

#[test]
fn argos_unqueue_takes_a_row_out_of_the_queue_and_keeps_it_closed_on_the_rail_with_its_message() {
    // Ending was the only way out of the queue, and it took the row off the rail with its pages
    // and its messages. A long settle keeps three senders "starting", so the gate is full and the
    // woken row waits in the queue; the wake again comes after one second.
    let d = start_with(Opts {
        waves_settle_ms: Some(60_000),
        mail_wake_again_secs: Some(1),
        ..Opts::default()
    });
    let mut c = d.client();
    let key = asleep_row(&d, &mut c);
    let a = sender(&d, &mut c, "remetente-a");
    sender(&d, &mut c, "remetente-b");
    sender(&d, &mut c, "remetente-c");
    kept(&d, &mut c, &a, "dorme", "fica para a volta");
    let row = || view(&TestClient::current(&d.socket()), &key).clone();
    assert!(comes_true_within(TIMEOUT, || {
        let v = row();
        v.queued && !v.open
    }));
    assert_eq!(
        unqueue(&d, &mut c, &a, "dorme"),
        (
            "dorme saiu da fila e fica fechada no trilho, com Retomar. 1 recado espera a volta dela."
                .to_string(),
            false
        )
    );
    assert!(comes_true_within(TIMEOUT, || {
        let v = row();
        !v.queued && !v.open && !v.asleep
    }));
    // Past the wake again, the message does not put it back: he resumes it.
    std::thread::sleep(Duration::from_secs(3));
    let v = row();
    assert!(!v.queued && !v.open, "back in the queue");
    assert_eq!(waiting(&d).count_for(&key, i64::MAX), 1);
    let on_disk = argos_core::registry::Registry::from_json(
        &fs::read_to_string(d.paths.home.join("sessions.json")).unwrap(),
    )
    .unwrap();
    let r = on_disk.get(&key).expect("it stays on the rail");
    assert!(r.closed_at.is_some() && !r.asleep);
}

#[test]
fn argos_unqueue_refuses_a_row_not_in_the_queue() {
    let d = start();
    let mut c = d.client();
    asleep_row(&d, &mut c);
    let by = sender(&d, &mut c, "quem-pede");
    assert_eq!(
        unqueue(&d, &mut c, &by, "dorme"),
        (argos_core::queue::not_queued("dorme"), true)
    );
    assert_eq!(
        unqueue(&d, &mut c, &by, "quem-pede"),
        (argos_core::queue::not_queued("quem-pede"), true)
    );
}

/// `Request::Unqueue` from inside the session `by`, on the socket itself, with no tool of argosd
/// in the way (`argos_unqueue` refuses before argosd is asked): argosd's reply.
fn unqueue_on_the_wire(d: &TestDaemon, c: &mut TestClient, by: &str, key: &str) -> Message {
    let file = d.paths.home.join(format!("fio-{by}-{key}.jsonl"));
    let lines = [
        ClientLine {
            id: 1,
            request: Request::Hello {
                version: PROTOCOL_VERSION,
            },
        },
        ClientLine {
            id: 2,
            request: Request::Unqueue {
                key: key.into(),
                by: by.into(),
            },
        },
    ];
    fs::write(&file, lines.iter().map(proto::encode).collect::<String>()).unwrap();
    let done = PathBuf::from(format!("{}.code", file.display()));
    c.input(
        by,
        &format!("wire {} {}\r", d.socket().display(), file.display()),
    );
    assert!(comes_true_within(Duration::from_secs(10), || done.exists()));
    fs::read_to_string(format!("{}.out", file.display()))
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Message>(l).ok())
        .find(|m| matches!(m, Message::Reply { id: 2, .. }))
        .expect("argosd's reply to the unqueue")
}

#[test]
fn unqueue_on_the_wire_refuses_a_sleeping_row_not_in_the_queue() {
    // Review of #281: argos_unqueue refuses it before argosd is asked, so an argosd that took the
    // row out anyway, and woke it no more, passed every test.
    let d = start();
    let mut c = d.client();
    let key = asleep_row(&d, &mut c);
    let by = sender(&d, &mut c, "quem-pede");
    let reply = unqueue_on_the_wire(&d, &mut c, &by, &key);
    assert_eq!(
        reply_error(&reply),
        Some(argos_core::queue::not_queued("dorme"))
    );
    assert!(asleep(&d, &key));
}

#[test]
fn the_central_never_leaves_the_queue_by_the_tool_or_on_the_wire() {
    let (d, central) = start_with_central();
    let mut c = d.client();
    let by = sender(&d, &mut c, "quem-pede");
    assert_eq!(
        unqueue(&d, &mut c, &by, "central"),
        (argos_core::queue::CENTRAL_STAYS.to_string(), true)
    );
    let reply = unqueue_on_the_wire(&d, &mut c, &by, &central);
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some(argos_core::queue::CENTRAL_STAYS)
    );
}

#[test]
fn a_message_wakes_its_row_past_the_awake_cap() {
    // His decision of 03/12: a row a message calls goes past the 20 awake, which the posts and
    // centrals, never asleep, held for good; only the three starting and the memory hold it.
    let d = start_with(Opts {
        waves_awake_max: Some(0),
        ..Opts::default()
    });
    let mut c = d.client();
    let key = asleep_row(&d, &mut c);
    let a = sender(&d, &mut c, "remetente-a");
    let (answer, error) = send(&d, &mut c, &a, "dorme", "acorda para isto");
    assert!(!error, "{answer}");
    assert!(comes_true_within(TIMEOUT, || {
        view(&TestClient::current(&d.socket()), &key).open
    }));
}

#[test]
fn argos_unqueue_of_a_row_whose_reminder_came_due_in_the_queue_says_it_once_and_what_it_does() {
    // Review of #287, from its probe: a reminder that comes due wakes its sleeping row into the
    // queue, the most common way there. It was told twice, as "1 recado espera a volta dela" and
    // as a reminder; out of the queue, closed and not asleep, the row has it open a new session
    // in its folder at the next tick. A reminder of another row is none of its own.
    // The row asleep, with its reminder due a few seconds after argosd starts: by then three
    // senders are starting, and they hold its wake in the queue (a wake goes past the 20 awake,
    // never past the three starting).
    let now = unix_now();
    let key = "k-dorme";
    let mut registry = argos_core::registry::Registry::default();
    registry
        .add(key.into(), "dorme", "{root}/work", now)
        .unwrap();
    registry.records[0].claude_session_id = Some(ID.into());
    registry.sleep(key, now);
    let mut mailbox = Mailbox::default();
    mailbox
        .remind(
            key,
            "remetente-a",
            "rodar a suíte",
            now - 120,
            now + 8,
            "{root}/work",
        )
        .unwrap();
    let d = start_with(Opts {
        waves_settle_ms: Some(60_000),
        sessions_json: Some(registry.to_json()),
        mail_json: Some(mailbox.to_json()),
        ..Opts::default()
    });
    let mut c = d.client();
    let a = sender(&d, &mut c, "remetente-a");
    sender(&d, &mut c, "remetente-b");
    sender(&d, &mut c, "remetente-c");
    assert!(
        unix_now() < now + 8,
        "the senders started before the reminder came due"
    );
    let (answer, error) = remind(
        &d,
        &mut c,
        &a,
        serde_json::json!({"at": "00:00", "text": "o de outra linha"}),
    );
    assert!(!error, "{answer}");
    // Until the reminder comes due, and then the tick that queues its wake.
    assert!(comes_true_within(Duration::from_secs(20), || {
        let v = view(&TestClient::current(&d.socket()), key).clone();
        v.queued && !v.open
    }));
    let (answer, error) = unqueue(&d, &mut c, &a, "dorme");
    assert!(!error, "{answer}");
    assert_eq!(
        answer,
        "dorme saiu da fila e fica fechada no trilho, com Retomar. O lembrete dela, que já venceu, \
         abre em seguida uma sessão nova na pasta dela."
    );
    assert!(comes_true_within(TIMEOUT, || {
        TestClient::current(&d.socket())
            .iter()
            .any(|v| v.name == "dorme-2" && v.open)
    }));
    assert_eq!(waiting(&d).count_for(key, i64::MAX), 0);
}

#[test]
fn argos_unqueue_of_a_row_with_a_reminder_says_the_reminder_opens_a_new_session() {
    // Review of #281: out of the queue the row is closed and not asleep, so its reminder, at its
    // time, opens a new session in its folder; the answer says so.
    let d = start_with(Opts {
        waves_settle_ms: Some(60_000),
        ..Opts::default()
    });
    let mut c = d.client();
    let key = asleep_row(&d, &mut c);
    let a = sender(&d, &mut c, "remetente-a");
    sender(&d, &mut c, "remetente-b");
    sender(&d, &mut c, "remetente-c");
    let (answer, error) = remind(
        &d,
        &mut c,
        &a,
        serde_json::json!({"at": "00:00", "text": "rodar a suíte", "session": "dorme"}),
    );
    assert!(!error, "{answer}");
    kept(&d, &mut c, &a, "dorme", "fica para a volta");
    assert!(comes_true_within(TIMEOUT, || {
        let v = view(&TestClient::current(&d.socket()), &key).clone();
        v.queued && !v.open
    }));
    // Said in its own words, not by `queue::unqueued`, whose count of reminders is the point.
    let (answer, error) = unqueue(&d, &mut c, &a, "dorme");
    assert!(!error, "{answer}");
    assert!(
        answer.ends_with(
            "1 recado espera a volta dela. O lembrete dela, na hora, abre uma sessão nova na \
             pasta dela."
        ),
        "{answer}"
    );
}

/// A rail on disk for the sender tests of `return_left`: `gone`, closed in the work folder, with
/// one message from the row `sender` kept for it (signed with its key), and `sender` itself in
/// `folder`, asleep or only closed. The profile `perfil-teste` is the work folder's, with its
/// central open; `outro` is the folder `outra`'s.
fn start_with_a_sender(folder: &str, asleep: bool) -> (TestDaemon, String) {
    let now = unix_now();
    let mut registry = argos_core::registry::Registry::default();
    registry
        .add("gone".into(), "gone", "{root}/work", now)
        .unwrap();
    registry.close("gone", now - 3_600);
    registry
        .add(
            "sender".into(),
            "remetente",
            &format!("{{root}}/{folder}"),
            now,
        )
        .unwrap();
    if asleep {
        registry.sleep("sender", now - 3_600);
    } else {
        registry.close("sender", now - 3_600);
    }
    let mut mailbox = Mailbox::default();
    let id = mailbox
        .push("gone", "remetente", "para quem saiu", now)
        .unwrap();
    mailbox.sign(id, "sender");
    let d = TestDaemon::start(Opts {
        central: true,
        sessions_json: Some(registry.to_json()),
        mail_json: Some(mailbox.to_json()),
        waves_settle_ms: Some(60_000),
        table: Some(
            "perfil-teste\t{root}/work\noutro\t{root}/outra\nclaude\tperfil-teste\t{root}/.claude-x\npadrao\tperfil-teste\n"
                .into(),
        ),
        ..Opts::default()
    });
    let mut c = d.client();
    c.next_sessions_within(Duration::from_secs(10), |s| {
        s.iter().any(|v| v.central && v.open)
    });
    let central = TestClient::current(&d.socket())
        .into_iter()
        .find(|v| v.central)
        .unwrap()
        .key;
    (d, central)
}

fn dismiss_gone(d: &TestDaemon) {
    let reply = d.client().request(Request::Dismiss {
        key: "gone".into(),
        force: false,
    });
    assert_eq!(reply_error(&reply), None);
    assert_eq!(serde_json::to_value(&reply).unwrap()["mail_left"], 1);
}

#[test]
fn a_message_goes_back_to_its_sender_asleep_which_it_wakes() {
    let (d, _) = start_with_a_sender("work", true);
    dismiss_gone(&d);
    assert!(back_waits_for(
        &d,
        "sender",
        "remetente",
        "gone",
        "para quem saiu"
    ));
}

#[test]
fn a_message_whose_sender_is_closed_and_not_asleep_goes_to_the_central() {
    // Nothing would wake it to read the letter (#279's way).
    let (d, central) = start_with_a_sender("work", false);
    dismiss_gone(&d);
    assert!(back_waits_for(
        &d,
        &central,
        "remetente",
        "gone",
        "para quem saiu"
    ));
    assert_eq!(waiting(&d).count_for("sender", i64::MAX), 0);
}

#[test]
fn a_message_whose_sender_is_of_another_profile_goes_to_the_central() {
    // A key that names a row of another profile (maybe a client's) is no sender of this one.
    let (d, central) = start_with_a_sender("outra", true);
    dismiss_gone(&d);
    assert!(back_waits_for(
        &d,
        &central,
        "remetente",
        "gone",
        "para quem saiu"
    ));
    assert_eq!(waiting(&d).count_for("sender", i64::MAX), 0);
}

/// A finished turn of row `key`, with `text` as its answer, sent from inside its session as the
/// plugin sends it; returns once argosd answered.
fn turn_inside(d: &TestDaemon, c: &mut TestClient, key: &str, text: &str) {
    turn_inside_from(d, c, key, text, "");
}

/// As `turn_inside`, from an account whose Pendências are `pendencias` (`argos`, `duck-os`; empty:
/// the plugin's default).
fn turn_inside_from(d: &TestDaemon, c: &mut TestClient, key: &str, text: &str, pendencias: &str) {
    let file = d.paths.home.join("turno.md");
    fs::write(&file, text).unwrap();
    c.input(
        key,
        &format!(
            "turn {} {} {key} c-inventada {} {pendencias}\r",
            env!("CARGO_BIN_EXE_argosd"),
            d.paths.home.display(),
            file.display()
        ),
    );
    c.wait_text(key, "turn-exit:0");
}

/// A row a program opened with a prompt, then named as opened by `by` (`argos_open`'s hang).
fn opened_by_row(d: &TestDaemon, c: &mut TestClient, name: &str, by: &str) -> String {
    let reply = c.request_as_is(Request::Create {
        name: name.into(),
        cwd: d.work_str(),
        resume: None,
        prompt: Some("confira a vitrine inventada".into()),
        folders: vec![],
        nonce: String::new(),
        auto_title: false,
    });
    assert_eq!(reply_error(&reply), None);
    let key = support::reply_key(&reply).unwrap();
    c.attach(&key, 100, 30);
    c.wait_text(&key, "args:");
    let hung = c.request(Request::CompanyHang {
        key: key.clone(),
        by: by.into(),
    });
    assert_eq!(reply_error(&hung), None);
    key
}

fn ended_letters(d: &TestDaemon, to: &str) -> Vec<String> {
    waiting(d)
        .messages_for(to)
        .into_iter()
        .filter(|l| l.from == argos_core::ended::FROM)
        .map(|l| l.text)
        .collect()
}

const DONE: &str = "feito · frente: a vitrine inventada · prova: vi";

/// The message a row named `name` whose state line is `rest` leaves for whoever opened it.
fn told(name: &str, rest: &str) -> String {
    let line = argos_core::company::line(&format!("> **Estado:** {rest}"), 0).unwrap();
    argos_core::ended::text(name, &line)
}

#[test]
fn a_row_that_ends_its_work_tells_the_row_that_opened_it_once_per_end() {
    let (d, central) = start_with_central();
    let mut c = d.client();
    let mother = sender(&d, &mut c, "mae");
    let child = opened_by_row(&d, &mut c, "filha", &mother);
    turn_inside(
        &d,
        &mut c,
        &child,
        &format!("Pronto.\n\n> **Estado:** {DONE}\n"),
    );
    assert_eq!(ended_letters(&d, &mother), [told("filha", DONE)]);
    // Saying the same line again (a thank-you answered), `igual` or no line tells no one twice.
    turn_inside(
        &d,
        &mut c,
        &child,
        &format!("De nada.\n\n> **Estado:** {DONE}\n"),
    );
    turn_inside(&d, &mut c, &child, "Nada mudou.\n\n> **Estado:** igual\n");
    turn_inside(&d, &mut c, &child, "Sem linha.");
    assert_eq!(ended_letters(&d, &mother).len(), 1);
    // Given the next step, it does it whole in one turn: one more.
    let step = "feito · frente: a vitrine inventada · prova: rodei a etapa 2";
    turn_inside(
        &d,
        &mut c,
        &child,
        &format!("Etapa 2 pronta.\n\n> **Estado:** {step}\n"),
    );
    assert_eq!(
        ended_letters(&d, &mother),
        [told("filha", DONE), told("filha", step)]
    );
    assert!(ended_letters(&d, &central).is_empty());
    assert!(ended_letters(&d, &child).is_empty());
}

#[test]
fn a_plan_that_ran_out_tells_the_opener_unless_it_waits_on_him() {
    let (d, central) = start_with_central();
    let mut c = d.client();
    let mother = sender(&d, &mut c, "mae");
    let child = opened_by_row(&d, &mut c, "filha", &mother);
    turn_inside(
        &d,
        &mut c,
        &child,
        "Falta ele.\n\n> **Estado:** esperando · frente: x · próximo: o ok · espera: ele · segue: nada, plano acabou\n",
    );
    assert!(ended_letters(&d, &mother).is_empty());
    let ran_out =
        "esperando · frente: x · próximo: o merge · espera: central · segue: nada, plano acabou";
    turn_inside(
        &d,
        &mut c,
        &child,
        &format!("Pronto.\n\n> **Estado:** {ran_out}\n"),
    );
    assert_eq!(ended_letters(&d, &mother), [told("filha", ran_out)]);
    assert!(ended_letters(&d, &central).is_empty());
}

#[test]
fn an_end_whose_opener_was_closed_by_him_goes_to_the_central() {
    let (d, central) = start_with_central();
    let mut c = d.client();
    let mother = sender(&d, &mut c, "mae");
    let child = opened_by_row(&d, &mut c, "filha", &mother);
    c.input(&mother, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == mother && !v.open && !v.asleep));
    turn_inside(
        &d,
        &mut c,
        &child,
        &format!("Pronto.\n\n> **Estado:** {DONE}\n"),
    );
    assert_eq!(ended_letters(&d, &central), [told("filha", DONE)]);
    assert!(ended_letters(&d, &mother).is_empty());
}

#[test]
fn an_end_of_a_row_a_program_opened_goes_to_the_central() {
    let (d, central) = start_with_central();
    let mut c = d.client();
    let reply = c.request_as_is(Request::Create {
        name: "do-programa".into(),
        cwd: d.work_str(),
        resume: None,
        prompt: Some("confira a vitrine inventada".into()),
        folders: vec![],
        nonce: String::new(),
        auto_title: false,
    });
    assert_eq!(reply_error(&reply), None);
    let key = support::reply_key(&reply).unwrap();
    c.attach(&key, 100, 30);
    c.wait_text(&key, "args:");
    turn_inside(
        &d,
        &mut c,
        &key,
        &format!("Pronto.\n\n> **Estado:** {DONE}\n"),
    );
    assert_eq!(ended_letters(&d, &central), [told("do-programa", DONE)]);
}

#[test]
fn an_end_from_an_account_whose_pendencias_are_the_duck_os_tells_the_opener_too() {
    let (d, _) = start_with_central();
    let mut c = d.client();
    let mother = sender(&d, &mut c, "mae");
    let child = opened_by_row(&d, &mut c, "filha", &mother);
    let answer = format!("Pronto.\n\n> **Estado:** {DONE}\n");
    turn_inside_from(&d, &mut c, &child, &answer, "duck-os");
    assert_eq!(ended_letters(&d, &mother), [told("filha", DONE)]);
}

#[test]
fn an_end_whose_opener_is_closed_waits_for_a_central_closed_for_now() {
    let (d, central) = start_with_central();
    let mut c = d.client();
    let mother = sender(&d, &mut c, "mae");
    let child = opened_by_row(&d, &mut c, "filha", &mother);
    c.input(&mother, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == mother && !v.open && !v.asleep));
    // The central closed for now, as its morning renewal closes it.
    c.attach(&central, 0, 0);
    c.input(&central, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == central && !v.open));
    turn_inside(
        &d,
        &mut c,
        &child,
        &format!("Pronto.\n\n> **Estado:** {DONE}\n"),
    );
    assert!(
        !view(&TestClient::current(&d.socket()), &central).open,
        "the central came back before the turn: the test did not reach a closed central"
    );
    assert_eq!(ended_letters(&d, &central), [told("filha", DONE)]);
    assert!(ended_letters(&d, &mother).is_empty());
}

#[test]
fn an_opener_of_another_profile_is_never_told_and_the_row_s_central_is() {
    let d = TestDaemon::start(Opts {
        central: true,
        table: Some(
            "perfil-teste\t{root}/work\noficina\t{root}/oficina\nclaude\tperfil-teste\t{root}/.claude-x\npadrao\tperfil-teste\n"
                .into(),
        ),
        files: vec![("oficina/.keep", String::new())],
        ..Opts::default()
    });
    let mut c = d.client();
    let both_open = |s: &[proto::SessionView]| {
        ["perfil-teste", "oficina"]
            .iter()
            .all(|p| s.iter().any(|v| v.central && v.open && v.profile == *p))
    };
    c.next_sessions_within(Duration::from_secs(10), both_open);
    let central_of = |profile: &str| {
        TestClient::current(&d.socket())
            .into_iter()
            .find(|v| v.central && v.profile == profile)
            .unwrap()
            .key
    };
    let (central, others) = (central_of("perfil-teste"), central_of("oficina"));
    let other = d.work().parent().unwrap().join("oficina");
    let (mother, _) = c.start_session("mae-de-fora", &other.display().to_string());
    c.attach(&mother, 0, 0);
    // A row of perfil-teste named as opened by a row of oficina.
    let child = opened_by_row(&d, &mut c, "filha", &mother);
    // The row's central closed for now, so the only open central is oficina's: the end must still
    // wait for its own profile's central, never go to the one that happens to be open.
    c.attach(&central, 0, 0);
    c.input(&central, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == central && !v.open));
    turn_inside(
        &d,
        &mut c,
        &child,
        &format!("Pronto.\n\n> **Estado:** {DONE}\n"),
    );
    let now = TestClient::current(&d.socket());
    assert!(
        !view(&now, &central).open && view(&now, &others).open,
        "the turn did not reach oficina's central as the only open one"
    );
    assert!(ended_letters(&d, &mother).is_empty());
    assert!(ended_letters(&d, &others).is_empty());
    assert_eq!(ended_letters(&d, &central), [told("filha", DONE)]);
}

#[test]
fn his_own_row_and_the_central_tell_no_one_when_they_end() {
    let (d, central) = start_with_central();
    let mut c = d.client();
    // Opened from the window: he watches it.
    let (his, _) = c.start_session("dele", &d.work_str());
    c.attach(&his, 0, 0);
    turn_inside(
        &d,
        &mut c,
        &his,
        &format!("Pronto.\n\n> **Estado:** {DONE}\n"),
    );
    c.attach(&central, 0, 0);
    turn_inside(
        &d,
        &mut c,
        &central,
        &format!("Pronto.\n\n> **Estado:** {DONE}\n"),
    );
    assert!(waiting(&d).is_empty());
}
