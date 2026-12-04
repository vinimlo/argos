//! The work queue's `fundo` class through `argosd vaga`, against a real argosd: one background job
//! at a time, a repeat joins the one waiting, a slot whose process died comes back, the list says
//! who holds and who waits, and with no argosd the command runs anyway.

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use argos_core::proto::{Message, Request};
use support::{Opts, TestDaemon, cli, comes_true_within, reply_error};

fn home(d: &TestDaemon) -> PathBuf {
    d.socket().parent().unwrap().to_path_buf()
}

/// `argosd vaga <args>` in the background, against the argosd of `home`.
fn vaga(home: &Path, args: &[&str]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_argosd"))
        .arg("vaga")
        .args(args)
        .env_clear()
        .env("HOME", home)
        .env("ARGOS_HOME", home)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the argosd binary runs")
}

fn finish(child: Child) -> (Option<i32>, String) {
    let out = child.wait_with_output().unwrap();
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.code(), text)
}

/// A job that marks its start and its end in `log`, holding its slot `secs` in between.
fn job(log: &Path, name: &str, secs: &str) -> String {
    let log = log.display();
    format!("echo start-{name} >> {log}; sleep {secs}; echo end-{name} >> {log}")
}

fn lines(log: &Path) -> Vec<String> {
    fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

#[test]
fn one_background_job_at_a_time() {
    let d = TestDaemon::start(Opts::default());
    let home = home(&d);
    let log = d.work().join("ordem.log");
    let a = vaga(
        &home,
        &[
            "fundo",
            "--chave",
            "a",
            "--",
            "/bin/sh",
            "-c",
            &job(&log, "a", "1"),
        ],
    );
    assert!(comes_true_within(Duration::from_secs(10), || !lines(&log).is_empty()));
    let b = vaga(
        &home,
        &[
            "fundo",
            "--chave",
            "b",
            "--",
            "/bin/sh",
            "-c",
            &job(&log, "b", "0"),
        ],
    );
    let (code_a, _) = finish(a);
    let (code_b, said_b) = finish(b);
    assert_eq!((code_a, code_b), (Some(0), Some(0)), "{said_b}");
    // b started only after a gave its slot back.
    assert_eq!(lines(&log), ["start-a", "end-a", "start-b", "end-b"]);
    assert!(said_b.contains("na fila, 0 na frente"), "{said_b}");
}

#[test]
fn a_repeat_joins_the_same_job_waiting() {
    let d = TestDaemon::start(Opts::default());
    let home = home(&d);
    let log = d.work().join("ordem.log");
    let holder = vaga(
        &home,
        &[
            "fundo",
            "--chave",
            "x",
            "--",
            "/bin/sh",
            "-c",
            &job(&log, "x", "2"),
        ],
    );
    assert!(comes_true_within(Duration::from_secs(10), || !lines(&log).is_empty()));
    let first = vaga(
        &home,
        &[
            "fundo",
            "--chave",
            "k",
            "--",
            "/bin/sh",
            "-c",
            &job(&log, "k1", "0"),
        ],
    );
    assert!(comes_true_within(Duration::from_secs(10), || {
        cli(&home, &["fila"]).1.contains("na fila: k")
    }));
    let (code, said) = cli(
        &home,
        &[
            "vaga",
            "fundo",
            "--chave",
            "k",
            "--",
            "/bin/sh",
            "-c",
            &job(&log, "k2", "0"),
        ],
    );
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("já na fila (k)"), "{said}");
    finish(holder);
    finish(first);
    assert_eq!(lines(&log), ["start-x", "end-x", "start-k1", "end-k1"]);
}

#[test]
fn a_slot_whose_process_died_comes_back() {
    let d = TestDaemon::start(Opts::default());
    let home = home(&d);
    let pid_file = d.work().join("job.pid");
    let log = d.work().join("ordem.log");
    let script = format!("echo $$ > {}; exec sleep 60", pid_file.display());
    let mut holder = vaga(&home, &["fundo", "--", "/bin/sh", "-c", &script]);
    assert!(comes_true_within(Duration::from_secs(10), || pid_file.exists()));
    // The wrapper dies, and the job goes on: the slot is still the job's.
    holder.kill().unwrap();
    holder.wait().unwrap();
    let next = vaga(
        &home,
        &["fundo", "--", "/bin/sh", "-c", &job(&log, "next", "0")],
    );
    std::thread::sleep(Duration::from_millis(1_500));
    assert!(
        lines(&log).is_empty(),
        "the job of the dead wrapper still runs"
    );
    // The job dies: its slot is back within five seconds.
    let pid = fs::read_to_string(&pid_file).unwrap().trim().to_string();
    Command::new("/bin/kill")
        .args(["-9", &pid])
        .status()
        .unwrap();
    assert!(comes_true_within(Duration::from_secs(5), || {
        lines(&log).contains(&"end-next".to_string())
    }));
    assert_eq!(finish(next).0, Some(0));
}

#[test]
fn the_list_says_who_holds_and_who_waits() {
    let d = TestDaemon::start(Opts::default());
    let home = home(&d);
    let log = d.work().join("ordem.log");
    let holder = vaga(
        &home,
        &[
            "fundo",
            "--chave",
            "derivar.w",
            "--",
            "/bin/sh",
            "-c",
            &job(&log, "a", "2"),
        ],
    );
    assert!(comes_true_within(Duration::from_secs(10), || !lines(&log).is_empty()));
    let waiting = vaga(
        &home,
        &["fundo", "--chave", "brain", "--ele", "--", "/bin/true"],
    );
    assert!(comes_true_within(Duration::from_secs(10), || {
        cli(&home, &["fila"]).1.contains("na fila: brain (dele)")
    }));
    let (code, list) = cli(&home, &["fila"]);
    assert_eq!(code, Some(0));
    assert!(list.contains("sessao: 0 de 3 vagas"), "{list}");
    assert!(
        list.contains("fundo: 1 de 1 vaga, a fila espera: vagas cheias"),
        "{list}"
    );
    assert!(list.contains("  derivar.w, pid "), "{list}");
    finish(holder);
    finish(waiting);
}

#[test]
fn the_command_says_its_own_exit_and_a_refused_class() {
    let d = TestDaemon::start(Opts::default());
    let home = home(&d);
    let (code, said) = cli(&home, &["vaga", "fundo", "--", "/bin/sh", "-c", "exit 7"]);
    assert_eq!(code, Some(7), "{said}");
    let (code, said) = cli(
        &home,
        &["vaga", "fundo", "--", "/bin/sh", "-c", "kill -9 $$"],
    );
    assert_eq!(code, Some(128 + 9), "{said}");
    let (code, said) = cli(&home, &["vaga", "pesada", "--", "/bin/true"]);
    assert_eq!(code, Some(2), "{said}");
    assert!(
        said.contains("Classe desconhecida: pesada. O vaga leva a classe fundo, local ou leve."),
        "{said}"
    );
    // --segura holds for a pid and runs nothing: a command with it is refused.
    let (code, said) = cli(&home, &["vaga", "leve", "--segura", "1", "--", "/bin/true"]);
    assert_eq!(code, Some(2), "{said}");
    let (code, said) = cli(&home, &["vaga", "fundo"]);
    assert_eq!(code, Some(2), "{said}");
    assert!(said.contains("argosd vaga <classe>"), "{said}");
    // The slot of each came back: the queue is empty.
    let (_, list) = cli(&home, &["fila"]);
    assert!(list.contains("fundo: 0 de 1 vaga\n"), "{list}");
}

#[test]
fn with_no_argosd_the_command_runs_anyway() {
    let empty = tempfile_dir();
    let (code, said) = cli(&empty, &["vaga", "fundo", "--", "/bin/sh", "-c", "exit 5"]);
    assert_eq!(code, Some(5), "{said}");
    assert!(said.contains("argosd sem fila"), "{said}");
    assert!(said.contains("rodo sem vaga"), "{said}");
    let _ = fs::remove_dir_all(&empty);
}

fn tempfile_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("argos-vaga-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// The ticket of a granted `vaga` asked by a test client.
fn granted(reply: &Message) -> u64 {
    match reply {
        Message::Reply {
            error: None,
            key: Some(ticket),
            ..
        } => ticket.parse().unwrap(),
        other => panic!("not granted: {other:?}"),
    }
}

#[test]
fn only_the_owner_gives_a_slot_back() {
    let d = TestDaemon::start(Opts::default());
    let mut owner = d.client();
    let mut other = d.client();
    let ticket = granted(&owner.request(Request::Vaga {
        class: "fundo".into(),
        key: Some("dono".into()),
        his: false,
        label: None,
    }));
    let job = Command::new("/bin/sleep").arg("30").spawn().unwrap();
    // Another connection can neither say the job's pid nor give the slot back.
    let started = Request::VagaStarted {
        ticket,
        pid: job.id(),
    };
    assert_eq!(
        reply_error(&other.request(started.clone())).as_deref(),
        Some("Essa vaga não é sua.")
    );
    assert_eq!(reply_error(&owner.request(started)), None);
    let done = Request::VagaDone { ticket };
    assert_eq!(
        reply_error(&other.request(done.clone())).as_deref(),
        Some("Essa vaga não é sua.")
    );
    assert!(cli(&home(&d), &["fila"]).1.contains("dono, pid "));
    // The owner leaves with its job running: the slot stays the job's.
    drop(owner);
    std::thread::sleep(Duration::from_millis(500));
    assert!(cli(&home(&d), &["fila"]).1.contains("fundo: 1 de 1 vaga"));
    let mut job = job;
    job.kill().unwrap();
    job.wait().unwrap();
    assert!(comes_true_within(Duration::from_secs(5), || {
        cli(&home(&d), &["fila"]).1.contains("fundo: 0 de 1 vaga")
    }));
    let _ = other.request(done);
}

#[test]
fn the_central_never_waits_for_a_slot() {
    let d = TestDaemon::start(Opts {
        central: true,
        table: Some("padrao\tworkspace\n".into()),
        ..Opts::default()
    });
    let home = home(&d);
    let mut c = d.client();
    let rail = c.next_sessions(|s| s.iter().any(|v| v.central && v.open && v.pid.is_some()));
    let central = rail.iter().find(|v| v.central).unwrap().key.clone();
    c.attach(&central, 80, 24);
    let log = d.work().join("ordem.log");
    // The slot is held, and a job waits before the central asks.
    let holder = vaga(
        &home,
        &[
            "fundo",
            "--chave",
            "x",
            "--",
            "/bin/sh",
            "-c",
            &job(&log, "x", "10"),
        ],
    );
    assert!(comes_true_within(Duration::from_secs(10), || !lines(&log).is_empty()));
    let waiting = vaga(
        &home,
        &[
            "fundo",
            "--chave",
            "w",
            "--",
            "/bin/sh",
            "-c",
            &job(&log, "w", "0"),
        ],
    );
    assert!(comes_true_within(Duration::from_secs(10), || {
        cli(&home, &["fila"]).1.contains("na fila: w")
    }));
    c.input(
        &central,
        &format!(
            "vaga {} {} central {}\r",
            env!("CARGO_BIN_EXE_argosd"),
            home.display(),
            log.display()
        ),
    );
    c.wait_text(&central, "vaga-sent:central");
    assert!(comes_true_within(Duration::from_secs(5), || {
        lines(&log).contains(&"start-central".to_string())
    }));
    // It went while x held the slot, and before w.
    let now = lines(&log);
    assert!(!now.contains(&"end-x".to_string()), "{now:?}");
    assert!(!now.contains(&"start-w".to_string()), "{now:?}");
    finish(holder);
    finish(waiting);
}

/// A shell that holds a slot as an agent's command does: `vaga --segura $$`, then its command,
/// here a long sleep in the same process. Its first line says the slot came.
fn holder(home: &Path, class: &str, label: &str) -> Child {
    Command::new("/bin/sh")
        .arg("-c")
        .arg(format!(
            "\"$0\" vaga {class} --segura $$ --rotulo {label} && echo held && exec sleep 60"
        ))
        .arg(env!("CARGO_BIN_EXE_argosd"))
        .env_clear()
        .env("HOME", home)
        .env("ARGOS_HOME", home)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("sh runs")
}

/// Waits for a holder's "held".
fn held(child: &mut Child) {
    use std::io::{BufRead, BufReader};
    let mut line = String::new();
    BufReader::new(child.stdout.as_mut().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert_eq!(line.trim(), "held");
}

fn gone(mut child: Child) {
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn a_held_slot_follows_the_shell_and_says_its_program() {
    let d = TestDaemon::start(Opts::default());
    let home = home(&d);
    let mut shell = holder(&home, "local", "pytest");
    held(&mut shell);
    let (_, list) = cli(&home, &["fila"]);
    assert!(
        list.contains("local: 1 de 2 vagas\n  pytest, pid "),
        "{list}"
    );
    // The vaga left at once; the slot is the shell's until it is gone.
    gone(shell);
    assert!(comes_true_within(Duration::from_secs(5), || {
        cli(&home, &["fila"]).1.contains("local: 0 de 2 vagas\n")
    }));
}

#[test]
fn a_held_slot_with_no_pid_is_the_shell_that_asked() {
    // `--segura` alone lends the slot to vaga's parent, the shell that runs the command next: the
    // agent's command line carries no `$$`, which a permission rule could not check.
    let d = TestDaemon::start(Opts::default());
    let home = home(&d);
    let mut shell = Command::new("/bin/sh")
        .arg("-c")
        .arg("\"$0\" vaga local --segura --rotulo pytest && echo held && exec sleep 60")
        .arg(env!("CARGO_BIN_EXE_argosd"))
        .env_clear()
        .env("HOME", &home)
        .env("ARGOS_HOME", &home)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("sh runs");
    held(&mut shell);
    let (_, list) = cli(&home, &["fila"]);
    assert!(
        list.contains(&format!("pytest, pid {}", shell.id())),
        "{list}"
    );
    gone(shell);
    assert!(comes_true_within(Duration::from_secs(5), || {
        cli(&home, &["fila"]).1.contains("local: 0 de 2 vagas\n")
    }));
}

#[test]
fn a_held_slot_takes_only_the_askers_own_process() {
    // A pid that is not the asker, above it or below it (launchd, here) would hold a slot until
    // argosd starts again: it is refused, and the slot comes back with the connection.
    let d = TestDaemon::start(Opts::default());
    let home = home(&d);
    let (code, said) = cli(&home, &["vaga", "local", "--segura", "1"]);
    // A held slot's shell stops its command only on a give-up (75): a refusal says why and lets
    // the command run, as with no argosd.
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("não é de quem pediu"), "{said}");
    assert!(comes_true_within(Duration::from_secs(5), || {
        cli(&home, &["fila"]).1.contains("local: 0 de 2 vagas\n")
    }));
}

#[test]
fn a_third_local_job_waits_and_a_light_command_never_does() {
    let d = TestDaemon::start(Opts::default());
    let home = home(&d);
    let (mut a, mut b) = (holder(&home, "local", "a"), holder(&home, "local", "b"));
    held(&mut a);
    held(&mut b);
    let mut third = holder(&home, "local", "cargo");
    assert!(comes_true_within(Duration::from_secs(5), || {
        cli(&home, &["fila"]).1.contains("na fila: cargo")
    }));
    // The local slots are full; a light command goes at once all the same.
    let mut light = holder(&home, "leve", "ls");
    held(&mut light);
    let (_, list) = cli(&home, &["fila"]);
    assert!(
        list.contains("leve: 1 rodando, sem teto\n  ls, pid "),
        "{list}"
    );
    gone(a);
    held(&mut third);
    assert!(cli(&home, &["fila"]).1.contains("cargo, pid "));
    for shell in [b, third, light] {
        gone(shell);
    }
}

#[test]
fn the_session_that_asked_names_the_job() {
    let d = TestDaemon::start(Opts {
        central: true,
        table: Some("padrao\tworkspace\n".into()),
        ..Opts::default()
    });
    let home = home(&d);
    let mut c = d.client();
    let rail = c.next_sessions(|s| s.iter().any(|v| v.central && v.open && v.pid.is_some()));
    let central = rail.iter().find(|v| v.central).unwrap().key.clone();
    c.attach(&central, 80, 24);
    c.input(
        &central,
        &format!(
            "marca {} {} ls\r",
            env!("CARGO_BIN_EXE_argosd"),
            home.display()
        ),
    );
    c.wait_text(&central, "marca-sent:ls");
    let (_, list) = cli(&home, &["fila"]);
    assert!(list.contains("  ls · central ("), "{list}");
}

#[test]
fn with_no_argosd_a_held_slot_runs_and_is_counted_without_the_command() {
    let empty = std::env::temp_dir().join(format!("argos-sem-fila-{}", std::process::id()));
    fs::create_dir_all(&empty).unwrap();
    for _ in 0..2 {
        let (code, said) = cli(
            &empty,
            &["vaga", "leve", "--segura", "1", "--rotulo", "segredo-xyz"],
        );
        assert_eq!(code, Some(0), "{said}");
        assert!(said.contains("argosd sem fila"), "{said}");
    }
    let (code, _) = cli(&empty, &["vaga", "fundo", "--", "/bin/true"]);
    assert_eq!(code, Some(0));
    let file = empty.join("sem-fila.log");
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(text.lines().count(), 3, "{text}");
    assert!(
        !text.contains("segredo") && !text.contains("true"),
        "{text}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    let _ = fs::remove_dir_all(&empty);
}

#[test]
fn the_list_says_the_commands_that_ran_without_the_queue() {
    let d = TestDaemon::start(Opts::default());
    let home = home(&d);
    fs::write(home.join("sem-fila.log"), "1764600000\n1764600060\n").unwrap();
    let (_, list) = cli(&home, &["fila"]);
    assert!(
        list.contains("sem fila: 2 comandos rodaram sem o argosd"),
        "{list}"
    );
}

/// An argosd of before the classes local and leve, as the one of 01/12: it says hello and refuses
/// every class but fundo with its own phrase. It serves one connection per command, and keeps
/// what it was asked.
#[cfg(unix)]
fn old_argosd(home: &Path) -> std::thread::JoinHandle<Vec<String>> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;
    // A socket file outlives its listener: the one of the run before goes first.
    let socket = home.join("argosd.sock");
    let _ = fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        let mut asked = Vec::new();
        let Ok((stream, _)) = listener.accept() else {
            return asked;
        };
        let mut writer = stream.try_clone().unwrap();
        for line in BufReader::new(stream).lines() {
            let Ok(line) = line else { break };
            let v: serde_json::Value = serde_json::from_str(&line).unwrap();
            let id = v["id"].as_u64().unwrap();
            asked.push(v["op"].as_str().unwrap_or_default().to_string());
            let reply = if v["op"] == "vaga" {
                serde_json::json!({"kind": "reply", "id": id, "error": format!(
                    "Classe desconhecida: {}. O vaga leva a classe fundo.", v["class"].as_str().unwrap()
                ), "key": null})
            } else {
                serde_json::json!({"kind": "reply", "id": id, "error": null, "key": null})
            };
            if writer.write_all(format!("{reply}\n").as_bytes()).is_err() {
                break;
            }
        }
        asked
    })
}

#[cfg(unix)]
#[test]
fn an_argosd_that_knows_only_fundo_lets_a_new_class_run_and_counts_it() {
    let home = std::env::temp_dir().join(format!("argos-velho-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    fs::create_dir_all(&home).unwrap();
    let mark = home.join("rodou");
    let old = old_argosd(&home);
    let (code, said) = cli(
        &home,
        &[
            "vaga",
            "local",
            "--",
            "/bin/sh",
            "-c",
            &format!("touch {}; exit 4", mark.display()),
        ],
    );
    assert_eq!(code, Some(4), "{said}");
    assert!(mark.exists(), "the command ran: {said}");
    assert!(said.contains("argosd sem fila"), "{said}");
    assert!(said.contains("rodo sem vaga"), "{said}");
    assert_eq!(old.join().unwrap(), ["hello", "vaga"]);
    let old = old_argosd(&home);
    let (code, said) = cli(&home, &["vaga", "leve", "--segura", "1", "--rotulo", "ls"]);
    assert_eq!(code, Some(0), "{said}");
    old.join().unwrap();
    let bare = fs::read_to_string(home.join("sem-fila.log")).unwrap();
    assert_eq!(bare.lines().count(), 2, "{bare}");
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn a_class_this_argosd_does_not_know_is_refused_before_asking() {
    // With no argosd at all: the refusal is the command's own, and nothing runs nor counts.
    let empty = std::env::temp_dir().join(format!("argos-classe-{}", std::process::id()));
    fs::create_dir_all(&empty).unwrap();
    let mark = empty.join("rodou");
    let (code, said) = cli(
        &empty,
        &[
            "vaga",
            "pesada",
            "--",
            "/bin/sh",
            "-c",
            &format!("touch {}", mark.display()),
        ],
    );
    assert_eq!(code, Some(2), "{said}");
    assert!(
        said.contains("Classe desconhecida: pesada. O vaga leva a classe fundo, local ou leve."),
        "{said}"
    );
    assert!(!mark.exists());
    assert!(!empty.join("sem-fila.log").exists());
    let _ = fs::remove_dir_all(&empty);
}

#[test]
fn a_held_slot_never_joins_another_ticket() {
    // A shell that holds a slot runs its command right after: joining a ticket that waits would
    // run it with no slot, so --segura takes no key.
    let d = TestDaemon::start(Opts::default());
    let (code, said) = cli(
        &home(&d),
        &["vaga", "local", "--segura", "1", "--chave", "k"],
    );
    assert_eq!(code, Some(2), "{said}");
    assert!(
        said.contains("argosd vaga <classe> --segura [<pid>]"),
        "{said}"
    );
    assert!(
        cli(&home(&d), &["fila"])
            .1
            .contains("local: 0 de 2 vagas\n")
    );
}

/// An argosd that hangs: it takes the connection and, with `hello`, answers the hello and nothing
/// after it; without, answers nothing. It holds the connection until the client leaves.
#[cfg(unix)]
fn stuck_argosd(home: &Path, hello: bool) -> std::thread::JoinHandle<()> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;
    let socket = home.join("argosd.sock");
    let _ = fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        let Ok((stream, _)) = listener.accept() else {
            return;
        };
        let mut writer = stream.try_clone().unwrap();
        for line in BufReader::new(stream).lines() {
            let Ok(line) = line else { break };
            let v: serde_json::Value = serde_json::from_str(&line).unwrap();
            if hello && v["op"] == "hello" {
                let id = v["id"].as_u64().unwrap();
                let reply =
                    serde_json::json!({"kind": "reply", "id": id, "error": null, "key": null});
                let _ = writer.write_all(format!("{reply}\n").as_bytes());
            }
        }
    })
}

#[cfg(unix)]
#[test]
fn a_light_slot_never_waits_on_an_argosd_that_does_not_answer() {
    // Every agent command asks a leve slot: an argosd that hangs must not hang the command. A leve
    // ask gives argosd a short time and then runs with no slot, counted as with no argosd.
    for hello in [true, false] {
        let home = std::env::temp_dir().join(format!("argos-preso-{}-{hello}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(&home).unwrap();
        let stuck = stuck_argosd(&home, hello);
        let began = std::time::Instant::now();
        let (code, said) = cli(&home, &["vaga", "leve", "--segura", "--rotulo", "ls"]);
        let took = began.elapsed();
        assert_eq!(code, Some(0), "hello {hello}: {said}");
        assert!(
            took < Duration::from_secs(5),
            "hello {hello}: took {took:?}"
        );
        assert!(said.contains("argosd sem fila"), "hello {hello}: {said}");
        let bare = fs::read_to_string(home.join("sem-fila.log")).unwrap();
        assert_eq!(bare.lines().count(), 1, "hello {hello}: {bare}");
        stuck.join().unwrap();
        let _ = fs::remove_dir_all(&home);
    }
}
