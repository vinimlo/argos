//! The chiefs (the per-sector switch he approved on 24/11): a sector turned on opens its chief in
//! the sector's first folder, with the role's model and effort and its first message; turned off,
//! the chief is told to write the desk and is closed once it rests, and no other session; a post's
//! occupant is reborn in the morning, in a sector folder, and a task is not.

mod support;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use argos_core::company::{CLOSE_CHIEF, WAKE_POST, wake_chief};
use argos_core::proto::{self, ClientLine, Message, PROTOCOL_VERSION, Request, SessionView};
use support::{
    Opts, TestClient, TestDaemon, now_ms, reply_error, view, write_janus, write_janus_with,
};

const PROFILE: &str = "perfil-teste";

/// An invented company of one sector, `loja`, whose folder is the test sessions' own.
const COMPANY: &str = r#"{
  "perfil-teste": {
    "setores": [
      {"id": "loja", "rotulo": "A loja", "pastas": ["{root}/work", "{root}/oficina"],
       "postos": [{"nome": "loja-chefe", "cargo": "chefe"}, {"nome": "loja-codigo", "cargo": "codigo"}]},
      {"id": "base", "pastas": ["{root}/work"],
       "postos": [{"nome": "base-chefe", "cargo": "chefe"}]}
    ],
    "servicos": [{"nome": "balcao-teste", "rotulo": "balcão"}],
    "cargos": {
      "chefe": {"modelo": "modelo-inventado-1", "esforco": "high"},
      "codigo": {"modelo": "modelo-inventado-2", "esforco": "xhigh"}
    }
  }
}"#;

const CONVERSATION: &str = "3e9b1c7a-5d2f-4a8e-b6c0-1f4d7e9a2b35";
const OTHER: &str = "8a2d4f6b-0c1e-4b3a-9d5f-7e6c8b0a1d24";

fn opts() -> Opts {
    Opts {
        table: Some(format!("{PROFILE}\t{{root}}/work\npadrao\t{PROFILE}\n")),
        company_json: Some(COMPANY.into()),
        ..Opts::default()
    }
}

fn power(c: &mut TestClient, sector: &str, on: bool) -> Option<String> {
    reply_error(&c.request(Request::CompanyPower {
        profile: PROFILE.into(),
        sector: sector.into(),
        on,
        nonce: String::new(),
    }))
}

fn open_named<'a>(sessions: &'a [SessionView], name: &str) -> Option<&'a SessionView> {
    sessions.iter().find(|v| v.name == name && v.open)
}

/// The sectors that are on, as the window hears them with the map.
fn powered(c: &mut TestClient) -> Vec<String> {
    let id = c.send(Request::Company {
        profile: PROFILE.into(),
    });
    let on = match c.next_matching(
        |m| matches!(m, Message::Company { .. }),
        Duration::from_secs(10),
    ) {
        Message::Company { on, .. } => on,
        _ => unreachable!(),
    };
    c.next_matching(
        |m| matches!(m, Message::Reply { id: i, .. } if *i == id),
        Duration::from_secs(10),
    );
    on
}

#[test]
fn a_sector_turned_on_opens_its_chief_in_its_first_folder_with_its_role_and_first_message() {
    let d = TestDaemon::start(opts());
    let mut c = d.client();
    assert_eq!(power(&mut c, "loja", true), None);
    let sessions = c.next_sessions_within(Duration::from_secs(10), |s| {
        open_named(s, "loja-chefe").is_some()
    });
    let chief = open_named(&sessions, "loja-chefe").unwrap();
    assert!(!chief.central, "{chief:?}");
    assert_eq!(chief.cwd, d.work_str());
    c.attach(&chief.key, 100, 30);
    c.wait_text(&chief.key, "args:");
    assert_eq!(
        d.argv("loja-chefe"),
        [
            "-n",
            "loja-chefe",
            "--model",
            "modelo-inventado-1",
            "--effort",
            "high",
            "--",
            &wake_chief("A loja"),
        ]
    );
    // Mutation: the chief launched as a central -> it gets CLAUDE_CENTRAL and hears what only the
    // central hears.
    let env = fs::read_to_string(d.work().join("env.txt")).unwrap();
    assert!(!env.contains("CLAUDE_CENTRAL"), "{env}");
    // A chief is taught the board of the fronts by the plugin, by this variable.
    assert!(env.contains("ARGOS_CHIEF=loja"), "{env}");
    assert!(
        env.contains(&format!("ARGOS_SESSION={}", chief.key)),
        "{env}"
    );
    // only that sector: the other's chief stays shut
    assert!(
        open_named(&sessions, "base-chefe").is_none(),
        "{sessions:?}"
    );
    assert_eq!(powered(&mut c), ["loja"]);
    let file = fs::read_to_string(d.paths.home.join("empresa.json")).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&file).unwrap(),
        serde_json::json!({ PROFILE: ["loja"] })
    );
    // turning it on again opens nothing more
    assert_eq!(power(&mut c, "loja", true), None);
    let now = TestClient::current(&d.socket());
    assert_eq!(now.iter().filter(|v| v.name == "loja-chefe").count(), 1);
}

#[test]
fn turning_a_sector_off_tells_the_chief_to_write_the_desk_and_closes_it_and_no_other_session() {
    let d = TestDaemon::start(opts());
    let mut c = d.client();
    let post = c.create("loja-codigo", &d.work_str());
    let bench = c.create("bancada-um", &d.work_str());
    assert_eq!(power(&mut c, "loja", true), None);
    let sessions = c.next_sessions_within(Duration::from_secs(10), |s| {
        open_named(s, "loja-chefe").is_some_and(|v| v.pid.is_some())
    });
    let chief = open_named(&sessions, "loja-chefe").unwrap().clone();
    c.attach(&chief.key, 100, 30);
    c.wait_text(&chief.key, "args:");
    // it rests after its first turn
    write_janus(
        &d.paths.janus_dir,
        CONVERSATION,
        "waiting",
        Some("finished"),
        chief.pid.unwrap(),
    );
    assert_eq!(power(&mut c, "loja", false), None);
    c.wait_text(&chief.key, &format!("eco:{CLOSE_CHIEF}"));
    assert!(powered(&mut c).is_empty());
    // it rests after writing the desk (a turn that ended after the message): the argosd types
    // /exit, and the stand-in leaves
    write_janus_with(
        &d.paths.janus_dir,
        CONVERSATION,
        "waiting",
        Some("finished"),
        chief.pid.unwrap(),
        serde_json::Value::Null,
        &utc_in(2),
    );
    let after = c.next_sessions_within(Duration::from_secs(15), |s| {
        s.iter().any(|v| v.key == chief.key && !v.open)
    });
    assert!(view(&after, &post).open, "{after:?}");
    assert!(view(&after, &bench).open, "{after:?}");
}

#[test]
fn a_working_chief_is_told_only_once_it_rests_and_closed_only_after_that_turn() {
    // Review of #123: a message typed while the chief works waits in Claude Code's queue, and the
    // short rest between the two turns looked like the rest after it: /exit came before the desk.
    let d = TestDaemon::start(opts());
    let mut c = d.client();
    assert_eq!(power(&mut c, "loja", true), None);
    let sessions = c.next_sessions_within(Duration::from_secs(10), |s| {
        open_named(s, "loja-chefe").is_some_and(|v| v.pid.is_some())
    });
    let chief = open_named(&sessions, "loja-chefe").unwrap().clone();
    let pid = chief.pid.unwrap();
    c.attach(&chief.key, 100, 30);
    c.wait_text(&chief.key, "args:");
    write_janus(&d.paths.janus_dir, CONVERSATION, "working", None, pid);
    assert_eq!(power(&mut c, "loja", false), None);
    // Mutation: the message typed whatever the chief does -> it shows while the chief works.
    assert!(
        !c.shows_within(&chief.key, CLOSE_CHIEF, Duration::from_secs(3)),
        "told while working"
    );
    // its turn ends: now it is told, and stays open while it writes the desk
    write_janus(
        &d.paths.janus_dir,
        CONVERSATION,
        "waiting",
        Some("finished"),
        pid,
    );
    c.wait_text(&chief.key, &format!("eco:{CLOSE_CHIEF}"));
    std::thread::sleep(Duration::from_secs(2));
    assert!(view(&TestClient::current(&d.socket()), &chief.key).open);
    // the turn that wrote the desk ends: /exit
    write_janus_with(
        &d.paths.janus_dir,
        CONVERSATION,
        "waiting",
        Some("finished"),
        pid,
        serde_json::Value::Null,
        &utc_in(2),
    );
    c.next_sessions_within(Duration::from_secs(15), |s| {
        s.iter().any(|v| v.key == chief.key && !v.open)
    });
}

#[test]
fn a_sector_left_on_opens_its_chief_when_the_argosd_starts() {
    let d = TestDaemon::start(Opts {
        power_json: Some(format!(r#"{{"{PROFILE}": ["base"]}}"#)),
        ..opts()
    });
    let mut c = d.client();
    let sessions = c.next_sessions_within(Duration::from_secs(10), |s| {
        open_named(s, "base-chefe").is_some()
    });
    assert!(
        open_named(&sessions, "loja-chefe").is_none(),
        "{sessions:?}"
    );
}

#[test]
fn only_the_window_turns_a_sector_on_and_only_one_that_exists() {
    let d = TestDaemon::start(opts());
    let mut c = d.client();
    assert_eq!(
        power(&mut c, "nao-existe", true).as_deref(),
        Some("Esse setor não existe na empresa deste perfil.")
    );
    let mut s = Stranger::connect(&d.socket());
    s.send(
        2,
        Request::CompanyPower {
            profile: PROFILE.into(),
            sector: "loja".into(),
            on: true,
            nonce: String::new(),
        },
    );
    assert_eq!(
        reply_error(&s.reply(2)).as_deref(),
        Some("Só a janela do Argos liga e desliga a empresa.")
    );
    std::thread::sleep(Duration::from_millis(500));
    let now = TestClient::current(&d.socket());
    assert!(open_named(&now, "loja-chefe").is_none(), "{now:?}");
}

/// `secs` from now in UTC, as Janus writes a time.
fn utc_in(secs: i64) -> String {
    let at = (now_ms() as i64 / 1000 + secs).to_string();
    let linux = Command::new("date")
        .args(["-u", "-d", &format!("@{at}"), "+%Y-%m-%dT%H:%M:%SZ"])
        .output()
        .unwrap();
    let out = if linux.status.success() {
        linux
    } else {
        Command::new("date")
            .args(["-u", "-r", &at, "+%Y-%m-%dT%H:%M:%SZ"])
            .output()
            .unwrap()
    };
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// A morning `secs` from now, in seconds after local midnight.
fn morning_in(secs: i64) -> i64 {
    let out = Command::new("date").arg("+%z").output().unwrap();
    let z = String::from_utf8(out.stdout).unwrap();
    let z = z.trim();
    let sign = if z.starts_with('-') { -1 } else { 1 };
    let offset =
        sign * (z[1..3].parse::<i64>().unwrap() * 3600 + z[3..5].parse::<i64>().unwrap() * 60);
    (now_ms() as i64 / 1000 + offset + secs).rem_euclid(86_400)
}

#[test]
fn a_posts_occupant_is_reborn_in_the_morning_and_a_task_is_not() {
    let d = TestDaemon::start(Opts {
        central_morning: Some(morning_in(2)),
        ..opts()
    });
    let mut c = d.client();
    let post = c.create("loja-codigo", &d.work_str());
    let task = c.create("tarefa-um", &d.work_str());
    assert_eq!(
        reply_error(&c.request(Request::CompanyHang {
            key: task.clone(),
            by: post.clone(),
        })),
        None
    );
    let sessions = c.next_sessions_within(Duration::from_secs(10), |s| {
        [&post, &task]
            .iter()
            .all(|k| s.iter().any(|v| &v.key == *k && v.pid.is_some()))
    });
    let (post_pid, task_pid) = (
        view(&sessions, &post).pid.unwrap(),
        view(&sessions, &task).pid.unwrap(),
    );
    write_janus(
        &d.paths.janus_dir,
        CONVERSATION,
        "waiting",
        Some("finished"),
        post_pid,
    );
    write_janus(
        &d.paths.janus_dir,
        OTHER,
        "waiting",
        Some("finished"),
        task_pid,
    );
    let renewed = c.next_sessions_within(Duration::from_secs(15), |s| {
        s.iter()
            .any(|v| v.key == post && v.open && v.pid.is_some_and(|p| p != post_pid))
    });
    // the reborn stand-in writes its arguments as it starts
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !fs::read(d.work().join("argv-loja-codigo.bin"))
        .is_ok_and(|a| String::from_utf8_lossy(&a).contains(WAKE_POST))
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(100));
    }
    // its line was in a sector folder already: it stays there
    assert_eq!(view(&renewed, &post).cwd, d.work_str());
    let task_now = view(&renewed, &task);
    assert!(
        task_now.open && task_now.pid == Some(task_pid),
        "{task_now:?}"
    );
    assert_eq!(
        d.argv("loja-codigo"),
        [
            "-n",
            "loja-codigo",
            "--model",
            "modelo-inventado-2",
            "--effort",
            "xhigh",
            "--",
            WAKE_POST,
        ]
    );
}

/// The same company with the `loja` sector in a folder of its own, under the profile's root.
const COMPANY_APART: &str = r#"{
  "perfil-teste": {
    "setores": [
      {"id": "loja", "rotulo": "A loja", "pastas": ["{root}/work/loja"],
       "postos": [{"nome": "loja-chefe", "cargo": "chefe"}, {"nome": "loja-codigo", "cargo": "codigo"}]}
    ],
    "cargos": {"codigo": {"modelo": "modelo-inventado-2", "esforco": "xhigh"}}
  }
}"#;

#[test]
fn a_posts_occupant_outside_its_sector_folders_is_reborn_in_the_first_of_them() {
    let d = TestDaemon::start(Opts {
        central_morning: Some(morning_in(2)),
        company_json: Some(COMPANY_APART.into()),
        ..opts()
    });
    let sector = d.work().join("loja");
    fs::create_dir(&sector).unwrap();
    let mut c = d.client();
    let post = c.create("loja-codigo", &d.work_str());
    let sessions = c.next_sessions_within(Duration::from_secs(10), |s| {
        s.iter().any(|v| v.key == post && v.pid.is_some())
    });
    let post_pid = view(&sessions, &post).pid.unwrap();
    write_janus(
        &d.paths.janus_dir,
        CONVERSATION,
        "waiting",
        Some("finished"),
        post_pid,
    );
    c.next_sessions_within(Duration::from_secs(10), |s| {
        s.iter()
            .any(|v| v.key == post && v.claude_session_id.as_deref() == Some(CONVERSATION))
    });
    let renewed = c.next_sessions_within(Duration::from_secs(15), |s| {
        s.iter()
            .any(|v| v.key == post && v.open && v.pid.is_some_and(|p| p != post_pid))
    });
    let now = view(&renewed, &post);
    // Mutation: the line reopened in its own folder -> the perfis hook loads no role there.
    assert_eq!(now.cwd, sector.display().to_string(), "{now:?}");
    // the conversation it held lives under the folder it left: no resume of it from here
    assert_ne!(
        now.claude_session_id.as_deref(),
        Some(CONVERSATION),
        "{now:?}"
    );
    // the stand-in writes its arguments in the folder it starts in
    let argv = sector.join("argv-loja-codigo.bin");
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !fs::read(&argv).is_ok_and(|a| String::from_utf8_lossy(&a).contains(WAKE_POST))
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(
        String::from_utf8_lossy(&fs::read(&argv).unwrap()).contains(WAKE_POST),
        "the reborn post did not start in the sector folder"
    );
    let file = fs::read_to_string(d.paths.home.join("sessions.json")).unwrap();
    assert!(
        file.contains(&format!("\"cwd\":\"{}\"", sector.display())),
        "{file}"
    );
}

/// A program that is not the window: `nc` on the socket, so its peer is not this test program.
struct Stranger {
    child: Child,
    stdin: ChildStdin,
    rx: mpsc::Receiver<String>,
}

impl Stranger {
    fn connect(sock: &Path) -> Stranger {
        let mut child = Command::new("nc")
            .arg("-U")
            .arg(sock)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("nc on the PATH");
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut s = Stranger { child, stdin, rx };
        s.send(
            1,
            Request::Hello {
                version: PROTOCOL_VERSION,
            },
        );
        assert_eq!(reply_error(&s.reply(1)), None);
        s
    }

    fn send(&mut self, id: u64, request: Request) {
        self.stdin
            .write_all(proto::encode(&ClientLine { id, request }).as_bytes())
            .unwrap();
    }

    fn reply(&mut self, id: u64) -> Message {
        loop {
            let line = self
                .rx
                .recv_timeout(Duration::from_secs(5))
                .expect("a reply");
            if let Ok(m) = serde_json::from_str::<Message>(&line)
                && matches!(m, Message::Reply { id: i, .. } if i == id)
            {
                return m;
            }
        }
    }
}

impl Drop for Stranger {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// Six sectors, each with its chief in the work folder, for the start's waves.
fn six_sectors() -> String {
    let sectors: Vec<String> = (1..=6)
        .map(|n| {
            format!(
                r#"{{"id": "s{n}", "pastas": ["{{root}}/work"], "postos": [{{"nome": "s{n}-chefe", "cargo": "chefe"}}]}}"#
            )
        })
        .collect();
    format!(
        r#"{{"{PROFILE}": {{"setores": [{}], "cargos": {{"chefe": {{"modelo": "modelo-inventado-1"}}}}}}}}"#,
        sectors.join(",")
    )
}

fn chiefs_open(sessions: &[SessionView]) -> Vec<String> {
    let mut open: Vec<String> = sessions
        .iter()
        .filter(|v| v.open && v.name.ends_with("-chefe"))
        .map(|v| v.name.clone())
        .collect();
    open.sort();
    open
}

#[test]
fn chiefs_at_start_open_three_at_a_time() {
    // 22:50:46-48 on 29/11: the start opened six chiefs at once, outside the waves, while the
    // sessions of the last life were still dying. They queue now, three starting at a time.
    let d = TestDaemon::start(Opts {
        company_json: Some(six_sectors()),
        power_json: Some(format!(
            r#"{{"{PROFILE}": ["s1", "s2", "s3", "s4", "s5", "s6"]}}"#
        )),
        ..opts()
    });
    let mut c = d.client();
    let first = c.next_sessions_within(Duration::from_secs(10), |s| chiefs_open(s).len() == 3);
    assert_eq!(chiefs_open(&first), ["s1-chefe", "s2-chefe", "s3-chefe"]);
    // With the real 30 s to settle and no record, the next three wait the whole test.
    std::thread::sleep(Duration::from_millis(1_500));
    let later = TestClient::current(&d.socket());
    assert_eq!(chiefs_open(&later).len(), 3, "{later:?}");
}

#[test]
fn chiefs_at_start_wait_for_the_awake_cap() {
    // His decision of 03/12 (pending 56d3f725) let a single row a wake, a message, a reminder or
    // a talk calls past the 20 awake; the chiefs the start opens keep the cap, as a "Retomar
    // todas" does. With the cap at 1, the first chief opens and the second waits, though the
    // three starting have room.
    let d = TestDaemon::start(Opts {
        company_json: Some(six_sectors()),
        power_json: Some(format!(r#"{{"{PROFILE}": ["s1", "s2"]}}"#)),
        waves_settle_ms: Some(300),
        waves_awake_max: Some(1),
        ..opts()
    });
    let mut c = d.client();
    let first = c.next_sessions_within(Duration::from_secs(10), |s| !chiefs_open(s).is_empty());
    assert_eq!(chiefs_open(&first), ["s1-chefe"]);
    std::thread::sleep(Duration::from_millis(1_500));
    let later = TestClient::current(&d.socket());
    assert_eq!(chiefs_open(&later), ["s1-chefe"], "{later:?}");
}

#[test]
fn a_chief_of_a_sector_turned_off_leaves_the_queue() {
    let d = TestDaemon::start(Opts {
        company_json: Some(six_sectors()),
        power_json: Some(format!(
            r#"{{"{PROFILE}": ["s1", "s2", "s3", "s4", "s5", "s6"]}}"#
        )),
        waves_settle_ms: Some(1_000),
        ..opts()
    });
    let mut c = d.client();
    c.next_sessions_within(Duration::from_secs(10), |s| chiefs_open(s).len() >= 3);
    assert_eq!(power(&mut c, "s6", false), None);
    c.next_sessions_within(Duration::from_secs(10), |s| chiefs_open(s).len() == 5);
    std::thread::sleep(Duration::from_millis(2_500));
    let later = TestClient::current(&d.socket());
    assert_eq!(
        chiefs_open(&later),
        ["s1-chefe", "s2-chefe", "s3-chefe", "s4-chefe", "s5-chefe"]
    );
}

/// One closed row, `linha`, with an invented conversation, in the work folder.
fn paused_row() -> String {
    let mut before = argos_core::registry::Registry::default();
    before
        .add("linha".into(), "linha", "{root}/work", 10)
        .unwrap();
    before.link("linha", CONVERSATION);
    before.to_json()
}

#[test]
fn the_resume_of_a_pause_from_the_start_opens_its_chiefs_through_the_queue() {
    // The path of `pause_resume` when the pause was on disk at the start: the chiefs it opens go
    // through the queue too, three starting at a time.
    let d = TestDaemon::start(Opts {
        company_json: Some(six_sectors()),
        power_json: Some(format!(
            r#"{{"{PROFILE}": ["s1", "s2", "s3", "s4", "s5", "s6"]}}"#
        )),
        // A pause with nothing in it ends at the start: one row it closed keeps it.
        sessions_json: Some(paused_row()),
        paused_json: Some(r#"{"v":1,"at":5,"frozen":[],"closed":["linha"]}"#.into()),
        ..opts()
    });
    let mut c = d.client();
    std::thread::sleep(Duration::from_millis(800));
    assert!(
        chiefs_open(&TestClient::current(&d.socket())).is_empty(),
        "the pause holds"
    );
    assert_eq!(
        reply_error(&c.request(Request::PauseResume {
            nonce: String::new()
        })),
        None
    );
    let first = c.next_sessions_within(Duration::from_secs(10), |s| chiefs_open(s).len() == 3);
    assert_eq!(chiefs_open(&first), ["s1-chefe", "s2-chefe", "s3-chefe"]);
    std::thread::sleep(Duration::from_millis(1_500));
    assert_eq!(chiefs_open(&TestClient::current(&d.socket())).len(), 3);
}

#[test]
fn a_company_file_that_does_not_read_keeps_the_chiefs_in_the_queue() {
    // Review of #238: a failed read of empresa.json dropped every chief waiting, with no word.
    let d = TestDaemon::start(Opts {
        company_json: Some(six_sectors()),
        power_json: Some(format!(
            r#"{{"{PROFILE}": ["s1", "s2", "s3", "s4", "s5"]}}"#
        )),
        waves_settle_ms: Some(1_000),
        ..opts()
    });
    let mut c = d.client();
    c.next_sessions_within(Duration::from_secs(10), |s| chiefs_open(s).len() >= 3);
    fs::write(d.paths.home.join("empresa.json"), "{ não é json").unwrap();
    c.next_sessions_within(Duration::from_secs(10), |s| chiefs_open(s).len() == 5);
}
