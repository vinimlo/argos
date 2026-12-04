//! The pause in the registry, on the wire and in the rail's words. Written before the code. A row
//! the pause closed is closed and paused, so "Retomar todas" and `argos_wake` leave it, and the
//! resume brings it back; a frozen row is open and paused.

use argos_core::janus::Activity;
use argos_core::list::state_words;
use argos_core::proto::{self, ClientLine, Message, PausedAs, Request, SessionView};
use argos_core::reading::Reading;
use argos_core::registry::Registry;

fn one_row() -> Registry {
    let mut r = Registry::default();
    r.add("k".into(), "estufa", "/tmp", 10).unwrap();
    r.link("k", "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17");
    r
}

#[test]
fn a_row_the_pause_closes_is_closed_and_paused() {
    let mut r = one_row();
    r.pause_close("k", 50);
    let row = r.get("k").unwrap();
    assert_eq!(
        (row.closed_at, row.paused, row.asleep),
        (Some(50), true, false)
    );
}

#[test]
fn reopening_takes_it_out_of_the_pause() {
    let mut r = one_row();
    r.pause_close("k", 50);
    r.reopen("k").unwrap();
    let row = r.get("k").unwrap();
    assert_eq!((row.closed_at, row.paused), (None, false));
}

#[test]
fn a_restart_keeps_it_paused_and_a_row_never_paused_writes_as_before() {
    let mut r = one_row();
    assert!(!r.to_json().contains("paused"));
    r.pause_close("k", 50);
    let back = Registry::from_json(&r.to_json()).unwrap();
    assert!(back.get("k").unwrap().paused);
}

#[test]
fn a_plain_close_is_no_pause() {
    let mut r = one_row();
    r.close("k", 50);
    assert!(!r.get("k").unwrap().paused);
}

fn view(open: bool, paused: Option<PausedAs>) -> SessionView {
    SessionView {
        key: "k".into(),
        number: 2,
        name: "estufa".into(),
        cwd: "/tmp".into(),
        central: false,
        open,
        activity: open.then_some(Activity::Working),
        reason: None,
        claude_session_id: Some("f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17".into()),
        closed_at: (!open).then_some(50),
        reading: Reading::Duckos,
        pid: open.then_some(4242),
        arriving: false,
        profile: "p".into(),
        last_input_at: None,
        terminal: None,
        folders: Vec::new(),
        forked: false,
        pending: 0,
        queued: false,
        asleep: false,
        mail: 0,
        empty: false,
        paused,
        group: None,
        title: None,
    }
}

#[test]
fn a_paused_row_says_it_is_paused_open_or_closed() {
    assert_eq!(state_words(&view(true, Some(PausedAs::Frozen))), "pausada");
    assert_eq!(state_words(&view(false, Some(PausedAs::Closed))), "pausada");
    // Before "dormindo": the pause is what brings it back.
    let both = SessionView {
        asleep: true,
        ..view(false, Some(PausedAs::Closed))
    };
    assert_eq!(state_words(&both), "pausada");
    assert_eq!(state_words(&view(true, None)), "trabalhando");
    assert_eq!(state_words(&view(false, None)), "fechada");
}

#[test]
fn the_view_says_how_it_is_paused_and_a_list_from_before_reads() {
    let text = serde_json::to_string(&view(true, Some(PausedAs::Frozen))).unwrap();
    assert!(text.contains(r#""paused":"frozen""#), "{text}");
    let text = serde_json::to_string(&view(false, Some(PausedAs::Closed))).unwrap();
    assert!(text.contains(r#""paused":"closed""#), "{text}");
    let mut old: serde_json::Value = serde_json::to_value(view(true, None)).unwrap();
    old.as_object_mut().unwrap().remove("paused");
    let back: SessionView = serde_json::from_value(old).unwrap();
    assert_eq!(back.paused, None);
}

#[test]
fn the_three_requests_and_the_message_go_and_come_back() {
    for request in [
        Request::Pause { nonce: "n".into() },
        Request::PauseResume { nonce: "n".into() },
        Request::PauseResumeOne {
            key: "k".into(),
            nonce: "n".into(),
        },
    ] {
        let line = proto::encode(&ClientLine {
            id: 3,
            request: request.clone(),
        });
        assert_eq!(proto::decode_client(&line).unwrap().request, request);
    }
    // The window sends them without a nonce when it has none; argosd refuses that.
    let bare = proto::decode_client(r#"{"id":1,"op":"pause"}"#).unwrap();
    assert_eq!(
        bare.request,
        Request::Pause {
            nonce: String::new()
        }
    );
    for message in [
        Message::Pause {
            since: Some(1_764_280_000),
            available: true,
            said: Some("Pausado desde 21:02.".into()),
        },
        Message::Pause {
            since: None,
            available: false,
            said: None,
        },
    ] {
        let line = proto::encode(&message);
        assert!(line.contains(r#""kind":"pause""#), "{line}");
        let back: Message = serde_json::from_str(line.trim_end()).unwrap();
        assert_eq!(back, message);
    }
}
