//! The Hoje lens's block "É com você" in argosd: only the window reads it, and a request is his
//! while the row that asked it waits on him. His look is kept private, and his undo brings a
//! request back.

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use argos_core::proto::{Message, Request};
use argos_core::today::{Fronts, Mine, Who};
use support::{Opts, TestClient, TestDaemon, reply_error};

const NOT_THE_WINDOW: &str = "Só a janela do Argos lê o Hoje.";
const NOT_THE_WINDOW_PENDING: &str = "Só a janela do Argos mexe nas Pendências do Argos.";
const INVENTED: &str = "00000000-0000-4000-8000-000000000000";

fn home(d: &TestDaemon) -> PathBuf {
    d.socket().parent().unwrap().to_path_buf()
}

/// Sends `text` as row `key`'s finished turn, from inside its session.
fn turn(d: &TestDaemon, c: &mut TestClient, key: &str, text: &str) {
    let file = home(d).join("turn.md");
    fs::write(&file, text).unwrap();
    c.input(
        key,
        &format!(
            "turn {} {} {key} c-inventada {}\r",
            env!("CARGO_BIN_EXE_argosd"),
            home(d).display(),
            file.display()
        ),
    );
    c.wait_text(key, "turn-exit:0");
}

/// What the window's `today` brings back: the message's profile and block, before the reply.
fn today_of(c: &mut TestClient) -> (String, Mine) {
    let (profile, mine, _, _) = today_full(c);
    (profile, mine)
}

/// The whole `today` message: its profile, block, cut and the time its data was read.
fn today_full(c: &mut TestClient) -> (String, Mine, Option<i64>, i64) {
    let id = c.send(Request::Today {
        profile: None,
        nonce: String::new(),
    });
    let mut found = None;
    loop {
        match c.next_matching(
            |m| {
                matches!(m, Message::Today { .. })
                    || matches!(m, Message::Reply { id: i, .. } if *i == id)
            },
            std::time::Duration::from_secs(10),
        ) {
            Message::Today {
                profile,
                mine,
                since,
                at,
                ..
            } => found = Some((profile, mine, since, at)),
            reply => {
                assert_eq!(reply_error(&reply), None);
                return found.expect("a today before the reply");
            }
        }
    }
}

const ASKS: &str = "Pronto o desenho.\n\n> **Para você:** Escolher a cor da vitrine inventada.\n\n";

#[test]
fn today_from_outside_the_window_is_refused() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    for nonce in ["", INVENTED] {
        let reply = c.request_as_is(Request::Today {
            profile: None,
            nonce: nonce.into(),
        });
        assert_eq!(
            reply_error(&reply).as_deref(),
            Some(NOT_THE_WINDOW),
            "{nonce}"
        );
    }
    let (_, mine) = today_of(&mut c);
    assert_eq!(mine, Mine::default());
}

#[test]
fn a_request_is_his_while_its_row_waits_on_him() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = c.start_session("teste-um", &d.work_str());
    turn(
        &d,
        &mut c,
        &key,
        &format!(
            "{ASKS}> **Estado:** esperando · frente: a vitrine · espera: ele · próximo: a cor\n"
        ),
    );
    let (_, mine) = today_of(&mut c);
    assert_eq!(mine.untimed.len(), 1, "{mine:?}");
    let line = &mine.untimed[0];
    assert_eq!(line.front, "a vitrine");
    assert_eq!(
        line.who,
        Who::Session {
            name: "teste-um".into()
        }
    );
    assert_eq!(line.entries[0].title, "Escolher a cor da vitrine inventada");
    assert_eq!(line.entries[0].key, key);
    assert_eq!((mine.tally.open, mine.tally.waiting), (1, 1));

    // The row goes on without him: no one waits on the request any more, and it is only counted.
    turn(
        &d,
        &mut c,
        &key,
        "Sigo.\n\n> **Estado:** andando · frente: a vitrine · próximo: o resto\n",
    );
    let (_, mine) = today_of(&mut c);
    assert!(mine.untimed.is_empty(), "{mine:?}");
    assert_eq!((mine.tally.open, mine.tally.nobody), (1, 1));
}

#[test]
fn his_look_is_kept_private_and_moves_the_cut() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let reply = c.request_as_is(Request::TodaySeen {
        profile: None,
        nonce: String::new(),
        at: None,
    });
    assert_eq!(reply_error(&reply).as_deref(), Some(NOT_THE_WINDOW));
    assert!(!home(&d).join("today.json").exists());
    let (_, _, since, _) = today_full(&mut c);
    assert_eq!(since, None, "no look and no message of his: no cut");

    let reply = c.request(Request::TodaySeen {
        profile: None,
        nonce: String::new(),
        at: None,
    });
    assert_eq!(reply_error(&reply), None);
    let file = home(&d).join("today.json");
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let (profile, _, since, _) = today_full(&mut c);
    let kept: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(kept["profiles"][&profile].as_i64(), since);
    assert!(since.is_some());
}

#[test]
fn his_undo_keeps_a_request_nobody_waits_on() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = c.start_session("teste-um", &d.work_str());
    turn(
        &d,
        &mut c,
        &key,
        &format!(
            "{ASKS}> **Estado:** esperando · frente: a vitrine · espera: ele · próximo: a cor\n"
        ),
    );
    let (_, mine) = today_of(&mut c);
    let id = mine.untimed[0].entries[0].id.clone();
    turn(
        &d,
        &mut c,
        &key,
        "Sigo.\n\n> **Estado:** andando · frente: a vitrine · próximo: o resto\n",
    );
    assert!(today_of(&mut c).1.untimed.is_empty());

    let reply = c.request_as_is(Request::TodayKeep {
        item: id.clone(),
        nonce: String::new(),
    });
    assert_eq!(reply_error(&reply).as_deref(), Some(NOT_THE_WINDOW_PENDING));
    let reply = c.request(Request::TodayKeep {
        item: id.clone(),
        nonce: String::new(),
    });
    assert_eq!(reply_error(&reply), None);
    let (_, mine) = today_of(&mut c);
    assert_eq!(mine.untimed.len(), 1, "{mine:?}");
    assert!(matches!(mine.untimed[0].who, Who::Kept { .. }));
    assert_eq!(mine.untimed[0].front, "teste-um");
}

#[test]
fn his_look_marks_the_time_of_what_he_saw_never_later_than_now() {
    // What left between the window's last read and his look must still show next time: the mark
    // is the time of the data on his screen, not the time of the look.
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (profile, _, _, seen) = today_full(&mut c);
    std::thread::sleep(std::time::Duration::from_millis(2100));
    let reply = c.request(Request::TodaySeen {
        profile: None,
        nonce: String::new(),
        at: Some(seen),
    });
    assert_eq!(reply_error(&reply), None);
    let read = |d: &TestDaemon| -> i64 {
        let kept: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(home(d).join("today.json")).unwrap()).unwrap();
        kept["profiles"][&profile].as_i64().unwrap()
    };
    assert_eq!(read(&d), seen);
    // A time ahead of argosd's clock is cut to now.
    let reply = c.request(Request::TodaySeen {
        profile: None,
        nonce: String::new(),
        at: Some(seen + 100_000),
    });
    assert_eq!(reply_error(&reply), None);
    let (_, _, _, now) = today_full(&mut c);
    assert!(read(&d) > seen && read(&d) <= now, "{} {now}", read(&d));
}

/// The `today` message's fronts moving without him.
fn fronts_of(c: &mut TestClient) -> Fronts {
    let id = c.send(Request::Today {
        profile: None,
        nonce: String::new(),
    });
    let mut found = None;
    loop {
        match c.next_matching(
            |m| {
                matches!(m, Message::Today { .. })
                    || matches!(m, Message::Reply { id: i, .. } if *i == id)
            },
            std::time::Duration::from_secs(10),
        ) {
            Message::Today { fronts, .. } => found = Some(fronts),
            reply => {
                assert_eq!(reply_error(&reply), None);
                return found.expect("a today before the reply");
            }
        }
    }
}

#[test]
fn a_front_moving_without_him_is_a_line_of_its_sector_until_it_waits_on_him() {
    const PROFILE: &str = "perfil-teste";
    let company = r#"{"perfil-teste": {"setores": [
        {"id": "loja", "rotulo": "A loja", "pastas": ["/r/loja"], "postos": [{"nome": "loja-chefe", "cargo": "chefe"}]},
        {"id": "base", "rotulo": "A base", "pastas": ["/r/base"], "postos": [{"nome": "base-chefe", "cargo": "chefe"}]}
    ]}}"#;
    let mut d = TestDaemon::start(Opts {
        table: Some(format!("{PROFILE}\t{{root}}/work\npadrao\t{PROFILE}\n")),
        company_json: Some(company.into()),
        ..Opts::default()
    });
    let front = |id: &str, sessions: &[&str], short: &str| {
        serde_json::json!({"id": id, "titulo": format!("A frente {id}"), "onde": "andando",
            "andou": ["Andou."], "proximo": "o resto", "curto": short, "sessoes": sessions})
    };
    let board = serde_json::json!({"profiles": {PROFILE: {
        "loja": {"at": 5, "by": "loja-chefe", "fronts": [front("vitrine", &["teste-um"], "fotos no ar → o ok dele")]},
        "base": {"at": 5, "by": "base-chefe", "fronts": [front("arquivo", &[], "")], "andou_em": {"arquivo": 5}}
    }}});
    d.restart_with(|h| fs::write(h.join("board.json"), board.to_string()).unwrap());
    let mut c = d.client();
    let (key, _) = c.start_session("teste-um", &d.work_str());
    turn(
        &d,
        &mut c,
        &key,
        "Sigo.\n\n> **Estado:** andando · frente: a vitrine · próximo: as fotos\n",
    );
    let got = fronts_of(&mut c);
    assert_eq!(
        got.moving
            .iter()
            .map(|l| (
                l.sector.as_str(),
                l.front.as_str(),
                l.short.as_str(),
                l.key.as_deref()
            ))
            .collect::<Vec<_>>(),
        vec![(
            "A loja",
            "A frente vitrine",
            "fotos no ar → o ok dele",
            Some(key.as_str())
        )]
    );
    // The line's identity is the sector's id and the front's, never its label or title.
    assert_eq!(
        (got.moving[0].sector_id.as_str(), got.moving[0].id.as_str()),
        ("loja", "vitrine")
    );
    // The arquivo has not moved since 5, and no session of it speaks: stopped.
    assert_eq!((got.stopped, got.closed), (1, 0));

    // The row waits on him now: the front is his, above, and leaves this block.
    turn(
        &d,
        &mut c,
        &key,
        &format!(
            "{ASKS}> **Estado:** esperando · frente: a vitrine · espera: ele · próximo: a cor\n"
        ),
    );
    let got = fronts_of(&mut c);
    assert!(got.moving.is_empty(), "{got:?}");
}
