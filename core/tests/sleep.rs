//! Idle sessions sleep (his "sim para dormir as sessoes", 25/11 ~16:20). Written before the code.
//! A row asleep is closed, keeps its conversation and its place, and wakes on his click or
//! `argos_wake`, through the waves.

use argos_core::janus::Activity;
use argos_core::list::state_words;
use argos_core::proto::SessionView;
use argos_core::reading::Reading;
use argos_core::registry::Registry;
use argos_core::sleep::{
    EXIT_WITHIN, Late, NOT_ASLEEP, Posts, Row, SLEEP_AFTER, is_post, late, sleeps, sleeps_after,
    waking,
};

const NOW: i64 = 1_000_000;
const LONG_AGO: i64 = NOW - SLEEP_AFTER;

/// A row that sleeps: at rest for three hours, nothing typed, nothing that keeps it awake.
fn idle() -> Row {
    Row {
        central: false,
        post: false,
        activity: Some(Activity::Idle),
        since: Some(LONG_AGO),
        last_input: None,
        born: Some(LONG_AGO - 60),
        waits_on_him: false,
        forked: false,
        terminal_busy: false,
        box_empty: true,
    }
}

#[test]
fn three_hours_is_the_measure() {
    assert_eq!(SLEEP_AFTER, 3 * 3600);
}

#[test]
fn a_row_at_rest_for_three_hours_sleeps() {
    assert!(sleeps(&idle(), NOW));
}

#[test]
fn the_daemon_may_shorten_the_three_hours() {
    // `ARGOS_SLEEP_AFTER_SECS`, for the daemon's tests.
    let r = Row {
        since: Some(NOW - 1),
        born: Some(NOW - 1),
        ..idle()
    };
    assert!(sleeps_after(&r, NOW, 1));
    assert!(!sleeps_after(&r, NOW, 2));
    assert_eq!(
        sleeps(&idle(), NOW),
        sleeps_after(&idle(), NOW, SLEEP_AFTER)
    );
}

#[test]
fn a_row_at_rest_for_less_does_not() {
    let r = Row {
        since: Some(LONG_AGO + 1),
        ..idle()
    };
    assert!(!sleeps(&r, NOW));
}

#[test]
fn a_row_with_no_known_state_time_does_not() {
    let r = Row {
        since: None,
        ..idle()
    };
    assert!(!sleeps(&r, NOW));
}

#[test]
fn a_key_of_his_in_the_three_hours_keeps_it_awake() {
    let r = Row {
        last_input: Some(LONG_AGO + 1),
        ..idle()
    };
    assert!(!sleeps(&r, NOW));
    let old = Row {
        last_input: Some(LONG_AGO),
        ..idle()
    };
    assert!(sleeps(&old, NOW));
}

#[test]
fn a_row_born_in_the_three_hours_does_not_sleep() {
    // A resume after a restart starts a new life: its first state is new too, but say it twice.
    let r = Row {
        born: Some(LONG_AGO + 1),
        ..idle()
    };
    assert!(!sleeps(&r, NOW));
}

#[test]
fn only_a_row_at_rest_sleeps() {
    for activity in [
        None,
        Some(Activity::Starting),
        Some(Activity::Working),
        Some(Activity::Waiting),
        Some(Activity::Background),
        Some(Activity::Unknown),
    ] {
        let r = Row { activity, ..idle() };
        assert!(!sleeps(&r, NOW), "{activity:?}");
    }
}

#[test]
fn the_central_and_the_posts_never_sleep() {
    let central = Row {
        central: true,
        ..idle()
    };
    let post = Row {
        post: true,
        ..idle()
    };
    assert!(!sleeps(&central, NOW));
    assert!(!sleeps(&post, NOW));
}

#[test]
fn a_row_waiting_on_him_never_sleeps() {
    let r = Row {
        waits_on_him: true,
        ..idle()
    };
    assert!(!sleeps(&r, NOW));
}

#[test]
fn a_forked_row_or_a_busy_terminal_never_sleeps() {
    let forked = Row {
        forked: true,
        ..idle()
    };
    let busy = Row {
        terminal_busy: true,
        ..idle()
    };
    assert!(!sleeps(&forked, NOW));
    assert!(!sleeps(&busy, NOW));
}

#[test]
fn a_row_with_text_in_its_box_never_sleeps() {
    let r = Row {
        box_empty: false,
        ..idle()
    };
    assert!(!sleeps(&r, NOW));
}

// --- the registry ---------------------------------------------------------------------------

fn one_row() -> Registry {
    let mut r = Registry::default();
    r.add("k".into(), "parada", "/tmp", 10).unwrap();
    r.link("k", "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17");
    r
}

#[test]
fn a_row_that_sleeps_is_closed_and_asleep() {
    let mut r = one_row();
    r.sleep("k", 50);
    let row = r.get("k").unwrap();
    assert_eq!((row.closed_at, row.asleep), (Some(50), true));
}

#[test]
fn reopening_wakes_it() {
    let mut r = one_row();
    r.sleep("k", 50);
    r.reopen("k").unwrap();
    let row = r.get("k").unwrap();
    assert_eq!((row.closed_at, row.asleep), (None, false));
}

#[test]
fn a_restart_keeps_it_asleep_and_an_awake_row_writes_as_before() {
    let mut r = one_row();
    assert!(!r.to_json().contains("asleep"));
    r.sleep("k", 50);
    let back = Registry::from_json(&r.to_json()).unwrap();
    assert!(back.get("k").unwrap().asleep);
}

#[test]
fn a_plain_close_is_not_sleep() {
    let mut r = one_row();
    r.close("k", 50);
    assert!(!r.get("k").unwrap().asleep);
}

// --- what the rail and the tools say --------------------------------------------------------

fn view(asleep: bool) -> SessionView {
    SessionView {
        key: "k".into(),
        number: 2,
        name: "parada".into(),
        cwd: "/tmp".into(),
        central: false,
        open: false,
        activity: None,
        reason: None,
        claude_session_id: Some("f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17".into()),
        closed_at: Some(50),
        reading: Reading::Duckos,
        pid: None,
        arriving: false,
        profile: "p".into(),
        last_input_at: None,
        terminal: None,
        folders: Vec::new(),
        forked: false,
        pending: 0,
        queued: false,
        asleep,
        mail: 0,
        empty: false,
        paused: None,
        group: None,
        title: None,
    }
}

#[test]
fn a_sleeping_row_says_it_sleeps() {
    assert_eq!(state_words(&view(true)), "dormindo");
    assert_eq!(state_words(&view(false)), "fechada");
}

#[test]
fn argos_wake_says_how_many_wait() {
    assert_eq!(
        waking("parada", 1),
        "Acordando: parada entrou na fila das ondas, a única nela."
    );
    assert_eq!(
        waking("parada", 4),
        "Acordando: parada entrou na fila das ondas, com 4 sessões nela."
    );
    assert_eq!(NOT_ASLEEP, "Essa sessão não está dormindo.");
}

const COMPANY: &str = r#"{"perfil-teste": {"setores": [{"id": "loja", "rotulo": "A loja",
"pastas": ["/r/loja"], "postos": [{"nome": "loja-chefe", "cargo": "chefe"}]}], "servicos": []}}"#;

#[test]
fn with_the_company_unreadable_every_row_counts_as_a_post_and_none_sleeps() {
    // Review of #145: not knowing who holds a post, the rule stays on the safe side.
    assert!(is_post(&Posts::Unreadable, "qualquer-uma"));
    // No company file at all: nobody holds a post.
    assert!(!is_post(&Posts::NoCompany, "loja-chefe"));
    assert!(is_post(&Posts::Known(COMPANY), "loja-chefe"));
    assert!(!is_post(&Posts::Known(COMPANY), "tarefa-um"));
}

#[test]
fn a_row_told_exit_is_ended_late_only_with_no_key_of_his_since() {
    // `/exit` typed at 100.
    assert_eq!(late(100, 100 + EXIT_WITHIN - 1, None, false), Late::Wait);
    assert_eq!(late(100, 100 + EXIT_WITHIN, None, false), Late::End);
    assert_eq!(late(100, 100 + EXIT_WITHIN, Some(50), false), Late::End);
    // His key after the `/exit`: he is back, and nothing is killed.
    assert_eq!(late(100, 100 + EXIT_WITHIN, Some(100), false), Late::Spare);
    assert_eq!(late(100, 101, Some(101), false), Late::Spare);
    // At work again (a message of another session came in before the `/exit`): not killed.
    assert_eq!(late(100, 100 + EXIT_WITHIN, None, true), Late::Spare);
}
