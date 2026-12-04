//! The board of the fronts against a real argosd: who writes it, through `argos_front_board` from
//! inside a session, and what the `board` request sends back joined with the live rail.

mod support;

use std::fs;
use std::time::Duration;

use argos_core::board::BoardView;
use argos_core::proto::{Message, Request};
use serde_json::json;
use support::{Opts, TestClient, TestDaemon, reply_error};

const PROFILE: &str = "perfil-teste";

const COMPANY: &str = r#"{
  "perfil-teste": {
    "setores": [
      {"id": "loja", "rotulo": "A loja", "pastas": ["/r/loja"],
       "postos": [{"nome": "loja-chefe", "cargo": "chefe"}, {"nome": "loja-codigo", "cargo": "codigo"}]},
      {"id": "base", "rotulo": "A base", "pastas": ["/r/base"],
       "postos": [{"nome": "base-chefe", "cargo": "chefe"}]}
    ]
  }
}"#;

fn daemon() -> TestDaemon {
    TestDaemon::start(Opts {
        table: Some(format!("{PROFILE}\t{{root}}/work\npadrao\t{PROFILE}\n")),
        company_json: Some(COMPANY.into()),
        ..Opts::default()
    })
}

fn front(id: &str) -> serde_json::Value {
    json!({
        "id": id,
        "titulo": "A vitrine nova",
        "onde": "A vitrine está pronta e espera o ok.",
        "andou": ["O teste entrou às 10:00."],
        "proximo": "Ler o teste às 18:00.",
        "dele": [{"texto": "Decidir a cor.", "id": "abcdef12"}],
        "sessoes": ["loja-codigo"],
        "numeros": [{"valor": "R$ 12,50", "rotulo": "gasto hoje", "fonte": "o painel inventado", "lido": "29/11 13:21"}]
    })
}

fn write(
    d: &TestDaemon,
    c: &mut TestClient,
    key: &str,
    sector: &str,
    fronts: serde_json::Value,
) -> (String, bool) {
    let call = support::mcp_inside(
        d,
        c,
        key,
        "argos_front_board",
        json!({"sector": sector, "fronts": fronts}),
        None,
    );
    support::mcp_result(&call, Duration::from_secs(10))
}

fn board(c: &mut TestClient, open: Option<Vec<String>>) -> BoardView {
    let id = c.send(Request::Board {
        profile: PROFILE.into(),
        open,
    });
    let got = match c.next_matching(
        |m| matches!(m, Message::Board { .. }),
        Duration::from_secs(10),
    ) {
        Message::Board { board, .. } => board,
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
fn a_chief_writes_its_sector_and_the_board_comes_back_joined_with_the_rail() {
    let mut d = daemon();
    let mut c = d.client();
    let (chief, _) = c.start_session("loja-chefe", &d.work_str());
    c.create("loja-codigo", &d.work_str());
    let (text, error) = write(&d, &mut c, &chief, "loja", json!([front("vitrine")]));
    assert_eq!(
        (text.as_str(), error),
        ("Quadro do setor loja gravado: 1 frente.", false)
    );
    let v = board(&mut c, Some(vec!["abcdef1234567890".into()]));
    assert_eq!(v.sectors.len(), 1);
    let s = &v.sectors[0];
    assert_eq!(
        (s.id.as_str(), s.label.as_str(), s.by.as_str()),
        ("loja", "A loja", "loja-chefe")
    );
    let f = &s.fronts[0];
    assert_eq!(f.title, "A vitrine nova");
    assert_eq!(f.his[0].open, Some(true));
    assert_eq!(f.sessions[0].place, "open");
    assert_eq!(f.numbers[0].read, "29/11 13:21");
    // With no read of the open requests, nothing is said gone.
    assert_eq!(board(&mut c, None).sectors[0].fronts[0].his[0].open, None);

    // The file is private, and the board outlives a restart.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(d.paths.home.join("board.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    drop(c);
    d.restart();
    let mut c = d.client();
    assert_eq!(board(&mut c, None).sectors[0].fronts[0].id, "vitrine");
}

#[test]
fn a_chief_is_refused_another_sector_and_a_task_any() {
    let d = daemon();
    let mut c = d.client();
    let (chief, _) = c.start_session("loja-chefe", &d.work_str());
    let (task, _) = c.start_session("tarefa-um", &d.work_str());
    let (text, error) = write(&d, &mut c, &chief, "base", json!([front("x")]));
    assert_eq!(
        (text.as_str(), error),
        (
            "Só a central e o chefe do setor escrevem o quadro dele.",
            true
        )
    );
    let (text, error) = write(&d, &mut c, &task, "loja", json!([front("x")]));
    assert_eq!(
        (text.as_str(), error),
        (
            "Só a central e o chefe do setor escrevem o quadro dele.",
            true
        )
    );
    let (text, error) = write(&d, &mut c, &chief, "nenhum", json!([front("x")]));
    assert_eq!(
        (text.as_str(), error),
        ("Esse setor não existe na empresa deste perfil.", true)
    );
    assert!(board(&mut c, None).sectors.is_empty());
    assert!(!d.paths.home.join("board.json").exists());
}

#[test]
fn a_board_that_does_not_read_is_refused_whole_by_its_field() {
    let d = daemon();
    let mut c = d.client();
    let (chief, _) = c.start_session("loja-chefe", &d.work_str());
    let mut bad = front("vitrine");
    bad["ondee"] = json!("typo");
    let (text, error) = write(&d, &mut c, &chief, "loja", json!([front("outra"), bad]));
    assert_eq!(
        (text.as_str(), error),
        (
            "A frente vitrine tem um campo que o quadro não conhece: ondee.",
            true
        )
    );
    assert!(board(&mut c, None).sectors.is_empty());
}

#[test]
fn a_request_that_says_it_comes_from_the_chief_but_comes_from_outside_it_is_refused() {
    let d = daemon();
    let mut c = d.client();
    let (chief, _) = c.start_session("loja-chefe", &d.work_str());
    let reply = c.request(Request::BoardSet {
        by: chief,
        sector: "loja".into(),
        fronts: json!([front("vitrine")]),
    });
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some("Só uma sessão do Argos muda a empresa, e de dentro dela.")
    );
    assert!(board(&mut c, None).sectors.is_empty());
}

#[test]
fn a_rewrite_keeps_when_each_front_last_moved() {
    let mut d = daemon();
    // A sector written long ago (at 5), with the vitrine's andou of then.
    let old = json!({"profiles": {PROFILE: {"loja": {
        "at": 5, "by": "loja-chefe", "fronts": [front("vitrine")], "andou_em": {"vitrine": 5}
    }}}});
    d.restart_with(|home| fs::write(home.join("board.json"), old.to_string()).unwrap());
    let mut c = d.client();
    let (chief, _) = c.start_session("loja-chefe", &d.work_str());
    let moved = |d: &TestDaemon| -> serde_json::Value {
        let b: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(d.paths.home.join("board.json")).unwrap())
                .unwrap();
        b["profiles"][PROFILE]["loja"]["andou_em"].clone()
    };
    // The chief writes the whole sector again: the vitrine did not move, the new front did.
    let mut nova = front("nova");
    nova["andou"] = json!(["A nova abriu."]);
    let (_, error) = write(&d, &mut c, &chief, "loja", json!([front("vitrine"), nova]));
    assert!(!error);
    let got = moved(&d);
    assert_eq!(got["vitrine"], json!(5), "{got}");
    assert!(got["nova"].as_i64().unwrap() > 1_000_000_000, "{got}");
    // Now the vitrine moves: its time is the write's.
    let mut vitrine = front("vitrine");
    vitrine["andou"] = json!(["O teste entrou às 10:00.", "O ok veio."]);
    let (_, error) = write(&d, &mut c, &chief, "loja", json!([vitrine]));
    assert!(!error);
    assert!(moved(&d)["vitrine"].as_i64().unwrap() > 1_000_000_000);
}

#[test]
fn a_board_file_that_does_not_read_is_set_aside() {
    let mut d = daemon();
    d.restart_with(|home| fs::write(home.join("board.json"), "{not json").unwrap());
    let mut c = d.client();
    assert!(board(&mut c, None).sectors.is_empty());
    let aside = fs::read_dir(&d.paths.home)
        .unwrap()
        .filter_map(Result::ok)
        .any(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("board.json.bad-")
        });
    assert!(aside);
}

#[cfg(unix)]
#[test]
fn a_board_file_that_cannot_be_opened_is_never_written_over() {
    use std::os::unix::fs::PermissionsExt;
    let mut d = daemon();
    let mut c = d.client();
    let (chief, _) = c.start_session("loja-chefe", &d.work_str());
    let (_, error) = write(&d, &mut c, &chief, "loja", json!([front("vitrine")]));
    assert!(!error);
    let file = d.paths.home.join("board.json");
    let before = fs::read(&file).unwrap();
    drop(c);
    d.restart_with(|home| {
        fs::set_permissions(home.join("board.json"), fs::Permissions::from_mode(0o000)).unwrap()
    });
    // As root the file still opens, and there is nothing to prove.
    if fs::read(&file).is_ok() {
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        return;
    }
    let mut c = d.client();
    // The chief's row came back closed: it opens again with its conversation.
    assert_eq!(
        reply_error(&c.request(Request::Resume { key: chief.clone() })),
        None
    );
    c.attach(&chief, 100, 30);
    c.wait_text(&chief, "args:");
    let (text, error) = write(&d, &mut c, &chief, "loja", json!([front("outra")]));
    assert_eq!(
        (text.as_str(), error),
        ("O quadro não foi gravado no disco; nada mudou.", true)
    );
    assert!(board(&mut c, None).sectors.is_empty());
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        fs::read(&file).unwrap(),
        before,
        "the file was never written over"
    );
    assert!(!d.paths.home.join("board.json.tmp").exists());
}

#[test]
fn a_profiles_board_never_shows_another_profiles_rows() {
    let other = "outro-perfil";
    let d = TestDaemon::start(Opts {
        table: Some(format!(
            "{PROFILE}\t{{root}}/work\n{other}\t{{root}}/outro\npadrao\t{PROFILE}\n"
        )),
        company_json: Some(COMPANY.into()),
        ..Opts::default()
    });
    let elsewhere = d.dir.path().join("outro");
    fs::create_dir_all(&elsewhere).unwrap();
    let mut c = d.client();
    let (chief, _) = c.start_session("loja-chefe", &d.work_str());
    // A row with the front's session name, in the other profile's folder.
    c.create("loja-codigo", &elsewhere.display().to_string());
    let (_, error) = write(&d, &mut c, &chief, "loja", json!([front("vitrine")]));
    assert!(!error);
    let v = board(&mut c, None);
    assert_eq!(v.sectors[0].fronts[0].sessions[0].place, "gone");
    // And the other profile has no board of its own.
    let id = c.send(Request::Board {
        profile: other.into(),
        open: None,
    });
    let got = match c.next_matching(
        |m| matches!(m, Message::Board { .. }),
        Duration::from_secs(10),
    ) {
        Message::Board { board, profile } => (profile, board),
        _ => unreachable!(),
    };
    c.next_matching(
        |m| matches!(m, Message::Reply { id: i, .. } if *i == id),
        Duration::from_secs(10),
    );
    assert_eq!(got, (other.to_string(), BoardView::default()));
}
