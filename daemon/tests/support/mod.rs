//! A background process in a temporary folder, with a fake Claude Code, and a client that speaks
//! the protocol.
#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use argos_core::proto::{
    self, ClientLine, Message, OutsideView, PROTOCOL_VERSION, Request, SessionView,
};
use argosd::{Paths, socket_path};
use base64::Engine;
use tokio::sync::watch;

/// How long any expected message may take.
pub const TIMEOUT: Duration = Duration::from_secs(5);

/// Claude Code's stand-in: writes the title as Claude Code does (the `-n` name), leaves its
/// environment in the session's folder, beats once as the central's loop does when it is the
/// central (and, like a Claude Code that is hung up, never says it ended), keeps its arguments
/// in `argv-<name>.bin` (NUL after each), prints them and answers line by line; `inner` starts
/// a child of its own that lives 30 s and prints its pid (another Claude Code inside it, say);
/// `quiet` stops the terminal echoing what is typed, `draw <file>` writes that file's bytes
/// to the terminal (a recorded Claude Code, drawn as it drew), and `turn <argosd> <home> <key>
/// <conversation> <file> [pendencias]` sends that file as a finished turn of row `key`, from inside
/// the session, as the `argos-claude` plugin does (with `--pendencias <pendencias>` when given), and
/// prints `turn-exit:<code>`; `ask <argosd> <home> <key> <conversation> <file>` sends that file as a
/// message he typed in row `key`, from inside the session, as the plugin does, and prints
/// `ask-exit:<code>`; `twice` takes the arguments of `ask` and sends the same message twice,
/// right after a second turns, so both land in it, and prints `twice-exit:<code>`; `mcp <argosd> <home> <key> <in> <out> <tag> <gate>` runs `argosd
/// mcp` from inside the session, in the background as Claude Code's servers run, under a shell
/// that prints `mcp-pid-<tag>:<its pid>` and, unless `gate` is `-`, waits for that file to exist
/// first; the answers land in `out` line by line. The server reads `in` and then a standard input
/// that stays open, as Claude Code's does, unless `in` is a fifo, which the test closes.
/// `send <argosd> <home> <by> <name> <file>` runs `argosd send <name> --by <by>` from inside the
/// session with that file on standard input, as the plugin's hook does; what it printed lands in
/// `<file>.out` and `<file>.err`, its code in `<file>.code`, and it prints `send-exit:<code>`.
/// `wire <socket> <file>` sends the JSON lines of that file on the socket with `nc -U`, from
/// inside the session, as a client of argosd that is no tool of it; the replies land in
/// `<file>.out`, and `<file>.code` says it is done. After `stubborn`, `/exit`
/// prints `exit-ignored` and the stand-in stays, as a Claude Code that does not close. `hup <file>`
/// makes a hang-up take 1 s, marked in that file; after `deaf`, a hang-up does nothing.
/// `open <argosd> <home> <name> <cwd> <file> [args]` runs `argosd open` from inside the session,
/// with a prompt on standard input and `args` after it; what it printed lands in the file, its exit
/// code in `<file>.code`, and it prints `open-exit:<code>`.
pub const FAKE_CLAUDE: &str = r#"#!/bin/sh
if [ "$1" = plugin ]; then   # Claude Code's plugin commands: noted, and done
  printf '%s|%s\n' "${CLAUDE_CONFIG_DIR-}" "$*" >> "$HOME/plugin-calls.txt"; exit 0
fi
if [ "$1" = stop ]; then   # `claude stop <id>`: noted with the folder it ran in, and done
  [ -e "$HOME/stop-lento" ] && sleep "$(cat "$HOME/stop-lento")"   # a stop that takes that long
  printf '%s|%s\n' "$2" "$PWD" >> "$HOME/stop-calls.txt"
  [ -e "$HOME/stop-falha" ] && exit 1   # a stop that fails
  exit 0
fi
name=; prev=
for a in "$@"; do [ "$prev" = "-n" ] && name=$a; prev=$a; done
printf '\033]0;\342\234\263 %s\007' "$name"   # the title as Claude Code writes it: ✳ <name>
env > ./env.txt
printf '%s\0' "$@" > "./argv-$name.bin"
if [ "$CLAUDE_CENTRAL" = 1 ]; then   # the central's loop beats, as hooks/central.js does
  mkdir -p "$HOME/.cache/central"
  printf '{"at":%s000,"ended":false}' "$(date +%s)" > "$HOME/.cache/central/alive"
fi
echo "args:$*"
while IFS= read -r line; do
  case "$line" in
    size) stty size ;;
    inner) sleep 30 & echo "inner:$!" ;;
    titulo) printf '\033]0;\342\234\263 novo-nome\007' ;;
    rotulo) printf '\033]0;\342\227\220 Login no Safari com sess\303\243o expirada\007' ;;   # a title of a conversation with no name
    quiet) stty -echo ;;
    "draw "*) cat "${line#draw }" ;;
    "turn "*) set -- ${line#turn }   # turn <argosd> <home> <row key> <conversation> <file> [pendencias]
      ARGOS_HOME=$2 ARGOS_SESSION=$3 "$1" turn --conversation "$4" ${6:+--pendencias "$6"} < "$5"
      echo "turn-exit:$?" ;;
    "part "*) set -- ${line#part }   # part <argosd> <home> <row key> <conversation> <file> [pendencias]
      ARGOS_HOME=$2 ARGOS_SESSION=$3 "$1" turn --conversation "$4" ${6:+--pendencias "$6"} --part < "$5"
      echo "part-exit:$?" ;;
    "ask "*) set -- ${line#ask }   # ask <argosd> <home> <row key> <conversation> <file>
      ARGOS_HOME=$2 ARGOS_SESSION=$3 "$1" ask --conversation "$4" < "$5"
      echo "ask-exit:$?" ;;
    "twice "*) set -- ${line#twice }   # twice <argosd> <home> <row key> <conversation> <file>
      s=$(date +%s); while [ "$(date +%s)" = "$s" ]; do :; done
      ARGOS_HOME=$2 ARGOS_SESSION=$3 "$1" ask --conversation "$4" < "$5" &&
        ARGOS_HOME=$2 ARGOS_SESSION=$3 "$1" ask --conversation "$4" < "$5"
      echo "twice-exit:$?" ;;
    "mcp "*) set -- ${line#mcp }   # mcp <argosd> <home> <row key> <in> <out> <tag> <gate>
      sh -c 'echo "mcp-pid-$6:$$"; while [ "$7" != - ] && [ ! -e "$7" ]; do sleep 0.1; done
        if [ -p "$4" ]; then ARGOS_HOME=$2 ARGOS_SESSION=$3 "$1" mcp < "$4" > "$5"
        else { cat "$4"; sleep 3600; } | ARGOS_HOME=$2 ARGOS_SESSION=$3 "$1" mcp > "$5"; fi' sh "$@" & ;;
    flood) head -c 20000000 /dev/zero | tr '\0' x; echo; echo flood-done ;;
    "vaga "*) set -- ${line#vaga }   # vaga <argosd> <home> <key> <log>: argosd vaga, from inside
      ARGOS_HOME=$2 "$1" vaga fundo --chave "$3" -- /bin/sh -c "echo start-$3 >> $4" > /dev/null 2>&1 &
      echo "vaga-sent:$3" ;;
    "marca "*) set -- ${line#marca }   # marca <argosd> <home> <label>: a light command's slot, held by this shell
      ARGOS_HOME=$2 "$1" vaga leve --segura $$ --rotulo "$3" > /dev/null 2>&1
      echo "marca-sent:$3" ;;
    "send "*) set -- ${line#send }   # send <argosd> <home> <by> <name> <file>: argosd send, from inside
      ARGOS_HOME=$2 "$1" send "$4" --by "$3" < "$5" > "$5.out" 2> "$5.err"
      code=$?; echo "$code" > "$5.code"; echo "send-exit:$code" ;;
    "wire "*) set -- ${line#wire }   # wire <socket> <file>: the JSON lines of <file> on the socket, from inside
      (cat "$2"; sleep 2) | timeout 4 nc -U "$1" > "$2.out" 2> /dev/null
      echo done > "$2.code"; echo "wire-done" ;;
    stubborn) stubborn=1 ;;
    "hup "*) echo hup-set   # hup <file>: a hang-up is marked `hup <pid>`, and 1 s later `out <pid>`
      exec sh -c 'trap "echo hup \$\$ >> \"\$1\"; sleep 1; echo out \$\$ >> \"\$1\"; exit 0" HUP
        while :; do sleep 0.1; done' sh "${line#hup }" ;;
    "drain "*) set -- ${line#drain }   # drain <argosd> <home> <file>: argosd drain from inside
      ARGOS_HOME=$2 "$1" drain > "$3" 2>&1; echo "drain-exit:$?" ;;
    "bare-drain "*) set -- ${line#bare-drain }   # the same, without the session's marks
      env -u ARGOS_SESSION -u ARGOS_TERMINAL ARGOS_HOME=$2 "$1" drain > "$3" 2>&1
      echo "drain-exit:$?" ;;
    deaf) echo deaf-set   # deaf: the hang-up is ignored, for 30 s
      exec sh -c 'trap "" HUP; i=0; while [ $i -lt 300 ]; do sleep 0.1; i=$((i+1)); done' ;;
    "open "*) set -- ${line#open }   # open <argosd> <home> <name> <cwd> <file> [args]: argosd open from inside
      a=$1 h=$2 n=$3 c=$4 f=$5; shift 5
      echo "pedido inventado" | ARGOS_HOME=$h "$a" open "$n" "$c" --prompt-file - "$@" > "$f" 2>&1
      rc=$?; echo "$rc" > "$f.code"; echo "open-exit:$rc" ;;
    /exit) [ -n "${stubborn-}" ] && echo "exit-ignored" || exit 0 ;;
    *) echo "eco:$line" ;;
  esac
done
"#;

#[derive(Default)]
pub struct Opts {
    /// A `sessions.json` already in the folder before the process starts; `{root}` is the
    /// temporary home.
    pub sessions_json: Option<String>,
    /// A `mail.json` already in the folder before the process starts.
    pub mail_json: Option<String>,
    /// Whether this process opens the central (in `workspace`).
    pub central: bool,
    /// A central's heartbeat (the iTerm one's, or one an earlier argos central left), already
    /// written before the process starts, at the old path the default profile still reads.
    pub central_alive: Option<String>,
    /// A profile's own heartbeat (`<dir>/<profile>/alive`), written before the process starts.
    pub profile_alive: Option<(&'static str, String)>,
    /// The perfis table (`raizes.tsv`) before the process starts; `{root}` is the temporary home.
    pub table: Option<String>,
    /// No central role file in the home (`workspace/infra/perfis/base/papeis/central.md`).
    pub no_role: bool,
    /// The hub a central waits for; none, as `ARGOS_HUB_HEALTH=off`.
    pub hub: Option<String>,
    /// How long it waits.
    pub hub_wait_secs: u64,
    /// No Janus folder, as on a Mac with no Janus; by default it exists, empty.
    pub no_janus: bool,
    /// How long a session with no record of its own counts as opening; none, the real default.
    pub opening_secs: Option<i64>,
    /// When a central's day starts (seconds after local midnight); none, as
    /// `ARGOS_CENTRAL_MORNING=off`, so no other test sees a central give way.
    pub central_morning: Option<i64>,
    /// Janus records already in the folder before the process starts (a Claude Code an earlier
    /// life of argosd left, say), each in the file its `session_id` names.
    pub janus: Vec<serde_json::Value>,
    /// The shell is the real zsh (`/bin/zsh`), for the sessions and the column terminal, with the
    /// test home's own startup files (`ZSHRC`); by default it is `/bin/sh`.
    pub zsh: bool,
    /// A `pending.json` already in the folder before the process starts, and the mode it gets.
    pub pending_json: Option<(String, u32)>,
    /// A `fronts.json` already in the folder before the process starts.
    pub fronts_json: Option<String>,
    /// A `remote-keys.json` already in the folder before the process starts.
    pub remote_keys_json: Option<String>,
    /// The perfis' company file (`~/.config/perfis/empresa.json`) before the process starts;
    /// `{root}` is the temporary home.
    pub company_json: Option<String>,
    /// The sectors that are on (`~/.argos/empresa.json`) before the process starts.
    pub power_json: Option<String>,
    /// How long his ok may take; none, the real two minutes.
    pub confirm_secs: Option<u64>,
    /// His phone's RP ID and origin; none, no phone configured.
    pub remote: Option<(&'static str, &'static str)>,
    /// How long (milliseconds) a resumed session with no record counts as starting; none, the
    /// real 30 s. The
    /// memory gate of "Retomar todas" is always off here: the count alone, on any machine.
    pub waves_settle_ms: Option<i64>,
    /// How many sessions may be awake before the queue holds the next; none, the real 20.
    pub waves_awake_max: Option<usize>,
    /// How long (seconds) a row rests before it sleeps; none, no row sleeps in the test.
    pub sleep_after_secs: Option<i64>,
    /// How long (seconds) a sleeping row with a message waits before another wake.
    pub mail_wake_again_secs: Option<i64>,
    /// A `paused.json` already in the folder before the process starts.
    pub paused_json: Option<String>,
    /// Files already in the temporary home before the process starts, by path under it; `{root}`
    /// in the text is the temporary home.
    pub files: Vec<(&'static str, String)>,
}

/// The test home's `.zshrc`: a prompt of its own, `teste% `, and nothing on the right. A shell
/// whose home has a file named `zsh-lento` waits that many seconds before its first prompt. With
/// no startup file of his own, zsh would run `zsh-newuser-install`, which waits for a key.
pub const ZSHRC: &str =
    "PS1='teste%% '\nRPROMPT=\n[[ -e $HOME/zsh-lento ]] && sleep $(<$HOME/zsh-lento)\n";

/// The test home's `.zshenv`: the system's completion setup (`compinit` in Ubuntu's
/// `/etc/zsh/zshrc`) is skipped, so the first prompt does not wait on it.
pub const ZSHENV: &str = "skip_global_compinit=1\n";

/// What zsh writes when it starts reading a line: one at each prompt.
pub const PROMPT_READY: &str = "\x1b[?2004h";

/// Where a client keeps the bytes of a row's column terminal, apart from its session's.
pub fn shell_key(key: &str) -> String {
    format!("terminal:{key}")
}

/// Whether the process `pid` exists (a zombie not yet reaped still does).
pub fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 sends nothing; it only asks whether the process exists.
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

/// Whether `now` comes to be true within `limit`.
pub fn comes_true_within(limit: Duration, now: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + limit;
    loop {
        if now() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Now in milliseconds, as the central's heartbeat writes it.
pub fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis()
}

/// A Janus state file, as the emitter writes it, replaced whole.
pub fn write_janus(dir: &Path, session_id: &str, state: &str, reason: Option<&str>, pid: u32) {
    write_janus_with(
        dir,
        session_id,
        state,
        reason,
        pid,
        serde_json::Value::Null,
        "2026-10-28T21:00:00Z",
    );
}

pub fn write_janus_with(
    dir: &Path,
    session_id: &str,
    state: &str,
    reason: Option<&str>,
    pid: u32,
    background: serde_json::Value,
    updated_at: &str,
) {
    fs::create_dir_all(dir).unwrap();
    let record = serde_json::json!({
        "v": 1, "harness": "claude-code", "session_id": session_id, "state": state,
        "reason": reason, "asker": null, "background": background, "badge": 0,
        "project": "work", "title": null, "cwd": "/w", "pid": pid,
        "since": updated_at, "updated_at": updated_at,
    });
    let path = dir.join(format!("claude-code-{session_id}.json"));
    let tmp = dir.join(format!(".claude-code-{session_id}.json.tmp"));
    fs::write(&tmp, record.to_string()).unwrap();
    fs::rename(&tmp, path).unwrap();
}

/// A Claude Code alive outside every session whose Janus record says argos started it as session
/// `key` (`ARGOS_SESSION`): one an earlier life of argosd left, or one that moved into Claude
/// Code's own background process. Its process, to end, and its record, to write.
pub fn left_behind(key: &str, session_id: &str) -> (std::process::Child, serde_json::Value) {
    let child = std::process::Command::new("/bin/sleep")
        .arg("30")
        .spawn()
        .unwrap();
    let record = serde_json::json!({
        "v": 1, "harness": "claude-code", "session_id": session_id, "state": "waiting",
        "reason": "finished", "cwd": "/w", "pid": child.id(),
        "host": {"app": "/Applications/Argos.app", "session": format!("argos:{key}")},
        "since": "2026-10-28T21:00:00Z", "updated_at": "2026-10-28T21:00:00Z",
    });
    (child, record)
}

/// The view of `key` in a list of sessions.
pub fn view<'a>(sessions: &'a [SessionView], key: &str) -> &'a SessionView {
    sessions
        .iter()
        .find(|v| v.key == key)
        .unwrap_or_else(|| panic!("no session {key} in {sessions:?}"))
}

pub struct TestDaemon {
    pub dir: tempfile::TempDir,
    pub paths: Paths,
    stop: watch::Sender<bool>,
    thread: Option<JoinHandle<io::Result<()>>>,
}

impl TestDaemon {
    pub fn start(opts: Opts) -> TestDaemon {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let root = dir.path().to_path_buf();
        let fake = root.join("fake-claude");
        fs::write(&fake, FAKE_CLAUDE).unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
        fs::create_dir(root.join("work")).unwrap();
        fs::create_dir(root.join("workspace")).unwrap();
        fs::create_dir(root.join("oficina")).unwrap();
        if !opts.no_janus {
            fs::create_dir(root.join("janus")).unwrap();
        }
        if !opts.no_role {
            let role = root.join("workspace/infra/perfis/base/papeis");
            fs::create_dir_all(&role).unwrap();
            fs::write(role.join("central.md"), "O papel da central.\n").unwrap();
        }
        if opts.zsh {
            fs::write(root.join(".zshrc"), ZSHRC).unwrap();
            fs::write(root.join(".zshenv"), ZSHENV).unwrap();
        }
        if let Some(table) = &opts.table {
            let dir = root.join(".config/perfis");
            fs::create_dir_all(&dir).unwrap();
            let text = table.replace("{root}", &root.display().to_string());
            fs::write(dir.join("raizes.tsv"), text).unwrap();
        }
        let inherited: BTreeMap<String, String> = [
            ("CLAUDE_CODE_CHILD_SESSION", "1".to_string()),
            ("HOME", root.display().to_string()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        let paths = Paths {
            home: root.join("home"),
            state_dir: root.join("state"),
            janus_dir: root.join("janus"),
            shell: if opts.zsh { "/bin/zsh" } else { "/bin/sh" }.into(),
            claude: fake.display().to_string(),
            central: opts.central,
            // Where the fake central beats: `$HOME/.cache/central/alive`, as the real loop does.
            central_dir: root.join(".cache/central"),
            workspace: root.join("workspace"),
            user_home: root.clone(),
            janus_poll_ms: 100,
            janus_opening_secs: opts.opening_secs.unwrap_or(argos_core::janus::OPENING_SECS),
            hub_health: opts.hub.clone(),
            hub_wait_secs: opts.hub_wait_secs,
            central_morning: opts.central_morning,
            confirm_secs: opts
                .confirm_secs
                .unwrap_or(argos_core::confirm::CONFIRM_SECS),
            // The test process plays the window.
            window: std::env::current_exe().unwrap(),
            remote: opts
                .remote
                .as_ref()
                .map(|(rp_id, origin)| argos_core::remote::Config {
                    rp_id: rp_id.to_string(),
                    origin: origin.to_string(),
                }),
            // None until a test makes it: no plugin is installed.
            plugin_dir: root.join("plugin-dir"),
            waves_memory: false,
            waves_settle_ms: opts
                .waves_settle_ms
                .unwrap_or(argos_core::waves::SETTLE_MAX_MS),
            waves_awake_max: opts.waves_awake_max.unwrap_or(argos_core::queue::AWAKE_MAX),
            sleep_after_secs: opts.sleep_after_secs,
            mail_wake_again_secs: opts
                .mail_wake_again_secs
                .unwrap_or(argos_core::mail::WAKE_AGAIN),
            inherited,
        };
        if let Some(text) = &opts.central_alive {
            fs::create_dir_all(&paths.central_dir).unwrap();
            fs::write(paths.central_dir.join("alive"), text).unwrap();
        }
        if let Some((profile, text)) = &opts.profile_alive {
            let dir = paths.central_dir.join(profile);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("alive"), text).unwrap();
        }
        // `{root}` in a record is the temporary home (its `cwd`, say).
        for record in &opts.janus {
            let id = record["session_id"].as_str().expect("a session_id");
            fs::write(
                root.join("janus").join(format!("claude-code-{id}.json")),
                record
                    .to_string()
                    .replace("{root}", &root.display().to_string()),
            )
            .unwrap();
        }
        for (path, text) in &opts.files {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text.replace("{root}", &root.display().to_string())).unwrap();
        }
        if let Some((text, mode)) = &opts.pending_json {
            fs::create_dir_all(&paths.home).unwrap();
            let file = paths.home.join("pending.json");
            fs::write(&file, text).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(*mode)).unwrap();
        }
        if let Some(text) = &opts.fronts_json {
            fs::create_dir_all(&paths.home).unwrap();
            fs::write(paths.home.join("fronts.json"), text).unwrap();
        }
        if let Some(text) = &opts.remote_keys_json {
            fs::create_dir_all(&paths.home).unwrap();
            fs::write(paths.home.join("remote-keys.json"), text).unwrap();
        }
        if let Some(text) = &opts.company_json {
            let dir = root.join(".config/perfis");
            fs::create_dir_all(&dir).unwrap();
            let text = text.replace("{root}", &root.display().to_string());
            fs::write(dir.join("empresa.json"), text).unwrap();
        }
        if let Some(text) = &opts.power_json {
            fs::create_dir_all(&paths.home).unwrap();
            fs::write(paths.home.join("empresa.json"), text).unwrap();
        }
        if let Some(text) = &opts.paused_json {
            fs::create_dir_all(&paths.home).unwrap();
            fs::write(paths.home.join("paused.json"), text).unwrap();
        }
        if let Some(text) = &opts.mail_json {
            fs::create_dir_all(&paths.home).unwrap();
            let text = text.replace("{root}", &root.display().to_string());
            fs::write(paths.home.join("mail.json"), text).unwrap();
        }
        if let Some(text) = opts.sessions_json {
            fs::create_dir_all(&paths.home).unwrap();
            let text = text.replace("{root}", &root.display().to_string());
            fs::write(paths.home.join("sessions.json"), text).unwrap();
        }
        let (stop, rx) = watch::channel(false);
        let run_paths = paths.clone();
        let thread = std::thread::spawn(move || argosd::run(run_paths, rx));
        let sock = socket_path(&paths.home);
        let deadline = Instant::now() + TIMEOUT;
        while UnixStream::connect(&sock).is_err() {
            if thread.is_finished() {
                panic!("argosd stopped before listening: {:?}", thread.join());
            }
            assert!(Instant::now() < deadline, "argosd never listened");
            std::thread::sleep(Duration::from_millis(20));
        }
        // argosd binds first, which keeps a second one out, and saves the registry right after:
        // a test that reads it must not run in between (review M9).
        while !paths.home.join("sessions.json").exists() {
            assert!(Instant::now() < deadline, "argosd never saved its registry");
            std::thread::sleep(Duration::from_millis(10));
        }
        // argosd binds first, which keeps a second one out, and saves the registry right after:
        // a test that reads it must not run in between (review M9).
        while !paths.home.join("sessions.json").exists() {
            assert!(Instant::now() < deadline, "argosd never saved its registry");
            std::thread::sleep(Duration::from_millis(10));
        }
        TestDaemon {
            dir,
            paths,
            stop,
            thread: Some(thread),
        }
    }

    /// Stops this background process, as at a shutdown, and keeps its folders to look at.
    pub fn shut_down(&mut self) {
        let _ = self.stop.send(true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    /// Stops this background process (its sessions hang up) and starts another on the same
    /// folders, as `make restart-daemon` does.
    pub fn restart(&mut self) {
        self.restart_with(|_| {});
    }

    /// `restart`, with `between` run on the home while argosd is stopped.
    pub fn restart_with(&mut self, between: impl FnOnce(&Path)) {
        let _ = self.stop.send(true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        // A process that exits takes its threads with it. Here argosd is a thread, and the one
        // that records a session's exit may outlive `run`: the next life starts once every
        // closing is on disk, as after a real exit. Two lives saving the registry at once lose
        // its temporary file to each other, and the new one stops before it listens (10/11).
        let deadline = Instant::now() + TIMEOUT;
        while self.open_on_disk() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        between(&self.paths.home);
        let (stop, rx) = watch::channel(false);
        let run_paths = self.paths.clone();
        let thread = std::thread::spawn(move || argosd::run(run_paths, rx));
        let deadline = Instant::now() + TIMEOUT;
        while UnixStream::connect(self.socket()).is_err() {
            assert!(!thread.is_finished(), "argosd stopped before listening");
            assert!(Instant::now() < deadline, "argosd never listened");
            std::thread::sleep(Duration::from_millis(20));
        }
        self.stop = stop;
        self.thread = Some(thread);
    }

    /// Whether the registry on the disk still has a session with no closing written.
    fn open_on_disk(&self) -> bool {
        let Ok(text) = fs::read_to_string(self.paths.home.join("sessions.json")) else {
            return false;
        };
        let Ok(file) = serde_json::from_str::<serde_json::Value>(&text) else {
            return false;
        };
        file["sessions"].as_array().is_some_and(|sessions| {
            sessions
                .iter()
                .any(|s| s.get("closed_at").is_none_or(serde_json::Value::is_null))
        })
    }

    /// The arguments of a new session, without the `--session-id <id>` argos gives every one of
    /// them (`Launch::Born`), which must be there.
    pub fn argv_born(&self, name: &str) -> Vec<String> {
        let mut argv = self.argv(name);
        let at = argv
            .iter()
            .position(|a| a == "--session-id")
            .unwrap_or_else(|| panic!("a new session is born with its id: {argv:?}"));
        argv.drain(at..at + 2);
        argv
    }

    /// The arguments the fake Claude Code named `name` was last started with.
    pub fn argv(&self, name: &str) -> Vec<String> {
        let path = self.work().join(format!("argv-{name}.bin"));
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        bytes
            .split(|b| *b == 0)
            .filter(|a| !a.is_empty())
            .map(|a| String::from_utf8_lossy(a).into_owned())
            .collect()
    }

    pub fn socket(&self) -> PathBuf {
        socket_path(&self.paths.home)
    }

    /// Whether the rail says, now, that the column terminal of `key` runs a command.
    pub fn terminal_runs(&self, key: &str) -> bool {
        view(&TestClient::current(&self.socket()), key)
            .terminal
            .as_ref()
            .is_some_and(|t| t.open && t.busy)
    }

    /// Whether the row `key` is on the rail now.
    pub fn on_rail(&self, key: &str) -> bool {
        TestClient::current(&self.socket())
            .iter()
            .any(|v| v.key == key)
    }

    /// The folder the test sessions run in.
    pub fn work(&self) -> PathBuf {
        self.dir.path().join("work")
    }

    pub fn work_str(&self) -> String {
        self.work().display().to_string()
    }

    /// A client that already said hello.
    pub fn client(&self) -> TestClient {
        TestClient::connect(&self.socket())
    }
}

impl Drop for TestDaemon {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub struct TestClient {
    writer: UnixStream,
    rx: mpsc::Receiver<Message>,
    pending: VecDeque<Message>,
    /// The terminal bytes (screens and output) of each session, as they arrived.
    text: HashMap<String, Vec<u8>>,
    next_id: u64,
    /// The nonce the reply to this connection's hello gave, which argosd gives the window alone.
    nonce: Option<String>,
}

pub fn reply_error(m: &Message) -> Option<String> {
    match m {
        Message::Reply { error, .. } => error.clone(),
        other => panic!("not a reply: {other:?}"),
    }
}

/// The closed rows a Retomar todas left out, and the offer that brings them.
pub fn older_of(m: &Message) -> (Option<usize>, Option<String>) {
    match m {
        Message::Reply {
            older_left,
            older_offer,
            ..
        } => (*older_left, older_offer.clone()),
        other => panic!("not a reply: {other:?}"),
    }
}

/// A Retomar todas that brings every closed row it may, as his two clicks do: the plain request,
/// then, when it left older rows out, the one that answers its offer.
pub fn resume_everything(c: &mut TestClient) -> Message {
    let first = c.request(Request::ResumeAll { older: None });
    match older_of(&first).1 {
        Some(offer) => c.request(Request::ResumeAll { older: Some(offer) }),
        None => first,
    }
}

/// The same, for the sessions of `profile`.
pub fn resume_profile_everything(c: &mut TestClient, profile: &str) -> Message {
    let first = c.request(Request::ResumeProfile {
        profile: profile.into(),
        older: None,
    });
    match older_of(&first).1 {
        Some(offer) => c.request(Request::ResumeProfile {
            profile: profile.into(),
            older: Some(offer),
        }),
        None => first,
    }
}

pub fn reply_key(m: &Message) -> Option<String> {
    match m {
        Message::Reply { key, .. } => key.clone(),
        other => panic!("not a reply: {other:?}"),
    }
}

pub fn decode(data: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(data)
        .expect("terminal data in base64")
}

pub fn encode_input(text: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(text.as_bytes())
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| from + i)
}

impl TestClient {
    /// Connects and says hello with this protocol's version.
    pub fn connect(sock: &Path) -> TestClient {
        let mut c = TestClient::connect_quiet(sock);
        let reply = c.request(Request::Hello {
            version: PROTOCOL_VERSION,
        });
        assert_eq!(reply_error(&reply), None);
        c
    }

    /// Closes the connection (its reader thread holds a clone, so dropping it does not).
    pub fn close(self) {
        let _ = self.writer.shutdown(std::net::Shutdown::Both);
    }

    /// Connects without saying hello.
    pub fn connect_quiet(sock: &Path) -> TestClient {
        let writer = UnixStream::connect(sock).expect("the socket accepts");
        let reader = writer.try_clone().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(reader).lines() {
                let Ok(line) = line else { break };
                let message: Message = serde_json::from_str(&line)
                    .unwrap_or_else(|e| panic!("a message the client cannot read: {e}: {line}"));
                if tx.send(message).is_err() {
                    break;
                }
            }
        });
        TestClient {
            writer,
            rx,
            pending: VecDeque::new(),
            text: HashMap::new(),
            next_id: 1,
            nonce: None,
        }
    }

    /// The nonce argosd gave this connection in the reply to its hello, if any.
    pub fn nonce(&self) -> Option<&str> {
        self.nonce.as_deref()
    }

    /// The request with this connection's nonce, when it is a column terminal request that
    /// carries none: as the window sends them.
    fn with_nonce(&self, mut request: Request) -> Request {
        if let Request::TerminalOpen { nonce, .. }
        | Request::TerminalInput { nonce, .. }
        | Request::TerminalResize { nonce, .. }
        | Request::TerminalPlace { nonce, .. }
        | Request::PendingSeen { nonce, .. }
        | Request::PendingRemove { nonce, .. }
        | Request::PendingRestore { nonce, .. }
        | Request::PendingSeparate { nonce, .. }
        | Request::PendingClear { nonce, .. }
        | Request::CompanyAssign { nonce, .. }
        | Request::CompanyPower { nonce, .. }
        | Request::ConfirmListen { nonce }
        | Request::ConfirmAnswer { nonce, .. }
        | Request::RemoteKeyRemove { nonce, .. }
        | Request::ProfileCreate { nonce, .. }
        | Request::GroupCreate { nonce, .. }
        | Request::GroupEdit { nonce, .. }
        | Request::GroupRemove { nonce, .. }
        | Request::Asks { nonce, .. }
        | Request::Today { nonce, .. }
        | Request::TodaySeen { nonce, .. }
        | Request::TodayKeep { nonce, .. }
        | Request::Pages { nonce, .. }
        | Request::Pause { nonce }
        | Request::PauseResume { nonce }
        | Request::PauseResumeOne { nonce, .. }
        | Request::Create { nonce, .. } = &mut request
            && nonce.is_empty()
        {
            *nonce = self.nonce.clone().unwrap_or_default();
        }
        request
    }

    /// The open requests of a row, as argosd answers a `pending_list`: the last `pending` of the
    /// row before the reply (an earlier change's may still be queued).
    pub fn pending_of(&mut self, key: &str) -> Vec<argos_core::pending::Item> {
        let id = self.send(Request::PendingList { key: key.into() });
        let mut items = None;
        loop {
            match self.next_matching(
                |m| {
                    matches!(m, Message::Pending { key: k, .. } if k == key)
                        || matches!(m, Message::Reply { id: i, .. } if *i == id)
                },
                TIMEOUT,
            ) {
                Message::Pending { items: now, .. } => items = Some(now),
                reply => {
                    assert_eq!(reply_error(&reply), None);
                    return items.expect("a pending before the reply");
                }
            }
        }
    }

    /// The fold "Saiu porque foi feito" of a row's profile, as the last `pending` of the row
    /// before the reply.
    pub fn pending_fold_of(&mut self, key: &str) -> Vec<argos_core::pending::Item> {
        let id = self.send(Request::PendingList { key: key.into() });
        let mut fold = None;
        loop {
            match self.next_matching(
                |m| {
                    matches!(m, Message::Pending { key: k, .. } if k == key)
                        || matches!(m, Message::Reply { id: i, .. } if *i == id)
                },
                TIMEOUT,
            ) {
                Message::Pending { cleared, .. } => fold = Some(cleared),
                reply => {
                    assert_eq!(reply_error(&reply), None);
                    return fold.expect("a pending before the reply");
                }
            }
        }
    }

    /// A row's open requests and every other row's of its profile (`elsewhere`), as the last
    /// `pending` of the row before the reply.
    pub fn pending_view_of(
        &mut self,
        key: &str,
    ) -> (
        Vec<argos_core::pending::Item>,
        Vec<argos_core::pending::Item>,
    ) {
        let id = self.send(Request::PendingList { key: key.into() });
        let mut view = None;
        loop {
            match self.next_matching(
                |m| {
                    matches!(m, Message::Pending { key: k, .. } if k == key)
                        || matches!(m, Message::Reply { id: i, .. } if *i == id)
                },
                TIMEOUT,
            ) {
                Message::Pending {
                    items, elsewhere, ..
                } => view = Some((items, elsewhere)),
                reply => {
                    assert_eq!(reply_error(&reply), None);
                    return view.expect("a pending before the reply");
                }
            }
        }
    }

    /// Sends without waiting; returns the request's id. A column terminal request with an empty
    /// nonce goes with this connection's; one with another nonce goes with that one.
    pub fn send(&mut self, request: Request) -> u64 {
        let request = self.with_nonce(request);
        self.send_as_is(request)
    }

    /// Sends exactly the request given, a column terminal request with no nonce included.
    pub fn send_as_is(&mut self, request: Request) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.writer
            .write_all(proto::encode(&ClientLine { id, request }).as_bytes())
            .expect("the daemon reads");
        id
    }

    /// Sends and waits for the reply with the same id, as `send` does.
    pub fn request(&mut self, request: Request) -> Message {
        let request = self.with_nonce(request);
        self.request_as_is(request)
    }

    /// Sends exactly the request given and waits for the reply with the same id. The reply to a
    /// hello leaves its nonce, if any, with this client.
    pub fn request_as_is(&mut self, request: Request) -> Message {
        let hello = matches!(request, Request::Hello { .. });
        let id = self.send_as_is(request);
        let reply = self.next_matching(
            |m| matches!(m, Message::Reply { id: i, .. } if *i == id),
            TIMEOUT,
        );
        if hello && let Message::Reply { nonce, .. } = &reply {
            self.nonce.clone_from(nonce);
        }
        reply
    }

    /// One message from the socket, or false at the deadline or when the connection closed.
    /// Output goes only to the terminal bytes; a screen goes there and to the pending messages.
    fn pull(&mut self, deadline: Instant) -> bool {
        let wait = deadline.saturating_duration_since(Instant::now());
        let Ok(message) = self.rx.recv_timeout(wait) else {
            return false;
        };
        match &message {
            Message::Output { key, data } => {
                self.text
                    .entry(key.clone())
                    .or_default()
                    .extend(decode(data));
            }
            Message::Screen { key, data } => {
                self.text
                    .entry(key.clone())
                    .or_default()
                    .extend(decode(data));
                self.pending.push_back(message);
            }
            Message::TerminalOutput { key, data } => {
                self.text
                    .entry(shell_key(key))
                    .or_default()
                    .extend(decode(data));
            }
            Message::TerminalScreen { key, data } => {
                self.text
                    .entry(shell_key(key))
                    .or_default()
                    .extend(decode(data));
                self.pending.push_back(message);
            }
            _ => self.pending.push_back(message),
        }
        true
    }

    /// Whether no message `pred` takes comes within `limit`; what came before the call does not
    /// count.
    pub fn quiet_for(&mut self, pred: impl Fn(&Message) -> bool, limit: Duration) -> bool {
        self.pending.retain(|m| !pred(m));
        let deadline = Instant::now() + limit;
        loop {
            if self.pending.iter().any(&pred) {
                return false;
            }
            if !self.pull(deadline) {
                return true;
            }
        }
    }

    pub fn next_matching(&mut self, pred: impl Fn(&Message) -> bool, timeout: Duration) -> Message {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(i) = self.pending.iter().position(&pred) {
                return self.pending.remove(i).unwrap();
            }
            if !self.pull(deadline) {
                panic!(
                    "no matching message in {timeout:?}; pending: {:?}",
                    self.pending
                );
            }
        }
    }

    /// Waits until the terminal of `key` shows `needle`, and consumes its bytes up to there.
    pub fn wait_text(&mut self, key: &str, needle: &str) {
        self.wait_text_within(key, needle, TIMEOUT);
    }

    /// The same, for output that takes its time on a busy machine.
    pub fn wait_text_within(&mut self, key: &str, needle: &str, limit: Duration) {
        if !self.shows_within(key, needle, limit) {
            let tail = String::from_utf8_lossy(&self.text[key]).into_owned();
            let tail: String = tail
                .chars()
                .rev()
                .take(400)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            panic!("the terminal never showed {needle:?}; its last bytes: {tail:?}");
        }
    }

    /// Whether the terminal of `key` comes to show `needle` within `limit`; when it does, its
    /// bytes are consumed up to there.
    pub fn shows_within(&mut self, key: &str, needle: &str, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        let needle = needle.as_bytes();
        let mut from = 0;
        loop {
            let buf = self.text.entry(key.to_string()).or_default();
            if let Some(at) = find(buf, needle, from) {
                buf.drain(..at + needle.len());
                return true;
            }
            from = buf.len().saturating_sub(needle.len());
            if buf.len() > 1 << 20 {
                buf.drain(..from);
                from = 0;
            }
            if !self.pull(deadline) {
                return false;
            }
        }
    }

    /// Waits until the terminal of `key` shows `start` and then `end`, and returns what came
    /// between them; its bytes are consumed up to `end`.
    pub fn between(&mut self, key: &str, start: &str, end: &str) -> String {
        self.wait_text(key, start);
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let buf = self.text.entry(key.to_string()).or_default();
            if let Some(at) = find(buf, end.as_bytes(), 0) {
                let got = String::from_utf8_lossy(&buf[..at]).into_owned();
                buf.drain(..at + end.len());
                return got;
            }
            assert!(
                self.pull(deadline),
                "the terminal never showed {end:?} after {start:?}"
            );
        }
    }

    /// The next list of sessions that satisfies `pred`.
    /// The next rail whose outside list `pred` takes.
    pub fn next_outside(&mut self, pred: impl Fn(&[OutsideView]) -> bool) -> Vec<OutsideView> {
        match self.next_matching(
            |m| matches!(m, Message::Sessions { outside, .. } if pred(outside)),
            TIMEOUT,
        ) {
            Message::Sessions { outside, .. } => outside,
            _ => unreachable!(),
        }
    }

    pub fn next_sessions(&mut self, pred: impl Fn(&[SessionView]) -> bool) -> Vec<SessionView> {
        self.next_sessions_within(TIMEOUT, pred)
    }

    pub fn next_sessions_within(
        &mut self,
        timeout: Duration,
        pred: impl Fn(&[SessionView]) -> bool,
    ) -> Vec<SessionView> {
        match self.next_matching(
            |m| matches!(m, Message::Sessions { sessions, .. } if pred(sessions)),
            timeout,
        ) {
            Message::Sessions { sessions, .. } => sessions,
            _ => unreachable!(),
        }
    }

    /// Creates a session in `cwd` and returns its key.
    /// A create with a conversation to resume or a first prompt; the reply as it came.
    pub fn create_with(
        &mut self,
        name: &str,
        cwd: &str,
        resume: Option<&str>,
        prompt: Option<&str>,
    ) -> Message {
        self.request(Request::Create {
            name: name.into(),
            cwd: cwd.into(),
            resume: resume.map(String::from),
            prompt: prompt.map(String::from),
            folders: vec![],
            nonce: String::new(),
            auto_title: false,
        })
    }

    pub fn create(&mut self, name: &str, cwd: &str) -> String {
        let reply = self.request(Request::Create {
            name: name.into(),
            cwd: cwd.into(),
            resume: None,
            prompt: None,
            folders: vec![],
            nonce: String::new(),
            auto_title: false,
        });
        assert_eq!(reply_error(&reply), None);
        reply_key(&reply).expect("a new session has a key")
    }

    /// Creates a session in `cwd`, attaches, waits for the fake to run, and returns the key and
    /// the pid of the session's process.
    pub fn start_session(&mut self, name: &str, cwd: &str) -> (String, u32) {
        let key = self.create(name, cwd);
        self.attach(&key, 100, 30);
        self.wait_text(&key, "args:");
        let sessions = self.next_sessions(|s| s.iter().any(|v| v.key == key && v.pid.is_some()));
        let pid = view(&sessions, &key).pid.unwrap();
        (key, pid)
    }

    /// The sessions as a window that connects now sees them.
    /// The connection is closed after: a test that polls it would otherwise run out of descriptors.
    pub fn current(sock: &Path) -> Vec<SessionView> {
        let mut c = TestClient::connect(sock);
        let sessions = c.next_sessions(|_| true);
        c.close();
        sessions
    }

    /// Attaches and returns the screen's bytes.
    pub fn attach(&mut self, key: &str, cols: u16, rows: u16) -> Vec<u8> {
        let reply = self.request(Request::Attach {
            key: key.into(),
            cols,
            rows,
        });
        assert_eq!(reply_error(&reply), None);
        match self.next_matching(
            |m| matches!(m, Message::Screen { key: k, .. } if k == key),
            TIMEOUT,
        ) {
            Message::Screen { data, .. } => decode(&data),
            _ => unreachable!(),
        }
    }

    pub fn input(&mut self, key: &str, text: &str) {
        self.send(Request::Input {
            key: key.into(),
            data: encode_input(text),
        });
    }

    /// Opens the column terminal of the row `key` (or attaches to the one alive) and returns its
    /// screen's bytes.
    pub fn terminal_open(&mut self, key: &str, cols: u16, rows: u16) -> Vec<u8> {
        let reply = self.request(Request::TerminalOpen {
            key: key.into(),
            cols,
            rows,
            nonce: String::new(),
        });
        assert_eq!(reply_error(&reply), None);
        match self.next_matching(
            |m| matches!(m, Message::TerminalScreen { key: k, .. } if k == key),
            TIMEOUT,
        ) {
            Message::TerminalScreen { data, .. } => decode(&data),
            _ => unreachable!(),
        }
    }

    pub fn terminal_input(&mut self, key: &str, text: &str) {
        self.send(Request::TerminalInput {
            key: key.into(),
            data: encode_input(text),
            nonce: String::new(),
        });
    }

    /// Places `text` at the prompt of the row's column terminal; the refusal, if any. The reply
    /// may wait for a shell just born to reach its first prompt.
    pub fn terminal_place(&mut self, key: &str, text: &str) -> Option<String> {
        let id = self.send(Request::TerminalPlace {
            key: key.into(),
            text: text.into(),
            nonce: String::new(),
        });
        reply_error(&self.next_matching(
            |m| matches!(m, Message::Reply { id: i, .. } if *i == id),
            TIMEOUT * 2,
        ))
    }

    /// Waits until the column terminal of `key` shows `needle`, and consumes its bytes up to there.
    pub fn wait_shell(&mut self, key: &str, needle: &str) {
        self.wait_text(&shell_key(key), needle);
    }

    pub fn wait_shell_within(&mut self, key: &str, needle: &str, limit: Duration) {
        self.wait_text_within(&shell_key(key), needle, limit);
    }

    /// The pid of the row's shell, as it says it at its prompt; then its next prompt.
    pub fn shell_pid(&mut self, key: &str) -> u32 {
        // The marks are split in what is typed: only the shell's answer has them whole.
        self.terminal_input(key, "echo \"pid\"\"<$$>\"\r");
        let pid = self.between(&shell_key(key), "pid<", ">");
        self.wait_shell(key, PROMPT_READY);
        pid.parse().unwrap_or_else(|_| panic!("not a pid: {pid:?}"))
    }

    /// True when the daemon closed this connection before the deadline.
    pub fn closed_within(&mut self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            let wait = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(wait) {
                Ok(_) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => return true,
                Err(mpsc::RecvTimeoutError::Timeout) => return false,
            }
        }
    }
}

/// Runs the argosd binary with `args` against the background process whose state is in `home`;
/// returns its exit code and what it printed.
pub fn cli(home: &Path, args: &[&str]) -> (Option<i32>, String) {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_argosd"))
        .args(args)
        .env_clear()
        .env("HOME", home)
        .env("ARGOS_HOME", home)
        .output()
        .expect("the argosd binary runs");
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.code(), text)
}

/// A tool call of `argosd mcp` from inside a session, on its way: what `mcp_result` waits on.
pub struct McpCall {
    pub tag: u32,
    pub out: PathBuf,
}

/// Starts `tool` of `argosd mcp` from inside the session `key`, as Claude Code does there; with a
/// `gate`, the server starts only once that file exists. The session must be attached by `c`.
pub fn mcp_inside(
    d: &TestDaemon,
    c: &mut TestClient,
    key: &str,
    tool: &str,
    args: serde_json::Value,
    gate: Option<&Path>,
) -> McpCall {
    let tag = next_tag();
    let input = d.paths.home.join(format!("mcp-{tag}.in"));
    fs::write(&input, format!("{}\n", tool_call(tool, args))).unwrap();
    mcp_inside_from(d, c, key, &input, tag, gate)
}

fn next_tag() -> u32 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// The `tools/call` line of `tool`, with id 1.
pub fn tool_call(tool: &str, args: serde_json::Value) -> String {
    tool_call_id(1, tool, args)
}

/// The `tools/call` line of `tool`, with the id `id`.
pub fn tool_call_id(id: u64, tool: &str, args: serde_json::Value) -> String {
    serde_json::json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": {"name": tool, "arguments": args}})
    .to_string()
}

/// The same, with the server's standard input read from `input` (a fifo the test writes, say).
pub fn mcp_inside_fed(d: &TestDaemon, c: &mut TestClient, key: &str, input: &Path) -> McpCall {
    mcp_inside_from(d, c, key, input, next_tag(), None)
}

fn mcp_inside_from(
    d: &TestDaemon,
    c: &mut TestClient,
    key: &str,
    input: &Path,
    tag: u32,
    gate: Option<&Path>,
) -> McpCall {
    let out = d.paths.home.join(format!("mcp-{tag}.out"));
    let gate = gate.map_or_else(|| "-".to_string(), |g| g.display().to_string());
    c.input(
        key,
        &format!(
            "mcp {} {} {key} {} {} {tag} {gate}\r",
            env!("CARGO_BIN_EXE_argosd"),
            d.paths.home.display(),
            input.display(),
            out.display()
        ),
    );
    McpCall { tag, out }
}

/// The pid of the shell above the server of `call`, once the session printed it.
pub fn mcp_pid(c: &mut TestClient, key: &str, call: &McpCall) -> u32 {
    let mark = format!("mcp-pid-{}:", call.tag);
    c.wait_text(key, &mark);
    let mut digits = String::new();
    let deadline = Instant::now() + TIMEOUT;
    while Instant::now() < deadline {
        let screen = String::from_utf8_lossy(&c.attach(key, 0, 0)).into_owned();
        if let Some(rest) = screen.split(&mark).nth(1) {
            digits = rest.chars().take_while(char::is_ascii_digit).collect();
            if !digits.is_empty() {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    digits.parse().expect("the pid of the server's shell")
}

/// The text of the answer to `call` and whether it is an error, waiting up to `limit`.
/// The answer of `call`'s server to the request `id`, once it wrote it, and the lines before it.
pub fn mcp_answer(call: &McpCall, id: u64, limit: Duration) -> ((String, bool), usize) {
    let deadline = Instant::now() + limit;
    loop {
        if let Ok(text) = fs::read_to_string(&call.out) {
            let lines: Vec<serde_json::Value> = text
                .split_inclusive('\n')
                .filter(|l| l.ends_with('\n'))
                .filter_map(|l| serde_json::from_str(l.trim()).ok())
                .collect();
            if let Some(at) = lines.iter().position(|a| a["id"] == id) {
                let result = &lines[at]["result"];
                return (
                    (
                        result["content"][0]["text"].as_str().unwrap().to_string(),
                        result["isError"].as_bool().unwrap(),
                    ),
                    at,
                );
            }
        }
        assert!(
            Instant::now() < deadline,
            "no answer to the request {id} of the tool call {} in {limit:?}",
            call.tag
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn mcp_result(call: &McpCall, limit: Duration) -> (String, bool) {
    let deadline = Instant::now() + limit;
    loop {
        if let Ok(text) = fs::read_to_string(&call.out)
            && let Some(first) = text
                .split_inclusive('\n')
                .next()
                .filter(|l| l.ends_with('\n'))
            && let Ok(answer) = serde_json::from_str::<serde_json::Value>(first.trim())
        {
            let result = &answer["result"];
            return (
                result["content"][0]["text"].as_str().unwrap().to_string(),
                result["isError"].as_bool().unwrap(),
            );
        }
        assert!(
            Instant::now() < deadline,
            "no answer to the tool call {} in {limit:?}",
            call.tag
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A line whose window moved into Claude Code's own background process (defect of 13/11): the
/// worker runs `to`, resumed from `from`, outside argos. Its record names `named`, the line whose
/// session started the daemon (`ARGOS_SESSION` goes to every spare), which may be another line.
/// Writes the perfis table with one Claude Code home; returns the worker's process, to end, and its
/// record, for `write_record`. The roster comes from `write_roster`, before or after the record.
pub fn background_worker(
    d: &TestDaemon,
    named: &str,
    to: &str,
) -> (std::process::Child, serde_json::Value) {
    let perfis = d.paths.user_home.join(".config/perfis");
    fs::create_dir_all(&perfis).unwrap();
    let table = format!("claude\tx\t{}\npadrao\tx\n", claude_home(d).display());
    fs::write(perfis.join("raizes.tsv"), table).unwrap();
    let (child, mut record) = left_behind(named, to);
    record["cwd"] = serde_json::json!(d.work_str());
    record["updated_at"] = serde_json::json!("2026-10-28T22:00:00Z");
    (child, record)
}

/// The worker's Janus record, where argosd reads it.
pub fn write_record(d: &TestDaemon, to: &str, record: &serde_json::Value) {
    fs::write(
        d.paths.janus_dir.join(format!("claude-code-{to}.json")),
        record.to_string(),
    )
    .unwrap();
}

pub fn claude_home(d: &TestDaemon) -> std::path::PathBuf {
    d.paths.user_home.join(".claude-x")
}

/// The daemon's roster: the worker of `pid` runs `to`, a fork of `from`.
pub fn write_roster(d: &TestDaemon, pid: u32, from: &str, to: &str) {
    let home = claude_home(d);
    fs::create_dir_all(home.join("daemon")).unwrap();
    let roster = serde_json::json!({"proto": 1, "workers": {"w1": {
        "sessionId": to, "replPid": pid, "cwd": d.work_str(),
        "dispatch": {"sessionId": to, "source": "slash",
                     "launch": {"mode": "resume", "fork": true,
                                "sessionId": format!("{}/projects/p/{from}.jsonl", home.display())}},
    }}});
    fs::write(home.join("daemon/roster.json"), roster.to_string()).unwrap();
}

/// The worker with its roster written first, as Claude Code's daemon does at the claim.
pub fn sent_to_background(
    d: &TestDaemon,
    named: &str,
    from: &str,
    to: &str,
) -> std::process::Child {
    let (child, record) = background_worker(d, named, to);
    write_roster(d, child.id(), from, to);
    write_record(d, to, &record);
    child
}

/// The `claude stop` calls the fake Claude Code took, each `<id>|<folder it ran in>`.
pub fn stop_calls(d: &TestDaemon) -> Vec<String> {
    fs::read_to_string(d.paths.user_home.join("stop-calls.txt"))
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}
