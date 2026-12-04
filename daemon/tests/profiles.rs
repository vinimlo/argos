//! The Argos's own profile table, `<ARGOS_HOME>/profiles.json`: read before the perfis files, which
//! stay the fallback.

mod support;

use std::fs;
use std::time::Duration;

use argos_core::profile::{PendingSource, ProfileView};
use argos_core::proto::Message;
use support::{Opts, TestDaemon};

/// What perfis writes today: one profile besides the default, with its word.
fn write_perfis(d: &TestDaemon) {
    let dir = d.paths.user_home.join(".config/perfis");
    fs::create_dir_all(&dir).unwrap();
    let root = d.paths.user_home.join("velho");
    fs::write(
        dir.join("raizes.tsv"),
        format!("velho\t{}\npadrao\tvelho\n", root.display()),
    )
    .unwrap();
    fs::write(
        dir.join("politica.json"),
        r#"{"perfis":{"velho":{"rotulo":"Velho"}}}"#,
    )
    .unwrap();
}

fn profiles_now(d: &TestDaemon) -> Vec<ProfileView> {
    // A session opens and closes nothing: `hello` answers with the rail, and its profiles.
    let mut c = d.client();
    let Message::Sessions { profiles, .. } = c.next_matching(
        |m| matches!(m, Message::Sessions { .. }),
        Duration::from_secs(5),
    ) else {
        unreachable!()
    };
    profiles
}

#[test]
fn the_argos_table_comes_before_the_perfis_files() {
    let d = TestDaemon::start(Opts::default());
    write_perfis(&d);
    let home = d.paths.user_home.display().to_string();
    fs::write(
        d.paths.home.join("profiles.json"),
        format!(
            r#"{{"padrao":"casa","perfis":[
                {{"id":"casa","rotulo":"Casa","pastas":["{home}/casa"],"claude":"{home}/.claude","dono":"argos"}},
                {{"id":"loja","rotulo":"Loja","pastas":[],"claude":"{home}/.claude-loja","preparado":true,"dono":"perfis"}}]}}"#
        ),
    )
    .unwrap();
    // Mutation: the perfis files read first -> `velho`, with its word.
    let seen: Vec<_> = profiles_now(&d)
        .into_iter()
        .map(|p| (p.id, p.label, p.prepared))
        .collect();
    assert_eq!(
        seen,
        [
            ("casa".to_string(), Some("Casa".to_string()), false),
            ("loja".to_string(), Some("Loja".to_string()), true)
        ]
    );
}

#[test]
fn a_table_that_does_not_read_is_set_aside_and_the_perfis_files_answer() {
    let d = TestDaemon::start(Opts::default());
    write_perfis(&d);
    fs::write(
        d.paths.home.join("profiles.json"),
        r#"{"padrao":"rua","perfis":[]}"#,
    )
    .unwrap();
    // Mutation: a broken table read as no table -> no profile at all; kept in place -> read again
    // and logged at every look.
    let seen: Vec<_> = profiles_now(&d)
        .into_iter()
        .map(|p| (p.id, p.label))
        .collect();
    assert_eq!(seen, [("velho".to_string(), Some("Velho".to_string()))]);
    assert!(!d.paths.home.join("profiles.json").exists());
    let aside: Vec<_> = fs::read_dir(&d.paths.home)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("profiles.json.bad-"))
        .collect();
    assert_eq!(aside.len(), 1, "{aside:?}");
}

/// The env of the session the fake Claude Code wrote in `cwd`.
fn session_env_in(d: &TestDaemon, name: &str) -> String {
    let mut c = d.client();
    c.start_session(name, &d.work_str());
    fs::read_to_string(d.work().join("env.txt")).unwrap()
}

fn table_with(d: &TestDaemon, owner: &str) {
    let home = d.paths.user_home.display().to_string();
    fs::write(
        d.paths.home.join("profiles.json"),
        format!(
            r#"{{"padrao":"obra","perfis":[
                {{"id":"obra","pastas":["{}"],"claude":"{home}/.claude-obra","dono":"{owner}"}}]}}"#,
            d.work_str()
        ),
    )
    .unwrap();
}

#[test]
fn a_session_of_a_window_profile_is_born_in_its_account() {
    // Slice 3 part D: the perfis `claude` function knows only raizes.tsv, so argosd names the
    // account of a profile made in the window.
    let d = TestDaemon::start(Opts::default());
    table_with(&d, "argos");
    let env = session_env_in(&d, "teste-conta");
    let want = format!(
        "CLAUDE_CONFIG_DIR={}/.claude-obra",
        d.paths.user_home.display()
    );
    assert!(env.lines().any(|l| l == want), "{env}");
}

#[test]
fn a_session_of_a_perfis_profile_is_left_to_the_shell() {
    let d = TestDaemon::start(Opts::default());
    table_with(&d, "perfis");
    let env = session_env_in(&d, "teste-conta");
    // Mutation: every profile named -> his reserve and proxy skipped.
    assert!(
        !env.lines().any(|l| l.starts_with("CLAUDE_CONFIG_DIR=")),
        "{env}"
    );
}

/// What an account's settings say, with argos-session on and its `pendencias` as given.
fn settings_text(pendencias: &str) -> String {
    format!(
        r#"{{"enabledPlugins":{{"argos-session@argos-session-plugin":true}},"pluginConfigs":{{"argos-session@argos-session-plugin":{{"options":{{"pendencias":"{pendencias}"}}}}}}}}"#
    )
}

/// The settings of an account, its time of change `at` seconds after a fixed hour.
fn settings_at(d: &TestDaemon, account: &str, text: &str, at: u64) {
    let dir = d.paths.user_home.join(account);
    fs::create_dir_all(&dir).unwrap();
    // Written aside with its time of change, then put in place at once: written in place, the
    // file had the time of now until it was set back, and a tick in between read the new text
    // as a change (an intermittent failure of the test below).
    let aside = dir.join("settings.json.tmp");
    fs::write(&aside, text).unwrap();
    fs::File::options()
        .write(true)
        .open(&aside)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + at))
        .unwrap();
    fs::rename(&aside, dir.join("settings.json")).unwrap();
}

/// The settings of an account, with argos-session on and its `pendencias` as given.
fn settings_of(d: &TestDaemon, account: &str, pendencias: &str) {
    // Each write gets a time of change of its own, however close in time to the last.
    static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let n = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    settings_at(d, account, &settings_text(pendencias), n);
}

/// A table of `casa` with an account of its own, and the other profiles given.
fn table_of(d: &TestDaemon, rows: &str) {
    let home = d.paths.user_home.display().to_string();
    let dir = d.paths.user_home.join(".config/perfis");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("raizes.tsv"),
        format!("casa\t{home}/casa\nclaude\tcasa\t{home}/.claude-casa\n{rows}padrao\tcasa\n")
            .replace("{home}", &home),
    )
    .unwrap();
}

fn source_of(d: &TestDaemon, id: &str) -> Option<PendingSource> {
    profiles_now(d)
        .into_iter()
        .find(|p| p.id == id)
        .and_then(|p| p.pending)
}

#[test]
fn each_profile_says_where_its_account_takes_his_pendencias_from() {
    let d = TestDaemon::start(Opts::default());
    let home = d.paths.user_home.display().to_string();
    let dir = d.paths.user_home.join(".config/perfis");
    fs::create_dir_all(&dir).unwrap();
    // `casa` has an account of its own, `loja` none (the shell's `claude` uses ~/.claude), and
    // `sem` an account with no plugin.
    fs::write(
        dir.join("raizes.tsv"),
        format!(
            "casa\t{home}/casa\nloja\t{home}/loja\nsem\t{home}/sem\nclaude\tcasa\t{home}/.claude-casa\nclaude\tsem\t{home}/.claude-sem\npadrao\tcasa\n"
        ),
    )
    .unwrap();
    settings_of(&d, ".claude-casa", "argos");
    settings_of(&d, ".claude", "duck-os");
    fs::create_dir_all(d.paths.user_home.join(".claude-sem")).unwrap();
    fs::write(d.paths.user_home.join(".claude-sem/settings.json"), "{}").unwrap();
    assert!(support::comes_true_within(support::TIMEOUT, || {
        source_of(&d, "casa") == Some(PendingSource::Argos)
    }));
    assert_eq!(source_of(&d, "loja"), Some(PendingSource::DuckOs));
    assert_eq!(source_of(&d, "sem"), None);
    // His apply turns it back: the next tick reads the changed file, and the rail goes out again
    // to a window already there, with no hello of its own.
    let mut window = d.client();
    window.next_matching(
        |m| matches!(m, Message::Sessions { .. }),
        Duration::from_secs(5),
    );
    settings_of(&d, ".claude-casa", "duck-os");
    window.next_matching(
        |m| {
            matches!(m, Message::Sessions { profiles, .. }
                if profiles.iter().any(|p| p.id == "casa" && p.pending == Some(PendingSource::DuckOs)))
        },
        support::TIMEOUT,
    );
}

#[test]
fn a_settings_file_that_is_no_plain_file_or_too_big_says_nothing_and_holds_no_tick() {
    // A pipe would hold the Janus tick on its read for good, a link to /dev/zero would grow without
    // end, and a file past 1 MiB is no settings: each says nothing, and the profile after them is
    // still read.
    let d = TestDaemon::start(Opts::default());
    table_of(
        &d,
        "loja\t{home}/loja\nclaude\tloja\t{home}/.claude-loja\nrua\t{home}/rua\nclaude\trua\t{home}/.claude-rua\nzero\t{home}/zero\nclaude\tzero\t{home}/.claude-zero\n",
    );
    let pipe = d.paths.user_home.join(".claude-casa");
    fs::create_dir_all(&pipe).unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(pipe.join("settings.json"))
        .status()
        .unwrap();
    assert!(made.success());
    // A watchdog: with the guard broken, the tick blocks opening the pipe, and the daemon's stop at
    // the end of the test would wait on it for good (review of #228). After a minute it opens the
    // pipe for writing, which frees the tick, so the test fails instead of hanging.
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fired = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watchdog = {
        let (done, fired) = (done.clone(), fired.clone());
        let fifo = pipe.join("settings.json");
        std::thread::spawn(move || {
            use std::os::unix::fs::OpenOptionsExt;
            use std::sync::atomic::Ordering;
            let deadline = std::time::Instant::now() + Duration::from_secs(60);
            while !done.load(Ordering::SeqCst) {
                if std::time::Instant::now() > deadline {
                    fired.store(true, Ordering::SeqCst);
                    // Succeeds only while a reader waits on the pipe; drops at once, an empty read.
                    let _ = fs::OpenOptions::new()
                        .write(true)
                        .custom_flags(libc::O_NONBLOCK)
                        .open(&fifo);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        })
    };
    let big = format!("{}{}", settings_text("argos"), " ".repeat(1 << 20));
    settings_at(&d, ".claude-loja", &big, 1);
    let zero = d.paths.user_home.join(".claude-zero");
    fs::create_dir_all(&zero).unwrap();
    std::os::unix::fs::symlink("/dev/zero", zero.join("settings.json")).unwrap();
    settings_of(&d, ".claude-rua", "argos");
    assert!(support::comes_true_within(support::TIMEOUT, || {
        source_of(&d, "rua") == Some(PendingSource::Argos)
    }));
    assert_eq!(source_of(&d, "casa"), None);
    assert_eq!(source_of(&d, "loja"), None);
    assert_eq!(source_of(&d, "zero"), None);
    done.store(true, std::sync::atomic::Ordering::SeqCst);
    watchdog.join().unwrap();
    assert!(
        !fired.load(std::sync::atomic::Ordering::SeqCst),
        "the tick held on the pipe for a minute"
    );
}

#[test]
fn the_settings_are_read_again_only_when_their_time_of_change_moves() {
    let d = TestDaemon::start(Opts::default());
    table_of(&d, "");
    settings_at(&d, ".claude-casa", &settings_text("argos"), 7);
    assert!(support::comes_true_within(support::TIMEOUT, || {
        source_of(&d, "casa") == Some(PendingSource::Argos)
    }));
    // Another text with the same time of change is not read: ten ticks later, the same source.
    settings_at(&d, ".claude-casa", &settings_text("duck-os"), 7);
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(source_of(&d, "casa"), Some(PendingSource::Argos));
    settings_at(&d, ".claude-casa", &settings_text("duck-os"), 8);
    assert!(support::comes_true_within(support::TIMEOUT, || {
        source_of(&d, "casa") == Some(PendingSource::DuckOs)
    }));
}

#[test]
fn the_rail_goes_out_again_only_when_a_source_changes() {
    let d = TestDaemon::start(Opts::default());
    table_of(&d, "");
    settings_at(&d, ".claude-casa", &settings_text("argos"), 1);
    let mut window = d.client();
    window.next_matching(
        |m| {
            matches!(m, Message::Sessions { profiles, .. }
                if profiles.iter().any(|p| p.id == "casa" && p.pending == Some(PendingSource::Argos)))
        },
        support::TIMEOUT,
    );
    let rail = |m: &Message| matches!(m, Message::Sessions { .. });
    // A new time of change with the same option: read again, and nothing goes out.
    settings_at(&d, ".claude-casa", &settings_text("argos"), 2);
    assert!(window.quiet_for(rail, Duration::from_millis(1000)));
    settings_at(&d, ".claude-casa", &settings_text("duck-os"), 3);
    window.next_matching(
        |m| {
            matches!(m, Message::Sessions { profiles, .. }
                if profiles.iter().any(|p| p.id == "casa" && p.pending == Some(PendingSource::DuckOs)))
        },
        support::TIMEOUT,
    );
}
