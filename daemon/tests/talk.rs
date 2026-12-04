//! The talks between profiles in argosd, on the binary's code: a session of one profile writes to
//! another, its own central releases it, the other profile's central passes it to a session, and
//! each text arrives typed into its row at rest. The fake Claude Code echoes each line it reads
//! (`eco:`). Every name and text here is made up.

mod support;

use std::fs;
use std::time::{Duration, Instant};

use argos_core::proto::{Request, TalkCall};
use argos_core::talk::{
    Book, CLIENT, DIRECTION, NOT_INSIDE, PRIVATE, PRIVATE_UNREADABLE, own_private_missing,
    own_private_unreadable,
};
use support::{
    Opts, TIMEOUT, TestClient, TestDaemon, comes_true_within, mcp_inside, mcp_result, reply_error,
    view, write_janus, write_janus_with,
};

/// Two profiles: `casa` at the workspace and `obra` at `<home>/oficina`, each with its central;
/// with `declared`, the perfis policy has each one's `fala_com` toward the other.
fn two_profiles(declared: bool) -> (TestDaemon, TestClient, String, String) {
    two_profiles_at(declared, |d| d.paths.user_home.join("oficina"))
}

/// The same, with `obra` at the folder `at` gives.
fn two_profiles_at(
    declared: bool,
    at: impl Fn(&TestDaemon) -> std::path::PathBuf,
) -> (TestDaemon, TestClient, String, String) {
    let d = TestDaemon::start(Opts {
        central: true,
        table: None,
        ..Opts::default()
    });
    let oficina = at(&d);
    let (c, casa, obra) = centrals_at(&d, declared, &oficina);
    (d, c, casa, obra)
}

/// The two profiles of `two_profiles` in `d`, started with `central: true` and no table: the
/// client, and the central of `casa` and of `obra`, both attached.
fn centrals_of(d: &TestDaemon, declared: bool) -> (TestClient, String, String) {
    centrals_at(d, declared, &d.paths.user_home.join("oficina"))
}

/// The same, with `obra` at `oficina`.
fn centrals_at(
    d: &TestDaemon,
    declared: bool,
    oficina: &std::path::Path,
) -> (TestClient, String, String) {
    fs::create_dir_all(oficina).unwrap();
    fs::write(
        d.paths.home.join("profiles.json"),
        format!(
            r#"{{"padrao":"casa","perfis":[{{"id":"casa","rotulo":"Casa","pastas":["{}"],"claude":"{}/.claude","dono":"perfis"}},{{"id":"obra","rotulo":"Obra","pastas":["{}"],"claude":"{}/.claude-obra","dono":"perfis"}}]}}"#,
            d.paths.workspace.display(),
            d.paths.user_home.display(),
            oficina.display(),
            d.paths.user_home.display()
        ),
    )
    .unwrap();
    if declared {
        let perfis = d.paths.user_home.join(".config/perfis");
        fs::create_dir_all(&perfis).unwrap();
        fs::write(
            perfis.join("politica.json"),
            r#"{"perfis":{"casa":{"rotulo":"Casa","fala_com":["obra"]},"obra":{"rotulo":"Obra","fala_com":["casa"]}}}"#,
        )
        .unwrap();
    }
    let mut c = d.client();
    let _ = c.request(Request::OpenCentral { profile: None });
    let _ = c.request(Request::OpenCentral {
        profile: Some("obra".into()),
    });
    let oficina = oficina.display().to_string();
    let sessions = c.next_sessions(|s| s.iter().filter(|v| v.central && v.open).count() == 2);
    let central_of = |folder: &str| {
        sessions
            .iter()
            .find(|v| v.central && v.cwd == folder)
            .unwrap()
            .key
            .clone()
    };
    let casa = central_of(&d.paths.workspace.display().to_string());
    let obra = central_of(&oficina);
    c.attach(&casa, 0, 0);
    c.attach(&obra, 0, 0);
    (c, casa, obra)
}

/// A session of `folder`, attached, with no Janus state yet.
fn session(c: &mut TestClient, name: &str, folder: &str) -> String {
    let (key, _) = c.start_session(name, folder);
    c.attach(&key, 0, 0);
    key
}

/// The row rests, as Janus writes it at the end of a turn: a text waiting for it is typed.
fn rests(d: &TestDaemon, key: &str, id: &str) {
    let rail = TestClient::current(&d.socket());
    let pid = view(&rail, key).pid.unwrap();
    write_janus(&d.paths.janus_dir, id, "waiting", Some("finished"), pid);
}

fn tool(
    d: &TestDaemon,
    c: &mut TestClient,
    key: &str,
    name: &str,
    args: serde_json::Value,
) -> (String, bool) {
    let call = mcp_inside(d, c, key, name, args, None);
    mcp_result(&call, Duration::from_secs(10))
}

fn book(d: &TestDaemon) -> Book {
    fs::read_to_string(d.paths.home.join("talks.json"))
        .map(|t| Book::from_json(&t).unwrap())
        .unwrap_or_default()
}

#[test]
fn a_message_goes_through_both_centrals_and_reaches_the_session_passed() {
    let (d, mut c, casa, obra) = two_profiles(true);
    let pede = session(&mut c, "pede", &d.paths.workspace.display().to_string());
    let (said, error) = tool(
        &d,
        &mut c,
        &pede,
        "argos_talk_open",
        serde_json::json!({"para": "obra", "tipo": "pergunta", "assunto": "Porta do serviço",
            "texto": "Qual a porta do serviço inventado?"}),
    );
    assert!(!error, "{said}");
    assert!(
        said.contains("aguardando saída") && said.contains("com Obra"),
        "{said}"
    );
    // On disk, private.
    use std::os::unix::fs::PermissionsExt;
    let file = d.paths.home.join("talks.json");
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let b = book(&d);
    let (conversation, message) = (b.conversations[0].id.clone(), b.messages[0].id.clone());

    // Its own central reads it at rest, and releases it.
    rests(&d, &casa, "a1b2c3d4-0000-4000-8000-00000000000a");
    c.wait_text(
        &casa,
        &format!("Conversa {conversation}, mensagem {message}: chame argos_talk_review"),
    );
    c.wait_text(&casa, "eco:> Qual a porta do serviço inventado?");
    let (said, error) = tool(
        &d,
        &mut c,
        &casa,
        "argos_talk_review",
        serde_json::json!({"mensagem": message, "acao": "liberar"}),
    );
    assert!(!error && said.contains("saiu"), "{said}");

    // The other profile's central gets the entry door, and passes it to a session of hers.
    rests(&d, &obra, "a1b2c3d4-0000-4000-8000-00000000000b");
    c.wait_text(
        &obra,
        &format!("Decida com argos_talk_decide na conversa {conversation}"),
    );
    let atende = session(
        &mut c,
        "atende",
        &d.paths.user_home.join("oficina").display().to_string(),
    );
    let number = view(&TestClient::current(&d.socket()), &atende).number;
    let (said, error) = tool(
        &d,
        &mut c,
        &obra,
        "argos_talk_decide",
        // By the number the rail shows, as the tool's description offers.
        serde_json::json!({"conversa": conversation, "acao": "passar", "sessao": number.to_string()}),
    );
    assert!(!error, "{said}");
    rests(&d, &atende, "a1b2c3d4-0000-4000-8000-00000000000c");
    c.wait_text(
        &atende,
        &format!("Responda com argos_talk_reply na conversa {conversation}"),
    );
    assert!(
        comes_true_within(TIMEOUT, || book(&d).deliveries.is_empty()),
        "every delivery typed once"
    );
    // The writer sees it delivered.
    let (mine, error) = tool(&d, &mut c, &pede, "argos_talks", serde_json::json!({}));
    assert!(!error && mine.contains("[entregue]"), "{mine}");
}

#[test]
fn a_talk_for_a_sleeping_row_wakes_it_past_the_awake_cap() {
    // His decision of 03/12 (pending 56d3f725): a single row something calls goes past the 20
    // awake. A talk passed to a sleeping row is such a call (`Route::Wake`, `queue_calls`), so
    // with the cap at 0 the row still opens, and the text reaches it.
    let d = TestDaemon::start(Opts {
        central: true,
        table: None,
        sleep_after_secs: Some(1),
        waves_awake_max: Some(0),
        ..Opts::default()
    });
    let (mut c, casa, obra) = centrals_of(&d, true);
    let oficina = d.paths.user_home.join("oficina").display().to_string();
    let atende = session(&mut c, "atende", &oficina);
    rests(&d, &atende, "a1b2c3d4-0000-4000-8000-00000000000c");
    assert!(comes_true_within(TIMEOUT, || {
        let v = view(&TestClient::current(&d.socket()), &atende).clone();
        v.asleep && !v.open
    }));
    let pede = session(&mut c, "pede", &d.paths.workspace.display().to_string());
    let (said, error) = tool(
        &d,
        &mut c,
        &pede,
        "argos_talk_open",
        serde_json::json!({"para": "obra", "tipo": "pergunta", "assunto": "Porta do serviço",
            "texto": "Qual a porta do serviço inventado?"}),
    );
    assert!(!error, "{said}");
    let b = book(&d);
    let (conversation, message) = (b.conversations[0].id.clone(), b.messages[0].id.clone());
    rests(&d, &casa, "a1b2c3d4-0000-4000-8000-00000000000a");
    c.wait_text(
        &casa,
        &format!("Conversa {conversation}, mensagem {message}: chame argos_talk_review"),
    );
    let (said, error) = tool(
        &d,
        &mut c,
        &casa,
        "argos_talk_review",
        serde_json::json!({"mensagem": message, "acao": "liberar"}),
    );
    assert!(!error && said.contains("saiu"), "{said}");
    rests(&d, &obra, "a1b2c3d4-0000-4000-8000-00000000000b");
    c.wait_text(
        &obra,
        &format!("Decida com argos_talk_decide na conversa {conversation}"),
    );
    let (said, error) = tool(
        &d,
        &mut c,
        &obra,
        "argos_talk_decide",
        serde_json::json!({"conversa": conversation, "acao": "passar", "sessao": "atende"}),
    );
    assert!(!error, "{said}");
    assert!(
        comes_true_within(Duration::from_secs(10), || {
            view(&TestClient::current(&d.socket()), &atende).open
        }),
        "the talk wakes its row past the awake cap"
    );
}

#[test]
fn only_a_session_from_inside_itself_talks() {
    let (d, mut c, _casa, _obra) = two_profiles(true);
    let pede = session(&mut c, "pede", &d.paths.workspace.display().to_string());
    let reply = c.request(Request::Talk {
        by: pede,
        call: TalkCall::Mine {},
    });
    assert_eq!(reply_error(&reply).as_deref(), Some(NOT_INSIDE));
    assert!(!d.paths.home.join("talks.json").exists());
}

#[test]
fn a_client_session_talks_to_nobody_and_its_text_is_never_kept() {
    let (d, mut c, _casa, _obra) = two_profiles(true);
    let folder = d.paths.workspace.join("negocios/clientes/acme");
    fs::create_dir_all(&folder).unwrap();
    let pede = session(&mut c, "pede", &folder.display().to_string());
    let (said, error) = tool(
        &d,
        &mut c,
        &pede,
        "argos_talk_open",
        serde_json::json!({"para": "obra", "tipo": "ideia", "assunto": "Ideia",
            "texto": "texto-que-nao-sai"}),
    );
    assert!(error && said.contains(CLIENT), "{said}");
    let text = fs::read_to_string(d.paths.home.join("talks.json")).unwrap();
    assert!(text.contains("\"rule\":\"client\""), "{text}");
    assert!(!text.contains("texto-que-nao-sai"), "{text}");
}

#[test]
fn with_no_fala_com_in_the_perfis_policy_a_profile_opens_nothing() {
    let (d, mut c, _casa, _obra) = two_profiles(false);
    let pede = session(&mut c, "pede", &d.paths.workspace.display().to_string());
    let (said, error) = tool(
        &d,
        &mut c,
        &pede,
        "argos_talk_open",
        serde_json::json!({"para": "obra", "tipo": "ideia", "assunto": "Ideia", "texto": "x"}),
    );
    assert!(error && said.contains(DIRECTION), "{said}");
    assert!(book(&d).conversations.is_empty());
}

/// `obra` lives in a client's folder, so its central's row is a client's.
fn client_profile() -> (TestDaemon, TestClient, String, String) {
    two_profiles_at(true, |d| d.paths.workspace.join("negocios/clientes/acme"))
}

fn open_from(
    d: &TestDaemon,
    c: &mut TestClient,
    key: &str,
    to: &str,
    text: &str,
) -> (String, bool) {
    tool(
        d,
        c,
        key,
        "argos_talk_open",
        serde_json::json!({"para": to, "tipo": "aviso", "assunto": "Aviso", "texto": text}),
    )
}

#[test]
fn a_client_folders_central_speaks_only_with_its_profiles_own_list() {
    let (d, mut c, casa, obra) = client_profile();
    let own = d.paths.home.join("privado/obra.txt");
    let missing = own_private_missing(&own.display().to_string());
    // No list of its own: nothing leaves, and it reads where the list goes.
    let (said, error) = open_from(&d, &mut c, &obra, "casa", "Ciente.");
    assert!(error && said.contains(&missing), "{said}");
    // The list of every profile never stands in for its own.
    fs::write(d.paths.home.join("privado.txt"), "termo-de-todos\n").unwrap();
    let (said, error) = open_from(&d, &mut c, &obra, "casa", "Ciente.");
    assert!(error && said.contains(&missing), "{said}");
    // An empty one neither.
    fs::create_dir_all(own.parent().unwrap()).unwrap();
    fs::write(&own, "# só comentário\n\n").unwrap();
    let (said, error) = open_from(&d, &mut c, &obra, "casa", "Ciente.");
    assert!(error && said.contains(&missing), "{said}");
    // Nor one whose comment starts with a byte-order mark, as some editors write the file.
    fs::write(&own, "\u{feff}# só comentário\n").unwrap();
    let (said, error) = open_from(&d, &mut c, &obra, "casa", "Ciente.");
    assert!(error && said.contains(&missing), "{said}");
    // With terms, it speaks, and a term of either list is refused.
    fs::write(&own, "termo-da-obra\n").unwrap();
    let (said, error) = open_from(&d, &mut c, &obra, "casa", "leva termo-da-obra");
    assert!(error && said.contains(PRIVATE), "{said}");
    let (said, error) = open_from(&d, &mut c, &obra, "casa", "leva termo-de-todos");
    assert!(error && said.contains(PRIVATE), "{said}");
    let (said, error) = open_from(&d, &mut c, &obra, "casa", "Ciente, nada aberto aqui.");
    assert!(!error && said.contains("saiu"), "{said}");
    // The writer's profile's list is the one checked: casa's text may carry obra's term.
    let (said, error) = open_from(&d, &mut c, &casa, "obra", "sobre termo-da-obra");
    assert!(!error, "{said}");
    let text = fs::read_to_string(d.paths.home.join("talks.json")).unwrap();
    assert!(text.contains("\"rule\":\"private_list\""), "{text}");
}

#[test]
fn a_session_in_the_client_profiles_folder_stays_refused_with_its_list() {
    let (d, mut c, _casa, _obra) = client_profile();
    let own = d.paths.home.join("privado/obra.txt");
    fs::create_dir_all(own.parent().unwrap()).unwrap();
    fs::write(&own, "termo-da-obra\n").unwrap();
    let folder = d.paths.workspace.join("negocios/clientes/acme/repo");
    fs::create_dir_all(&folder).unwrap();
    let pede = session(&mut c, "pede", &folder.display().to_string());
    let (said, error) = open_from(&d, &mut c, &pede, "casa", "Oi.");
    assert!(error && said.contains(CLIENT), "{said}");
    assert!(book(&d).conversations.is_empty());
}

#[test]
fn a_profiles_own_list_that_does_not_read_sends_nothing() {
    let (d, mut c, casa, _obra) = two_profiles(true);
    use std::os::unix::fs::PermissionsExt;
    let own = d.paths.home.join("privado/casa.txt");
    fs::create_dir_all(own.parent().unwrap()).unwrap();
    fs::write(&own, "termo-inventado\n").unwrap();
    fs::set_permissions(&own, fs::Permissions::from_mode(0o000)).unwrap();
    let (said, error) = open_from(&d, &mut c, &casa, "obra", "x");
    let unreadable = own_private_unreadable(&own.display().to_string());
    assert!(error && said.contains(&unreadable), "{said}");
    assert!(book(&d).conversations.is_empty());
}

#[test]
fn a_private_list_that_does_not_read_sends_nothing() {
    let (d, mut c, _casa, _obra) = two_profiles(true);
    use std::os::unix::fs::PermissionsExt;
    let file = d.paths.home.join("privado.txt");
    fs::write(&file, "termo-inventado\n").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    let pede = session(&mut c, "pede", &d.paths.workspace.display().to_string());
    let (said, error) = tool(
        &d,
        &mut c,
        &pede,
        "argos_talk_open",
        serde_json::json!({"para": "obra", "tipo": "ideia", "assunto": "Ideia", "texto": "x"}),
    );
    assert!(error && said.contains(PRIVATE_UNREADABLE), "{said}");
    assert!(book(&d).conversations.is_empty());
    // Reading its own talks sends nothing: it still answers.
    let (mine, error) = tool(&d, &mut c, &pede, "argos_talks", serde_json::json!({}));
    assert!(!error, "{mine}");
}

#[test]
fn after_a_book_that_did_not_read_no_old_id_comes_back() {
    let (mut d, _c, _casa, _obra) = two_profiles(true);
    d.restart_with(|home| fs::write(home.join("talks.json"), "{").unwrap());
    let mut c = d.client();
    assert!(fs::read_dir(&d.paths.home).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("talks.json.bad-")
    }));
    let pede = session(&mut c, "pede", &d.paths.workspace.display().to_string());
    let (said, error) = tool(
        &d,
        &mut c,
        &pede,
        "argos_talk_open",
        serde_json::json!({"para": "obra", "tipo": "ideia", "assunto": "Ideia", "texto": "x"}),
    );
    assert!(!error, "{said}");
    let id = book(&d).conversations[0].id.clone();
    let n: u64 = id[1..].parse().unwrap();
    assert!(n > 1_700_000_000, "{id}");
}

/// What `argos_talks` says to `key`, read again until `wanted` holds or the time is up.
fn talks_until(
    d: &TestDaemon,
    c: &mut TestClient,
    key: &str,
    wanted: impl Fn(&str) -> bool,
) -> String {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let (mine, error) = tool(d, c, key, "argos_talks", serde_json::json!({}));
        assert!(!error, "{mine}");
        if wanted(&mine) || Instant::now() > deadline {
            return mine;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn a_central_with_a_command_behind_her_takes_the_talk_and_the_writer_reads_why_it_waited() {
    let (d, mut c, casa, obra) = two_profiles(true);
    let rail = TestClient::current(&d.socket());
    let pid = view(&rail, &obra).pid.unwrap();
    let id = "a1b2c3d4-0000-4000-8000-0000000000b1";
    // The other central at work: the message waits, and its writer reads why.
    write_janus(&d.paths.janus_dir, id, "working", None, pid);
    let (said, error) = tool(
        &d,
        &mut c,
        &casa,
        "argos_talk_open",
        serde_json::json!({"para": "obra", "tipo": "pergunta", "assunto": "Hora de um ajuste",
            "texto": "Que hora serve para um ajuste inventado?"}),
    );
    assert!(!error, "{said}");
    let conversation = book(&d).conversations[0].id.clone();
    let mine = talks_until(&d, &mut c, &casa, |m| {
        m.contains("[esperando: a central de Obra está trabalhando desde ")
    });
    assert!(
        mine.contains("· com Obra · esperando: a central de Obra está trabalhando desde "),
        "{mine}"
    );
    // A second message says it at once.
    let (said, error) = tool(
        &d,
        &mut c,
        &casa,
        "argos_talk_reply",
        serde_json::json!({"conversa": conversation, "texto": "E amanhã cedo, serve?"}),
    );
    assert!(
        !error && said.contains("Por agora ela espera: a central de Obra está trabalhando desde "),
        "{said}"
    );
    // Her turn ends with a command of his left running behind her: she takes both, one a turn.
    write_janus_with(
        &d.paths.janus_dir,
        id,
        "waiting",
        Some("finished"),
        pid,
        serde_json::json!({"agents": 0, "tasks": 1}),
        "2026-10-28T21:05:00Z",
    );
    c.wait_text(
        &obra,
        &format!("Decida com argos_talk_decide na conversa {conversation}"),
    );
    c.wait_text(&obra, "eco:> Que hora serve para um ajuste inventado?");
    let mine = talks_until(&d, &mut c, &casa, |m| {
        m.contains("[entregue]") && m.contains("recebeu um texto do Argos às ")
    });
    assert!(
        mine.contains("- você [entregue]: Que hora serve")
            && mine.contains("- você [esperando: a central de Obra recebeu um texto do Argos às "),
        "{mine}"
    );
    // The next turn of hers, the command still behind her: the second one.
    write_janus_with(
        &d.paths.janus_dir,
        id,
        "waiting",
        Some("finished"),
        pid,
        serde_json::json!({"agents": 0, "tasks": 1}),
        "2099-01-01T00:00:00Z",
    );
    c.wait_text(&obra, "eco:> E amanhã cedo, serve?");
    assert!(
        comes_true_within(TIMEOUT, || book(&d).deliveries.is_empty()),
        "every delivery typed once"
    );
}
