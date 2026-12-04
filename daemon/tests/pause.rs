//! The pause on the argosd binary's code: what runs freezes (SIGSTOP down its tree), what rests
//! closes by `/exit`, and the resume thaws the frozen rows at once and sends the closed ones
//! through the waves. Only the window pauses and resumes.

mod support;

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use argos_core::janus::Activity;
use argos_core::pause::{self, Paused};
use argos_core::proto::{Message, PausedAs, Request, SessionView};
use argos_core::registry::Registry;
use support::{
    Opts, TIMEOUT, TestClient, TestDaemon, alive, comes_true_within, reply_error,
    resume_everything, view, write_janus,
};

const A: &str = "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17";
const B: &str = "0b5c1a1e-2f3d-4e5f-8a9b-0c1d2e3f4a5b";
const C: &str = "7d3e2c1b-4a5f-4b6c-8d7e-9f0a1b2c3d4e";

/// Every process a pause in `home` stopped is killed when the test ends, passed or failed: a
/// stopped process outlives the test otherwise.
struct Reap(PathBuf);

impl Drop for Reap {
    fn drop(&mut self) {
        let Ok(text) = fs::read_to_string(self.0.join("paused.json")) else {
            return;
        };
        for f in pause::lenient(&text, 0)
            .map(|p| p.frozen)
            .unwrap_or_default()
        {
            for (pid, _) in f.procs {
                if let Some(pid) = pause::signalable(pid) {
                    // SAFETY: a plain kill(2) of a process this test's argosd stopped.
                    unsafe { libc::kill(pid, libc::SIGKILL) };
                }
            }
        }
    }
}

/// A daemon whose sessions' zsh stays above the program, as on his Mac: there `claude` is the
/// perfis shell function, so zsh does not `exec` it, and runs it as a job in a group of its own.
fn start(opts: Opts) -> TestDaemon {
    let d = TestDaemon::start(Opts { zsh: true, ..opts });
    let rc = d.paths.user_home.join(".zshrc");
    let mut text = fs::read_to_string(&rc).unwrap();
    let fake = d.paths.claude.clone();
    text.push_str(&format!("function {fake} {{ command {fake} \"$@\"; }}\n"));
    fs::write(&rc, text).unwrap();
    d
}

fn reap(d: &TestDaemon) -> Reap {
    Reap(d.paths.home.clone())
}

/// Whether `ps` says the process is stopped (`T`).
fn stopped(pid: u32) -> bool {
    let out = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .expect("ps runs");
    String::from_utf8_lossy(&out.stdout)
        .trim_start()
        .starts_with('T')
}

fn wait_activity(c: &mut TestClient, key: &str, activity: Activity) {
    c.next_sessions(|s| {
        s.iter()
            .any(|v| v.key == key && v.activity == Some(activity))
    });
}

/// A session at rest, as Janus says it.
fn idle(d: &TestDaemon, c: &mut TestClient, name: &str, id: &str) -> (String, u32) {
    let (key, pid) = c.start_session(name, &d.work_str());
    write_janus(&d.paths.janus_dir, id, "waiting", Some("finished"), pid);
    wait_activity(c, &key, Activity::Idle);
    (key, pid)
}

/// A session at work, with a child of its own (another program it started); its pid and the
/// child's.
fn working(d: &TestDaemon, c: &mut TestClient, name: &str, id: &str) -> (String, u32, u32) {
    let (key, pid) = c.start_session(name, &d.work_str());
    // The text and its Enter apart, so the box is known empty after it.
    c.input(&key, "inner");
    c.input(&key, "\r");
    c.wait_text(&key, "inner:");
    let screen = String::from_utf8_lossy(&c.attach(&key, 0, 0)).into_owned();
    let inner = screen
        .split("inner:")
        .nth(1)
        .and_then(|rest| rest.split(|ch: char| !ch.is_ascii_digit()).next())
        .and_then(|n| n.parse().ok())
        .expect("the inner pid");
    write_janus(&d.paths.janus_dir, id, "working", None, pid);
    wait_activity(c, &key, Activity::Working);
    (key, pid, inner)
}

fn pause(c: &mut TestClient) -> Option<String> {
    reply_error(&c.request(Request::Pause {
        nonce: String::new(),
    }))
}

fn resume(c: &mut TestClient) -> Option<String> {
    reply_error(&c.request(Request::PauseResume {
        nonce: String::new(),
    }))
}

fn on_disk(d: &TestDaemon) -> Option<Paused> {
    fs::read_to_string(d.paths.home.join("paused.json"))
        .ok()
        .map(|t| Paused::from_json(&t).expect("the file reads whole"))
}

fn registry_on_disk(d: &TestDaemon) -> Registry {
    Registry::from_json(&fs::read_to_string(d.paths.home.join("sessions.json")).unwrap()).unwrap()
}

fn rail(d: &TestDaemon) -> Vec<SessionView> {
    TestClient::current(&d.socket())
}

fn paused_as(d: &TestDaemon, key: &str) -> Option<PausedAs> {
    view(&rail(d), key).paused
}

/// The next pause message this client gets.
fn next_pause(c: &mut TestClient) -> (Option<i64>, bool, Option<String>) {
    match c.next_matching(|m| matches!(m, Message::Pause { .. }), TIMEOUT) {
        Message::Pause {
            since,
            available,
            said,
        } => (since, available, said),
        _ => unreachable!(),
    }
}

/// The first pause message that says it is over.
fn pause_ended(c: &mut TestClient) -> (Option<i64>, bool, Option<String>) {
    loop {
        let m = next_pause(c);
        if m.0.is_none() {
            return m;
        }
    }
}

#[test]
fn what_works_freezes_and_what_rests_closes() {
    let d = start(Opts::default());
    let _reap = reap(&d);
    let mut c = d.client();
    // Right after the hello: no pause, and this system can pause.
    assert_eq!(next_pause(&mut c), (None, true, None));
    let (rests, _) = idle(&d, &mut c, "parada", A);
    let (works, pid, child) = working(&d, &mut c, "ativa", B);

    assert_eq!(pause(&mut c), None);
    c.wait_text(&rests, "/exit");
    assert!(comes_true_within(TIMEOUT, || {
        let r = rail(&d);
        let v = view(&r, &rests);
        !v.open && v.paused == Some(PausedAs::Closed)
    }));
    assert!(comes_true_within(TIMEOUT, || stopped(pid) && stopped(child)));
    let r = rail(&d);
    let v = view(&r, &works);
    assert!(v.open, "a frozen row stays open");
    assert_eq!(v.paused, Some(PausedAs::Frozen));
    let (since, available, said) = next_pause(&mut c);
    assert!(since.is_some() && available);
    assert!(said.unwrap().starts_with("Pausado desde "));

    let file = d.paths.home.join("paused.json");
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let p = on_disk(&d).unwrap();
    let frozen = p.frozen.iter().find(|f| f.key == works).expect("it froze");
    let pids: Vec<u32> = frozen.procs.iter().map(|(p, _)| *p).collect();
    assert!(pids.contains(&pid) && pids.contains(&child), "{pids:?}");
    assert!(frozen.note, "it was at work");
    assert_eq!(p.closed, vec![rests.clone()]);
    let on = registry_on_disk(&d);
    assert!(on.get(&rests).unwrap().paused);
    assert!(!on.get(&works).unwrap().paused);

    // The resume: the frozen row goes on at once, the closed one comes back through the waves.
    assert_eq!(resume(&mut c), None);
    assert!(comes_true_within(TIMEOUT, || !stopped(pid) && !stopped(child)));
    assert!(!file.exists());
    let (since, _, said) = pause_ended(&mut c);
    assert_eq!(since, None);
    assert_eq!(
        said.as_deref(),
        Some("Retomando: 1 voltou, 1 na fila das ondas.")
    );
    c.next_sessions_within(Duration::from_secs(5), |s| {
        s.iter()
            .any(|v| v.key == rests && v.open && v.paused.is_none())
    });
    c.attach(&rests, 0, 0);
    c.wait_text(&rests, &format!("args:--resume {A} -n parada"));
    assert!(!registry_on_disk(&d).get(&rests).unwrap().paused);
    // The row that was at work reads where it was, once it rests.
    write_janus(&d.paths.janus_dir, B, "waiting", Some("finished"), pid);
    c.wait_text(&works, "O Argos pausou esta sessão das ");
    c.wait_text(&works, "Confira o que ficou antes de repetir.");
}

#[test]
fn a_second_pause_changes_nothing_and_a_resume_with_none_answers() {
    let d = start(Opts::default());
    let _reap = reap(&d);
    let mut c = d.client();
    assert_eq!(resume(&mut c), None);
    assert!(!d.paths.home.join("paused.json").exists());
    let (_, pid, _) = working(&d, &mut c, "ativa", B);
    assert_eq!(pause(&mut c), None);
    assert!(comes_true_within(TIMEOUT, || stopped(pid)));
    let first = fs::read_to_string(d.paths.home.join("paused.json")).unwrap();
    assert_eq!(pause(&mut c), None);
    assert_eq!(
        fs::read_to_string(d.paths.home.join("paused.json")).unwrap(),
        first
    );
    assert_eq!(resume(&mut c), None);
    assert!(comes_true_within(TIMEOUT, || !stopped(pid)));
}

#[test]
fn only_the_window_pauses_and_resumes() {
    let d = start(Opts::default());
    let _reap = reap(&d);
    let mut c = d.client();
    let (key, pid, _) = working(&d, &mut c, "ativa", B);
    for request in [
        Request::Pause {
            nonce: "outro".into(),
        },
        Request::PauseResume {
            nonce: "outro".into(),
        },
        Request::PauseResumeOne {
            key: key.clone(),
            nonce: "outro".into(),
        },
    ] {
        assert_eq!(
            reply_error(&c.request_as_is(request)),
            Some(pause::ONLY_WINDOW.to_string())
        );
    }
    std::thread::sleep(Duration::from_millis(300));
    assert!(!stopped(pid));
    assert!(!d.paths.home.join("paused.json").exists());
}

#[test]
fn a_paused_row_takes_no_command_no_end_no_rename_and_no_keys() {
    let d = start(Opts::default());
    let _reap = reap(&d);
    let mut c = d.client();
    let (key, pid, _) = working(&d, &mut c, "ativa", B);
    assert_eq!(pause(&mut c), None);
    assert!(comes_true_within(TIMEOUT, || stopped(pid)));
    let paused = Some(pause::PAUSED.to_string());
    assert_eq!(
        reply_error(&c.request(Request::Command {
            key: key.clone(),
            text: "/effort high".into(),
        })),
        paused
    );
    assert_eq!(
        reply_error(&c.request(Request::End {
            key: key.clone(),
            force: false,
        })),
        paused
    );
    assert_eq!(
        reply_error(&c.request(Request::Rename {
            key: key.clone(),
            name: "outra".into(),
        })),
        paused
    );
    // A key he types into a frozen row goes nowhere: read whole on the way back, it would run.
    c.input(&key, "perdida\r");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(resume(&mut c), None);
    assert!(comes_true_within(TIMEOUT, || !stopped(pid)));
    c.input(&key, "depois\r");
    c.wait_text(&key, "eco:depois");
    let screen = String::from_utf8_lossy(&c.attach(&key, 0, 0)).into_owned();
    assert!(!screen.contains("eco:perdida"), "{screen}");
    assert_eq!(view(&rail(&d), &key).name, "ativa");
}

#[test]
fn a_message_for_a_frozen_row_waits_for_the_resume() {
    let d = start(Opts::default());
    let _reap = reap(&d);
    let mut c = d.client();
    let (to, pid, _) = working(&d, &mut c, "ativa", B);
    assert_eq!(pause(&mut c), None);
    assert!(comes_true_within(TIMEOUT, || stopped(pid)));
    // A session opened during the pause is not in it, and sends from inside itself.
    let (by, _) = c.start_session("quem-manda", &d.work_str());
    assert_eq!(paused_as(&d, &by), None);
    let file = d.paths.home.join("recado.txt");
    fs::write(&file, "Um recado inventado.").unwrap();
    c.input(
        &by,
        &format!(
            "send {} {} {by} ativa {}\r",
            env!("CARGO_BIN_EXE_argosd"),
            d.paths.home.display(),
            file.display()
        ),
    );
    c.wait_text(&by, "send-exit:0");
    let out = fs::read_to_string(format!("{}.out", file.display())).unwrap();
    assert_eq!(out.trim_end(), pause::kept("ativa"));
    assert_eq!(view(&rail(&d), &to).mail, 1);
    // Resting while frozen changes nothing: nothing is typed into a stopped process.
    write_janus(&d.paths.janus_dir, B, "waiting", Some("finished"), pid);
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(view(&rail(&d), &to).mail, 1);
    assert_eq!(resume(&mut c), None);
    c.wait_text(&to, "Recado de quem-manda");
    c.wait_text(&to, "Um recado inventado.");
}

#[test]
fn an_end_with_force_thaws_the_row_before_it_hangs_up() {
    let d = start(Opts::default());
    let _reap = reap(&d);
    let mut c = d.client();
    let (key, pid, child) = working(&d, &mut c, "ativa", B);
    let (other, other_pid, _) = working(&d, &mut c, "outra", C);
    assert_eq!(pause(&mut c), None);
    assert!(comes_true_within(TIMEOUT, || stopped(pid) && stopped(other_pid)));
    assert_eq!(
        reply_error(&c.request(Request::End {
            key: key.clone(),
            force: true,
        })),
        None
    );
    assert!(comes_true_within(TIMEOUT, || !alive(pid)), "it never ended");
    assert!(!stopped(child) || !alive(child));
    let r = rail(&d);
    assert!(!view(&r, &key).open);
    assert_eq!(view(&r, &key).paused, None, "it left the pause");
    let p = on_disk(&d).unwrap();
    assert!(p.frozen.iter().all(|f| f.key != key));
    assert!(p.frozen.iter().any(|f| f.key == other));
    assert_eq!(resume(&mut c), None);
}

#[test]
fn a_row_he_types_in_after_its_exit_freezes_instead() {
    let d = start(Opts::default());
    let _reap = reap(&d);
    let mut c = d.client();
    let (key, pid) = c.start_session("teimosa", &d.work_str());
    // A Claude Code that does not close on `/exit`; the text and its Enter apart, so the box is
    // known empty after it.
    c.input(&key, "stubborn");
    c.input(&key, "\r");
    write_janus(&d.paths.janus_dir, A, "waiting", Some("finished"), pid);
    wait_activity(&mut c, &key, Activity::Idle);
    assert_eq!(pause(&mut c), None);
    c.wait_text(&key, "exit-ignored");
    // His key, before the ten seconds: it is not killed, it freezes.
    c.input(&key, "x");
    assert!(comes_true_within(Duration::from_secs(5), || stopped(pid)));
    let r = rail(&d);
    assert!(view(&r, &key).open);
    assert_eq!(view(&r, &key).paused, Some(PausedAs::Frozen));
    assert_eq!(resume(&mut c), None);
    assert!(comes_true_within(TIMEOUT, || !stopped(pid)));
}

#[test]
fn retomar_todas_leaves_the_paused_rows_and_the_waves_wait_for_the_resume() {
    let d = start(Opts::default());
    let _reap = reap(&d);
    let mut c = d.client();
    // A row he closed before the pause, and one the pause closes.
    let (closed, _) = idle(&d, &mut c, "fechada", C);
    assert_eq!(
        reply_error(&c.request(Request::End {
            key: closed.clone(),
            force: false,
        })),
        None
    );
    c.next_sessions(|s| s.iter().any(|v| v.key == closed && !v.open));
    let (rests, _) = idle(&d, &mut c, "parada", A);
    assert_eq!(pause(&mut c), None);
    c.next_sessions(|s| s.iter().any(|v| v.key == rests && !v.open));
    assert_eq!(reply_error(&resume_everything(&mut c)), None);
    std::thread::sleep(Duration::from_millis(800));
    let r = rail(&d);
    assert!(!view(&r, &closed).open, "the waves wait for the resume");
    assert!(view(&r, &closed).queued);
    assert!(!view(&r, &rests).open && !view(&r, &rests).queued);
    assert_eq!(view(&r, &rests).paused, Some(PausedAs::Closed));
    assert_eq!(resume(&mut c), None);
    c.next_sessions_within(Duration::from_secs(5), |s| {
        [&closed, &rests]
            .iter()
            .all(|k| s.iter().any(|v| &v.key == *k && v.open))
    });
}

#[test]
fn resuming_one_row_leaves_the_others_paused_and_the_last_ends_the_pause() {
    let d = start(Opts::default());
    let _reap = reap(&d);
    let mut c = d.client();
    let (rests, _) = idle(&d, &mut c, "parada", A);
    let (works, pid, _) = working(&d, &mut c, "ativa", B);
    assert_eq!(pause(&mut c), None);
    c.next_sessions(|s| s.iter().any(|v| v.key == rests && !v.open));
    assert!(comes_true_within(TIMEOUT, || stopped(pid)));
    let one = |c: &mut TestClient, key: &str| {
        reply_error(&c.request(Request::PauseResumeOne {
            key: key.into(),
            nonce: String::new(),
        }))
    };
    assert_eq!(one(&mut c, &works), None);
    assert!(comes_true_within(TIMEOUT, || !stopped(pid)));
    assert_eq!(paused_as(&d, &works), None);
    assert_eq!(paused_as(&d, &rests), Some(PausedAs::Closed));
    assert!(d.paths.home.join("paused.json").exists());
    assert_eq!(one(&mut c, &rests), None);
    c.next_sessions_within(Duration::from_secs(5), |s| {
        s.iter().any(|v| v.key == rests && v.open)
    });
    assert!(!d.paths.home.join("paused.json").exists());
    assert_eq!(pause_ended(&mut c).0, None);
}

#[test]
fn a_pause_on_disk_holds_across_a_restart_and_its_trees_go() {
    let mut d = start(Opts {
        central: true,
        table: Some("padrao\tworkspace\n".into()),
        ..Opts::default()
    });
    let _reap = reap(&d);
    let mut c = d.client();
    let centrals = c.next_sessions(|s| s.iter().any(|v| v.central && v.open && v.pid.is_some()));
    let central = centrals.iter().find(|v| v.central).unwrap();
    let (central_key, central_pid) = (central.key.clone(), central.pid.unwrap());
    let (rests, _) = idle(&d, &mut c, "parada", A);
    let (works, pid, child) = working(&d, &mut c, "ativa", B);
    assert_eq!(pause(&mut c), None);
    assert!(comes_true_within(TIMEOUT, || stopped(pid) && stopped(central_pid)));
    assert_eq!(paused_as(&d, &central_key), Some(PausedAs::Frozen));
    c.next_sessions(|s| s.iter().any(|v| v.key == rests && !v.open));
    drop(c);

    d.restart();
    // The trees the pause stopped are continued, and go with the hang-up they kept.
    assert!(
        comes_true_within(Duration::from_secs(5), || !alive(pid)
            && !alive(central_pid)
            && !alive(child)),
        "a stopped tree outlived the restart"
    );
    let mut c = d.client();
    let (since, _, _) = next_pause(&mut c);
    assert!(since.is_some(), "the pause holds");
    std::thread::sleep(Duration::from_millis(800));
    let r = rail(&d);
    for key in [&central_key, &rests, &works] {
        let v = view(&r, key);
        assert!(!v.open, "{key} opened during the pause");
        assert_eq!(v.paused, Some(PausedAs::Closed), "{key}");
    }
    let p = on_disk(&d).unwrap();
    assert!(p.frozen.is_empty());
    let closed: HashSet<&String> = p.closed.iter().collect();
    assert_eq!(closed, HashSet::from([&central_key, &rests, &works]));
    assert_eq!(resume(&mut c), None);
    c.next_sessions_within(Duration::from_secs(10), |s| {
        s.iter()
            .any(|v| v.key == central_key && v.open && v.paused.is_none())
    });
}

#[test]
fn a_file_that_does_not_read_is_set_aside_and_its_processes_continued() {
    let mut sleeper = Command::new("/bin/sleep").arg("30").spawn().unwrap();
    let pid = sleeper.id();
    // SAFETY: a plain kill(2) on the child this test started.
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGSTOP) };
    assert!(comes_true_within(TIMEOUT, || stopped(pid)));
    let start = argosd::process_started(pid).expect("a start");
    // Of a newer argosd: another version and a field this one does not know.
    let text = format!(
        r#"{{"v":99,"at":5,"more":1,"frozen":[{{"key":"k","note":true,"procs":[[{pid},{start}]]}}],"closed":[]}}"#
    );
    let d = TestDaemon::start(Opts {
        paused_json: Some(text),
        ..Opts::default()
    });
    assert!(comes_true_within(TIMEOUT, || !stopped(pid)));
    let aside: Vec<PathBuf> = fs::read_dir(&d.paths.home)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("paused.json.bad-")
        })
        .collect();
    assert_eq!(aside.len(), 1, "set aside once");
    sleeper.kill().unwrap();
    sleeper.wait().unwrap();
}
