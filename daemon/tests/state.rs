//! What the background process learns and does after a session is born: its state from Janus,
//! its name from the title, and the actions on it (rename, end, resume, dismiss).

mod support;

use std::fs;
use std::time::{Duration, Instant};

use argos_core::janus::Activity;
use argos_core::proto::{Message, Request, SessionView};
use argos_core::reading::Reading;
use argos_core::registry::{Registry, RegistryError};
use support::{
    Opts, TestClient, TestDaemon, background_worker, claude_home, cli, left_behind, reply_error,
    reply_key, resume_everything, resume_profile_everything, sent_to_background, stop_calls, view,
    write_janus, write_janus_with, write_record, write_roster,
};

const ID: &str = "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17";
const ID2: &str = "0b5c1a1e-2f3d-4e5f-8a9b-0c1d2e3f4a5b";

fn registry_on_disk(d: &TestDaemon) -> Registry {
    Registry::from_json(&fs::read_to_string(d.paths.home.join("sessions.json")).unwrap()).unwrap()
}

/// The perfis table of this home, with `estudio` as a root; returns that folder.
fn write_table(d: &TestDaemon) -> std::path::PathBuf {
    let estudio = d.paths.user_home.join("estudio");
    fs::create_dir_all(&estudio).unwrap();
    let dir = d.paths.user_home.join(".config/perfis");
    fs::create_dir_all(&dir).unwrap();
    let table = format!("estudio\t{}\npadrao\tworkspace\n", estudio.display());
    fs::write(dir.join("raizes.tsv"), table).unwrap();
    estudio
}

fn order_on_disk(d: &TestDaemon) -> Vec<String> {
    registry_on_disk(d)
        .records
        .into_iter()
        .map(|r| r.key)
        .collect()
}

/// Waits until the session `key` shows `activity`.
fn wait_activity(c: &mut TestClient, key: &str, activity: Activity) {
    c.next_sessions(|s| {
        s.iter()
            .any(|v| v.key == key && v.activity == Some(activity))
    });
}

/// A session linked to `id` and at rest (Janus: waiting, finished).
fn idle_session(d: &TestDaemon, c: &mut TestClient, name: &str, id: &str) -> (String, u32) {
    let (key, pid) = c.start_session(name, &d.work_str());
    write_janus(&d.paths.janus_dir, id, "waiting", Some("finished"), pid);
    wait_activity(c, &key, Activity::Idle);
    (key, pid)
}

/// Ends the fake by typing `/exit` and waits for the rail to show it closed, in a list read
/// after the `/exit`: one the client kept from before (a row closed, resumed and closed again)
/// says nothing of this close.
fn exit_and_wait(d: &TestDaemon, c: &mut TestClient, key: &str) {
    c.input(key, "/exit\r");
    let deadline = Instant::now() + Duration::from_secs(10);
    while view(&rail_now(d), key).open {
        assert!(Instant::now() < deadline, "{key} did not close");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The rail as argosd sends it to a new connection now, which is closed after.
fn rail_now(d: &TestDaemon) -> Vec<SessionView> {
    let mut c = TestClient::connect(&d.socket());
    let rail = c.next_sessions(|_| true);
    c.close();
    rail
}

/// The rail read on a new connection until `pred` holds, for up to 10 s. A list the client kept
/// from before a request (the second row closed while the first was still open) holds `pred`
/// and says nothing of what that request did.
fn rail_when(d: &TestDaemon, pred: impl Fn(&[SessionView]) -> bool) -> Vec<SessionView> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let rail = rail_now(d);
        if pred(&rail) {
            return rail;
        }
        assert!(
            Instant::now() < deadline,
            "the rail never held it: {rail:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_session_says_its_profile_and_the_rail_lists_them() {
    let d = TestDaemon::start(Opts::default());
    let estudio = write_table(&d);
    let mut c = d.client();
    let (here, _) = c.start_session("pessoal", &d.work_str());
    let (there, _) = c.start_session("da-estudio", estudio.to_str().unwrap());
    let line = d.client().next_matching(
        |m| matches!(m, Message::Sessions { .. }),
        Duration::from_secs(5),
    );
    let Message::Sessions {
        sessions, profiles, ..
    } = line
    else {
        unreachable!()
    };
    assert_eq!(view(&sessions, &here).profile, "workspace");
    assert_eq!(view(&sessions, &there).profile, "estudio");
    let ids: Vec<_> = profiles.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["workspace", "estudio"]);
    assert_eq!(profiles[1].root.as_deref(), estudio.to_str());
}

#[test]
fn the_profiles_carry_their_labels() {
    let d = TestDaemon::start(Opts::default());
    let estudio = write_table(&d);
    fs::write(
        d.paths.user_home.join(".config/perfis/politica.json"),
        r#"{"dados":{},"perfis":{"estudio":{"rotulo":"Estudio"}}}"#,
    )
    .unwrap();
    let mut c = d.client();
    let (there, _) = c.start_session("da-estudio", estudio.to_str().unwrap());
    let Message::Sessions {
        sessions, profiles, ..
    } = d.client().next_matching(
        |m| matches!(m, Message::Sessions { .. }),
        Duration::from_secs(5),
    )
    else {
        unreachable!()
    };
    assert_eq!(profiles[0].label, None);
    assert_eq!(profiles[1].label.as_deref(), Some("Estudio"));
    // The Estudio goes whole to the Leitura (spec perfis §8).
    assert_eq!(view(&sessions, &there).reading, Reading::Duckos);
}

#[test]
fn a_prepared_profile_comes_after_the_table_with_no_folder() {
    // perfis prepares a profile without moving any folder into it (`preparados` in the policy): the
    // window lists it after the table's, with no root, and nothing goes to it. An id the table has
    // stays a profile like the others. Mutation: the policy's `preparados` ignored -> two profiles.
    let d = TestDaemon::start(Opts::default());
    let estudio = write_table(&d);
    fs::write(
        d.paths.user_home.join(".config/perfis/politica.json"),
        r#"{"perfis":{"estudio":{"rotulo":"Estudio"}},
            "preparados":{"oficina":{"rotulo":"Oficina"},"estudio":{"rotulo":"Estudio"}}}"#,
    )
    .unwrap();
    let mut c = d.client();
    let (there, _) = c.start_session("da-estudio", estudio.to_str().unwrap());
    let Message::Sessions {
        sessions, profiles, ..
    } = d.client().next_matching(
        |m| matches!(m, Message::Sessions { .. }),
        Duration::from_secs(5),
    )
    else {
        unreachable!()
    };
    let seen: Vec<_> = profiles
        .iter()
        .map(|p| (p.id.as_str(), p.prepared, p.root.is_some()))
        .collect();
    assert_eq!(
        seen,
        [
            ("workspace", false, false),
            ("estudio", false, true),
            ("oficina", true, false)
        ]
    );
    assert_eq!(profiles[2].label.as_deref(), Some("Oficina"));
    assert_eq!(view(&sessions, &there).profile, "estudio");
}

#[test]
fn with_no_table_no_profile_and_every_reading_unknown() {
    let d = TestDaemon::start(Opts::default());
    let estudio = d.paths.user_home.join("estudio");
    fs::create_dir_all(&estudio).unwrap();
    let mut c = d.client();
    let (key, _) = c.start_session("da-estudio", estudio.to_str().unwrap());
    let Message::Sessions {
        sessions, profiles, ..
    } = d.client().next_matching(
        |m| matches!(m, Message::Sessions { .. }),
        Duration::from_secs(5),
    )
    else {
        unreachable!()
    };
    // One rail, as with no table the shell opens everything in the default.
    assert_eq!(view(&sessions, &key).profile, "workspace");
    assert_eq!(view(&sessions, &key).reading, Reading::Unknown);
    assert!(profiles.is_empty(), "{profiles:?}");
}

#[test]
fn a_table_removed_while_running_turns_the_readings_unknown() {
    let d = TestDaemon::start(Opts::default());
    write_table(&d);
    let mut c = d.client();
    let (first, _) = c.start_session("antes", &d.work_str());
    assert_eq!(
        view(&TestClient::current(&d.socket()), &first).reading,
        Reading::Duckos
    );
    fs::remove_file(d.paths.user_home.join(".config/perfis/raizes.tsv")).unwrap();
    c.start_session("depois", &d.work_str());
    let sessions = TestClient::current(&d.socket());
    assert_eq!(view(&sessions, &first).reading, Reading::Unknown);
    assert!(view(&sessions, &first).open);
}

#[test]
fn resume_profile_resumes_only_that_profile() {
    let d = TestDaemon::start(Opts::default());
    let estudio = write_table(&d);
    let mut c = d.client();
    let (there, pid) = c.start_session("da-estudio", estudio.to_str().unwrap());
    write_janus(&d.paths.janus_dir, ID2, "waiting", Some("finished"), pid);
    wait_activity(&mut c, &there, Activity::Idle);
    let (here, _) = idle_session(&d, &mut c, "pessoal", ID);
    for key in [&here, &there] {
        exit_and_wait(&d, &mut c, key);
    }
    let reply = resume_profile_everything(&mut c, "estudio");
    assert_eq!(reply_error(&reply), None);
    c.wait_text(&there, &format!("args:--resume {ID2} -n da-estudio"));
    let sessions = rail_when(&d, |s| s.iter().any(|v| v.key == there && v.open));
    let v = view(&sessions, &here);
    assert_eq!((v.open, v.arriving, v.queued), (false, false, false));
}

#[test]
fn reorder_moves_a_session_and_the_rail_says_so() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (first, _) = c.start_session("primeira", &d.work_str());
    let (second, _) = c.start_session("segunda", &d.work_str());
    let m = c.request(Request::Reorder {
        key: second.clone(),
        before: Some(first.clone()),
    });
    assert_eq!(reply_error(&m), None);
    c.next_sessions(|s| s.first().is_some_and(|v| v.key == second));
    assert_eq!(order_on_disk(&d), [second, first]);
}

#[test]
fn reorder_before_a_session_gone_is_refused() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (first, _) = c.start_session("primeira", &d.work_str());
    let (second, _) = c.start_session("segunda", &d.work_str());
    let m = c.request(Request::Reorder {
        key: second.clone(),
        before: Some("gone".into()),
    });
    assert_eq!(
        reply_error(&m).as_deref(),
        Some(RegistryError::Unknown.message())
    );
    assert_eq!(order_on_disk(&d), [first, second]);
}

#[test]
fn janus_file_links_and_sets_activity() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("question"), pid);
    let sessions = c.next_sessions_within(Duration::from_secs(2), |s| {
        s.iter()
            .any(|v| v.key == key && v.activity == Some(Activity::Waiting))
    });
    let v = view(&sessions, &key);
    assert_eq!(v.reason.as_deref(), Some("question"));
    assert_eq!(v.claude_session_id.as_deref(), Some(ID));
    assert_eq!(
        registry_on_disk(&d)
            .get(&key)
            .unwrap()
            .claude_session_id
            .as_deref(),
        Some(ID)
    );
}

/// A fixture of the Claude Code `record_claude.rs` recorded.
fn recorded(name: &str) -> String {
    format!(
        "{}/../tests/fixtures/claude/{name}",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// Defect of 16/11: no hook fires between a granted permission and the end of the command, so the
/// record says "permission" for as long as the command runs. The line waits while Claude Code
/// shows the question, and works once its input box is back with the spinner over it.
#[test]
fn a_granted_permission_works_once_the_input_box_is_back() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    c.attach(&key, 110, 30);
    c.input(&key, "quiet\r");
    c.input(
        &key,
        &format!("draw {}\r", recorded("permission-asked.live.bin")),
    );
    c.wait_text(&key, "proceed");
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("permission"), pid);
    wait_activity(&mut c, &key, Activity::Waiting);
    // A few looks later the question is still on the screen, and the line still waits.
    std::thread::sleep(Duration::from_millis(500));
    let v = view(&TestClient::current(&d.socket()), &key).clone();
    assert_eq!(
        (v.activity, v.reason.as_deref()),
        (Some(Activity::Waiting), Some("permission"))
    );
    c.input(
        &key,
        &format!("draw {}\r", recorded("permission-granted.live.bin")),
    );
    c.wait_text(&key, "interrupt");
    wait_activity(&mut c, &key, Activity::Working);
}

#[test]
fn janus_file_of_a_foreign_process_is_ignored() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = c.start_session("teste-um", &d.work_str());
    let born = view(&TestClient::current(&d.socket()), &key)
        .claude_session_id
        .clone();
    // This test's own process: alive, and no session's descendant (a session in iTerm, say).
    write_janus(
        &d.paths.janus_dir,
        ID,
        "waiting",
        Some("question"),
        std::process::id(),
    );
    std::thread::sleep(Duration::from_millis(600));
    let sessions = TestClient::current(&d.socket());
    let v = view(&sessions, &key);
    assert_eq!(
        (
            v.activity,
            v.reason.as_deref(),
            v.claude_session_id.as_deref()
        ),
        (Some(Activity::Starting), None, born.as_deref())
    );
    assert_ne!(born.as_deref(), Some(ID));
    assert_eq!(
        registry_on_disk(&d).get(&key).unwrap().claude_session_id,
        born
    );
}

#[test]
fn janus_file_of_a_dead_process_is_ignored() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = c.start_session("teste-um", &d.work_str());
    let born = view(&TestClient::current(&d.socket()), &key)
        .claude_session_id
        .clone();
    // A pid that is surely gone: a child that already exited and was reaped.
    let mut gone = std::process::Command::new("/usr/bin/true").spawn().unwrap();
    let dead = gone.id();
    gone.wait().unwrap();
    write_janus(&d.paths.janus_dir, ID, "working", None, dead);
    std::thread::sleep(Duration::from_millis(600));
    let v = view(&TestClient::current(&d.socket()), &key).clone();
    assert_eq!(
        (v.activity, v.claude_session_id.clone()),
        (Some(Activity::Starting), born.clone())
    );
    assert_ne!(born.as_deref(), Some(ID));
}

/// A session at rest with a command left running behind it.
fn background_session(d: &TestDaemon, c: &mut TestClient, name: &str) -> (String, u32) {
    let (key, pid) = idle_session(d, c, name, ID);
    write_janus_with(
        &d.paths.janus_dir,
        ID,
        "waiting",
        Some("finished"),
        pid,
        serde_json::json!({"agents": 0, "tasks": 1}),
        "2026-10-28T21:00:01Z",
    );
    wait_activity(c, &key, Activity::Background);
    (key, pid)
}

#[test]
fn janus_finished_with_a_command_behind_is_in_the_background() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    background_session(&d, &mut c, "teste-um");
}

#[test]
fn janus_finished_with_background_is_working() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = idle_session(&d, &mut c, "teste-um", ID);
    // The turn finished but left an agent running: it delegated, and goes on by itself.
    write_janus_with(
        &d.paths.janus_dir,
        ID,
        "waiting",
        Some("finished"),
        pid,
        serde_json::json!({"agents": 1}),
        "2026-10-28T21:00:01Z",
    );
    wait_activity(&mut c, &key, Activity::Working);
}

#[test]
fn janus_newest_file_of_a_session_wins() {
    // After a /clear the same process writes a new session id; the newest file is the one.
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus_with(
        &d.paths.janus_dir,
        ID,
        "waiting",
        Some("finished"),
        pid,
        serde_json::Value::Null,
        "2026-10-28T21:00:00Z",
    );
    write_janus_with(
        &d.paths.janus_dir,
        ID2,
        "working",
        None,
        pid,
        serde_json::Value::Null,
        "2026-10-28T21:05:00Z",
    );
    let sessions = c.next_sessions(|s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(ID2))
    });
    assert_eq!(view(&sessions, &key).activity, Some(Activity::Working));
}

#[test]
fn title_rename_inside_session_updates_name() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = c.start_session("teste-um", &d.work_str());
    c.input(&key, "titulo\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == key && v.name == "novo-nome"));
    assert_eq!(registry_on_disk(&d).get(&key).unwrap().name, "novo-nome");
}

#[test]
fn title_with_a_taken_name_keeps_the_registry_name() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (other, _) = c.start_session("novo-nome", &d.work_str());
    let (key, _) = c.start_session("teste-um", &d.work_str());
    c.input(&key, "titulo\r");
    c.input(&key, "depois\r");
    c.wait_text(&key, "eco:depois");
    std::thread::sleep(Duration::from_millis(400));
    let sessions = TestClient::current(&d.socket());
    assert_eq!(view(&sessions, &key).name, "teste-um");
    assert_eq!(view(&sessions, &other).name, "novo-nome");
}

#[test]
fn with_janus_a_session_with_no_record_yet_is_opening() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = c.start_session("teste-um", &d.work_str());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        view(&TestClient::current(&d.socket()), &key).activity,
        Some(Activity::Starting)
    );
}

#[test]
fn with_an_empty_janus_folder_a_session_opens_only_for_a_while_then_has_no_state() {
    // Mutation: the folder alone says Janus -> "abrindo" for good and the rename refused for good
    // on a Mac whose island made the folder and whose hooks write no record there.
    let d = TestDaemon::start(Opts {
        opening_secs: Some(1),
        ..Opts::default()
    });
    let mut c = d.client();
    let (key, _) = c.start_session("teste-um", &d.work_str());
    c.next_sessions(|s| {
        s.iter()
            .any(|v| v.key == key && v.activity == Some(Activity::Unknown))
    });
    let reply = c.request(Request::Rename {
        key: key.clone(),
        name: "outro".into(),
    });
    assert_eq!(reply_error(&reply), None);
    c.next_sessions(|s| s.iter().any(|v| v.key == key && v.name == "outro"));
    let screen = String::from_utf8_lossy(&c.attach(&key, 0, 0)).into_owned();
    assert!(
        !screen.contains("/rename"),
        "typed into the session: {screen}"
    );
}

#[test]
fn a_record_of_its_own_after_the_window_wins_and_holds() {
    // Mutation: the poll's turn to "sem estado" takes sessions that have a record too -> once the
    // window is over, every look writes "sem estado" over the record's state, and on a healthy
    // Mac every session reads "sem estado" from its third minute on (review of 658284b).
    let d = TestDaemon::start(Opts {
        opening_secs: Some(1),
        ..Opts::default()
    });
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    wait_activity(&mut c, &key, Activity::Unknown);
    write_janus(&d.paths.janus_dir, ID, "working", None, pid);
    wait_activity(&mut c, &key, Activity::Working);
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        view(&TestClient::current(&d.socket()), &key).activity,
        Some(Activity::Working)
    );
}

#[test]
fn a_record_of_another_conversation_does_not_keep_a_session_opening() {
    // Mutation: any record in the folder says Janus for every session -> one stale or foreign
    // record keeps every session with none of its own "abrindo" for good.
    let d = TestDaemon::start(Opts {
        opening_secs: Some(1),
        ..Opts::default()
    });
    write_janus(
        &d.paths.janus_dir,
        "other-conversation",
        "working",
        None,
        std::process::id(),
    );
    let mut c = d.client();
    let (key, _) = c.start_session("teste-um", &d.work_str());
    c.next_sessions(|s| {
        s.iter()
            .any(|v| v.key == key && v.activity == Some(Activity::Unknown))
    });
}

#[test]
fn with_no_janus_a_session_has_no_state_and_a_rename_types_nothing() {
    // Mutation: Starting with no Janus -> "abrindo" for good and the rename refused; typed ->
    // an Enter into a screen nobody can read, which may answer a permission.
    let d = TestDaemon::start(Opts {
        no_janus: true,
        ..Opts::default()
    });
    let mut c = d.client();
    let (key, _) = c.start_session("teste-um", &d.work_str());
    // Born after the first look at the folder, it may never change: read it, not the next message.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        view(&TestClient::current(&d.socket()), &key).activity,
        Some(Activity::Unknown)
    );
    let reply = c.request(Request::Rename {
        key: key.clone(),
        name: "outro".into(),
    });
    assert_eq!(reply_error(&reply), None);
    c.next_sessions(|s| s.iter().any(|v| v.key == key && v.name == "outro"));
    assert_eq!(registry_on_disk(&d).get(&key).unwrap().name, "outro");
    std::thread::sleep(Duration::from_millis(400));
    let screen = String::from_utf8_lossy(&c.attach(&key, 0, 0)).into_owned();
    assert!(
        !screen.contains("/rename"),
        "typed into the session: {screen}"
    );
}

#[test]
fn rename_when_idle_sends_slash_rename() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = idle_session(&d, &mut c, "teste-um", ID);
    let reply = c.request(Request::Rename {
        key: key.clone(),
        name: "outro".into(),
    });
    assert_eq!(reply_error(&reply), None);
    c.wait_text(&key, "eco:/rename outro");
    c.next_sessions(|s| s.iter().any(|v| v.key == key && v.name == "outro"));
    assert_eq!(registry_on_disk(&d).get(&key).unwrap().name, "outro");
    // The title still says the old name (the fake never rewrites it): that is no rename.
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(view(&TestClient::current(&d.socket()), &key).name, "outro");
}

#[test]
fn rename_in_the_background_types_it() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = background_session(&d, &mut c, "teste-um");
    let reply = c.request(Request::Rename {
        key: key.clone(),
        name: "outro".into(),
    });
    assert_eq!(reply_error(&reply), None);
    c.wait_text(&key, "eco:/rename outro");
}

#[test]
fn rename_with_text_in_the_box_is_refused() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = idle_session(&d, &mut c, "teste-um", ID);
    // He started a prompt and has not sent it.
    c.input(&key, "rascunho");
    let reply = c.request(Request::Rename {
        key: key.clone(),
        name: "outro".into(),
    });
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some("A sessão pode ter texto digitado; envie ou apague antes de renomear.")
    );
    assert_eq!(registry_on_disk(&d).get(&key).unwrap().name, "teste-um");
    // His draft is as he left it: nothing was added to it.
    c.input(&key, "\r");
    c.wait_text(&key, "eco:rascunho\r\n");
    // Sent, the box is empty again, and the rename goes.
    let reply = c.request(Request::Rename {
        key: key.clone(),
        name: "outro".into(),
    });
    assert_eq!(reply_error(&reply), None);
    c.wait_text(&key, "eco:/rename outro\r\n");
}

#[test]
fn rename_while_working_types_it() {
    // Claude Code runs `/rename` at once mid-turn (he showed it, 30/10): only the empty box matters then
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus(&d.paths.janus_dir, ID, "working", None, pid);
    wait_activity(&mut c, &key, Activity::Working);
    let reply = c.request(Request::Rename {
        key: key.clone(),
        name: "outro".into(),
    });
    assert_eq!(reply_error(&reply), None);
    c.wait_text(&key, "eco:/rename outro\r\n");
    assert_eq!(registry_on_disk(&d).get(&key).unwrap().name, "outro");
}

#[test]
fn rename_while_a_question_waits_is_refused() {
    // what argos types would answer the question, not rename
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("question"), pid);
    wait_activity(&mut c, &key, Activity::Waiting);
    let reply = c.request(Request::Rename {
        key: key.clone(),
        name: "outro".into(),
    });
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some("A sessão espera uma resposta sua; responda antes de renomear.")
    );
    assert_eq!(registry_on_disk(&d).get(&key).unwrap().name, "teste-um");
}

#[test]
fn rename_follows_the_name_rules() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    c.start_session("dois", &d.work_str());
    let (key, _) = idle_session(&d, &mut c, "teste-um", ID);
    for (name, phrase) in [
        (
            "Outro",
            "O nome usa só letras minúsculas, números e hífen, até 40 caracteres.",
        ),
        ("central", "Esse nome é da central."),
        ("dois", "Já existe uma sessão com esse nome."),
    ] {
        let reply = c.request(Request::Rename {
            key: key.clone(),
            name: name.into(),
        });
        assert_eq!(reply_error(&reply).as_deref(), Some(phrase), "{name}");
    }
    // Nothing was typed into the session.
    c.input(&key, "depois\r");
    c.wait_text(&key, "eco:depois");
    assert_eq!(registry_on_disk(&d).get(&key).unwrap().name, "teste-um");
}

#[test]
fn rename_of_a_closed_session_goes_with_its_resume() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = idle_session(&d, &mut c, "teste-um", ID);
    exit_and_wait(&d, &mut c, &key);
    let reply = c.request(Request::Rename {
        key: key.clone(),
        name: "outro".into(),
    });
    assert_eq!(reply_error(&reply), None);
    assert_eq!(registry_on_disk(&d).get(&key).unwrap().name, "outro");
    c.request(Request::Resume { key: key.clone() });
    c.wait_text(&key, &format!("args:--resume {ID} -n outro"));
    // The title of the earlier process is not taken for a rename.
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(view(&TestClient::current(&d.socket()), &key).name, "outro");
}

/// What `command` answers for `key`: the error, or None when it was typed.
fn command(c: &mut TestClient, key: &str, text: &str) -> Option<String> {
    reply_error(&c.request(Request::Command {
        key: key.into(),
        text: text.into(),
    }))
}

/// Whether anything argos typed reached the session: what comes after it is echoed, and the
/// command is not on its screen.
fn nothing_typed(c: &mut TestClient, key: &str) {
    c.input(key, "depois\r");
    c.wait_text(key, "eco:depois");
    let screen = String::from_utf8_lossy(&c.attach(key, 0, 0)).into_owned();
    assert!(!screen.contains("/effort"), "typed into it: {screen}");
}

#[test]
fn command_at_rest_types_it_and_is_not_his_input() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = idle_session(&d, &mut c, "teste-um", ID);
    assert_eq!(command(&mut c, &key, "/effort high"), None);
    c.wait_text(&key, "eco:/effort high\r\n");
    // What argos typed for a program is not an input: the governor reads it as his.
    assert_eq!(
        view(&TestClient::current(&d.socket()), &key).last_input_at,
        None
    );
}

#[test]
fn command_types_nothing_into_claude_codes_agent_view() {
    // The guard of what argos types, alone, with no conversation in the background: the agent
    // view's box reads empty (its words are a faint suggestion) and its Enter starts a new
    // background session (live on 01/12, Claude Code 2.1.334). Its words keep `/rename`, `/exit`,
    // `command` and the letters out of it.
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = idle_session(&d, &mut c, "teste-um", ID);
    let rule = "──────────────────────────────────────────";
    let view = d.paths.home.join("agentes.txt");
    fs::write(
        &view,
        format!(
            "   alguma-sessao   stopped   2h\n\n{rule}\n❯ \x1b[2mdescribe a task for a new \
             session\x1b[22m\n{rule}\n  enter to return · space to reply · ctrl+x to remove\n"
        ),
    )
    .unwrap();
    c.input(&key, &format!("draw {}\r", view.display()));
    c.wait_text(&key, "space to reply");
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(
        command(&mut c, &key, "/effort high").as_deref(),
        Some(argos_core::command::DRAFT)
    );
    nothing_typed(&mut c, &key);
}

#[test]
fn command_only_at_rest_with_nothing_behind() {
    // Mutation: the rest of `/rename` and `/exit` (Background too) -> typed while a command of
    // his runs behind the prompt.
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    let refused = "A sessão não está parada; o comando fica para depois.";
    // Opening: Janus has no record of it yet.
    assert_eq!(
        command(&mut c, &key, "/effort high").as_deref(),
        Some(refused)
    );
    for (n, (state, reason, background, activity)) in [
        ("working", None, serde_json::Value::Null, Activity::Working),
        (
            "waiting",
            Some("question"),
            serde_json::Value::Null,
            Activity::Waiting,
        ),
        // A turn that failed (a quota's 429) leaves a prompt of his to send again.
        (
            "waiting",
            Some("failed"),
            serde_json::Value::Null,
            Activity::Waiting,
        ),
        (
            "waiting",
            Some("finished"),
            serde_json::json!({"agents": 0, "tasks": 1}),
            Activity::Background,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        write_janus_with(
            &d.paths.janus_dir,
            ID,
            state,
            reason,
            pid,
            background,
            &format!("2026-10-28T21:00:0{n}Z"),
        );
        // The two waits differ only by their reason.
        c.next_sessions(|s| {
            s.iter().any(|v| {
                v.key == key
                    && v.activity == Some(activity)
                    && (activity != Activity::Waiting || v.reason.as_deref() == reason)
            })
        });
        assert_eq!(
            command(&mut c, &key, "/effort high").as_deref(),
            Some(refused),
            "{state} {reason:?}"
        );
    }
    nothing_typed(&mut c, &key);
}

#[test]
fn with_no_janus_a_command_types_nothing() {
    let d = TestDaemon::start(Opts {
        no_janus: true,
        ..Opts::default()
    });
    let mut c = d.client();
    let (key, _) = c.start_session("teste-um", &d.work_str());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        command(&mut c, &key, "/effort high").as_deref(),
        Some("A sessão não está parada; o comando fica para depois.")
    );
    nothing_typed(&mut c, &key);
}

#[test]
fn command_with_text_in_the_box_is_refused() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = idle_session(&d, &mut c, "teste-um", ID);
    c.input(&key, "rascunho");
    assert_eq!(
        command(&mut c, &key, "/effort high").as_deref(),
        Some("A sessão pode ter texto digitado; o comando fica para depois.")
    );
    // His draft is as he left it.
    c.input(&key, "\r");
    c.wait_text(&key, "eco:rascunho\r\n");
    assert_eq!(command(&mut c, &key, "/effort high"), None);
    c.wait_text(&key, "eco:/effort high\r\n");
}

#[test]
fn command_is_one_slash_command_on_one_line() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = idle_session(&d, &mut c, "teste-um", ID);
    for text in ["effort high", "/effort high\r", "/effort\nhigh"] {
        assert_eq!(
            command(&mut c, &key, text).as_deref(),
            Some("Um comando começa por / e cabe numa linha."),
            "{text:?}"
        );
    }
    nothing_typed(&mut c, &key);
}

#[test]
fn command_of_a_closed_or_unknown_session_is_refused() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = idle_session(&d, &mut c, "teste-um", ID);
    exit_and_wait(&d, &mut c, &key);
    assert_eq!(
        command(&mut c, &key, "/effort high").as_deref(),
        Some("A sessão está fechada.")
    );
    assert_eq!(
        command(&mut c, "nenhuma", "/effort high").as_deref(),
        Some(RegistryError::Unknown.message())
    );
}

#[test]
fn the_rail_says_when_a_session_last_received_input() {
    // Mutation: the time taken from the window's list instead of kept per session, or never
    // set -> the governor types into a session he just used.
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = idle_session(&d, &mut c, "teste-um", ID);
    let (other, _) = c.start_session("teste-dois", &d.work_str());
    assert_eq!(
        view(&TestClient::current(&d.socket()), &key).last_input_at,
        None
    );
    let before = unix_now();
    c.input(&key, "oi\r");
    c.wait_text(&key, "eco:oi");
    let after = unix_now();
    let rail = TestClient::current(&d.socket());
    let at = view(&rail, &key).last_input_at.expect("a time");
    assert!(
        (before..=after).contains(&at),
        "{before} <= {at} <= {after}"
    );
    // Each session has its own.
    assert_eq!(view(&rail, &other).last_input_at, None);
    // Closed, it still says it: its next process may be resumed under him.
    exit_and_wait(&d, &mut c, &key);
    let rail = TestClient::current(&d.socket());
    assert!(view(&rail, &key).last_input_at.is_some_and(|t| t >= at));
}

#[test]
fn the_terminals_own_answers_are_no_input_of_his() {
    // Mutation: the time taken for any bytes the window sends -> a session he only looked at
    // (its focus going and coming, xterm answering what Claude Code asks when it opens) reads
    // as just used, and the governor and the morning's central wait on it (seen 06/11: every
    // session resumed after the restart said "há 1 min").
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = idle_session(&d, &mut c, "teste-um", ID);
    c.input(&key, "\x1b[I\x1b[?1;2c\x1b]11;rgb:2a2a/2828/2525\x1b\\");
    c.input(&key, "\x1b[O");
    // A reply on the same connection comes after the daemon has read the lines before it.
    let reply = c.request(Request::Rename {
        key: key.clone(),
        name: "Nome Fora!".into(),
    });
    assert!(reply_error(&reply).is_some());
    assert_eq!(
        view(&TestClient::current(&d.socket()), &key).last_input_at,
        None
    );
    // A key with an answer around it is a key.
    c.input(&key, "\x1b[Ioi\r");
    // The program echoes the line raw; the terminal's own echo spells ESC as `^[`.
    c.wait_text(&key, "\x1b[Ioi\r\n");
    assert!(
        view(&TestClient::current(&d.socket()), &key)
            .last_input_at
            .is_some()
    );
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

#[test]
fn end_when_idle_sends_exit() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = idle_session(&d, &mut c, "teste-um", ID);
    let reply = c.request(Request::End {
        key: key.clone(),
        force: false,
    });
    assert_eq!(reply_error(&reply), None);
    // The terminal echoes what was typed: the session was asked, not killed.
    c.wait_text(&key, "/exit");
    c.next_sessions(|s| s.iter().any(|v| v.key == key && !v.open));
}

#[test]
fn end_in_the_background_sends_exit() {
    // At rest at its prompt: asked, so Claude Code closes its own way, not killed.
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = background_session(&d, &mut c, "teste-um");
    let reply = c.request(Request::End {
        key: key.clone(),
        force: false,
    });
    assert_eq!(reply_error(&reply), None);
    c.wait_text(&key, "/exit");
    c.next_sessions(|s| s.iter().any(|v| v.key == key && !v.open));
}

#[test]
fn end_with_text_in_the_box_ends_the_process() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = idle_session(&d, &mut c, "teste-um", ID);
    c.input(&key, "rascunho");
    let reply = c.request(Request::End {
        key: key.clone(),
        force: false,
    });
    assert_eq!(reply_error(&reply), None);
    // `/exit` after his draft would be one prompt, not the command: the process is ended.
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter().any(|v| v.key == key && !v.open)
    });
}

#[test]
fn end_when_working_kills_the_process() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus(&d.paths.janus_dir, ID, "working", None, pid);
    wait_activity(&mut c, &key, Activity::Working);
    let reply = c.request(Request::End {
        key: key.clone(),
        force: false,
    });
    assert_eq!(reply_error(&reply), None);
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter().any(|v| v.key == key && !v.open)
    });
}

#[test]
fn resume_spawns_with_resume_args() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = idle_session(&d, &mut c, "teste-um", ID);
    exit_and_wait(&d, &mut c, &key);
    let reply = c.request(Request::Resume { key: key.clone() });
    assert_eq!(reply_error(&reply), None);
    assert_eq!(reply_key(&reply).as_deref(), Some(key.as_str()));
    c.wait_text(&key, &format!("args:--resume {ID} -n teste-um"));
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.key == key && v.open));
    let v = view(&sessions, &key);
    assert_eq!(
        (v.number, v.name.as_str(), v.closed_at),
        (2, "teste-um", None)
    );
    assert!(v.pid.is_some());
    assert_eq!(registry_on_disk(&d).get(&key).unwrap().closed_at, None);
    // A resume of a session that is open is refused.
    let again = c.request(Request::Resume { key: key.clone() });
    assert_eq!(
        reply_error(&again).as_deref(),
        Some("A sessão está aberta.")
    );
}

#[test]
fn resume_without_conversation_is_refused() {
    // A row from before the sessions were born with their id, closed with none.
    let before = r#"{"v":1,"sessions":[{"key":"velha","number":2,"name":"teste-um","cwd":"{root}/work","central":false,"claude_session_id":null,"created_at":10,"closed_at":null,"arriving":false}]}"#;
    let d = TestDaemon::start(Opts {
        sessions_json: Some(before.into()),
        ..Opts::default()
    });
    let mut c = d.client();
    let key = "velha".to_string();
    let reply = c.request(Request::Resume { key: key.clone() });
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some("Essa sessão não chegou a ter conversa para retomar.")
    );
    assert!(registry_on_disk(&d).get(&key).unwrap().closed_at.is_some());
}

#[test]
fn resume_with_missing_folder_is_refused() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let folder = d.work().join("sumida");
    fs::create_dir(&folder).unwrap();
    let cwd = folder.display().to_string();
    let (key, pid) = c.start_session("teste-um", &cwd);
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("finished"), pid);
    wait_activity(&mut c, &key, Activity::Idle);
    exit_and_wait(&d, &mut c, &key);
    fs::remove_dir_all(&folder).unwrap();
    let reply = c.request(Request::Resume { key: key.clone() });
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some(format!("A pasta não existe mais: {cwd}").as_str())
    );
    // Nothing was born: the session stays closed, with no process.
    std::thread::sleep(Duration::from_millis(300));
    let v = view(&TestClient::current(&d.socket()), &key).clone();
    assert_eq!((v.open, v.pid), (false, None));
}

/// Claude Code's file of conversation `id`, in the default account's project folder `folder`.
fn write_conversation(d: &TestDaemon, folder: &str, id: &str) {
    let dir = d.paths.user_home.join(".claude/projects").join(folder);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(format!("{id}.jsonl")), "{}\n").unwrap();
}

#[test]
fn resume_all_resumes_every_resumable_closed() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (a, _) = idle_session(&d, &mut c, "teste-a", ID);
    let (b, _) = idle_session(&d, &mut c, "teste-b", ID2);
    // Born with an id, closed before its first message: Claude Code never wrote it down.
    let (never, _) = c.start_session("teste-c", &d.work_str());
    for key in [&a, &b, &never] {
        exit_and_wait(&d, &mut c, key);
    }
    write_conversation(&d, "-work", ID);
    write_conversation(&d, "-outra", ID2);
    let reply = resume_everything(&mut c);
    assert_eq!(reply_error(&reply), None);
    c.wait_text(&a, &format!("args:--resume {ID} -n teste-a"));
    c.wait_text(&b, &format!("args:--resume {ID2} -n teste-b"));
    let sessions = c.next_sessions(|s| {
        s.iter().filter(|v| v.open).count() == 2
            && s.iter().any(|v| v.key == a && v.open)
            && s.iter().any(|v| v.key == b && v.open)
    });
    assert!(!view(&sessions, &never).open);
    // Mutation: resume_all reading no account -> the empty one opens with the others.
    std::thread::sleep(Duration::from_millis(600));
    assert!(!view(&TestClient::current(&d.socket()), &never).open);
    assert!(view(&sessions, &never).claude_session_id.is_some());
    // With nothing left to resume, it still answers without an error.
    for key in [&a, &b] {
        exit_and_wait(&d, &mut c, key);
    }
    for key in [&a, &b] {
        let reply = c.request(Request::Dismiss {
            key: key.clone(),
            force: false,
        });
        assert_eq!(reply_error(&reply), None, "the row left the rail");
    }
    let rail = rail_now(&d);
    assert!(rail.iter().all(|v| v.key != a && v.key != b));
    let none = resume_everything(&mut c);
    assert_eq!(reply_error(&none), None);
}

#[test]
fn the_list_says_which_closed_rows_have_no_conversation_to_resume() {
    // 69838f03: "Retomar todas" counted the empty rows too, and with only those left its click
    // opened nothing. The window counts only the rows the list does not call empty.
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (a, _) = idle_session(&d, &mut c, "teste-a", ID);
    write_conversation(&d, "-work", ID);
    // Born with an id, closed before its first message: Claude Code never wrote it down.
    let (never, _) = c.start_session("teste-c", &d.work_str());
    for key in [&a, &never] {
        exit_and_wait(&d, &mut c, key);
    }
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.key == never && v.empty));
    assert!(!view(&sessions, &a).empty);
    // The id stays on the rail: argos_list and argos_end use it.
    assert!(view(&sessions, &never).claude_session_id.is_some());
}

#[test]
fn dismiss_removes_closed_only() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = c.start_session("teste-um", &d.work_str());
    let open = c.request(Request::Dismiss {
        key: key.clone(),
        force: false,
    });
    assert_eq!(reply_error(&open).as_deref(), Some("A sessão está aberta."));
    exit_and_wait(&d, &mut c, &key);
    let reply = c.request(Request::Dismiss {
        key: key.clone(),
        force: false,
    });
    assert_eq!(reply_error(&reply), None);
    c.next_sessions(|s| !s.iter().any(|v| v.key == key));
    assert!(registry_on_disk(&d).get(&key).is_none());
    // Its screen went with it.
    let attach = c.request(Request::Attach {
        key: key.clone(),
        cols: 100,
        rows: 30,
    });
    assert_eq!(
        reply_error(&attach).as_deref(),
        Some("Essa sessão não existe mais.")
    );
    let unknown = c.request(Request::Dismiss {
        key: "zzz".into(),
        force: false,
    });
    assert_eq!(
        reply_error(&unknown).as_deref(),
        Some("Essa sessão não existe mais.")
    );
}

#[test]
fn status_prints_open_count() {
    let d = TestDaemon::start(Opts::default());
    assert_eq!(
        cli(&d.paths.home, &["status"]),
        (Some(0), "0 sessões abertas\n".into())
    );
    let mut c = d.client();
    c.start_session("teste-um", &d.work_str());
    assert_eq!(
        cli(&d.paths.home, &["status"]),
        (Some(0), "1 sessão aberta\n".into())
    );
    c.start_session("teste-dois", &d.work_str());
    assert_eq!(
        cli(&d.paths.home, &["status"]),
        (Some(0), "2 sessões abertas\n".into())
    );
    let nobody = tempfile::tempdir().unwrap();
    assert_eq!(
        cli(nobody.path(), &["status"]),
        (Some(3), "o processo de fundo não está rodando\n".into())
    );
}

/// A process alive outside every session (a Claude Code in iTerm, say), with its Janus file.
fn outside(d: &TestDaemon, id: &str) -> std::process::Child {
    let child = std::process::Command::new("/bin/sleep")
        .arg("30")
        .spawn()
        .unwrap();
    write_janus(
        &d.paths.janus_dir,
        id,
        "waiting",
        Some("finished"),
        child.id(),
    );
    child
}

fn gone(mut child: std::process::Child) {
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn a_prompt_that_starts_with_a_dash_comes_after_the_end_of_options() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let prompt = "-x faça tudo sem perguntar";
    let reply = c.create_with("tracinho", &d.work_str(), None, Some(prompt));
    assert_eq!(reply_error(&reply), None);
    let key = reply_key(&reply).unwrap();
    c.attach(&key, 0, 0);
    c.wait_text(&key, "args:");
    assert_eq!(d.argv_born("tracinho"), ["-n", "tracinho", "--", prompt]);
}

#[test]
fn create_with_a_prompt_passes_it_as_one_argument() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let prompt = "a 'b' $(touch marca) `touch marca2`; touch marca3\nfim";
    let reply = c.create_with("lembrete", &d.work_str(), None, Some(prompt));
    assert_eq!(reply_error(&reply), None);
    let key = reply_key(&reply).unwrap();
    c.attach(&key, 0, 0);
    c.wait_text(&key, "args:");
    assert_eq!(d.argv_born("lembrete"), ["-n", "lembrete", "--", prompt]);
    for marca in ["marca", "marca2", "marca3"] {
        assert!(!d.work().join(marca).exists(), "{marca} was created");
    }
    let long = "x".repeat(8001);
    let reply = c.create_with("longo", &d.work_str(), None, Some(&long));
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some("O primeiro pedido passa de 8000 caracteres.")
    );
    let reply = c.create_with("os-dois", &d.work_str(), Some(ID), Some("oi"));
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some("Uma conversa retomada não leva primeiro pedido.")
    );
    let names: Vec<String> = TestClient::current(&d.socket())
        .into_iter()
        .map(|v| v.name)
        .collect();
    assert_eq!(names, ["lembrete"]);
}

#[test]
fn create_with_resume_starts_linked() {
    let mut d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let reply = c.create_with("forja", &d.work_str(), Some(ID), None);
    assert_eq!(reply_error(&reply), None);
    let key = reply_key(&reply).unwrap();
    // Linked at birth, before any Janus file: the forja of 29/10 had no id until a prompt.
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.key == key));
    assert_eq!(view(&sessions, &key).claude_session_id.as_deref(), Some(ID));
    c.attach(&key, 0, 0);
    c.wait_text(&key, &format!("args:--resume {ID} -n forja"));
    drop(c);
    d.restart();
    let mut c = d.client();
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.key == key));
    let v = view(&sessions, &key);
    assert_eq!((v.open, v.claude_session_id.as_deref()), (false, Some(ID)));
    assert_eq!(reply_error(&resume_everything(&mut c)), None);
    c.next_sessions(|s| s.iter().any(|v| v.key == key && v.open));
    // Open on the rail is before the stand-in runs: its arguments are whole in the file only
    // once it has printed them, which it does after writing them (read empty under load, 10/11).
    c.attach(&key, 0, 0);
    c.wait_text(&key, &format!("args:--resume {ID} -n forja"));
    assert_eq!(d.argv("forja"), ["--resume", ID, "-n", "forja"]);
}

#[test]
fn create_with_resume_of_a_conversation_on_the_rail_is_refused() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    idle_session(&d, &mut c, "teste-um", ID);
    let reply = c.create_with("de-novo", &d.work_str(), Some(ID), None);
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some("Essa conversa já está no trilho.")
    );
    let reply = c.create_with("torto", &d.work_str(), Some("../x"), None);
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some("Esse id de conversa não é válido.")
    );
    assert_eq!(TestClient::current(&d.socket()).len(), 1);
    assert!(!d.work().join("argv-de-novo.bin").exists());
}

#[test]
fn a_conversation_open_outside_arrives_when_it_closes() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let elsewhere = outside(&d, ID);
    std::thread::sleep(Duration::from_millis(400));
    let reply = c.create_with("trazida", &d.work_str(), Some(ID), None);
    assert_eq!(reply_error(&reply), None);
    let key = reply_key(&reply).unwrap();
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.key == key));
    let v = view(&sessions, &key);
    assert_eq!((v.open, v.arriving, v.pid), (false, true, None));
    assert!(!d.work().join("argv-trazida.bin").exists());
    gone(elsewhere);
    let sessions = c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter().any(|v| v.key == key && v.open)
    });
    assert!(!view(&sessions, &key).arriving);
    c.attach(&key, 0, 0);
    c.wait_text(&key, &format!("args:--resume {ID} -n trazida"));
}

#[test]
fn an_outside_session_that_dies_without_ending_still_arrives() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let elsewhere = outside(&d, ID);
    std::thread::sleep(Duration::from_millis(400));
    let key = reply_key(&c.create_with("trazida", &d.work_str(), Some(ID), None)).unwrap();
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.key == key));
    assert_eq!(
        (view(&sessions, &key).open, view(&sessions, &key).arriving),
        (false, true)
    );
    gone(elsewhere);
    // The Janus file stays: the tab was closed by force, no SessionEnd.
    assert!(
        d.paths
            .janus_dir
            .join(format!("claude-code-{ID}.json"))
            .exists()
    );
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter().any(|v| v.key == key && v.open)
    });
}

#[test]
fn resume_of_a_conversation_open_outside_is_refused() {
    // The awake held at 0: Retomar todas leaves the rows it takes in the queue of the waves, still
    // closed. A row it took by mistake is refused at its wave by the resume itself (the
    // conversation open outside) and leaves the queue, so once the other row is open the rail no
    // longer shows it: only the queue, held, tells.
    let d = TestDaemon::start(Opts {
        waves_awake_max: Some(0),
        ..Opts::default()
    });
    let mut c = d.client();
    let (key, _) = idle_session(&d, &mut c, "teste-um", ID);
    let (other, _) = idle_session(&d, &mut c, "teste-dois", ID2);
    exit_and_wait(&d, &mut c, &key);
    exit_and_wait(&d, &mut c, &other);
    // He opened the first conversation again in iTerm.
    let elsewhere = outside(&d, ID);
    std::thread::sleep(Duration::from_millis(400));
    let reply = c.request(Request::Resume { key: key.clone() });
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some("Essa conversa está aberta fora do argos; feche-a lá antes de retomar.")
    );
    assert_eq!(reply_error(&resume_everything(&mut c)), None);
    let sessions = rail_when(&d, |s| s.iter().any(|v| v.key == other && v.queued));
    let v = view(&sessions, &key);
    assert_eq!((v.open, v.arriving, v.queued), (false, false, false));
    gone(elsewhere);
}

#[test]
fn resume_all_brings_back_a_session_whose_last_life_is_still_closing() {
    // The restart of 08/11: the Claude Code one session had in the last life of argosd had not
    // exited yet when "Retomar todas" came, so its conversation counted as open outside argos and
    // was left out, with nothing said.
    let mut before = Registry::default();
    before
        .add("lenta".into(), "lenta", "{root}/work", 10)
        .unwrap();
    before.link("lenta", ID);
    before
        .add("pronta".into(), "pronta", "{root}/work", 10)
        .unwrap();
    before.link("pronta", ID2);
    let (closing, record) = left_behind("lenta", ID);
    let d = TestDaemon::start(Opts {
        sessions_json: Some(before.to_json()),
        janus: vec![record],
        ..Opts::default()
    });
    let mut c = d.client();
    assert_eq!(reply_error(&resume_everything(&mut c)), None);
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.key == "pronta" && v.open));
    let v = view(&sessions, "lenta");
    assert_eq!((v.open, v.arriving), (false, true));
    assert!(!d.work().join("argv-lenta.bin").exists());
    gone(closing);
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter().any(|v| v.key == "lenta" && v.open)
    });
    c.attach("lenta", 0, 0);
    c.wait_text("lenta", &format!("args:--resume {ID} -n lenta"));
}

#[test]
fn arriving_survives_a_restart() {
    let mut d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let elsewhere = outside(&d, ID);
    std::thread::sleep(Duration::from_millis(400));
    let key = reply_key(&c.create_with("trazida", &d.work_str(), Some(ID), None)).unwrap();
    drop(c);
    d.restart();
    let mut c = d.client();
    std::thread::sleep(Duration::from_millis(400));
    let v = view(&TestClient::current(&d.socket()), &key).clone();
    assert_eq!((v.open, v.arriving), (false, true));
    gone(elsewhere);
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter().any(|v| v.key == key && v.open)
    });
}

#[test]
fn a_second_claude_inside_a_session_does_not_take_it() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = idle_session(&d, &mut c, "teste-um", ID);
    c.input(&key, "inner\r");
    c.wait_text(&key, "inner:");
    let screen = String::from_utf8_lossy(&c.attach(&key, 0, 0)).into_owned();
    let pid: u32 = screen
        .split("inner:")
        .nth(1)
        .and_then(|rest| rest.split(|ch: char| !ch.is_ascii_digit()).next())
        .and_then(|n| n.parse().ok())
        .expect("the inner pid");
    write_janus(&d.paths.janus_dir, ID2, "working", None, pid);
    std::thread::sleep(Duration::from_millis(600));
    let v = view(&TestClient::current(&d.socket()), &key).clone();
    assert_eq!(
        (v.claude_session_id.as_deref(), v.activity),
        (Some(ID), Some(Activity::Idle))
    );
}

/// A Janus file of a session outside argos, as the emitter writes it for one in iTerm.
fn write_outside(d: &TestDaemon, id: &str, pid: u32, cwd: &str, title: &str) {
    fs::create_dir_all(&d.paths.janus_dir).unwrap();
    let record = serde_json::json!({
        "v": 1, "harness": "claude-code", "session_id": id, "state": "waiting",
        "reason": "question", "badge": 3, "project": "w", "title": title, "cwd": cwd,
        "pid": pid, "host": {"app": "/Applications/iTerm.app", "session": "ABC-1"},
        "since": "2026-10-29T12:00:00Z", "updated_at": "2026-10-29T12:00:00Z",
    });
    fs::write(
        d.paths.janus_dir.join(format!("claude-code-{id}.json")),
        record.to_string(),
    )
    .unwrap();
}

#[test]
fn the_rail_lists_sessions_outside_argos() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, _) = idle_session(&d, &mut c, "teste-um", ID);
    let iterm = std::process::Command::new("/bin/sleep")
        .arg("30")
        .spawn()
        .unwrap();
    let diary = std::process::Command::new("/bin/sleep")
        .arg("30")
        .spawn()
        .unwrap();
    let mut dead = std::process::Command::new("/usr/bin/true").spawn().unwrap();
    let dead_pid = dead.id();
    dead.wait().unwrap();
    const ID3: &str = "3c3c3c3c-3c3c-4c3c-8c3c-3c3c3c3c3c3c";
    write_table(&d);
    // A folder the perfis policy listed in `dados.pessoal`: since 02/11 it reads as any other.
    let listed = d.paths.user_home.join("workspace/diario");
    fs::create_dir_all(&listed).unwrap();
    let policy = d.paths.user_home.join(".config/perfis");
    fs::create_dir_all(&policy).unwrap();
    fs::write(
        policy.join("politica.json"),
        r#"{"dados":{"pessoal":["~/workspace/diario"]}}"#,
    )
    .unwrap();
    write_outside(&d, ID2, iterm.id(), &d.work_str(), "Plano do artefato");
    write_outside(&d, ID3, diary.id(), &listed.display().to_string(), "Diário");
    write_outside(
        &d,
        "4d4d4d4d-4d4d-4d4d-8d4d-4d4d4d4d4d4d",
        dead_pid,
        &d.work_str(),
        "Morta",
    );
    let outside = c.next_outside(|o| o.len() == 2);
    let iterm_row = outside.iter().find(|o| o.claude_session_id == ID2).unwrap();
    assert_eq!(iterm_row.title.as_deref(), Some("Plano do artefato"));
    assert_eq!(iterm_row.host, argos_core::janus::Host::Iterm);
    assert_eq!(iterm_row.activity, Activity::Waiting);
    assert_eq!(iterm_row.reason.as_deref(), Some("question"));
    let diary_row = outside.iter().find(|o| o.claude_session_id == ID3).unwrap();
    assert_eq!(diary_row.title.as_deref(), Some("Diário"));
    assert_eq!(diary_row.reading, Reading::Duckos);
    // argos's own session is on the rail, never outside.
    assert!(outside.iter().all(|o| o.claude_session_id != ID));
    assert_eq!(
        view(&TestClient::current(&d.socket()), &key)
            .claude_session_id
            .as_deref(),
        Some(ID)
    );
    for mut p in [iterm, diary] {
        p.kill().unwrap();
        p.wait().unwrap();
    }
    c.next_outside(|o| o.is_empty());
}

#[test]
fn a_record_whose_pid_went_to_a_later_process_is_not_outside() {
    // macOS reuses pids: on 26/11 a record written on 22/11 by a Claude Code that died named a pid
    // a system service took that day, and it showed outside argos, waiting for him.
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    write_table(&d);
    let mut later = std::process::Command::new("/bin/sleep")
        .arg("30")
        .spawn()
        .unwrap();
    let mut alive = std::process::Command::new("/bin/sleep")
        .arg("30")
        .spawn()
        .unwrap();
    const GONE: &str = "5e5e5e5e-5e5e-4e5e-8e5e-5e5e5e5e5e5e";
    // Written on 29/10, file and all, long before the process now under its pid started.
    write_outside(&d, GONE, later.id(), &d.work_str(), "Morta há dias");
    let file = fs::File::options()
        .write(true)
        .open(d.paths.janus_dir.join(format!("claude-code-{GONE}.json")))
        .unwrap();
    file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_793_275_200))
        .unwrap();
    drop(file);
    // The same old times inside, but the file was written now, by a process alive since before.
    write_outside(&d, ID2, alive.id(), &d.work_str(), "Viva");
    let outside = c.next_outside(|o| !o.is_empty());
    let ids: Vec<&str> = outside
        .iter()
        .map(|o| o.claude_session_id.as_str())
        .collect();
    assert_eq!(ids, [ID2]);
    for p in [&mut later, &mut alive] {
        p.kill().unwrap();
        p.wait().unwrap();
    }
}

#[test]
fn cli_open_prints_the_key_and_takes_a_free_name() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    c.start_session("lembrete", &d.work_str());
    let prompt_file = d.dir.path().join("pedido.txt");
    fs::write(&prompt_file, "Revise o PR 'x' $(nada)\nhoje.").unwrap();
    let (code, out) = cli(
        &d.paths.home,
        &[
            "open",
            "lembrete",
            &d.work_str(),
            "--prompt-file",
            &prompt_file.display().to_string(),
            "--free-name",
        ],
    );
    assert_eq!(code, Some(0), "{out}");
    let key = out.trim().to_string();
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.key == key));
    assert_eq!(view(&sessions, &key).name, "lembrete-2");
    c.attach(&key, 0, 0);
    c.wait_text(&key, "args:");
    assert_eq!(
        d.argv_born("lembrete-2"),
        ["-n", "lembrete-2", "--", "Revise o PR 'x' $(nada)\nhoje."]
    );
    // Without --free-name the taken name is refused with the rule's phrase.
    let (code, out) = cli(&d.paths.home, &["open", "lembrete", &d.work_str()]);
    assert_eq!(
        (code, out.as_str()),
        (Some(1), "Já existe uma sessão com esse nome.\n")
    );
}

#[test]
fn cli_open_and_show_without_the_daemon_exit_3() {
    let nobody = tempfile::tempdir().unwrap();
    for args in [&["open", "x", "/tmp"][..], &["show", "k"][..]] {
        assert_eq!(
            cli(nobody.path(), args),
            (Some(3), "o processo de fundo não está rodando\n".into())
        );
    }
}

#[test]
fn cli_against_a_daemon_of_another_version_exits_4() {
    use argos_core::proto::{self, ClientLine, Message, VERSION_MISMATCH};
    use std::io::{BufRead, BufReader, Write};
    // An older background process: it refuses this hello, as v0 does any version but its own.
    let home = tempfile::tempdir().unwrap();
    let listener =
        std::os::unix::net::UnixListener::bind(argosd::socket_path(home.path())).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            if BufReader::new(&stream).read_line(&mut line).is_err() {
                continue;
            }
            let Ok(hello) = serde_json::from_str::<ClientLine>(&line) else {
                continue;
            };
            let refusal = Message::Reply {
                id: hello.id,
                error: Some(VERSION_MISMATCH.into()),
                key: None,
                mail_left: None,
                mail_lost: None,
                older_left: None,
                older_offer: None,
                nonce: None,
            };
            let _ = (&stream).write_all(proto::encode(&refusal).as_bytes());
        }
    });
    for args in [
        &["status"][..],
        &["open", "x", "/tmp"][..],
        &["show", "k"][..],
    ] {
        assert_eq!(
            cli(home.path(), args),
            (Some(4), format!("{VERSION_MISMATCH}\n")),
            "{args:?}"
        );
    }
}

#[test]
fn cli_open_reads_the_prompt_from_stdin_with_a_dash() {
    use std::io::Write;
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_argosd"))
        .args(["open", "lembrete", &d.work_str(), "--prompt-file", "-"])
        .env_clear()
        .env("HOME", &d.paths.home)
        .env("ARGOS_HOME", &d.paths.home)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all("Revise o PR 'x'\nhoje.".as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let key = String::from_utf8_lossy(&out.stdout).trim().to_string();
    c.next_sessions(|s| s.iter().any(|v| v.key == key));
    c.attach(&key, 0, 0);
    c.wait_text(&key, "args:");
    assert_eq!(
        d.argv_born("lembrete"),
        ["-n", "lembrete", "--", "Revise o PR 'x'\nhoje."]
    );
}

/// A create that also names the folders the session works in beyond its own.
fn create_in(c: &mut TestClient, name: &str, cwd: &str, folders: &[String]) -> Message {
    c.request(Request::Create {
        name: name.into(),
        cwd: cwd.into(),
        resume: None,
        prompt: None,
        folders: folders.to_vec(),
        nonce: String::new(),
        auto_title: false,
    })
}

/// Where `path` really is: the record keeps the extra folders by their real path (on macOS the
/// temporary folder is under `/var`, a link to `/private/var`).
fn real(path: impl AsRef<std::path::Path>) -> String {
    fs::canonicalize(path).unwrap().display().to_string()
}

#[test]
fn a_session_with_extra_folders_is_born_with_each_in_an_add_dir() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let extra = d.paths.user_home.join("oficina").display().to_string();
    // The session's own folder and a repeated one are left out, the same folder by a dotted path
    // too; each goes by its real path.
    let asked = [
        extra.clone(),
        d.work_str(),
        format!("{extra}/"),
        format!("{}/../oficina", d.work_str()),
    ];
    let reply = create_in(&mut c, "dupla", &d.work_str(), &asked);
    assert_eq!(reply_error(&reply), None);
    let key = reply_key(&reply).unwrap();
    c.attach(&key, 0, 0);
    c.wait_text(&key, "args:");
    let extra = real(&extra);
    assert_eq!(
        d.argv_born("dupla"),
        ["--add-dir", extra.as_str(), "-n", "dupla"]
    );
    assert_eq!(registry_on_disk(&d).get(&key).unwrap().folders, [extra]);
}

#[test]
fn a_resume_goes_with_the_extra_folders_the_session_was_born_with() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let extra = d.paths.user_home.join("oficina").display().to_string();
    let reply = create_in(&mut c, "dupla", &d.work_str(), std::slice::from_ref(&extra));
    let key = reply_key(&reply).unwrap();
    c.attach(&key, 0, 0);
    c.wait_text(&key, "args:");
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.key == key && v.pid.is_some()));
    let pid = view(&sessions, &key).pid.unwrap();
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("finished"), pid);
    wait_activity(&mut c, &key, Activity::Idle);
    exit_and_wait(&d, &mut c, &key);
    let reply = c.request(Request::Resume { key: key.clone() });
    assert_eq!(reply_error(&reply), None);
    let extra = real(&extra);
    c.wait_text(
        &key,
        &format!("args:--add-dir {extra} --resume {ID} -n dupla"),
    );
}

#[test]
fn an_extra_folder_that_does_not_exist_or_is_not_a_whole_path_is_refused_before_any_birth() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let gone = d.paths.user_home.join("sumiu").display().to_string();
    let reply = create_in(&mut c, "dupla", &d.work_str(), std::slice::from_ref(&gone));
    assert_eq!(
        reply_error(&reply),
        Some(format!("A pasta não existe: {gone}"))
    );
    let reply = create_in(&mut c, "dupla", &d.work_str(), &["oficina".to_string()]);
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some("A pasta a mais pede o caminho inteiro: oficina")
    );
    assert!(registry_on_disk(&d).records.is_empty());
    std::thread::sleep(Duration::from_millis(300));
    assert!(!d.work().join("env.txt").exists());
}

#[test]
fn an_extra_folder_of_another_profile_is_refused_before_any_birth() {
    // `oficina` is a profile of its own; the session's folder is the default's.
    let d = TestDaemon::start(Opts {
        table: Some("oficina\t{root}/oficina\npadrao\tpatio\n".into()),
        ..Opts::default()
    });
    let mut c = d.client();
    let extra = d.paths.user_home.join("oficina").display().to_string();
    let reply = create_in(&mut c, "dupla", &d.work_str(), std::slice::from_ref(&extra));
    assert_eq!(
        reply_error(&reply),
        Some(format!(
            "A pasta a mais é de outro perfil (oficina): {}",
            real(&extra)
        ))
    );
    assert!(registry_on_disk(&d).records.is_empty());
    std::thread::sleep(Duration::from_millis(300));
    assert!(!d.work().join("env.txt").exists());
}

#[test]
fn a_dotted_path_or_a_link_into_another_profile_is_refused_before_any_birth() {
    // Both read as the session's own profile by the letters, and lead into `oficina`.
    let d = TestDaemon::start(Opts {
        table: Some("oficina\t{root}/oficina\npadrao\tpatio\n".into()),
        ..Opts::default()
    });
    let mut c = d.client();
    let oficina = d.paths.user_home.join("oficina");
    let link = d.work().join("atalho");
    std::os::unix::fs::symlink(&oficina, &link).unwrap();
    let refusal = format!(
        "A pasta a mais é de outro perfil (oficina): {}",
        real(&oficina)
    );
    for asked in [
        format!("{}/../oficina", d.work_str()),
        link.display().to_string(),
    ] {
        let reply = create_in(&mut c, "dupla", &d.work_str(), std::slice::from_ref(&asked));
        assert_eq!(
            reply_error(&reply).as_deref(),
            Some(refusal.as_str()),
            "{asked}"
        );
    }
    assert!(registry_on_disk(&d).records.is_empty());
    std::thread::sleep(Duration::from_millis(300));
    assert!(!d.work().join("env.txt").exists());
}

#[test]
fn a_root_that_is_a_link_still_owns_its_real_folders() {
    // The node's stand-in for macOS's `/var`, a link to `/private/var`: the table names the root by
    // a link, and the extra folder comes by its real path. Written by revisao-argos-67 (review of
    // 7e686c3): without `create` resolving the table's roots, nothing on Linux noticed.
    let d = TestDaemon::start(Opts {
        table: Some("oficina\t{root}/oficina-link\npadrao\tpatio\n".into()),
        ..Opts::default()
    });
    let mut c = d.client();
    let oficina = d.paths.user_home.join("oficina");
    std::os::unix::fs::symlink(&oficina, d.paths.user_home.join("oficina-link")).unwrap();
    let reply = create_in(
        &mut c,
        "dupla",
        &d.work_str(),
        &[oficina.display().to_string()],
    );
    assert_eq!(
        reply_error(&reply),
        Some(format!(
            "A pasta a mais é de outro perfil (oficina): {}",
            real(&oficina)
        ))
    );
}

#[test]
fn resuming_a_row_whose_conversation_runs_in_its_own_worker_names_the_stop_and_stops_nothing() {
    // 30/11: after a restart the window said "feche-a lá antes de retomar", and there was no
    // window to close: the conversation ran in Claude Code's background. A row he may have sent
    // there on purpose is never stopped by argos (a "Retomar todas" would kill its task midway):
    // the reply names his `claude stop`. Mutation: the stop on every row's resume -> a stop call.
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("finished"), pid);
    c.next_sessions_within(Duration::from_secs(2), |s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(ID))
    });
    c.input(&key, "/exit\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == key && !v.open));
    // The worker outlived the window, on a fork of the row's conversation; its record names
    // another line, as a spare's does.
    let mut worker = sent_to_background(&d, "outra-linha", ID, ID2);
    std::thread::sleep(Duration::from_millis(600));
    let reply = c.request(Request::Resume { key: key.clone() });
    assert_eq!(
        reply_error(&reply).as_deref(),
        Some(
            "Essa conversa segue no fundo do Claude Code; pare-a com `claude stop 0b5c1a1e` (a conversa fica) antes de retomar."
        )
    );
    // Nor in the waves of a "Retomar todas".
    let all = resume_everything(&mut c);
    assert_eq!(reply_error(&all), None);
    std::thread::sleep(Duration::from_millis(800));
    assert!(stop_calls(&d).is_empty(), "{:?}", stop_calls(&d));
    assert!(!view(&TestClient::current(&d.socket()), &key).open);
    worker.kill().unwrap();
    worker.wait().unwrap();
}

#[test]
fn a_line_follows_the_conversation_its_window_sent_into_the_background() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus(&d.paths.janus_dir, ID, "working", None, pid);
    c.next_sessions_within(Duration::from_secs(2), |s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(ID))
    });
    let mut worker = sent_to_background(&d, &key, ID, ID2);
    // Its own process still says the old conversation; the column must ask for the new one.
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(ID2))
    });
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(
        registry_on_disk(&d)
            .get(&key)
            .unwrap()
            .claude_session_id
            .as_deref(),
        Some(ID2)
    );
    worker.kill().unwrap();
    worker.wait().unwrap();
}

#[test]
fn the_rosters_are_read_from_the_accounts_of_the_argos_table() {
    // Slice 3 part A: with `profiles.json`, the Claude Code homes whose rosters tie a fork come from
    // it. Mutation: the rosters left on `raizes.tsv` (gone here) -> the line keeps the old conversation.
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus(&d.paths.janus_dir, ID, "working", None, pid);
    c.next_sessions_within(Duration::from_secs(2), |s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(ID))
    });
    let (mut worker, record) = background_worker(&d, &key, ID2);
    fs::remove_file(d.paths.user_home.join(".config/perfis/raizes.tsv")).unwrap();
    fs::write(
        d.paths.home.join("profiles.json"),
        serde_json::json!({"padrao": "x", "perfis": [{"id": "x", "pastas": [d.work_str()],
            "claude": claude_home(&d).display().to_string(), "dono": "argos"}]})
        .to_string(),
    )
    .unwrap();
    write_roster(&d, worker.id(), ID, ID2);
    write_record(&d, ID2, &record);
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(ID2))
    });
    worker.kill().unwrap();
    worker.wait().unwrap();
}

#[test]
fn a_fork_whose_worker_names_another_line_is_followed_by_the_line_it_came_from() {
    // Review of d6f91bc: the Estudio daemon's spares carry the central's key, so a fork of any other
    // line names the central. The tie is the conversation the line holds, and its folder.
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus(&d.paths.janus_dir, ID, "working", None, pid);
    c.next_sessions_within(Duration::from_secs(2), |s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(ID))
    });
    let mut worker = sent_to_background(&d, "a-central", ID, ID2);
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(ID2))
    });
    worker.kill().unwrap();
    worker.wait().unwrap();
}

#[test]
fn a_roster_written_after_the_worker_s_record_still_ties_them() {
    // Review of d6f91bc: a "none" kept for the worker's whole life left the line on the old one.
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus(&d.paths.janus_dir, ID, "working", None, pid);
    c.next_sessions_within(Duration::from_secs(2), |s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(ID))
    });
    let (mut worker, record) = background_worker(&d, &key, ID2);
    write_record(&d, ID2, &record);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        view(&TestClient::current(&d.socket()), &key)
            .claude_session_id
            .as_deref(),
        Some(ID)
    );
    write_roster(&d, worker.id(), ID, ID2);
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(ID2))
    });
    worker.kill().unwrap();
    worker.wait().unwrap();
}

#[test]
fn a_worker_whose_daemon_the_line_itself_started_is_still_followed() {
    // Defect of 18/11: Claude Code 2.1.327 started its background daemon as a child of the session
    // that sent the conversation there, so the worker runs inside the line's own process tree. Read
    // as "a Claude Code inside the session", its roster was never asked, and the line stayed on the
    // old conversation, "working" since the fork: no piece of the last answer was ever drawn.
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus(&d.paths.janus_dir, ID, "working", None, pid);
    wait_activity(&mut c, &key, Activity::Working);
    let worker = inner_pid(&mut c, &key);
    // The table and the record of a worker; its own process is the one inside, not this one.
    let (mut outside, mut record) = background_worker(&d, &key, ID2);
    outside.kill().unwrap();
    outside.wait().unwrap();
    record["pid"] = serde_json::json!(worker);
    write_roster(&d, worker, ID, ID2);
    write_record(&d, ID2, &record);
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter().any(|v| {
            v.key == key
                && v.claude_session_id.as_deref() == Some(ID2)
                && v.activity == Some(Activity::Idle)
        })
    });
}

/// A child of the session's own process that lives 30 s (the fake's `inner`): its pid.
fn inner_pid(c: &mut TestClient, key: &str) -> u32 {
    c.input(key, "inner\r");
    c.wait_text(key, "inner:");
    let screen = String::from_utf8_lossy(&c.attach(key, 0, 0)).into_owned();
    screen
        .split("inner:")
        .nth(1)
        .and_then(|rest| rest.split(|ch: char| !ch.is_ascii_digit()).next())
        .and_then(|n| n.parse().ok())
        .expect("the inner pid")
}

#[test]
fn a_line_sent_into_the_background_shows_the_worker_s_state() {
    // The window's own record stays where the fork left it ("working", 13/11), and the line with
    // it: the morning never found the Estudio central at rest. The worker's newer record is the line's.
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus(&d.paths.janus_dir, ID, "working", None, pid);
    wait_activity(&mut c, &key, Activity::Working);
    let mut worker = sent_to_background(&d, &key, ID, ID2);
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter().any(|v| {
            v.key == key
                && v.claude_session_id.as_deref() == Some(ID2)
                && v.activity == Some(Activity::Idle)
        })
    });
    worker.kill().unwrap();
    worker.wait().unwrap();
}

#[test]
fn a_worker_record_older_than_the_window_s_leaves_the_line_with_the_window_s_state() {
    // The line follows the worker's conversation, but its state comes from the newer of the two
    // records: here the window's (23:00, working) is newer than the worker's (22:00, at rest).
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus_with(
        &d.paths.janus_dir,
        ID,
        "working",
        None,
        pid,
        serde_json::Value::Null,
        "2026-10-28T23:00:00Z",
    );
    wait_activity(&mut c, &key, Activity::Working);
    let mut worker = sent_to_background(&d, &key, ID, ID2);
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(ID2))
    });
    std::thread::sleep(Duration::from_millis(800));
    let sessions = TestClient::current(&d.socket());
    assert_eq!(view(&sessions, &key).activity, Some(Activity::Working));
    worker.kill().unwrap();
    worker.wait().unwrap();
}

#[test]
fn a_line_sent_into_the_background_ends_only_with_force() {
    // Its window only attaches to the worker: an `/exit` there detaches it, and the conversation
    // keeps running in Claude Code's daemon after the line left the rail (review of #68). At rest
    // by the worker's record, the line still says it, and `end` asks for force.
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus(&d.paths.janus_dir, ID, "working", None, pid);
    wait_activity(&mut c, &key, Activity::Working);
    assert!(!view(&TestClient::current(&d.socket()), &key).forked);
    let mut worker = sent_to_background(&d, &key, ID, ID2);
    c.next_sessions_within(Duration::from_secs(3), |s| {
        s.iter()
            .any(|v| v.key == key && v.forked && v.activity == Some(Activity::Idle))
    });
    let (code, out) = cli(&d.paths.home, &["end", "teste-um"]);
    assert_eq!(code, Some(1), "{out}");
    assert_eq!(
        out.trim(),
        "teste-um está numa conversa no fundo do Claude Code, que não fecha com ela. Com --force ela sai do trilho, e a conversa segue rodando lá."
    );
    assert!(view(&TestClient::current(&d.socket()), &key).open);
    worker.kill().unwrap();
    worker.wait().unwrap();
}

#[test]
fn a_background_worker_that_resumed_another_conversation_takes_no_line() {
    // The daemon's spares carry the ARGOS_SESSION of whoever started the daemon: a worker another
    // session claimed names this line but resumed a conversation it never had.
    const OTHER: &str = "6a5b4c3d-2e1f-4a0b-9c8d-7e6f5a4b3c2d";
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus(&d.paths.janus_dir, ID, "working", None, pid);
    c.next_sessions_within(Duration::from_secs(2), |s| {
        s.iter()
            .any(|v| v.key == key && v.claude_session_id.as_deref() == Some(ID))
    });
    let mut worker = sent_to_background(&d, &key, OTHER, ID2);
    std::thread::sleep(Duration::from_millis(800));
    let sessions = TestClient::current(&d.socket());
    assert_eq!(view(&sessions, &key).claude_session_id.as_deref(), Some(ID));
    assert_eq!(view(&sessions, &key).activity, Some(Activity::Working));
    assert!(!view(&sessions, &key).forked);
    worker.kill().unwrap();
    worker.wait().unwrap();
}

#[test]
fn a_state_record_drives_the_row_without_janus() {
    let d = TestDaemon::start(Opts {
        no_janus: true,
        ..Opts::default()
    });
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    fs::create_dir_all(&d.paths.state_dir).unwrap();
    write_janus(&d.paths.state_dir, "c-inventada", "working", None, pid);
    wait_activity(&mut c, &key, Activity::Working);
}

#[test]
fn the_state_record_wins_over_janus() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let (key, pid) = c.start_session("teste-um", &d.work_str());
    write_janus(
        &d.paths.janus_dir,
        "c-inventada",
        "waiting",
        Some("finished"),
        pid,
    );
    fs::create_dir_all(&d.paths.state_dir).unwrap();
    write_janus(&d.paths.state_dir, "c-inventada", "working", None, pid);
    wait_activity(&mut c, &key, Activity::Working);
}
