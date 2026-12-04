//! How a session and a column terminal are born on Windows.
//!
//! On Windows the program called parses its own command line, so every layer between argosd and
//! Claude Code (PowerShell, or the `cmd.exe` behind a `.cmd`) would parse the first prompt again
//! and could run part of it. A session is therefore `claude.exe` itself with an argument vector,
//! never a line for a shell: the PTY builds the command line by the MSVCRT rule. Only the column
//! terminal is PowerShell, and it carries none of our values.
//!
//! No login shell rebuilds the environment either: argosd starts at logon with the user's own
//! (PATH, a corporate proxy, `CLAUDE_CODE_GIT_BASH_PATH`), and a session keeps it, minus what
//! would make Claude Code think it runs inside another session.

use std::collections::BTreeMap;

use crate::launch::{FOLDERS_MAX, FOLDERS_TOO_MANY, Launch};

pub const NO_CENTRAL: &str = "A central não roda no Windows.";
pub const NO_CLAUDE: &str = "O Claude Code não está instalado: falta o claude.exe no PATH. Instale-o pelo instalador nativo do Windows.";

/// The variables a session or a terminal never takes from the process that started argosd: the
/// marks of a Claude Code session (argosd started from inside one), argos's own and the
/// terminal's name. Compared without case, as Windows compares them. `CLAUDE_CODE_GIT_BASH_PATH`
/// and the user's other `CLAUDE_CODE_*` settings stay: on Windows they come from the user's own
/// environment, not from a parent session.
pub const ENV_DROP: &[&str] = &[
    "CLAUDECODE",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_SSE_PORT",
    "CLAUDE_CENTRAL",
    "ARGOS_SESSION",
    "ARGOS_TERMINAL",
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
];

/// The arguments after `claude.exe` for a launch, one per element: nothing is quoted, because no
/// shell reads them. A central does not run on Windows.
pub fn claude_args(launch: &Launch, folders: &[String]) -> Result<Vec<String>, String> {
    if folders.len() > FOLDERS_MAX {
        return Err(FOLDERS_TOO_MANY.into());
    }
    let mut args: Vec<String> = Vec::new();
    let s = |v: &str| v.to_string();
    if matches!(
        launch,
        Launch::New { .. } | Launch::Born { .. } | Launch::Resume { .. }
    ) {
        for folder in folders {
            args.extend([s("--add-dir"), folder.clone()]);
        }
    }
    let prompt = |args: &mut Vec<String>, prompt: Option<&str>| {
        if let Some(prompt) = prompt {
            // `--` ends the options: a prompt that starts with a dash stays the prompt.
            args.extend([s("--"), s(prompt)]);
        }
    };
    match launch {
        Launch::New { name, prompt: p } => {
            args.extend([s("-n"), s(name)]);
            prompt(&mut args, *p);
        }
        Launch::Born {
            claude_session_id,
            name,
            prompt: p,
            auto_title,
        } => {
            args.extend([s("--session-id"), s(claude_session_id)]);
            if !auto_title {
                args.extend([s("-n"), s(name)]);
            }
            prompt(&mut args, *p);
        }
        Launch::Resume {
            claude_session_id,
            name,
            auto_title,
        } => {
            args.extend([s("--resume"), s(claude_session_id)]);
            if !auto_title {
                args.extend([s("-n"), s(name)]);
            }
        }
        Launch::Post {
            name,
            model,
            effort,
            prompt: p,
        } => {
            args.extend([s("-n"), s(name)]);
            if let Some(model) = model {
                args.extend([s("--model"), s(model)]);
            }
            if let Some(effort) = effort {
                args.extend([s("--effort"), s(effort)]);
            }
            prompt(&mut args, Some(p));
        }
        Launch::Central { .. } | Launch::CentralResume { .. } => return Err(NO_CENTRAL.into()),
    }
    Ok(args)
}

/// `claude.exe` on the PATH (`;`-separated, as Windows writes it), first folder first; `exists`
/// says whether a file is there. Only the `.exe`: a `claude.cmd` (the npm install) would run
/// through `cmd.exe`, which reads `&` and `|` in a prompt as commands.
pub fn find_claude(path: &str, exists: impl Fn(&str) -> bool) -> Result<String, String> {
    path.split(';')
        .map(|dir| dir.trim().trim_matches('"').trim_end_matches(['\\', '/']))
        .filter(|dir| !dir.is_empty())
        .map(|dir| format!("{dir}\\claude.exe"))
        .find(|candidate| exists(candidate))
        .ok_or_else(|| NO_CLAUDE.to_string())
}

/// The Claude Code a session runs: `ARGOS_CLAUDE` when it is set, else `claude.exe` on the PATH.
/// What is set must be the whole path of an `.exe` that is there: a `.cmd` runs under `cmd.exe`,
/// which reads the first prompt again, and a bare name would be completed by the PATHEXT.
pub fn claude_from(
    given: &str,
    path: &str,
    exists: impl Fn(&str) -> bool,
) -> Result<String, String> {
    if given == "claude" {
        return find_claude(path, exists);
    }
    let b = given.as_bytes();
    let whole = given.starts_with("\\\\")
        || (b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\');
    let exe = given.len() > 4
        && given.is_char_boundary(given.len() - 4)
        && given[given.len() - 4..].eq_ignore_ascii_case(".exe");
    if whole && exe && exists(given) {
        Ok(given.to_string())
    } else {
        Err(not_an_exe(given))
    }
}

/// What a session hears when `ARGOS_CLAUDE` is not the whole path of an `.exe`.
pub fn not_an_exe(given: &str) -> String {
    format!("O ARGOS_CLAUDE precisa ser o caminho inteiro de um claude.exe: {given}")
}

/// The session's name read from its title (`crate::title`), but never the program's own: on
/// Windows Node names the console after the program, and ConPTY hands that on as a title, so a
/// session opened as `amostra` was renamed `claude` (sample of 26/11).
pub fn name_from_title(title: &str) -> Option<String> {
    crate::title::name_from_title(title).filter(|name| name != "claude")
}

/// The port of the accounts proxy on Windows, on the loopback only.
pub const PROXY_PORT: u16 = 4130;

/// The profile the proxy serves, the one key of its queue in `politica.json`.
pub const PROXY_PROFILE: &str = "argos";

/// A session's environment through the accounts proxy, as the perfis' `claude` function sets it: the
/// base URL on the loopback, Claude Code's first-party features kept, and the profile in a header.
/// A session with an account or a base URL of its own goes as it is, and headers of its own stay.
/// Only for a port that answers: argosd asks before each birth.
pub fn with_proxy(mut env: BTreeMap<String, String>, port: u16) -> BTreeMap<String, String> {
    let has =
        |env: &BTreeMap<String, String>, key: &str| env.keys().any(|k| k.eq_ignore_ascii_case(key));
    if has(&env, "ANTHROPIC_BASE_URL") || has(&env, "CLAUDE_CONFIG_DIR") {
        return env;
    }
    env.insert(
        "ANTHROPIC_BASE_URL".into(),
        format!("http://127.0.0.1:{port}"),
    );
    env.insert(
        "_CLAUDE_CODE_ASSUME_FIRST_PARTY_BASE_URL".into(),
        "1".into(),
    );
    if !has(&env, "ANTHROPIC_CUSTOM_HEADERS") {
        env.insert(
            "ANTHROPIC_CUSTOM_HEADERS".into(),
            format!("x-perfis-perfil: {PROXY_PROFILE}"),
        );
    }
    env
}

/// The accounts proxy's argument vector: the embedded Python, isolated (`-I`: no user site, no
/// variables of Python's), the proxy and its options. No shell reads it, and no secret is on it:
/// the proxy reads each account's token from its folder.
pub fn proxy_argv(python: &str, script: &str, claude: &str, port: u16) -> Vec<String> {
    [
        python,
        "-I",
        script,
        "--perfil",
        PROXY_PROFILE,
        "--porta",
        &port.to_string(),
        "--claude",
        claude,
    ]
    .map(str::to_string)
    .to_vec()
}

/// The PowerShell of the column terminal: `pwsh.exe` when the PATH has it, else Windows
/// PowerShell 5.1, which every Windows 10 and 11 carries under the system root.
pub fn pick_shell(pwsh: Option<&str>, system_root: &str) -> String {
    match pwsh {
        Some(pwsh) => pwsh.to_string(),
        None => format!(
            "{}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe",
            system_root.trim_end_matches('\\')
        ),
    }
}

/// The column terminal: PowerShell with the user's profile and no banner.
pub fn terminal_argv(shell: &str) -> Vec<String> {
    vec![shell.to_string(), "-NoLogo".to_string()]
}

/// What every process argosd starts on Windows has: the inherited environment minus `ENV_DROP`,
/// `HOME` (the user's profile folder when there is none: Claude Code plugins read it), `TERM` and
/// `COLORTERM`. A key keeps the spelling it came with.
fn base_env(inherited: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut env: BTreeMap<String, String> = inherited
        .iter()
        .filter(|(k, _)| !ENV_DROP.iter().any(|d| d.eq_ignore_ascii_case(k)))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let has = |env: &BTreeMap<String, String>, name: &str| {
        env.keys().any(|k| k.eq_ignore_ascii_case(name))
    };
    if !has(&env, "HOME") {
        let profile = env
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("USERPROFILE"))
            .map(|(_, v)| v.clone());
        if let Some(profile) = profile {
            env.insert("HOME".into(), profile);
        }
    }
    for (name, value) in [("TERM", "xterm-256color"), ("COLORTERM", "truecolor")] {
        env.retain(|k, _| !k.eq_ignore_ascii_case(name));
        env.insert(name.into(), value.into());
    }
    env
}

/// A session's environment on Windows: `base_env`, the terminal's name as Claude Code reads it
/// (the same as on the Mac, `launch::session_env`) and the session's key as `ARGOS_SESSION`.
pub fn session_env(inherited: &BTreeMap<String, String>, key: &str) -> BTreeMap<String, String> {
    let mut env = base_env(inherited);
    env.insert("TERM_PROGRAM".into(), "WezTerm".into());
    env.insert("FORCE_HYPERLINK".into(), "1".into());
    env.insert("ARGOS_SESSION".into(), key.into());
    env
}

/// A column terminal's environment on Windows: `base_env` and its key as `ARGOS_TERMINAL`.
pub fn terminal_env(inherited: &BTreeMap<String, String>, key: &str) -> BTreeMap<String, String> {
    let mut env = base_env(inherited);
    env.insert("ARGOS_TERMINAL".into(), key.into());
    env
}

/// The mark of argosd's pipe for a home (`transport::address`): FNV-1a 64 in hex of the home's
/// path, lowercase and with `/` read as `\\`, as Windows names one folder by many spellings.
pub fn pipe_mark(home: &str) -> String {
    let path = home.replace('/', "\\").to_lowercase();
    crate::profile::plugin_mark(path.trim_end_matches('\\'))
}

/// The pipe's security descriptor in SDDL: the user `sid` as its owner, said outright (an elevated
/// process would otherwise give it to the Administrators group), and a protected DACL (nothing
/// inherited) with one entry, all access for that user. No other user, not even an administrator's
/// process, opens it; a client checks the owner (`transport::connect`).
pub fn pipe_sddl(sid: &str) -> String {
    format!("O:{sid}D:P(A;;GA;;;{sid})")
}

/// Whether two canonical image paths name the same program: without the `\\?\` prefix that
/// canonicalizing adds, with `/` read as `\\` and without case. Short 8.3 names are resolved by
/// canonicalizing first, not here.
pub fn same_image(a: &str, b: &str) -> bool {
    let bare = |p: &str| {
        let p = p.strip_prefix(r"\\?\UNC\").map_or_else(
            || p.strip_prefix(r"\\?\").unwrap_or(p).to_string(),
            |rest| format!(r"\\{rest}"),
        );
        p.replace('/', "\\").to_lowercase()
    };
    bare(a) == bare(b)
}

/// ConPTY asks the terminal where the cursor is (`ESC[6n`) before anything else, and lets none of
/// the program's output through until it hears back. A session opened with no window attached
/// would wait for ever, and a window attached later never sees the question. So argosd answers it
/// (`CURSOR_HOME`) and takes it out of the output: the window would answer twice. Only the
/// question that opens the stream: any later one is the program's own, and the window answers it.
pub const CURSOR_QUERY: &[u8] = b"\x1b[6n";
pub const CURSOR_HOME: &[u8] = b"\x1b[1;1R";

/// The first output of a PTY without ConPTY's opening question, when it starts with it.
pub fn opening_query(first: &[u8]) -> Option<&[u8]> {
    first.strip_prefix(CURSOR_QUERY)
}

/// A session on Windows starts as `argosd launch` (the trampoline, in the session's own console,
/// where the login shell is on the Mac): it installs the plugin when told, then runs Claude Code.
pub fn launch_argv(argosd: &str) -> Vec<String> {
    vec![argosd.to_string(), "launch".to_string()]
}

/// What the trampoline reads, beside a session's environment: Claude Code's argument vector as JSON
/// (`ARGOS_LAUNCH`, never a command line), the plugin to install first (`ARGOS_PLUGIN_DIR` and the
/// mark it leaves, `ARGOS_PLUGIN_MARK`), argosd for the plugin's hooks (`ARGOS_BIN`) and, in a
/// standalone build, `ARGOS_VOCABULARY=off`, which keeps the maker's way of writing out of the
/// sessions.
pub fn launch_env(
    mut env: BTreeMap<String, String>,
    argosd: &str,
    claude: &[String],
    plugin: Option<(&str, &str)>,
    standalone: bool,
) -> BTreeMap<String, String> {
    env.insert("ARGOS_BIN".into(), argosd.into());
    env.insert(
        "ARGOS_LAUNCH".into(),
        serde_json::to_string(claude).unwrap_or_default(),
    );
    if let Some((dir, mark)) = plugin {
        env.insert("ARGOS_PLUGIN_DIR".into(), dir.into());
        env.insert("ARGOS_PLUGIN_MARK".into(), mark.into());
    }
    if standalone {
        env.insert("ARGOS_VOCABULARY".into(), "off".into());
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inherited(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn a_prompt_that_reads_as_code_stays_one_argument() {
        // Anything PowerShell or cmd.exe would run, and a newline, goes to Claude Code as text:
        // one element of the vector, as written.
        let prompt = "olá'; $(Remove-Item x); `whoami`; \"a\" & calc | more\nsegunda linha";
        let args = claude_args(
            &Launch::Born {
                claude_session_id: "0b0e3d8e-1c1a-4c43-9a63-2b4a3c3f0e11",
                name: "estudo",
                prompt: Some(prompt),
                auto_title: false,
            },
            &[],
        )
        .unwrap();
        assert_eq!(
            args,
            [
                "--session-id",
                "0b0e3d8e-1c1a-4c43-9a63-2b4a3c3f0e11",
                "-n",
                "estudo",
                "--",
                prompt
            ]
        );
    }

    #[test]
    fn a_prompt_that_starts_with_a_dash_comes_after_the_end_of_options() {
        let args = claude_args(
            &Launch::New {
                name: "x",
                prompt: Some("--help"),
            },
            &[],
        )
        .unwrap();
        assert_eq!(args, ["-n", "x", "--", "--help"]);
    }

    #[test]
    fn extra_folders_go_before_the_name_each_in_its_own_add_dir() {
        let folders = vec!["C:\\repo\\a b".to_string(), "D:\\docs".to_string()];
        let args = claude_args(
            &Launch::Resume {
                claude_session_id: "0b0e3d8e-1c1a-4c43-9a63-2b4a3c3f0e11",
                name: "x",
                auto_title: false,
            },
            &folders,
        )
        .unwrap();
        assert_eq!(
            args,
            [
                "--add-dir",
                "C:\\repo\\a b",
                "--add-dir",
                "D:\\docs",
                "--resume",
                "0b0e3d8e-1c1a-4c43-9a63-2b4a3c3f0e11",
                "-n",
                "x"
            ]
        );
    }

    #[test]
    fn a_post_carries_its_model_and_effort() {
        let args = claude_args(
            &Launch::Post {
                name: "chefe",
                model: Some("opus"),
                effort: None,
                prompt: "acorde",
            },
            &[],
        )
        .unwrap();
        assert_eq!(args, ["-n", "chefe", "--model", "opus", "--", "acorde"]);
    }

    #[test]
    fn a_central_is_refused_on_windows() {
        assert_eq!(
            claude_args(&Launch::Central { role: None }, &[]),
            Err(NO_CENTRAL.to_string())
        );
    }

    #[test]
    fn a_claude_given_is_a_whole_path_to_an_exe() {
        let path = "C:\\Users\\ana\\.local\\bin";
        let every = |_: &str| true;
        // The default searches the PATH, for claude.exe only.
        assert_eq!(
            claude_from("claude", path, every),
            Ok("C:\\Users\\ana\\.local\\bin\\claude.exe".to_string())
        );
        // A whole path to an .exe that is there, in any case.
        assert_eq!(
            claude_from("D:\\tools\\Claude.EXE", "", every),
            Ok("D:\\tools\\Claude.EXE".to_string())
        );
        assert_eq!(
            claude_from("\\\\server\\share\\claude.exe", "", every),
            Ok("\\\\server\\share\\claude.exe".to_string())
        );
        // Never a .cmd, a name the PATHEXT would complete, a relative path or one not there.
        for given in [
            "C:\\npm\\claude.cmd",
            "claude.exe",
            "bin\\claude.exe",
            "C:claude.exe",
            "C:\\x\\claude",
        ] {
            assert_eq!(
                claude_from(given, path, every),
                Err(not_an_exe(given)),
                "{given}"
            );
        }
        assert_eq!(
            claude_from("C:\\x\\claude.exe", path, |_| false),
            Err(not_an_exe("C:\\x\\claude.exe"))
        );
    }

    #[test]
    fn the_program_s_own_name_in_the_title_is_no_name() {
        assert_eq!(name_from_title("claude"), None);
        assert_eq!(name_from_title("\u{2733} claude"), None);
        assert_eq!(name_from_title("\u{2733} amostra"), Some("amostra".into()));
        assert_eq!(
            name_from_title("claude-na-sala"),
            Some("claude-na-sala".into())
        );
    }

    #[test]
    fn a_session_goes_through_the_accounts_proxy_unless_it_has_its_own_way() {
        let inherited: BTreeMap<String, String> =
            [("Path".to_string(), "C:\\Windows".to_string())].into();
        let env = with_proxy(inherited.clone(), 4130);
        assert_eq!(env["ANTHROPIC_BASE_URL"], "http://127.0.0.1:4130");
        assert_eq!(env["_CLAUDE_CODE_ASSUME_FIRST_PARTY_BASE_URL"], "1");
        assert_eq!(env["ANTHROPIC_CUSTOM_HEADERS"], "x-perfis-perfil: argos");
        assert_eq!(env["Path"], "C:\\Windows");
        // An account of its own, or a base URL of its own, in any case: the session goes as it is.
        for own in [
            "CLAUDE_CONFIG_DIR",
            "claude_config_dir",
            "ANTHROPIC_BASE_URL",
        ] {
            let mut given = inherited.clone();
            given.insert(own.into(), "x".into());
            assert_eq!(with_proxy(given.clone(), 4130), given, "{own}");
        }
        // Headers of its own stay as they are.
        let mut given = inherited.clone();
        given.insert("ANTHROPIC_CUSTOM_HEADERS".into(), "x-a: b".into());
        assert_eq!(
            with_proxy(given, 4130)["ANTHROPIC_CUSTOM_HEADERS"],
            "x-a: b"
        );
    }

    #[test]
    fn the_proxy_starts_with_no_shell_and_no_secret_on_its_line() {
        assert_eq!(
            proxy_argv(
                "C:\\A\\python\\pythonw.exe",
                "C:\\A\\proxy\\conta_proxy.py",
                "C:\\U\\.local\\bin\\claude.exe",
                4130
            ),
            [
                "C:\\A\\python\\pythonw.exe",
                "-I",
                "C:\\A\\proxy\\conta_proxy.py",
                "--perfil",
                "argos",
                "--porta",
                "4130",
                "--claude",
                "C:\\U\\.local\\bin\\claude.exe",
            ]
        );
    }

    #[test]
    fn only_claude_exe_is_found_never_a_cmd() {
        let path = "C:\\Windows\\system32;\"C:\\Users\\ana\\AppData\\Roaming\\npm\";C:\\Users\\ana\\.local\\bin\\";
        let npm_only = |p: &str| p == "C:\\Users\\ana\\AppData\\Roaming\\npm\\claude.cmd";
        assert_eq!(find_claude(path, npm_only), Err(NO_CLAUDE.to_string()));
        let native = |p: &str| p == "C:\\Users\\ana\\.local\\bin\\claude.exe";
        assert_eq!(
            find_claude(path, native),
            Ok("C:\\Users\\ana\\.local\\bin\\claude.exe".to_string())
        );
    }

    #[test]
    fn the_first_folder_on_the_path_wins() {
        let found = find_claude("C:\\a;;C:\\b", |p| p.ends_with("claude.exe"));
        assert_eq!(found, Ok("C:\\a\\claude.exe".to_string()));
    }

    #[test]
    fn pwsh_when_there_else_windows_powershell() {
        assert_eq!(
            pick_shell(
                Some("C:\\Program Files\\PowerShell\\7\\pwsh.exe"),
                "C:\\Windows"
            ),
            "C:\\Program Files\\PowerShell\\7\\pwsh.exe"
        );
        assert_eq!(
            pick_shell(None, "C:\\Windows\\"),
            "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"
        );
        assert_eq!(
            terminal_argv("powershell.exe"),
            ["powershell.exe", "-NoLogo"]
        );
    }

    #[test]
    fn a_session_keeps_the_users_environment_minus_a_parent_sessions_marks() {
        let env = session_env(
            &inherited(&[
                ("Path", "C:\\Windows;C:\\Users\\ana\\.local\\bin"),
                ("HTTPS_PROXY", "http://proxy:3128"),
                ("CLAUDE_CODE_GIT_BASH_PATH", "C:\\Git\\bin\\bash.exe"),
                ("ClaudeCode", "1"),
                ("CLAUDE_CODE_ENTRYPOINT", "cli"),
                ("argos_terminal", "7"),
                ("TERM_PROGRAM", "vscode"),
                ("term", "dumb"),
                ("USERPROFILE", "C:\\Users\\ana"),
            ]),
            "12",
        );
        assert_eq!(env["Path"], "C:\\Windows;C:\\Users\\ana\\.local\\bin");
        assert_eq!(env["HTTPS_PROXY"], "http://proxy:3128");
        assert_eq!(env["CLAUDE_CODE_GIT_BASH_PATH"], "C:\\Git\\bin\\bash.exe");
        for gone in [
            "ClaudeCode",
            "CLAUDE_CODE_ENTRYPOINT",
            "argos_terminal",
            "term",
        ] {
            assert!(!env.contains_key(gone), "{gone}");
        }
        assert_eq!(env["TERM"], "xterm-256color");
        assert_eq!(env["COLORTERM"], "truecolor");
        assert_eq!(env["TERM_PROGRAM"], "WezTerm");
        assert_eq!(env["FORCE_HYPERLINK"], "1");
        assert_eq!(env["ARGOS_SESSION"], "12");
        assert_eq!(env["HOME"], "C:\\Users\\ana");
    }

    #[test]
    fn a_home_already_set_stays() {
        let env = terminal_env(
            &inherited(&[("Home", "D:\\casa"), ("USERPROFILE", "C:\\Users\\ana")]),
            "3",
        );
        assert_eq!(env["Home"], "D:\\casa");
        assert!(!env.contains_key("HOME"));
        assert_eq!(env["ARGOS_TERMINAL"], "3");
        assert!(!env.contains_key("ARGOS_SESSION"));
        assert!(!env.contains_key("TERM_PROGRAM"));
    }

    #[test]
    fn one_home_by_any_spelling_has_one_pipe() {
        assert_eq!(
            pipe_mark("C:\\Users\\Ana\\.argos"),
            pipe_mark("c:/users/ana/.argos/")
        );
        assert_ne!(
            pipe_mark("C:\\Users\\ana\\.argos"),
            pipe_mark("C:\\Users\\ana\\.argos-dev")
        );
        assert_eq!(pipe_mark("C:\\Users\\ana\\.argos").len(), 16);
    }

    #[test]
    fn the_pipe_is_the_users_alone() {
        assert_eq!(
            pipe_sddl("S-1-5-21-1-2-3-1001"),
            "O:S-1-5-21-1-2-3-1001D:P(A;;GA;;;S-1-5-21-1-2-3-1001)"
        );
    }

    #[test]
    fn the_window_is_the_same_program_without_case_or_prefix() {
        let installed = r"C:\Users\ana\AppData\Local\Argos\argos.exe";
        assert!(same_image(
            r"\\?\C:\Users\Ana\AppData\Local\Argos\Argos.exe",
            installed
        ));
        assert!(same_image(
            "c:/users/ana/appdata/local/argos/argos.exe",
            installed
        ));
        assert!(!same_image(r"C:\Users\ana\Downloads\argos.exe", installed));
        assert!(same_image(
            r"\\?\UNC\srv\share\argos.exe",
            r"\\srv\share\argos.exe"
        ));
    }

    #[test]
    fn only_the_opening_cursor_question_is_answered_by_argosd() {
        assert_eq!(opening_query(b"\x1b[6n\x1b[?25l"), Some(&b"\x1b[?25l"[..]));
        assert_eq!(opening_query(b"\x1b[6n"), Some(&b""[..]));
        assert_eq!(opening_query(b"ola\x1b[6n"), None);
        assert_eq!(CURSOR_HOME, b"\x1b[1;1R");
    }

    #[test]
    fn the_trampoline_gets_the_vector_whole_and_nothing_for_a_shell() {
        let claude = vec![
            "C:\\a b\\claude.exe".to_string(),
            "--".to_string(),
            "x\" & calc; $(y)".to_string(),
        ];
        let env = launch_env(
            BTreeMap::new(),
            "C:\\Argos\\argosd.exe",
            &claude,
            None,
            false,
        );
        let back: Vec<String> = serde_json::from_str(&env["ARGOS_LAUNCH"]).unwrap();
        assert_eq!(back, claude);
        assert_eq!(env["ARGOS_BIN"], "C:\\Argos\\argosd.exe");
        assert!(!env.contains_key("ARGOS_PLUGIN_DIR"));
        assert!(!env.contains_key("ARGOS_VOCABULARY"));
        assert_eq!(
            launch_argv("C:\\Argos\\argosd.exe"),
            ["C:\\Argos\\argosd.exe", "launch"]
        );
    }

    #[test]
    fn a_standalone_session_learns_no_vocabulary_and_installs_the_plugin_once() {
        let env = launch_env(
            BTreeMap::new(),
            "argosd.exe",
            &["claude.exe".to_string()],
            Some((
                "C:\\Argos\\plugin\\argos-session",
                "C:\\h\\.argos\\plugin\\ab",
            )),
            true,
        );
        assert_eq!(env["ARGOS_VOCABULARY"], "off");
        assert_eq!(env["ARGOS_PLUGIN_DIR"], "C:\\Argos\\plugin\\argos-session");
        assert_eq!(env["ARGOS_PLUGIN_MARK"], "C:\\h\\.argos\\plugin\\ab");
    }
}
