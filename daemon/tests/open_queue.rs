//! A new session one session asks for (`argos_open`, `argosd open` typed in a session) waits its
//! turn in the `sessao` class; one he opens (the window, his terminal) and one the central asks for
//! open at once. Nothing of a waiting one is on the rail until its turn.

mod support;

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use argos_core::mail::Mailbox;
use argos_core::queue::queued_text;
use support::{Opts, TestClient, TestDaemon, cli, comes_true_within};

fn home(d: &TestDaemon) -> PathBuf {
    d.paths.home.clone()
}

/// Every session counts as starting for `settle_ms` (the fake writes no Janus record).
fn settling(settle_ms: i64) -> Opts {
    Opts {
        waves_settle_ms: Some(settle_ms),
        ..Opts::default()
    }
}

/// Three sessions opened by him, all still starting: the class is full.
fn full(d: &TestDaemon, c: &mut TestClient) -> Vec<String> {
    (0..3)
        .map(|i| c.start_session(&format!("abre-{i}"), &d.work_str()).0)
        .collect()
}

/// `argosd open <name> <args>` typed inside the session `by`: its exit code and what it printed.
fn open_inside_with(
    d: &TestDaemon,
    c: &mut TestClient,
    by: &str,
    name: &str,
    tag: &str,
    args: &[&str],
) -> (i32, String) {
    let file = d.work().join(format!("open-{tag}.txt"));
    let code = d.work().join(format!("open-{tag}.txt.code"));
    c.input(
        by,
        &format!(
            "open {} {} {name} {} {} {}\r",
            env!("CARGO_BIN_EXE_argosd"),
            home(d).display(),
            d.work_str(),
            file.display(),
            args.join(" ")
        ),
    );
    assert!(comes_true_within(Duration::from_secs(10), || {
        fs::read_to_string(&code).is_ok_and(|t| t.ends_with('\n'))
    }));
    let code = fs::read_to_string(&code).unwrap().trim().parse().unwrap();
    (code, fs::read_to_string(&file).unwrap().trim().to_string())
}

/// `argosd open <name>` typed inside the session `by`, which exits 0: what it printed.
fn open_inside(d: &TestDaemon, c: &mut TestClient, by: &str, name: &str, tag: &str) -> String {
    let (code, said) = open_inside_with(d, c, by, name, tag, &[]);
    assert_eq!(code, 0, "{said}");
    said
}

fn on_rail(d: &TestDaemon, name: &str) -> bool {
    TestClient::current(&d.socket())
        .iter()
        .any(|v| v.name == name)
}

fn open_on_rail(d: &TestDaemon, name: &str) -> bool {
    TestClient::current(&d.socket())
        .iter()
        .any(|v| v.name == name && v.open)
}

#[test]
fn an_open_from_inside_a_session_waits_when_the_class_is_full() {
    let d = TestDaemon::start(settling(4_000));
    let mut c = d.client();
    let rows = full(&d, &mut c);
    let said = open_inside(&d, &mut c, &rows[0], "quarta", "a");
    assert_eq!(said, queued_text("quarta", 0));
    // Nothing on the rail while it waits.
    assert!(!on_rail(&d, "quarta"));
    // Once the three settle, it opens, with the prompt it was asked with.
    assert!(comes_true_within(Duration::from_secs(15), || open_on_rail(
        &d, "quarta"
    )));
    let argv = d.work().join("argv-quarta.bin");
    assert!(comes_true_within(Duration::from_secs(5), || argv.exists()));
    assert!(
        d.argv("quarta")
            .iter()
            .any(|a| a == "pedido inventado\n" || a == "pedido inventado")
    );
}

#[test]
fn an_open_from_outside_any_session_opens_at_once() {
    let d = TestDaemon::start(settling(30_000));
    let mut c = d.client();
    full(&d, &mut c);
    // His terminal: no session above it.
    let (code, said) = cli(&home(&d), &["open", "quinta", &d.work_str()]);
    assert_eq!(code, Some(0), "{said}");
    assert!(!said.contains("Na fila"), "{said}");
    assert!(open_on_rail(&d, "quinta"));
}

#[test]
fn a_second_open_of_the_same_name_joins_only_from_the_same_asker() {
    let d = TestDaemon::start(settling(4_000));
    let mut c = d.client();
    let rows = full(&d, &mut c);
    assert_eq!(
        open_inside(&d, &mut c, &rows[0], "quarta", "a"),
        queued_text("quarta", 0)
    );
    // The same asker again: it joins its own ticket.
    assert_eq!(
        open_inside(&d, &mut c, &rows[0], "quarta", "b"),
        queued_text("quarta", 0)
    );
    // Another asker: the name is taken by the one that waits, never joined in silence (its
    // prompt, folder and asker would be lost).
    let (code, said) = open_inside_with(&d, &mut c, &rows[1], "quarta", "c", &[]);
    assert_eq!(
        (code, said.as_str()),
        (1, "Já existe uma sessão com esse nome.")
    );
    // With a free name, it gets a number past the names that wait too.
    let (code, said) = open_inside_with(&d, &mut c, &rows[1], "quarta", "d", &["--free-name"]);
    assert_eq!(code, 0, "{said}");
    assert_eq!(said, queued_text("quarta-2", 1));
    // Both are born, each its asker's.
    assert!(comes_true_within(Duration::from_secs(15), || open_on_rail(
        &d, "quarta"
    )
        && open_on_rail(&d, "quarta-2")));
    std::thread::sleep(Duration::from_secs(1));
    let rail = TestClient::current(&d.socket());
    assert_eq!(
        rail.iter().filter(|v| v.name.starts_with("quarta")).count(),
        2
    );
    let key = |name: &str| rail.iter().find(|v| v.name == name).unwrap().key.clone();
    assert_eq!(
        opened_by(&d, &key("quarta")).as_deref(),
        Some(rows[0].as_str())
    );
    assert_eq!(
        opened_by(&d, &key("quarta-2")).as_deref(),
        Some(rows[1].as_str())
    );
}

#[test]
fn the_central_opens_at_once_with_the_class_full() {
    let d = TestDaemon::start(Opts {
        central: true,
        table: Some("padrao\tworkspace\n".into()),
        waves_settle_ms: Some(30_000),
        ..Opts::default()
    });
    let mut c = d.client();
    let rail = c.next_sessions(|s| s.iter().any(|v| v.central && v.open && v.pid.is_some()));
    let central = rail.iter().find(|v| v.central).unwrap().key.clone();
    c.attach(&central, 100, 30);
    full(&d, &mut c);
    let said = open_inside(&d, &mut c, &central, "da-central", "c");
    assert!(!said.contains("Na fila"), "{said}");
    assert!(open_on_rail(&d, "da-central"));
}

#[test]
fn a_queued_open_is_gone_after_a_restart() {
    let mut d = TestDaemon::start(settling(30_000));
    let mut c = d.client();
    let rows = full(&d, &mut c);
    assert_eq!(
        open_inside(&d, &mut c, &rows[0], "quarta", "a"),
        queued_text("quarta", 0)
    );
    drop(c);
    d.restart();
    std::thread::sleep(Duration::from_secs(2));
    assert!(!on_rail(&d, "quarta"));
}

#[test]
fn argos_open_says_the_place_in_the_queue() {
    let d = TestDaemon::start(settling(4_000));
    let mut c = d.client();
    let rows = full(&d, &mut c);
    c.attach(&rows[0], 0, 0);
    let call = support::mcp_inside(
        &d,
        &mut c,
        &rows[0],
        "argos_open",
        serde_json::json!({"name": "quarta", "folder": d.work_str(), "prompt": "pedido inventado"}),
        None,
    );
    let (answer, error) = support::mcp_result(&call, Duration::from_secs(10));
    assert!(!error, "{answer}");
    assert_eq!(answer, queued_text("quarta", 0));
}

#[test]
fn a_name_taken_while_it_waited_is_never_answered_with_the_other_row() {
    let d = TestDaemon::start(settling(4_000));
    let mut c = d.client();
    let rows = full(&d, &mut c);
    assert_eq!(
        open_inside(&d, &mut c, &rows[0], "quarta", "a"),
        queued_text("quarta", 0)
    );
    // He opens a row of that name himself while it waits: his opens at once.
    let mine = c.create("quarta", &d.work_str());
    // Its turn comes and the name is taken: it is not born, and nothing else is said to be it.
    std::thread::sleep(Duration::from_secs(6));
    let named: Vec<String> = TestClient::current(&d.socket())
        .iter()
        .filter(|v| v.name.starts_with("quarta"))
        .map(|v| v.key.clone())
        .collect();
    assert_eq!(named, [mine]);
}

#[test]
fn an_open_from_inside_a_session_goes_past_the_awake_cap() {
    // Like a wake (his decision of 03/12), a new session one session asks for passes the 20
    // awake, which the posts and centrals, never asleep, hold for good; only the three starting
    // and the memory hold it.
    let d = TestDaemon::start(Opts {
        waves_awake_max: Some(0),
        ..settling(30_000)
    });
    let mut c = d.client();
    let by = c.start_session("abre-0", &d.work_str()).0;
    let said = open_inside(&d, &mut c, &by, "quarta", "a");
    assert!(!said.contains("Na fila"), "{said}");
    assert!(open_on_rail(&d, "quarta"));
}

/// Who opened `key`, as the registry on disk says it.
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

/// The messages from the Argos that a row which ended its work left for `to`.
fn ended_letters(d: &TestDaemon, to: &str) -> Vec<String> {
    fs::read_to_string(home(d).join("mail.json"))
        .map(|t| Mailbox::from_json(&t).unwrap())
        .unwrap_or_default()
        .messages_for(to)
        .into_iter()
        .filter(|l| l.from == argos_core::ended::FROM)
        .map(|l| l.text)
        .collect()
}

#[test]
fn a_queued_open_is_its_askers_and_its_end_tells_the_asker() {
    // A row born from the queue is marked as opened by the row that asked, as one that opens at
    // once is: when it ends its work, the asker is told, not the central.
    let d = TestDaemon::start(Opts {
        central: true,
        table: Some(
            "perfil-teste\t{root}/work\nclaude\tperfil-teste\t{root}/.claude-x\npadrao\tperfil-teste\n"
                .into(),
        ),
        ..settling(4_000)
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
    let rows = full(&d, &mut c);
    assert_eq!(
        open_inside(&d, &mut c, &rows[0], "quarta", "a"),
        queued_text("quarta", 0)
    );
    assert!(comes_true_within(Duration::from_secs(15), || open_on_rail(
        &d, "quarta"
    )));
    let child = TestClient::current(&d.socket())
        .into_iter()
        .find(|v| v.name == "quarta")
        .unwrap()
        .key;
    assert_eq!(opened_by(&d, &child).as_deref(), Some(rows[0].as_str()));
    c.attach(&child, 100, 30);
    let done = "feito · frente: a vitrine inventada · prova: vi";
    let file = home(&d).join("turno.md");
    fs::write(&file, format!("Pronto.\n\n> **Estado:** {done}\n")).unwrap();
    c.input(
        &child,
        &format!(
            "turn {} {} {child} c-inventada {} \r",
            env!("CARGO_BIN_EXE_argosd"),
            home(&d).display(),
            file.display()
        ),
    );
    c.wait_text(&child, "turn-exit:0");
    let line = argos_core::company::line(&format!("> **Estado:** {done}"), 0).unwrap();
    assert_eq!(
        ended_letters(&d, &rows[0]),
        [argos_core::ended::text("quarta", &line)]
    );
    assert!(ended_letters(&d, &central).is_empty());
}

#[test]
fn an_open_granted_at_once_from_inside_a_session_is_its_askers() {
    // A slot free: the ticket is granted inside the ask, and the row is still the asker's.
    let d = TestDaemon::start(settling(30_000));
    let mut c = d.client();
    let by = c.start_session("abre-0", &d.work_str()).0;
    let said = open_inside(&d, &mut c, &by, "quarta", "a");
    assert!(!said.contains("Na fila"), "{said}");
    let key = TestClient::current(&d.socket())
        .into_iter()
        .find(|v| v.name == "quarta")
        .unwrap()
        .key;
    assert_eq!(opened_by(&d, &key).as_deref(), Some(by.as_str()));
}

#[test]
fn an_extra_folder_that_would_refuse_it_at_its_turn_refuses_it_now() {
    let d = TestDaemon::start(Opts {
        table: Some(
            "perfil-teste\t{root}/work\nperfil-outro\t{root}/outro\nclaude\tperfil-teste\t{root}/.claude-x\npadrao\tperfil-teste\n"
                .into(),
        ),
        ..settling(30_000)
    });
    let outro = d.work().parent().unwrap().join("outro");
    fs::create_dir_all(&outro).unwrap();
    let mut c = d.client();
    let rows = full(&d, &mut c);
    let (code, said) = open_inside_with(
        &d,
        &mut c,
        &rows[0],
        "quarta",
        "a",
        &["--add-dir", "relativa"],
    );
    assert_eq!(
        (code, said.as_str()),
        (1, "A pasta a mais pede o caminho inteiro: relativa")
    );
    let missing = d.work().join("nao-existe");
    let (code, said) = open_inside_with(
        &d,
        &mut c,
        &rows[0],
        "quarta",
        "b",
        &["--add-dir", missing.to_str().unwrap()],
    );
    assert_eq!(
        (code, said),
        (1, format!("A pasta não existe: {}", missing.display()))
    );
    let (code, said) = open_inside_with(
        &d,
        &mut c,
        &rows[0],
        "quarta",
        "c",
        &["--add-dir", outro.to_str().unwrap()],
    );
    let real = fs::canonicalize(&outro).unwrap();
    assert_eq!(
        (code, said),
        (
            1,
            format!(
                "A pasta a mais é de outro perfil (perfil-outro): {}",
                real.display()
            )
        )
    );
    // Nothing waits for it.
    std::thread::sleep(Duration::from_secs(1));
    assert!(!on_rail(&d, "quarta"));
}
