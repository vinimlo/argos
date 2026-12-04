//! The book of his asks in argosd (livro de pedidos, slice 1): a message he types reaches argosd
//! from inside its session, the turn that follows gives it its answer, and both land in the store.

mod support;

use std::fs;
use std::path::PathBuf;

use argos_core::asks::{Block, Book, Volta};
use argos_core::proto::{Message, Request};
use support::{Opts, TestClient, TestDaemon, reply_error, reply_key};

const NOT_THE_SESSION: &str = "Só a própria sessão manda a pergunta dela ao Argos.";
const NOT_THE_WINDOW: &str = "Só a janela do Argos lê o livro.";
const INVENTED: &str = "00000000-0000-4000-8000-000000000000";
const ASK_TOO_LONG: &str = "A pergunta passa de 256 KiB.";

fn home(d: &TestDaemon) -> PathBuf {
    d.socket().parent().unwrap().to_path_buf()
}

/// The store as argosd would load it at start.
fn stored(d: &TestDaemon) -> Book {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    argosd::asks_store::load(&home(d), 30, now, argosd::utc_offset(now))
}

/// Runs `verb` (`ask` or `turn`) with `text` from inside the session of row `key`, for row
/// `as_key`, and waits for it to end with `code`.
fn from_inside(
    d: &TestDaemon,
    c: &mut TestClient,
    verb: &str,
    key: &str,
    as_key: &str,
    text: &str,
    code: u8,
) {
    let file = home(d).join(format!("{verb}.md"));
    fs::write(&file, text).unwrap();
    c.input(
        key,
        &format!(
            "{verb} {} {} {as_key} c-inventada {}\r",
            env!("CARGO_BIN_EXE_argosd"),
            home(d).display(),
            file.display()
        ),
    );
    c.wait_text(key, &format!("{verb}-exit:{code}"));
}

fn opened_by(d: &TestDaemon, key: &str) -> Option<String> {
    let text = fs::read_to_string(home(d).join("sessions.json")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    json["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["key"] == key)
        .and_then(|s| s["opened_by"].as_str().map(String::from))
}

#[test]
fn an_ask_from_outside_the_session_is_refused() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = c.start_session("teste-um", &d.work_str());
    let reply = c.request(Request::Ask {
        key: key.clone(),
        conversation: "c-inventada".into(),
        text: "como está a vitrine inventada?".into(),
    });
    assert_eq!(reply_error(&reply).as_deref(), Some(NOT_THE_SESSION));
    // From inside another row's session, for this one: refused too.
    let (other, _) = c.start_session("teste-dois", &d.work_str());
    from_inside(&d, &mut c, "ask", &other, &key, "de lá", 1);
    let reply = c.request(Request::Ask {
        key: key.clone(),
        conversation: "c-inventada".into(),
        text: "x".repeat(262_145),
    });
    assert_eq!(reply_error(&reply).as_deref(), Some(ASK_TOO_LONG));
    assert!(stored(&d).entries.is_empty());
}

#[test]
fn an_ask_then_a_turn_links_the_answer() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = c.start_session("teste-um", &d.work_str());
    from_inside(
        &d,
        &mut c,
        "ask",
        &key,
        &key,
        "como está a vitrine inventada?",
        0,
    );
    // What is not his never enters.
    from_inside(
        &d,
        &mut c,
        "ask",
        &key,
        &key,
        "<task-notification>x</task-notification>",
        0,
    );
    let book = stored(&d);
    assert_eq!(book.entries.len(), 1);
    assert_eq!(book.entries[0].key, key);
    assert_eq!(book.entries[0].conversation, "c-inventada");
    assert_eq!(book.entries[0].answer, None);
    let turn =
        "Está pronta, conferi a página.\n\n> **Estado:** feito · frente: vitrine · prova: vi\n";
    from_inside(&d, &mut c, "turn", &key, &key, turn, 0);
    // The store replays the ask with its answer, without the Estado line.
    let book = stored(&d);
    let reply = book.entries[0].answer.as_ref().expect("an answer");
    assert_eq!(reply.text, "Está pronta, conferi a página.");
    assert_eq!(reply.block, None);
    // A later turn answers nothing more: the ask has its answer.
    from_inside(&d, &mut c, "turn", &key, &key, "Outra coisa.", 0);
    assert_eq!(
        stored(&d).entries[0].answer.as_ref().unwrap().text,
        "Está pronta, conferi a página."
    );
}

#[test]
fn a_turn_gives_its_block_to_the_answer() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = c.start_session("teste-um", &d.work_str());
    from_inside(&d, &mut c, "ask", &key, &key, "e a chave inventada?", 0);
    let turn = "> **Foco:** a chave\n\nOlhei.\n\n> **Atenção:** a chave inventada **venceu** ontem.\n\n> **Estado:** feito\n";
    from_inside(&d, &mut c, "turn", &key, &key, turn, 0);
    let book = stored(&d);
    let reply = book.entries[0].answer.as_ref().expect("an answer");
    assert_eq!(
        reply.block,
        Some(Block {
            label: "Atenção".into(),
            text: "a chave inventada venceu ontem.".into(),
        })
    );
}

#[test]
fn an_opening_prompt_of_another_session_is_not_his() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (mother, _) = c.start_session("teste-mae", &d.work_str());
    // The window opening a row with a prompt names no opener: that prompt is his.
    let prompt = "abra a vitrine inventada e confira o preço";
    let reply = c.create_with("teste-dele", &d.work_str(), None, Some(prompt));
    assert_eq!(reply_error(&reply), None);
    assert_eq!(opened_by(&d, &reply_key(&reply).unwrap()), None);
    // A program (not the window: no nonce) opens a row with a first prompt.
    let reply = c.request_as_is(Request::Create {
        name: "teste-filha".into(),
        cwd: d.work_str(),
        resume: None,
        prompt: Some(prompt.into()),
        folders: vec![],
        nonce: String::new(),
        auto_title: false,
    });
    assert_eq!(reply_error(&reply), None);
    let key = reply_key(&reply).unwrap();
    c.attach(&key, 100, 30);
    c.wait_text(&key, "args:");
    assert_eq!(opened_by(&d, &key).as_deref(), Some("-"));
    // `argos_open` names who opened it afterwards.
    let hung = c.request(Request::CompanyHang {
        key: key.clone(),
        by: mother.clone(),
    });
    assert_eq!(reply_error(&hung), None);
    assert_eq!(opened_by(&d, &key), Some(mother.clone()));
    // Its first ask with the opening prompt's text is not his; the next one with it is.
    from_inside(&d, &mut c, "ask", &key, &key, &format!("  {prompt}\n"), 0);
    assert!(stored(&d).entries.is_empty());
    from_inside(&d, &mut c, "ask", &key, &key, prompt, 0);
    assert_eq!(stored(&d).entries.len(), 1);
    // A row he opened (no prompt) keeps every ask, and records no opener.
    assert_eq!(opened_by(&d, &mother), None);
}

/// What the window's `asks` brings back: the `asks` message's profile and Volta, before the reply.
fn volta_of(c: &mut TestClient, profile: Option<&str>) -> (String, Volta) {
    let id = c.send(Request::Asks {
        profile: profile.map(String::from),
        nonce: String::new(),
    });
    let mut found = None;
    loop {
        match c.next_matching(
            |m| {
                matches!(m, Message::Asks { .. })
                    || matches!(m, Message::Reply { id: i, .. } if *i == id)
            },
            std::time::Duration::from_secs(10),
        ) {
            Message::Asks { profile, volta } => found = Some((profile, volta)),
            reply => {
                assert_eq!(reply_error(&reply), None);
                return found.expect("an asks before the reply");
            }
        }
    }
}

#[test]
fn asks_from_outside_the_window_is_refused() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = c.start_session("teste-um", &d.work_str());
    from_inside(&d, &mut c, "ask", &key, &key, "pergunta inventada", 0);
    // A program with no nonce, and the window with one not its own.
    for nonce in ["", INVENTED] {
        let reply = c.request_as_is(Request::Asks {
            profile: None,
            nonce: nonce.into(),
        });
        assert_eq!(
            reply_error(&reply).as_deref(),
            Some(NOT_THE_WINDOW),
            "{nonce}"
        );
    }
    // The window itself reads it.
    let (_, volta) = volta_of(&mut c, None);
    assert_eq!(volta.title_count, 1);
}

#[test]
fn asks_lists_only_the_profile() {
    let d = TestDaemon::start(Opts {
        table: Some("oficina\t{root}/oficina\npadrao\tworkspace\n".into()),
        ..Opts::default()
    });
    let oficina = d.dir.path().join("oficina");
    fs::create_dir_all(&oficina).unwrap();
    let mut c = d.client();
    let (mine, _) = c.start_session("teste-um", &d.work_str());
    let (other, _) = c.start_session("teste-dois", &oficina.display().to_string());
    from_inside(
        &d,
        &mut c,
        "ask",
        &mine,
        &mine,
        "pergunta inventada do padrão",
        0,
    );
    from_inside(
        &d,
        &mut c,
        "ask",
        &other,
        &other,
        "pergunta inventada da oficina",
        0,
    );
    let (profile, volta) = volta_of(&mut c, Some("oficina"));
    assert_eq!(profile, "oficina");
    assert_eq!(volta.title_count, 1);
    assert_eq!(volta.items[0].key, other);
    assert_eq!(volta.items[0].question, "pergunta inventada da oficina");
    assert!(
        volta.items[0]
            .waiting
            .as_deref()
            .is_some_and(|w| w.starts_with("Sem resposta há ")),
        "{volta:?}"
    );
    // Without a profile, the table's default.
    let (profile, volta) = volta_of(&mut c, None);
    assert_eq!(profile, "workspace");
    let keys: Vec<&str> = volta.items.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(keys, [mine.as_str()]);
    assert!(volta.seen.is_empty());
}
