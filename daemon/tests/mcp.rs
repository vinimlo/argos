//! `argosd mcp`: the tools the central (and any session) calls to list, read, open and end the
//! sessions of its own profile, over MCP's stdio transport, against a test background process.

mod support;

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use argos_core::janus::Activity;
use argos_core::pending::{Kind, Seen};
use argos_core::proto::Request;
use argos_core::terminal::RUNNING;
use serde_json::{Value, json};
use support::{
    Opts, PROMPT_READY, TIMEOUT, TestClient, TestDaemon, alive, comes_true_within, view,
    write_janus,
};

const ID: &str = "c0ffee00-1111-2222-3333-444455556666";
const TABLE: &str = "oficina\t{root}/oficina\ncliente\t{root}/cliente\npadrao\toficina\n";

struct Mcp {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next: u64,
}

impl Mcp {
    /// `argosd mcp` as Claude Code starts it from a session: `ARGOS_SESSION` names the caller (or
    /// none), in `cwd`.
    fn start(d: &TestDaemon, caller: Option<&str>, cwd: &Path, duckos: &str) -> Mcp {
        Mcp::start_with(d, caller, cwd, duckos, &[])
    }

    /// The same, with more variables, as Claude Code passes `MCP_TOOL_TIMEOUT`.
    fn start_with(
        d: &TestDaemon,
        caller: Option<&str>,
        cwd: &Path,
        duckos: &str,
        vars: &[(&str, &str)],
    ) -> Mcp {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_argosd"));
        cmd.arg("mcp")
            .env_clear()
            // `gh` and `git` are the test's own: nothing here reaches GitHub (`fake_gh`).
            .env("PATH", fake_bin(d))
            .env("HOME", d.dir.path())
            .env("ARGOS_HOME", &d.paths.home)
            .env("ARGOS_DUCKOS_ADDR", duckos)
            // How long argos_open waits for the conversation id: short here.
            .env("ARGOS_MCP_ID_WAIT_MS", "300")
            .current_dir(cwd)
            // As a shell hands it down: the folder before links are resolved.
            .env("PWD", cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(key) = caller {
            cmd.env("ARGOS_SESSION", key);
        }
        for (k, v) in vars {
            cmd.env(k, v);
        }
        let mut child = cmd.spawn().expect("argosd mcp runs");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let mut mcp = Mcp {
            child,
            stdin,
            stdout,
            next: 1,
        };
        let init = mcp.call(
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "0"}}),
        );
        assert!(init.get("result").is_some(), "{init}");
        mcp.notify("notifications/initialized");
        mcp
    }

    fn notify(&mut self, method: &str) {
        let line = json!({"jsonrpc": "2.0", "method": method}).to_string();
        writeln!(self.stdin, "{line}").unwrap();
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();
        let mut answer = String::new();
        self.stdout.read_line(&mut answer).unwrap();
        let v: Value = serde_json::from_str(&answer).expect(&answer);
        assert_eq!(v["id"], json!(id), "{v}");
        assert_eq!(v["jsonrpc"], json!("2.0"), "{v}");
        v
    }

    /// A tool call sent with no wait for its answer: its id.
    fn send(&mut self, name: &str, args: Value) -> u64 {
        let id = self.next;
        self.next += 1;
        let line = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": name, "arguments": args}});
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();
        id
    }

    /// The next answer line, whichever call it answers.
    fn answer(&mut self) -> Value {
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        serde_json::from_str(&line).expect(&line)
    }

    /// Claude Code cancels the call `id`.
    fn cancel(&mut self, id: u64) {
        let line = json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
            "params": {"requestId": id, "reason": "inventado"}});
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();
    }

    /// Standard input closes, as when Claude Code goes away: every answer still to come.
    fn rest(mut self) -> Vec<Value> {
        drop(std::mem::replace(&mut self.stdin, null_stdin()));
        let mut out = Vec::new();
        let mut line = String::new();
        while self.stdout.read_line(&mut line).unwrap_or(0) > 0 {
            out.push(serde_json::from_str(&line).expect(&line));
            line.clear();
        }
        out
    }

    /// A tool's text and whether it is an error.
    fn tool(&mut self, name: &str, args: Value) -> (String, bool) {
        let v = self.call("tools/call", json!({"name": name, "arguments": args}));
        let result = &v["result"];
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{v}"));
        (text.to_string(), result["isError"] == json!(true))
    }
}

/// A standard input to stand in for the one `rest` closes.
fn null_stdin() -> ChildStdin {
    Command::new("cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap()
        .stdin
        .take()
        .unwrap()
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A port nothing listens on.
/// The folder of the `gh` and `git` an `argosd mcp` of `d` runs: each fails, unless `fake_gh`
/// gave it answers.
fn fake_bin(d: &TestDaemon) -> std::path::PathBuf {
    let bin = d.dir.path().join("fakebin");
    if !bin.exists() {
        fake_gh(d, &[]);
    }
    bin
}

/// A `gh` and a `git` that print, for a call whose words match a pattern of `answers` (a `case`
/// pattern of the shell, the program first), its output (or run it, after `sh:`), and fail
/// otherwise.
fn fake_gh(d: &TestDaemon, answers: &[(&str, &str)]) {
    use std::os::unix::fs::PermissionsExt;
    let bin = d.dir.path().join("fakebin");
    fs::create_dir_all(&bin).unwrap();
    for program in ["gh", "git"] {
        let mut script = format!("#!/bin/sh\ncase \"{program} $*\" in\n");
        for (pattern, out) in answers.iter().filter(|(p, _)| {
            p.trim_start_matches('\'')
                .starts_with(&format!("{program} "))
        }) {
            // `sh:` runs the rest (a slow `gh`, say); anything else is printed.
            match out.strip_prefix("sh:") {
                Some(command) => script.push_str(&format!("  {pattern}) {command} ;;\n")),
                None => script.push_str(&format!("  {pattern}) printf '%s\\n' '{out}' ;;\n")),
            }
        }
        script.push_str("  *) exit 1 ;;\nesac\n");
        let file = bin.join(program);
        fs::write(&file, script).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn no_duckos() -> String {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .to_string()
}

/// A duck-os that answers every request with `body`.
fn fake_duckos(body: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let answer = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    addr
}

/// A duck-os that answers every request with `body` and counts the connections it took.
fn counting_duckos(body: &'static str) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let taken = Arc::new(AtomicUsize::new(0));
    let count = taken.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            count.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let answer = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    (addr, taken)
}

const MIRRORED: &str = r#"{"session": {"id": "c0ffee00-1111-2222-3333-444455556666", "lastState": {"state": "andando", "front": "do espelho"}}, "entries": [{"position": 0, "kind": "user", "text": "pedido do espelho", "tools": []}, {"position": 1, "kind": "assistant", "text": "Resposta do espelho.", "tools": []}]}"#;

/// A test background process with two profiles, a session at rest in each.
fn two_profiles() -> (TestDaemon, TestClient, String, String) {
    two_profiles_with(Opts::default())
}

/// The same, on top of `opts`.
fn two_profiles_with(opts: Opts) -> (TestDaemon, TestClient, String, String) {
    let d = TestDaemon::start(Opts {
        table: Some(TABLE.into()),
        ..opts
    });
    fs::create_dir(d.dir.path().join("cliente")).unwrap();
    let mut c = d.client();
    let oficina = d.dir.path().join("oficina").display().to_string();
    let cliente = d.dir.path().join("cliente").display().to_string();
    let (forja, pid) = c.start_session("forja", &oficina);
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("finished"), pid);
    let (gama, _) = c.start_session("gama", &cliente);
    c.next_sessions(|s| {
        s.iter()
            .any(|v| v.key == forja && v.activity == Some(Activity::Idle))
    });
    (d, c, forja, gama)
}

#[test]
fn initialize_says_how_to_use_the_tools() {
    let (d, _c, forja, _) = two_profiles();
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let v = m.call(
        "initialize",
        json!({"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "t", "version": "0"}}),
    );
    let r = &v["result"];
    assert_eq!(r["protocolVersion"], json!("2025-03-26"), "{v}");
    assert_eq!(r["serverInfo"]["name"], json!("argos"), "{v}");
    let text = r["instructions"]
        .as_str()
        .expect("instructions reach the system prompt");
    for word in [
        "argos_list",
        "argos_read",
        "argos_open",
        "argos_end",
        "argos_wake",
        "argos_unqueue",
        "argos_send",
        "argos_remind",
        "dormindo",
        "force",
        "central",
        "terminal",
        "argos_pending",
        "argos_pending_check",
        "argos_company",
        "argos_company_assign",
        "argos_company_power",
        "argos_company_hire",
        "argos_front_board",
        "argos_round",
        "argos_talk_open",
        "argos_talk_reply",
        "argos_talks",
        "argos_talk_review",
        "argos_talk_decide",
        "argos_queue",
        "Decisão sua",
    ] {
        assert!(text.contains(word), "{word}: {text}");
    }
    let tools = m.call("tools/list", json!({}));
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "argos_list",
            "argos_read",
            "argos_open",
            "argos_end",
            "argos_wake",
            "argos_unqueue",
            "argos_send",
            "argos_remind",
            "argos_pending",
            "argos_pending_check",
            "argos_round",
            "argos_company",
            "argos_company_assign",
            "argos_company_power",
            "argos_company_hire",
            "argos_front_board",
            "argos_talk_open",
            "argos_talk_reply",
            "argos_talks",
            "argos_talk_review",
            "argos_talk_decide",
            "argos_queue"
        ]
    );
    for t in tools["result"]["tools"].as_array().unwrap() {
        assert_eq!(t["inputSchema"]["type"], json!("object"), "{t}");
        assert!(t["description"].as_str().unwrap().len() > 40, "{t}");
    }
    // Ending a session closes the terminal of its row too, and says so.
    let end = &tools["result"]["tools"][3];
    assert!(
        end["description"].as_str().unwrap().contains("terminal"),
        "{end}"
    );
    assert_eq!(m.call("ping", json!({}))["result"], json!({}));
    assert_eq!(
        m.call("resources/list", json!({}))["error"]["code"],
        json!(-32601)
    );
}

#[test]
fn list_shows_only_the_callers_profile() {
    let (d, _c, forja, _) = two_profiles();
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let (text, error) = m.tool("argos_list", json!({}));
    assert!(!error, "{text}");
    assert!(text.contains("forja"), "{text}");
    assert!(!text.contains("gama"), "{text}");
    // The whole conversation id, which the duck-os talks ask for.
    assert!(text.contains(ID), "{text}");
    // Nothing closed today: no closing line.
    assert!(!text.contains("fechadas hoje"), "{text}");
}

#[test]
fn a_caller_outside_argos_acts_in_its_folders_profile() {
    let (d, _c, _, _) = two_profiles();
    let mut m = Mcp::start(&d, None, &d.dir.path().join("cliente"), &no_duckos());
    let (text, _) = m.tool("argos_list", json!({}));
    assert!(text.contains("gama"), "{text}");
    assert!(!text.contains("forja"), "{text}");
}

/// `oficina` with `forja` open and at rest, plus rows from before the process started: `dorme`
/// asleep, `hoje-a` and `hoje-b` closed today, `ontem` closed two days ago. An MCP server in
/// `oficina`, from outside argos.
fn a_rail_with_closed_rows() -> (TestDaemon, TestClient, Mcp) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let mut registry = argos_core::registry::Registry::default();
    for key in ["dorme", "hoje-a", "hoje-b", "ontem"] {
        registry
            .add(key.into(), key, "{root}/oficina", now - 3 * 86_400)
            .unwrap();
    }
    registry.sleep("dorme", now - 2 * 86_400);
    registry.close("hoje-a", now);
    registry.close("hoje-b", now);
    registry.close("ontem", now - 2 * 86_400);
    let d = TestDaemon::start(Opts {
        table: Some(TABLE.into()),
        sessions_json: Some(registry.to_json()),
        ..Opts::default()
    });
    let mut c = d.client();
    let oficina = d.dir.path().join("oficina");
    let (forja, pid) = c.start_session("forja", &oficina.display().to_string());
    write_janus(&d.paths.janus_dir, ID, "waiting", Some("finished"), pid);
    c.next_sessions(|s| {
        s.iter()
            .any(|v| v.key == forja && v.activity == Some(Activity::Idle))
    });
    let m = Mcp::start(&d, None, &oficina, &no_duckos());
    (d, c, m)
}

#[test]
fn closed_rows_are_one_line_by_default() {
    let (_d, _c, mut m) = a_rail_with_closed_rows();
    let (text, error) = m.tool("argos_list", json!({}));
    assert!(!error, "{text}");
    assert!(text.contains("forja"), "{text}");
    for closed in ["hoje-a", "hoje-b", "ontem"] {
        assert!(!text.contains(closed), "{closed}: {text}");
    }
    // Only the two closed today count; the one of two days ago does not.
    assert_eq!(
        text.lines().last(),
        Some("+ 2 fechadas hoje (todas=true)"),
        "{text}"
    );
}

#[test]
fn todas_gives_todays_table() {
    let (_d, _c, mut m) = a_rail_with_closed_rows();
    let (text, error) = m.tool("argos_list", json!({"todas": true}));
    assert!(!error, "{text}");
    for name in ["forja", "dorme", "hoje-a", "hoje-b", "ontem"] {
        assert!(text.contains(name), "{name}: {text}");
    }
    assert!(!text.contains("fechadas hoje"), "{text}");
    assert_eq!(
        text.lines()
            .filter(|l| l.split("  ").any(|c| c.trim() == "fechada"))
            .count(),
        3,
        "{text}"
    );
    let tools = m.call("tools/list", json!({}));
    let todas = &tools["result"]["tools"][0]["inputSchema"]["properties"]["todas"];
    assert_eq!(todas["type"], json!("boolean"), "{tools}");
    assert!(todas["description"].as_str().is_some(), "{tools}");
}

#[test]
fn a_sleeping_row_is_listed() {
    let (_d, _c, mut m) = a_rail_with_closed_rows();
    let (text, _) = m.tool("argos_list", json!({}));
    let row = text
        .lines()
        .find(|l| l.contains("dorme"))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(row.contains("dormindo"), "{text}");
}

#[test]
fn read_tells_the_state_the_turns_and_the_screen() {
    let (d, _c, forja, _) = two_profiles();
    let entries = r#"{"session": {"id": "c0ffee00-1111-2222-3333-444455556666", "lastState": {"state": "andando", "front": "relatório de teste", "next": "o resumo", "waitsOn": null, "proofKind": "vi", "proofText": "a suíte"}}, "entries": [{"position": 0, "kind": "user", "text": "monte o relatório", "tools": []}, {"position": 1, "kind": "assistant", "text": "Relatório pronto.", "tools": []}]}"#;
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &fake_duckos(entries));
    let (text, error) = m.tool("argos_read", json!({"session": "forja"}));
    assert!(!error, "{text}");
    assert!(text.starts_with("forja · sessão"), "{text}");
    assert!(text.contains("parada"), "{text}");
    assert!(text.contains(ID), "{text}");
    assert!(
        text.contains("Estado: andando · frente: relatório de teste"),
        "{text}"
    );
    assert!(text.contains("Ele: monte o relatório"), "{text}");
    assert!(text.contains("Resposta: Relatório pronto."), "{text}");
    // The fake Claude Code printed its arguments on the screen.
    assert!(text.contains("Tela agora:"), "{text}");
    assert!(text.contains("args:"), "{text}");
}

#[test]
fn read_without_the_duckos_still_shows_the_screen() {
    let (d, _c, forja, _) = two_profiles();
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let (text, error) = m.tool("argos_read", json!({"session": "forja", "lines": 5}));
    assert!(!error, "{text}");
    assert!(text.contains("Turnos: o duck-os não respondeu."), "{text}");
    assert!(text.contains("args:"), "{text}");
}

#[test]
fn read_takes_the_sessions_own_answers_before_the_mirror() {
    let (d, mut c, forja, _) = two_profiles();
    let file = d.dir.path().join("resposta.md");
    fs::write(
        &file,
        "Relatório pronto.\n\n> **Estado:** feito · frente: relatório de teste · prova: vi a suíte\n",
    )
    .unwrap();
    c.input(
        &forja,
        &format!(
            "turn {} {} {forja} c-inventada {}\r",
            env!("CARGO_BIN_EXE_argosd"),
            d.paths.home.display(),
            file.display()
        ),
    );
    c.wait_text(&forja, "turn-exit:0");
    // A duck-os that would answer: with answers kept, it is never asked.
    let (addr, taken) = counting_duckos(MIRRORED);
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &addr);
    let (text, error) = m.tool("argos_read", json!({"session": "forja"}));
    assert!(!error, "{text}");
    assert!(text.contains("respostas guardadas pelo Argos"), "{text}");
    assert!(text.contains("Resposta: Relatório pronto."), "{text}");
    assert!(
        text.contains("Estado: feito · frente: relatório de teste"),
        "{text}"
    );
    assert!(!text.contains("Ele:"), "{text}");
    assert!(!text.contains("do espelho"), "{text}");
    assert_eq!(taken.load(Ordering::SeqCst), 0, "the mirror was asked");
}

#[test]
fn read_with_the_duckos_off_asks_nothing() {
    let (d, _c, forja, _) = two_profiles();
    let (_addr, taken) = counting_duckos(MIRRORED);
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), "off");
    let (text, error) = m.tool("argos_read", json!({"session": "forja", "lines": 5}));
    assert!(!error, "{text}");
    assert!(
        text.contains("Turnos: o Argos ainda não guardou resposta desta sessão."),
        "{text}"
    );
    // The screen is still read locally.
    assert!(text.contains("args:"), "{text}");
    assert_eq!(taken.load(Ordering::SeqCst), 0);
}

#[test]
fn read_refuses_another_profiles_session() {
    let (d, _c, forja, _) = two_profiles();
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let (text, error) = m.tool("argos_read", json!({"session": "gama"}));
    assert!(error, "{text}");
    assert_eq!(
        text,
        "Nenhuma sessão do seu perfil com esse nome ou chave: gama"
    );
}

#[test]
fn open_starts_a_session_in_a_folder_of_the_profile() {
    let (d, mut c, forja, _) = two_profiles();
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let folder = d.dir.path().join("oficina").display().to_string();
    let (text, error) = m.tool(
        "argos_open",
        json!({"name": "nova", "folder": folder, "prompt": "Revise o PR de teste."}),
    );
    assert!(!error, "{text}");
    assert!(text.starts_with("Aberta: nova"), "{text}");
    c.next_sessions(|s| s.iter().any(|v| v.name == "nova" && v.open));
    // A name in use, with free_name, gets a number.
    let (text, error) = m.tool(
        "argos_open",
        json!({"name": "nova", "folder": folder, "free_name": true}),
    );
    assert!(!error, "{text}");
    assert!(text.starts_with("Aberta: nova-2"), "{text}");
}

#[test]
fn open_refuses_a_folder_of_another_profile() {
    let (d, _c, forja, _) = two_profiles();
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let folder = d.dir.path().join("cliente").display().to_string();
    let (text, error) = m.tool("argos_open", json!({"name": "nova", "folder": folder}));
    assert!(error, "{text}");
    assert!(
        text.contains("é do perfil cliente") && text.contains("oficina"),
        "{text}"
    );
}

#[test]
fn open_reads_the_profiles_of_the_argos_table_first() {
    // With `profiles.json` (slice 3 part A), the folder `cliente` is a root of `oficina` there,
    // whatever the perfis table says. Mutation: the MCP left on `raizes.tsv` -> "é do perfil cliente".
    let (d, _c, forja, _) = two_profiles();
    let root = d.dir.path().display().to_string();
    fs::write(
        d.paths.home.join("profiles.json"),
        format!(
            r#"{{"padrao":"oficina","perfis":[{{"id":"oficina","pastas":["{root}/oficina","{root}/cliente"],"claude":"{root}/.claude","dono":"perfis"}}]}}"#
        ),
    )
    .unwrap();
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let folder = d.dir.path().join("cliente").display().to_string();
    let (text, error) = m.tool("argos_open", json!({"name": "nova", "folder": folder}));
    assert!(!error, "{text}");
}

#[test]
fn end_keeps_the_guard_of_argosd_end() {
    let (d, mut c, forja, _) = two_profiles();
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let (key, pid) = c.start_session(
        "ocupada",
        &d.dir.path().join("oficina").display().to_string(),
    );
    write_janus(
        &d.paths.janus_dir,
        "ab12cd34-0000-1111-2222-333344445555",
        "working",
        None,
        pid,
    );
    c.next_sessions(|s| {
        s.iter()
            .any(|v| v.key == key && v.activity == Some(Activity::Working))
    });
    let (text, error) = m.tool("argos_end", json!({"session": "ocupada"}));
    assert!(error, "{text}");
    assert_eq!(
        text,
        "ocupada está no meio de um turno. Com --force ela encerra assim mesmo."
    );
    let (text, error) = m.tool("argos_end", json!({"session": "central"}));
    assert!(error, "{text}");
    // At rest it ends, leaves the rail and says how to resume.
    let (text, error) = m.tool("argos_end", json!({"session": "forja"}));
    assert!(!error, "{text}");
    assert!(text.starts_with("Encerrada: forja"), "{text}");
    assert!(text.contains(&format!("claude --resume {ID}")), "{text}");
}

#[test]
fn end_waits_for_force_while_the_rows_terminal_runs_a_command() {
    let (d, mut c, forja, _) = two_profiles_with(Opts {
        zsh: true,
        ..Opts::default()
    });
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    c.terminal_open(&forja, 120, 30);
    c.wait_shell(&forja, PROMPT_READY);
    let shell = c.shell_pid(&forja);
    c.terminal_input(&forja, "sleep 30\r");
    assert!(
        comes_true_within(TIMEOUT, || d.terminal_runs(&forja)),
        "sleep never led the terminal"
    );
    let (text, error) = m.tool("argos_end", json!({"session": "forja"}));
    assert!(error, "{text}");
    assert_eq!(text, RUNNING);
    // Refused before anything was asked of it: the session is open, and the shell runs on.
    assert!(view(&TestClient::current(&d.socket()), &forja).open);
    assert!(alive(shell));
    let (text, error) = m.tool("argos_end", json!({"session": "forja", "force": true}));
    assert!(!error, "{text}");
    assert!(text.starts_with("Encerrada: forja"), "{text}");
    assert!(!d.on_rail(&forja));
    assert!(
        comes_true_within(TIMEOUT, || !alive(shell)),
        "the shell outlived its row"
    );
}

#[test]
fn end_refuses_another_profiles_session() {
    let (d, _c, forja, _) = two_profiles();
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let (text, error) = m.tool("argos_end", json!({"session": "gama"}));
    assert!(error, "{text}");
    assert_eq!(
        text,
        "Nenhuma sessão do seu perfil com esse nome ou chave: gama"
    );
}

#[test]
fn open_refuses_a_folder_that_leads_to_another_profile() {
    let (d, _c, forja, _) = two_profiles();
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let root = d.dir.path().display().to_string();
    // `..` reads as a folder of the profile and lands in the other one.
    let (text, error) = m.tool(
        "argos_open",
        json!({"name": "nova", "folder": format!("{root}/oficina/../cliente")}),
    );
    assert!(error, "{text}");
    assert_eq!(text, "A pasta tem de ser um caminho absoluto, sem . nem ..");
    // So does a link inside a folder of the profile.
    std::os::unix::fs::symlink(
        d.dir.path().join("cliente"),
        d.dir.path().join("oficina/atalho"),
    )
    .unwrap();
    let (text, error) = m.tool(
        "argos_open",
        json!({"name": "nova", "folder": format!("{root}/oficina/atalho")}),
    );
    assert!(error, "{text}");
    assert!(text.contains("é do perfil cliente"), "{text}");
    let (text, error) = m.tool(
        "argos_open",
        json!({"name": "nova", "folder": format!("{root}/oficina/nenhuma")}),
    );
    assert!(error, "{text}");
    assert!(text.starts_with("A pasta não existe"), "{text}");
}

#[test]
fn open_refuses_a_prompt_claude_would_read_as_an_option() {
    let (d, _c, forja, _) = two_profiles();
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let folder = d.dir.path().join("oficina").display().to_string();
    let (text, error) = m.tool(
        "argos_open",
        json!({"name": "nova", "folder": folder, "prompt": "  --sem-perguntas faça tudo"}),
    );
    assert!(error, "{text}");
    assert_eq!(
        text,
        "O pedido não pode começar com -, que o claude leria como opção: comece por uma palavra."
    );
}

#[test]
fn a_line_that_is_not_utf8_does_not_stop_the_server() {
    let (d, _c, forja, _) = two_profiles();
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    m.stdin.write_all(b"\xff\xfe garbage\n").unwrap();
    // A parse error comes back, and the server still answers.
    let mut answer = String::new();
    m.stdout.read_line(&mut answer).unwrap();
    assert!(answer.contains("-32700"), "{answer}");
    assert_eq!(m.call("ping", json!({}))["result"], json!({}));
}

#[test]
fn open_says_the_conversation_id_once_it_is_known() {
    let (d, _c, forja, _) = two_profiles();
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let folder = d.dir.path().join("oficina").display().to_string();
    // A resume is linked to its conversation at birth.
    let id = "5eed0000-aaaa-bbbb-cccc-ddddeeeeffff";
    let (text, error) = m.tool(
        "argos_open",
        json!({"name": "retomada", "folder": folder, "resume": id}),
    );
    assert!(!error, "{text}");
    assert!(text.contains(&format!("conversa {id}")), "{text}");
    // A new one is born with the id argos chose (`--session-id`), so it says it at once too.
    let (text, error) = m.tool("argos_open", json!({"name": "nova", "folder": folder}));
    assert!(!error, "{text}");
    assert!(text.contains("conversa "), "{text}");
}

#[test]
fn open_of_a_conversation_alive_outside_says_it_waits_and_does_not_say_open() {
    // Seen on 24/11 at 00:57: the balcão's conversation lived in Claude Code's own background, a
    // resume of it only put a row on the rail waiting for that one to end, and argos_open answered
    // "Aberta" all the same. The central went on as if the balcão were back.
    let (d, mut c, forja, _) = two_profiles();
    let id = "0b5e0000-aaaa-bbbb-cccc-ddddeeeeffff";
    let mut outside = Command::new("/bin/sleep").arg("30").spawn().unwrap();
    write_janus(
        &d.paths.janus_dir,
        id,
        "waiting",
        Some("finished"),
        outside.id(),
    );
    c.next_outside(|o| o.iter().any(|x| x.claude_session_id == id));
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let folder = d.dir.path().join("oficina").display().to_string();
    let (text, error) = m.tool(
        "argos_open",
        json!({"name": "de-fora", "folder": folder, "resume": id}),
    );
    outside.kill().ok();
    outside.wait().ok();
    assert!(!error, "{text}");
    // Mutation: the answer of an opened session -> "Aberta", with nothing running in the Argos.
    assert!(!text.starts_with("Aberta"), "{text}");
    let key = TestClient::current(&d.socket())
        .into_iter()
        .find(|s| s.name == "de-fora")
        .map(|s| s.key)
        .expect("the row on the rail");
    assert_eq!(
        text,
        format!(
            "A conversa {id} está aberta fora do Argos (no fundo do próprio Claude Code ou em outro terminal). \
             A linha de-fora (chave {key}) fica no trilho esperando ela fechar e abre sozinha quando isso acontecer. \
             Para trazê-la agora, feche-a onde está; no fundo do Claude Code é `claude stop 0b5e0000`, que guarda a conversa. \
             Se o `claude stop` não achar a sessão (o Claude Code perdeu o registro dela), o processo de fundo segue vivo \
             e só quem é dono dele o para: é o que segura o socket `rv/0b5e0000.sock` do daemon do Claude Code \
             (`lsof -U | grep rv/0b5e0000.sock` mostra o número dele). O Argos não encerra esse processo."
        )
    );
}

/// The window reports a Para você on `key`; its id.
fn reported(c: &mut TestClient, key: &str, title: &str) -> String {
    let reply = c.request(Request::PendingSeen {
        seen: Seen {
            key: key.into(),
            conversation: None,
            kind: Kind::Task,
            title: title.into(),
            body: String::new(),
            commands: vec![],
            profile: None,
            name: None,
        },
        nonce: String::new(),
    });
    assert_eq!(support::reply_error(&reply), None);
    c.pending_of(key)
        .into_iter()
        .find(|i| i.title == title)
        .expect("the request reported")
        .id
}

#[test]
fn argos_pending_lists_the_open_ones() {
    let (d, mut c, forja, _) = two_profiles();
    let id = reported(&mut c, &forja, "Rodar o roteiro inventado.");
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let (text, error) = m.tool("argos_pending", json!({"session": "forja"}));
    assert!(!error, "{text}");
    assert_eq!(
        text,
        format!("{id} · Para você · Rodar o roteiro inventado.")
    );
    let (none, error) = m.tool("argos_pending", json!({"session": "forja-nada"}));
    assert!(error, "{none}");
}

#[test]
fn argos_round_groups_the_profile_s_rows_by_their_last_line() {
    let (d, mut c, forja, _) = two_profiles();
    turn_inside(
        &d,
        &mut c,
        &forja,
        "Pronto o roteiro.\n\n> **Estado:** esperando · frente: o roteiro inventado · próximo: rodar a linha · \
         espera: ele · segue: nada, plano acabou · prova: rodei\n",
    );
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let (text, error) = m.tool("argos_round", json!({}));
    assert!(!error, "{text}");
    assert!(
        text.starts_with("# Ronda — 1 sessão aberta: 1 espera ele"),
        "{text}"
    );
    assert!(
        text.contains("Chamando agora: o roteiro inventado (forja)."),
        "{text}"
    );
    assert!(
        text.contains("## Esperando ele\n- forja · o roteiro inventado → rodar a linha · há "),
        "{text}"
    );
    // The other profile's row never shows, and a session that is not the central marks nothing.
    assert!(!text.contains("gama"), "{text}");
    assert!(
        text.contains("Primeira leitura: nada marcado como mudado."),
        "{text}"
    );
    let (again, _) = m.tool("argos_round", json!({}));
    assert!(again.contains("Primeira leitura"), "{again}");
}

#[test]
fn argos_round_as_the_central_marks_on_disk_and_another_read_does_not_move_it() {
    let (d, mut c, forja, _) = two_profiles_with(Opts {
        central: true,
        ..Opts::default()
    });
    let rail = c.next_sessions(|s| s.iter().any(|v| v.central && v.profile == "oficina"));
    let central = rail
        .iter()
        .find(|v| v.central && v.profile == "oficina")
        .expect("the central of oficina")
        .key
        .clone();
    turn_inside(
        &d,
        &mut c,
        &forja,
        "Pronto.\n\n> **Estado:** esperando · frente: o roteiro inventado · próximo: rodar · espera: ele · \
         segue: nada, plano acabou · prova: rodei\n",
    );
    let file = d.paths.home.join("round").join("oficina.json");
    let mut m = Mcp::start(&d, Some(&central), d.dir.path(), &no_duckos());
    let (first, error) = m.tool("argos_round", json!({}));
    assert!(!error, "{first}");
    assert!(first.contains("Primeira leitura"), "{first}");
    assert!(!first.contains("- central"), "{first}");
    let kept = fs::read_to_string(&file).expect("the central's mark is on disk");
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&file).unwrap().permissions())
            & 0o777,
        0o600
    );
    // A new line, then another session reads the round: it moves nothing, so the central still
    // sees the line as news.
    turn_inside(
        &d,
        &mut c,
        &forja,
        "Andando.\n\n> **Estado:** andando · frente: o roteiro inventado · próximo: outro passo · prova: rodei\n",
    );
    let mut other = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let (theirs, _) = other.tool("argos_round", json!({}));
    assert!(theirs.contains("Primeira leitura"), "{theirs}");
    assert_eq!(fs::read_to_string(&file).unwrap(), kept);
    // A new process of the central (an argosd restart, the morning's central) reads the mark.
    let mut again = Mcp::start(&d, Some(&central), d.dir.path(), &no_duckos());
    let (second, _) = again.tool("argos_round", json!({}));
    assert!(
        second.contains("- forja · o roteiro inventado → outro passo · há ")
            && second.contains(" · mudou"),
        "{second}"
    );
    assert!(
        second.contains("0 sem novidade desde a sua última leitura"),
        "{second}"
    );
}

#[test]
fn argos_pending_check_notes_it() {
    let (d, mut c, forja, _) = two_profiles();
    let id = reported(&mut c, &forja, "Rodar o roteiro inventado.");
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let (text, error) = m.tool(
        "argos_pending_check",
        json!({"id": id, "note": "vi o #140"}),
    );
    assert!(!error, "{text}");
    // No gh answers here: nothing confirms the PR.
    assert_eq!(
        text,
        "Conferido, mas não consegui confirmar pelo gh o PR #140 mesclado: o pedido fica na lista com a nota, para ele tirar."
    );
    let (list, _) = m.tool("argos_pending", json!({"session": "forja"}));
    assert!(list.ends_with("\n   Conferido: vi o #140"), "{list}");
    // It stays open: only he takes it off.
    assert_eq!(c.pending_of(&forja).len(), 1);
    // A plain proof takes it into the fold, and the session that checked it is named there.
    let (text, error) = m.tool(
        "argos_pending_check",
        json!({"id": id, "note": "Gravei em /tmp/saida.txt."}),
    );
    assert!(!error, "{text}");
    assert!(text.contains("saiu da lista dele"), "{text}");
    assert!(c.pending_of(&forja).is_empty());
    let fold = c.pending_fold_of(&forja);
    assert_eq!(fold[0].checked_by.as_deref(), Some(forja.as_str()));
}

#[test]
fn a_pr_or_a_commit_the_note_cites_is_confirmed_with_gh_in_the_row_s_folder() {
    let (d, mut c, forja, _) = two_profiles();
    fake_gh(
        &d,
        &[
            (
                "'git -C '*'/oficina remote get-url origin'",
                "git@github.com:dono-x/oficina.git",
            ),
            (
                "'gh repo view dono-x/oficina --json defaultBranchRef -q .defaultBranchRef.name'",
                "main",
            ),
            (
                "'gh pr view 12 -R dono-x/oficina --json state -q .state'",
                "MERGED",
            ),
            (
                "'gh pr view 13 -R dono-x/oficina --json state -q .state'",
                "OPEN",
            ),
            (
                "'gh api repos/dono-x/oficina/compare/main...a5f3670b -q .status'",
                "behind",
            ),
        ],
    );
    let open = reported(&mut c, &forja, "Abrir o conserto inventado.");
    let merged = reported(&mut c, &forja, "Juntar o conserto inventado.");
    let unknown = reported(&mut c, &forja, "Olhar o conserto inventado.");
    let pushed = reported(&mut c, &forja, "Subir o conserto inventado.");
    let timed = reported(&mut c, &forja, "Rodar o conserto inventado.");
    let not_done = reported(&mut c, &forja, "Fechar o conserto inventado.");
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let mut check = |id: &str, note: &str| {
        let (text, error) = m.tool("argos_pending_check", json!({"id": id, "note": note}));
        assert!(!error, "{text}");
        text
    };
    // A PR found unmerged says the work is not done: it stays.
    assert_eq!(
        check(&open, "Subiu no PR #13."),
        "Conferido, mas o gh mostra o PR #13 sem merge: o pedido fica na lista com a nota, para ele tirar."
    );
    // One found nowhere says nothing: it stays.
    assert_eq!(
        check(&unknown, "Subiu no PR #14."),
        "Conferido, mas não consegui confirmar pelo gh o PR #14 mesclado: o pedido fica na lista com a nota, para ele tirar."
    );
    // A PR merged and a commit on the default branch each take theirs into the fold.
    let left = "Conferido: o gh confirmou a prova, e o pedido saiu da lista dele para \"Saiu porque foi feito\" (ele pode desfazer).";
    assert_eq!(check(&merged, "Juntei o PR #12."), left);
    assert_eq!(check(&pushed, "Subiu no a5f3670b."), left);
    // Nothing found by gh, and a time: it leaves by the time, and gh is not said to confirm it.
    assert_eq!(
        check(&timed, "Subiu no PR #14 às 10:00."),
        "Conferido: a nota cita um arquivo ou uma hora, e o pedido saiu da lista dele para \"Saiu porque foi feito\" (ele pode desfazer)."
    );
    // A note that says it was not done proves nothing, with a merged PR and a time in it.
    assert_eq!(
        check(
            &not_done,
            "Não foi feito: virou lembrete às 09:00, o PR #12 era outro (ab12cd34)."
        ),
        "Conferido: a nota fica no pedido, que segue na lista para ele tirar."
    );
    let mut still: Vec<String> = c.pending_of(&forja).into_iter().map(|i| i.id).collect();
    still.sort();
    let mut want = vec![open.clone(), unknown.clone(), not_done.clone()];
    want.sort();
    assert_eq!(still, want);
    let mut fold: Vec<String> = c
        .pending_fold_of(&forja)
        .into_iter()
        .map(|i| i.id)
        .collect();
    fold.sort();
    let mut gone = vec![merged, pushed, timed];
    gone.sort();
    assert_eq!(fold, gone);
}

/// `text` as the answer of a turn of `key`, sent from inside its session (`argosd turn`).
fn turn_inside(d: &TestDaemon, c: &mut TestClient, key: &str, text: &str) {
    let file = d.paths.home.join(format!("turno-{key}.md"));
    fs::write(&file, text).unwrap();
    c.input(
        key,
        &format!(
            "turn {} {} {key} c-inventada {}\r",
            env!("CARGO_BIN_EXE_argosd"),
            d.paths.home.display(),
            file.display()
        ),
    );
    c.wait_text(key, "turn-exit:0");
}

/// Two rows of the profile in their own repositories: `balcao` first on the rail, then `caixa`.
fn two_repositories(d: &TestDaemon, c: &mut TestClient) -> (String, String) {
    let mut keys = Vec::new();
    for (name, folder) in [("balcao", "outra"), ("caixa", "loja")] {
        let dir = d.dir.path().join("oficina").join(folder);
        fs::create_dir_all(&dir).unwrap();
        keys.push(c.start_session(name, &dir.display().to_string()).0);
    }
    (keys.remove(0), keys.remove(0))
}

const PR_7: &[(&str, &str)] = &[
    (
        "'git -C '*'/loja remote get-url origin'",
        "git@github.com:dono-x/loja.git",
    ),
    (
        "'git -C '*'/outra remote get-url origin'",
        "git@github.com:dono-x/outra.git",
    ),
    (
        "'gh repo view dono-x/loja --json defaultBranchRef -q .defaultBranchRef.name'",
        "main",
    ),
    (
        "'gh repo view dono-x/outra --json defaultBranchRef -q .defaultBranchRef.name'",
        "main",
    ),
    (
        "'gh pr view 7 -R dono-x/loja --json state -q .state'",
        "MERGED",
    ),
    (
        "'gh pr view 7 -R dono-x/outra --json state -q .state'",
        "OPEN",
    ),
];

#[test]
fn a_bare_pr_is_looked_up_in_the_folder_of_the_row_that_asked_it_never_a_repeater_s() {
    // `caixa` asks it, and `balcao`, earlier on the rail, repeats it (a central or a chief
    // relays so): its list has the request too, and its repository is not the one the PR is in.
    let (d, mut c, forja, _) = two_profiles();
    fake_gh(&d, PR_7);
    let (balcao, caixa) = two_repositories(&d, &mut c);
    turn_inside(
        &d,
        &mut c,
        &caixa,
        "> **Para você:** Juntar o conserto inventado da loja.\n",
    );
    let id = c.pending_of(&caixa)[0].id.clone();
    turn_inside(
        &d,
        &mut c,
        &balcao,
        &format!(
            "Repasso.\n\n> **Para você:** Juntar o conserto inventado da loja (pedido {id}).\n"
        ),
    );
    assert_eq!(c.pending_of(&balcao)[0].id, id, "the repeat joined it");
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let (text, error) = m.tool(
        "argos_pending_check",
        json!({"id": id, "note": "Juntei o PR #7."}),
    );
    assert!(!error, "{text}");
    assert!(
        text.starts_with("Conferido: o gh confirmou a prova"),
        "{text}"
    );
    assert!(c.pending_of(&caixa).is_empty());
}

#[test]
fn a_check_waiting_on_gh_holds_no_other_tool_and_one_cut_short_sends_no_proof() {
    let (d, mut c, forja, _) = two_profiles();
    let mut slow: Vec<(&str, &str)> = PR_7[..4].to_vec();
    slow.push((
        "'gh pr view 7 -R dono-x/loja --json state -q .state'",
        "sh:/bin/sleep 4; printf 'MERGED\\n'",
    ));
    fake_gh(&d, &slow);
    let (_, caixa) = two_repositories(&d, &mut c);
    turn_inside(
        &d,
        &mut c,
        &caixa,
        "> **Para você:** Juntar o conserto inventado da loja.\n",
    );
    let id = c.pending_of(&caixa)[0].id.clone();
    // Claude Code gives up on a call at 6 s: the check has 1 s for gh in all.
    let mut m = Mcp::start_with(
        &d,
        Some(&forja),
        d.dir.path(),
        &no_duckos(),
        &[("MCP_TOOL_TIMEOUT", "6000")],
    );
    let check = m.send(
        "argos_pending_check",
        json!({"id": id, "note": "Juntei o PR #7."}),
    );
    // The session's other tools answer meanwhile (`tool` asserts the answer is its own).
    let (list, _) = m.tool("argos_pending", json!({"session": "caixa"}));
    assert!(list.contains(&id), "{list}");
    let cut = m.answer();
    assert_eq!(cut["id"], json!(check), "{cut}");
    assert_eq!(
        cut["result"]["content"][0]["text"],
        json!(
            "Conferido, mas o gh não respondeu a tempo: o pedido fica na lista com a nota, para ele tirar."
        )
    );
    assert_eq!(c.pending_of(&caixa).len(), 1, "no proof went");
    drop(m);
    // Cancelled by Claude Code while gh runs, with all the time it wants, a check gets no
    // answer and sends no proof, though gh says merged at the end.
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let gone = m.send(
        "argos_pending_check",
        json!({"id": id, "note": "Juntei o PR #7."}),
    );
    std::thread::sleep(std::time::Duration::from_millis(500));
    m.cancel(gone);
    let rest = m.rest();
    assert!(rest.iter().all(|v| v["id"] != json!(gone)), "{rest:?}");
    assert_eq!(c.pending_of(&caixa).len(), 1, "no proof went");
}

#[test]
fn a_request_of_another_profile_is_unknown() {
    let (d, mut c, forja, gama) = two_profiles();
    let id = reported(&mut c, &gama, "Pedido do outro perfil.");
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let (text, error) = m.tool("argos_pending_check", json!({"id": id, "note": "vi"}));
    assert!(error, "{text}");
    assert_eq!(text, "Esse pedido não existe mais.");
    assert!(c.pending_of(&gama)[0].note.is_none());
    let (text, error) = m.tool("argos_pending", json!({"session": "gama"}));
    assert!(error, "{text}");
}

#[test]
fn argos_pending_says_when_nothing_waits() {
    let (d, _c, forja, _) = two_profiles();
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let (text, error) = m.tool("argos_pending", json!({"session": "forja"}));
    assert!(!error, "{text}");
    assert_eq!(text, "Nada espera por ele nesta sessão.");
}

#[test]
fn company_assign_named_for_a_session_from_outside_it_is_refused() {
    // ARGOS_SESSION says what the environment wants: argosd checks that the call comes from
    // inside the session it names, and this process is not.
    let (d, mut c, forja, _) = two_profiles();
    let oficina = d.dir.path().join("oficina").display().to_string();
    c.create("tarefa-um", &oficina);
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let (text, error) = m.tool(
        "argos_company_assign",
        json!({"session": "tarefa-um", "post": "loja-codigo"}),
    );
    assert!(error, "{text}");
    assert_eq!(
        text,
        "Só uma sessão do Argos muda a empresa, e de dentro dela."
    );
}

#[test]
fn open_refuses_the_name_of_a_post_of_the_company() {
    // A session with a post's name is its occupant, and a chief by its name: filling a post is
    // his (decision E, and the security review of #129).
    let (d, _c, forja, _) = two_profiles_with(Opts {
        company_json: Some(
            r#"{"oficina": {"setores": [{"id": "forno", "pastas": ["/r/forno"],
                "postos": [{"nome": "forno-chefe", "cargo": "chefe"},
                           {"nome": "forno-2", "cargo": "codigo"}]}],
                "servicos": [{"nome": "balcao-teste"}]}}"#
                .into(),
        ),
        ..Opts::default()
    });
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let folder = d.dir.path().join("oficina").display().to_string();
    for name in ["forno-chefe", "balcao-teste"] {
        let (text, error) = m.tool(
            "argos_open",
            json!({"name": name, "folder": folder, "prompt": "Abra o posto."}),
        );
        assert!(error, "{text}");
        assert_eq!(
            text,
            format!(
                "O nome {name} é de um posto da empresa: peça à central o argos_company_hire, que pede o ok dele."
            )
        );
    }
    assert!(
        !TestClient::current(&d.socket())
            .iter()
            .any(|v| v.name == "forno-chefe" || v.name == "balcao-teste")
    );
    let (text, error) = m.tool(
        "argos_open",
        json!({"name": "forno", "folder": folder, "prompt": "Uma tarefa."}),
    );
    assert!(!error, "{text}");
    // With the name in use, the free name skips the post forno-2 (security review of #129).
    let (text, error) = m.tool(
        "argos_open",
        json!({"name": "forno", "folder": folder, "free_name": true}),
    );
    assert!(!error, "{text}");
    assert!(text.starts_with("Aberta: forno-3"), "{text}");
}

#[test]
fn argos_queue_reads_the_work_queue() {
    let (d, _c, forja, _) = two_profiles();
    let mut m = Mcp::start(&d, Some(&forja), d.dir.path(), &no_duckos());
    let (text, error) = m.tool("argos_queue", json!({}));
    assert!(!error, "{text}");
    assert_eq!(
        text,
        "sessao: 0 de 3 vagas\nfundo: 0 de 1 vaga\nlocal: 0 de 2 vagas\nleve: 0 rodando, sem teto\n"
    );
}
