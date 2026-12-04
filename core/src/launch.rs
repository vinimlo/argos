//! How a session is born: the Claude Code command, the shell that runs it and the environment.

use std::collections::BTreeMap;

use crate::profile::ProfileTable;

/// What a session is born to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launch<'a> {
    New {
        name: &'a str,
        /// The first prompt, as the clock's reminder brings it.
        prompt: Option<&'a str>,
    },
    /// A new session with its conversation id chosen by argos (`--session-id`), so the rail knows
    /// it from birth and "retomar" works after a restart, Janus or not.
    Born {
        claude_session_id: &'a str,
        name: &'a str,
        /// The first prompt, as the clock's reminder brings it.
        prompt: Option<&'a str>,
        /// Born with no `-n` (`Record::auto_title`): Claude Code titles the conversation from the first
        /// prompt, which it does only for a conversation with no name.
        auto_title: bool,
    },
    Resume {
        claude_session_id: &'a str,
        name: &'a str,
        /// Still waiting for its title: resumed with no `-n` too.
        auto_title: bool,
    },
    /// A central, with its profile's own role (`papel_central`, slice 3 part C) or, with None,
    /// the role of today (`CENTRAL_ROLE` in the home).
    Central { role: Option<&'a str> },
    CentralResume {
        claude_session_id: &'a str,
        role: Option<&'a str>,
    },
    /// The occupant of a company post the argosd opens (a chief): its name, its role's model and
    /// effort (`company::cargo`) and its first message. Never `CLAUDE_CENTRAL`.
    Post {
        name: &'a str,
        model: Option<&'a str>,
        effort: Option<&'a str>,
        prompt: &'a str,
    },
}

impl<'a> Launch<'a> {
    /// The session's name, when the launch carries one: a central's is the rail's, not the launch's.
    pub fn name(&self) -> Option<&'a str> {
        match self {
            Launch::New { name, .. }
            | Launch::Born { name, .. }
            | Launch::Resume { name, .. }
            | Launch::Post { name, .. } => Some(name),
            Launch::Central { .. } | Launch::CentralResume { .. } => None,
        }
    }
}

/// The only variables a session takes from the process that started argos; the login shell
/// builds the rest (the perfis `claude` function chooses the profile by the folder).
pub const ENV_KEEP: &[&str] = &[
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TMPDIR",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "SSH_AUTH_SOCK",
];

/// The longest first prompt a session is born with (the `PROMPT_MAX` of `abrir-sessao`).
pub const PROMPT_MAX: usize = 8000;
pub const PROMPT_TOO_LONG: &str = "O primeiro pedido passa de 8000 caracteres.";
pub const RESUME_WITH_PROMPT: &str = "Uma conversa retomada não leva primeiro pedido.";

/// The PATH a session starts with, before its login shell adds the user's own.
pub const BASE_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// The central's written role, from the home; `CENTRAL_FLAGS` names it, and argosd refuses to open
/// a central without it, which would exit at birth with nothing said.
pub const CENTRAL_ROLE: &str = "workspace/infra/perfis/base/papeis/central.md";

/// The central's flags, as the iTerm central runs it: born with its written role (infra/perfis
/// base/papeis/central.md). The login shell expands `$HOME`. It compacts at the profile's
/// window like any session: a 200k cap here (02/11 to 11/11) made it compact every 9 minutes.
/// It coordinates and never works by hand, so the Chrome and computer-use servers are
/// denied whole (a server name with no tool part is the rule for all its tools); plugins/leitura
/// bin/central carries the same deny. The next flag ends the deny's list.
const CENTRAL_FLAGS: &str = "-n central --allowedTools SendMessage --disallowedTools mcp__claude-in-chrome mcp__computer-use --append-system-prompt-file \"$HOME/workspace/infra/perfis/base/papeis/central.md\"";

/// The central's flags with its role: a profile's own file, quoted, or today's.
fn central_flags(role: Option<&str>) -> String {
    match role {
        None => CENTRAL_FLAGS.to_string(),
        Some(role) => {
            let head = CENTRAL_FLAGS
                .split(" --append-system-prompt-file ")
                .next()
                .unwrap_or(CENTRAL_FLAGS);
            format!("{head} --append-system-prompt-file {}", quote(role))
        }
    }
}

/// The line on a central's screen while it waits, until Claude Code takes the screen.
const HUB_WAIT_LINE: &str = "Esperando o hub de MCP.";

/// One argument for the shell: in single quotes, a quote inside written as `'\''`.
pub(crate) fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// The program goes bare when it is a plain path or name, so a shell function named `claude` is
/// still found; anything else is quoted.
pub(crate) fn program(claude: &str) -> String {
    let plain = !claude.is_empty()
        && claude
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'/' | b'-'));
    if plain {
        claude.to_string()
    } else {
        quote(claude)
    }
}

/// The most folders a session has beyond its own.
pub const FOLDERS_MAX: usize = 8;
pub const FOLDERS_TOO_MANY: &str = "Uma sessão leva até 8 pastas a mais.";

/// The folders a session works in beyond its own, as they go to `--add-dir`: each a whole path,
/// with no slash at the end, once, in the order asked; the session's own folder and a blank line
/// are left out. A path that does not start at the root is refused, and so is a ninth folder.
pub fn extra_folders(cwd: &str, asked: &[String]) -> Result<Vec<String>, String> {
    let bare = |p: &str| match p.trim().trim_end_matches('/') {
        "" if p.trim().starts_with('/') => "/".to_string(),
        rest => rest.to_string(),
    };
    let own = bare(cwd);
    let mut folders: Vec<String> = Vec::new();
    for folder in asked {
        let folder = bare(folder);
        if folder.is_empty() || folder == own || folders.contains(&folder) {
            continue;
        }
        if !folder.starts_with('/') {
            return Err(format!("A pasta a mais pede o caminho inteiro: {folder}"));
        }
        folders.push(folder);
    }
    if folders.len() > FOLDERS_MAX {
        return Err(FOLDERS_TOO_MANY.into());
    }
    Ok(folders)
}

/// The refusal for the first extra folder whose profile is not the one of the session's own
/// folder, or None: the profile is chosen by the session's folder alone, so Claude Code would work
/// in it with the session's profile, its rules and its memory. With no perfis table the shell opens
/// every folder in the default, and none is refused.
pub fn foreign_folder(
    table: Option<&ProfileTable>,
    cwd: &str,
    folders: &[String],
) -> Option<String> {
    let table = table?;
    let own = table.of(cwd);
    folders.iter().find_map(|folder| {
        let theirs = table.of(folder);
        (theirs != own).then(|| format!("A pasta a mais é de outro perfil ({theirs}): {folder}"))
    })
}

/// The extra folders (`extra_folders`) by their real path, as `real` resolves it (`..` and links;
/// None for a folder that is not there): the profile is read on the real path, so a dotted path or
/// a link cannot carry a folder of another profile past `foreign_folder`, and the record keeps the
/// real path. A folder that is not there is refused; one that turns out to be the session's own,
/// or one already in the list, is left out.
pub fn real_folders(
    cwd: &str,
    folders: &[String],
    real: impl Fn(&str) -> Option<String>,
) -> Result<Vec<String>, String> {
    let own = real(cwd);
    let mut out: Vec<String> = Vec::new();
    for folder in folders {
        let path = real(folder).ok_or_else(|| format!("A pasta não existe: {folder}"))?;
        if own.as_deref() != Some(path.as_str()) && !out.contains(&path) {
            out.push(path);
        }
    }
    Ok(out)
}

/// The `--add-dir` of each folder a session works in beyond its own, each with a space before it.
pub(crate) fn add_dirs(folders: &[String]) -> String {
    folders
        .iter()
        .map(|folder| format!(" --add-dir {}", quote(folder)))
        .collect()
}

/// The command line the login shell runs for a launch.
pub fn claude_command(launch: &Launch, claude: &str) -> String {
    claude_command_in(launch, claude, &[])
}

/// ` -n <name>`, or nothing for a session that waits for the title Claude Code gives it.
fn named(name: &str, auto_title: bool) -> String {
    if auto_title {
        String::new()
    } else {
        format!(" -n {}", quote(name))
    }
}

/// The same, for a session that also works in `folders` (`extra_folders`): each goes in its own
/// `--add-dir`, before the name, so the flag never takes the first prompt for a folder. A central
/// works in its own folder only.
pub fn claude_command_in(launch: &Launch, claude: &str, folders: &[String]) -> String {
    let mut prog = program(claude);
    if matches!(
        launch,
        Launch::New { .. } | Launch::Born { .. } | Launch::Resume { .. }
    ) {
        prog.push_str(&add_dirs(folders));
    }
    match launch {
        Launch::New { name, prompt } => match prompt {
            // `--` ends the options: a prompt that starts with a dash stays the prompt.
            Some(prompt) => format!("{prog} -n {} -- {}", quote(name), quote(prompt)),
            None => format!("{prog} -n {}", quote(name)),
        },
        Launch::Born {
            claude_session_id,
            name,
            prompt,
            auto_title,
        } => {
            let born = format!(
                "{prog} --session-id {}{}",
                quote(claude_session_id),
                named(name, *auto_title)
            );
            match prompt {
                Some(prompt) => format!("{born} -- {}", quote(prompt)),
                None => born,
            }
        }
        Launch::Resume {
            claude_session_id,
            name,
            auto_title,
        } => {
            format!(
                "{prog} --resume {}{}",
                quote(claude_session_id),
                named(name, *auto_title)
            )
        }
        Launch::Central { role } => format!("{prog} {}", central_flags(*role)),
        Launch::Post {
            name,
            model,
            effort,
            prompt,
        } => {
            let mut line = format!("{prog} -n {}", quote(name));
            if let Some(model) = model {
                line.push_str(&format!(" --model {}", quote(model)));
            }
            if let Some(effort) = effort {
                line.push_str(&format!(" --effort {}", quote(effort)));
            }
            format!("{line} -- {}", quote(prompt))
        }
        Launch::CentralResume {
            claude_session_id,
            role,
        } => {
            format!(
                "{prog} --resume {} {}",
                quote(claude_session_id),
                central_flags(*role)
            )
        }
    }
}

/// A central's command, held until the MCP hub answers or `seconds` went by. At login launchd starts
/// argosd and the hub together, with no order between them, and the hub opens its port only after
/// loading its servers; Claude Code does not retry a server that refused it, so a central born
/// first would stay without them. Any answer counts, a 503 included: the hub is up, and a server
/// that failed there fails anyway. The wait is in the session's shell, so the socket never waits
/// and the central's line is on the rail from the start. The deadline is read from `date`, not from
/// `$SECONDS`, which only some shells keep (zsh and bash; not dash, a Linux `/bin/sh`).
pub fn after_hub(command: &str, health: &str, seconds: u64) -> String {
    format!(
        "hub_until=$(( $(date +%s) + {seconds} )); \
         until curl -s -o /dev/null --max-time 1 {}; do \
         [ \"$(date +%s)\" -ge \"$hub_until\" ] && break; \
         [ -n \"$told\" ] || {{ told=1; echo {}; }}; \
         sleep 1; done; {command}",
        quote(health),
        quote(HUB_WAIT_LINE)
    )
}

/// The plugin a profile made in the window installs in its account, and its marketplace.
pub const ARGOS_PLUGIN: &str = "argos-session@argos-session-plugin";
/// The line on the session's screen while it installs.
const PLUGIN_LINE: &str = "Instalando o plugin do Argos nesta conta.";

/// A session's command, after the session's own shell installs `argos-session` in its account by
/// Claude Code's documented commands (slice 3 part D: argosd starts nothing but sessions). The
/// marketplace is the plugin folder the app carries; `marker` is written once the install
/// succeeded, so the next session goes straight to Claude Code. A failure is quiet: the session
/// opens without the plugin, and the next one tries again.
pub fn plugin_first(command: &str, claude: &str, marketplace: &str, marker: &str) -> String {
    let prog = program(claude);
    format!(
        "echo {}; {{ {prog} plugin marketplace add {}; {prog} plugin install {} && : > {}; }} > /dev/null 2>&1; {command}",
        quote(PLUGIN_LINE),
        quote(marketplace),
        quote(ARGOS_PLUGIN),
        quote(marker)
    )
}

/// An interactive login shell running one command: `[shell, -l, -i, -c, command]`.
pub fn shell_argv(shell: &str, command: &str) -> Vec<String> {
    [shell, "-l", "-i", "-c", command]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// What every shell argosd starts has: the kept variables, the base PATH, `TERM` and `COLORTERM`.
pub fn base_env(inherited: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut env: BTreeMap<String, String> = ENV_KEEP
        .iter()
        .filter_map(|k| inherited.get(*k).map(|v| (k.to_string(), v.clone())))
        .collect();
    env.insert("PATH".into(), BASE_PATH.into());
    env.insert("TERM".into(), "xterm-256color".into());
    env.insert("COLORTERM".into(), "truecolor".into());
    env
}

/// The environment of a session, built from scratch: the kept variables, the base PATH and the
/// terminal's (as Claude Code reads it: `TERM_PROGRAM=WezTerm`, `FORCE_HYPERLINK=1`), the session's own key as `ARGOS_SESSION` (Janus names argos as its host by it),
/// and `CLAUDE_CENTRAL=1` only for the central (set on purpose, never inherited).
pub fn session_env(
    inherited: &BTreeMap<String, String>,
    central: bool,
    key: &str,
) -> BTreeMap<String, String> {
    let mut env = base_env(inherited);
    // Claude Code knows its terminal by name: it turns on extended keys (Ctrl+Enter, "send now")
    // only for a fixed list, and marks links (OSC 8) only where it believes they work. WezTerm is
    // the name on that list whose other cases the window meets (synchronized output, true color);
    // images and the pixel mouse it asks the terminal for, and the window never answers.
    env.insert("TERM_PROGRAM".into(), "WezTerm".into());
    env.insert("FORCE_HYPERLINK".into(), "1".into());
    env.insert("ARGOS_SESSION".into(), key.into());
    if central {
        env.insert("CLAUDE_CENTRAL".into(), "1".into());
    }
    env
}

/// An interactive login shell with no command, for the column terminal: `[shell, -l, -i]`.
pub fn terminal_argv(shell: &str) -> Vec<String> {
    [shell, "-l", "-i"].iter().map(|s| s.to_string()).collect()
}

/// The environment of a column terminal, built from scratch: the kept variables, the base PATH,
/// the terminal's own `TERM` and `COLORTERM`, and the terminal's key as `ARGOS_TERMINAL`. It is a
/// plain shell, so no `TERM_PROGRAM`, `FORCE_HYPERLINK`, `ARGOS_SESSION` or `CLAUDE_CENTRAL`.
pub fn terminal_env(inherited: &BTreeMap<String, String>, key: &str) -> BTreeMap<String, String> {
    let mut env = base_env(inherited);
    env.insert("ARGOS_TERMINAL".into(), key.into());
    env
}

/// A Claude Code session id: a UUID with hyphens, 36 characters, lowercase hex.
pub fn is_session_id(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn a_window_profile_installs_the_plugin_before_claude() {
        // Slice 3 part D: argosd starts nothing but sessions, so the session's own shell installs
        // argos-session in the account the first time, by Claude Code's own commands.
        assert_eq!(
            plugin_first(
                "claude -n 'x'",
                "claude",
                "/App/Resources/plugin dir",
                "/h/.argos/plugin/estudio"
            ),
            "echo 'Instalando o plugin do Argos nesta conta.'; \
             { claude plugin marketplace add '/App/Resources/plugin dir'; \
             claude plugin install 'argos-session@argos-session-plugin' && : > '/h/.argos/plugin/estudio'; } \
             > /dev/null 2>&1; claude -n 'x'"
        );
    }

    #[test]
    fn a_central_waits_for_the_hub_before_claude() {
        let command = after_hub("claude -n central", "http://127.0.0.1:4120/health", 60);
        // The deadline is POSIX: `$SECONDS` is zsh's and bash's, and a shell without it (dash, the
        // node's /bin/sh) read it empty, `[` refused it, and the wait never ended.
        assert!(
            command.starts_with(
                "hub_until=$(( $(date +%s) + 60 )); \
                 until curl -s -o /dev/null --max-time 1 'http://127.0.0.1:4120/health'; do "
            ),
            "{command}"
        );
        assert!(
            command.contains("[ \"$(date +%s)\" -ge \"$hub_until\" ] && break"),
            "{command}"
        );
        assert!(!command.contains("SECONDS"), "{command}");
        assert!(command.contains("Esperando o hub de MCP"), "{command}");
        assert!(command.ends_with("; done; claude -n central"), "{command}");
    }

    /// The central's written role (infra/perfis base/papeis/central.md); the login shell expands `$HOME`.
    const ROLE: &str =
        "--append-system-prompt-file \"$HOME/workspace/infra/perfis/base/papeis/central.md\"";

    #[test]
    fn the_flags_name_the_role_argosd_checks() {
        assert!(CENTRAL_FLAGS.contains(&format!("\"$HOME/{CENTRAL_ROLE}\"")));
    }

    /// The central coordinates and never works by hand: no browser, no screen. The same deny as
    /// plugins/leitura bin/central, agreed with it word for word.
    const NO_HANDS: &str = "--disallowedTools mcp__claude-in-chrome mcp__computer-use";

    #[test]
    fn the_central_has_no_browser_and_no_screen() {
        assert!(
            CENTRAL_FLAGS.contains(&format!("--allowedTools SendMessage {NO_HANDS} --")),
            "{CENTRAL_FLAGS}"
        );
    }

    #[test]
    fn a_post_is_born_with_its_name_its_roles_model_and_effort_and_its_first_message() {
        assert_eq!(
            claude_command(
                &Launch::Post {
                    name: "loja-chefe",
                    model: Some("modelo-inventado-1"),
                    effort: Some("high"),
                    prompt: "A empresa do setor loja está ligada.",
                },
                "claude"
            ),
            "claude -n 'loja-chefe' --model 'modelo-inventado-1' --effort 'high' -- 'A empresa do setor loja está ligada.'"
        );
        assert_eq!(
            claude_command(
                &Launch::Post {
                    name: "loja-chefe",
                    model: None,
                    effort: None,
                    prompt: "-x"
                },
                "claude"
            ),
            "claude -n 'loja-chefe' -- '-x'"
        );
    }

    #[test]
    fn claude_command_for_each_launch() {
        let id = "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17";
        assert_eq!(
            claude_command(
                &Launch::New {
                    name: "forja-x",
                    prompt: None
                },
                "claude"
            ),
            "claude -n 'forja-x'"
        );
        assert_eq!(
            claude_command(
                &Launch::Resume {
                    claude_session_id: id,
                    name: "forja-x",
                    auto_title: false,
                },
                "claude"
            ),
            format!("claude --resume '{id}' -n 'forja-x'")
        );
        assert_eq!(
            claude_command(&Launch::Central { role: None }, "claude"),
            format!("claude -n central --allowedTools SendMessage {NO_HANDS} {ROLE}")
        );
        // Slice 3 part C: a profile's own role, quoted; None is today's line, byte for byte.
        assert_eq!(
            claude_command(
                &Launch::Central {
                    role: Some("/h/papel da casa's.md")
                },
                "claude"
            ),
            format!(
                "claude -n central --allowedTools SendMessage {NO_HANDS} --append-system-prompt-file '/h/papel da casa'\\''s.md'"
            )
        );
        assert_eq!(
            claude_command(
                &Launch::CentralResume {
                    claude_session_id: id,
                    role: None
                },
                "claude"
            ),
            format!(
                "claude --resume '{id}' -n central --allowedTools SendMessage {NO_HANDS} {ROLE}"
            )
        );
        // A program path with a space is quoted; a bare name is not, so the perfis `claude` function is still found.
        assert_eq!(
            claude_command(
                &Launch::New {
                    name: "x",
                    prompt: None
                },
                "/tmp/a b/fake"
            ),
            "'/tmp/a b/fake' -n 'x'"
        );
    }

    #[test]
    fn a_launch_says_its_name_and_a_central_none() {
        let named = [
            Launch::New {
                name: "n1",
                prompt: None,
            },
            Launch::Born {
                claude_session_id: "id",
                name: "n1",
                prompt: None,
                auto_title: false,
            },
            Launch::Resume {
                claude_session_id: "id",
                name: "n1",
                auto_title: false,
            },
            Launch::Post {
                name: "n1",
                model: None,
                effort: None,
                prompt: "p",
            },
        ];
        for launch in named {
            assert_eq!(launch.name(), Some("n1"), "{launch:?}");
        }
        assert_eq!(Launch::Central { role: None }.name(), None);
        assert_eq!(
            Launch::CentralResume {
                claude_session_id: "id",
                role: None
            }
            .name(),
            None
        );
    }

    #[test]
    fn session_env_is_built_from_scratch() {
        let inherited: BTreeMap<String, String> = [
            ("HOME", "/Users/v"),
            ("USER", "v"),
            ("PATH", "/custom"),
            ("CLAUDE_CODE_CHILD_SESSION", "1"),
            ("CLAUDE_CONFIG_DIR", "/x"),
            ("CLAUDE_CENTRAL", "1"),
            ("ITERM_SESSION_ID", "w0t0p0"),
            ("TERM_PROGRAM", "iTerm.app"),
            ("SSH_AUTH_SOCK", "/tmp/agent"),
        ]
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect();
        let env = session_env(&inherited, false, "k");
        for gone in [
            "CLAUDE_CODE_CHILD_SESSION",
            "CLAUDE_CONFIG_DIR",
            "CLAUDE_CENTRAL",
            "ITERM_SESSION_ID",
        ] {
            assert!(!env.contains_key(gone), "{gone}");
        }
        assert_eq!(env["PATH"], BASE_PATH);
        assert_eq!(env["TERM"], "xterm-256color");
        assert_eq!(env["COLORTERM"], "truecolor");
        assert_eq!(env["SSH_AUTH_SOCK"], "/tmp/agent");
        assert_eq!(session_env(&inherited, true, "k")["CLAUDE_CENTRAL"], "1");
    }

    #[test]
    fn claude_code_reads_the_terminal_as_wezterm_with_links() {
        // Claude Code turns on extended keys (Ctrl+Enter) only for terminals it knows, and marks
        // links only where it believes they work: xterm.js has both, and an inherited value
        // (iTerm's, from where argosd started) never passes.
        let inherited: BTreeMap<String, String> = [
            ("TERM_PROGRAM", "iTerm.app"),
            ("TERM_PROGRAM_VERSION", "3.6"),
        ]
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect();
        let env = session_env(&inherited, false, "k");
        assert_eq!(env["TERM_PROGRAM"], "WezTerm");
        assert_eq!(env["FORCE_HYPERLINK"], "1");
        assert!(!env.contains_key("TERM_PROGRAM_VERSION"));
    }

    #[test]
    fn a_first_prompt_is_one_quoted_argument() {
        assert_eq!(
            claude_command(
                &Launch::New {
                    name: "lembrete",
                    prompt: Some("it's $(touch x)\n`y`; z"),
                },
                "claude"
            ),
            "claude -n 'lembrete' -- 'it'\\''s $(touch x)\n`y`; z'"
        );
        // After `--` a prompt that starts with a dash is the prompt, not an option of claude
        // (Claude Code 2.1.318: `claude -n x '-x y'` fails with "unknown option").
        assert_eq!(
            claude_command(
                &Launch::New {
                    name: "lembrete",
                    prompt: Some("--sem-perguntas faça tudo"),
                },
                "claude"
            ),
            "claude -n 'lembrete' -- '--sem-perguntas faça tudo'"
        );
        assert_eq!(
            claude_command(
                &Launch::New {
                    name: "gama",
                    prompt: None
                },
                "claude"
            ),
            "claude -n 'gama'"
        );
    }

    #[test]
    fn every_session_carries_its_key() {
        let inherited = BTreeMap::new();
        let env = session_env(&inherited, false, "k1");
        assert_eq!(env["ARGOS_SESSION"], "k1");
        assert!(!env.contains_key("CLAUDE_CENTRAL"));
        let central = session_env(&inherited, true, "kc");
        assert_eq!(central["ARGOS_SESSION"], "kc");
        assert_eq!(central["CLAUDE_CENTRAL"], "1");
    }

    #[test]
    fn shell_argv_is_an_interactive_login_zsh() {
        assert_eq!(
            shell_argv("/bin/zsh", "claude -n 'x'"),
            ["/bin/zsh", "-l", "-i", "-c", "claude -n 'x'"]
        );
    }

    #[test]
    fn terminal_env_is_built_from_scratch() {
        let inherited: BTreeMap<String, String> = [
            ("HOME", "/Users/v"),
            ("USER", "v"),
            ("PATH", "/custom"),
            ("CLAUDE_CODE_X", "1"),
            ("CLAUDE_CONFIG_DIR", "/x"),
            ("CLAUDE_CENTRAL", "1"),
            ("ARGOS_SESSION", "s1"),
            ("ITERM_SESSION_ID", "w0t0p0"),
            ("TERM_PROGRAM", "iTerm.app"),
            ("FORCE_HYPERLINK", "0"),
            ("ZZ_UNLISTED_VAR", "1"),
            ("SSH_AUTH_SOCK", "/tmp/agent"),
        ]
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect();
        let env = terminal_env(&inherited, "k");
        for gone in [
            "CLAUDE_CODE_X",
            "CLAUDE_CONFIG_DIR",
            "CLAUDE_CENTRAL",
            "ARGOS_SESSION",
            "ITERM_SESSION_ID",
            "TERM_PROGRAM",
            "FORCE_HYPERLINK",
            "ZZ_UNLISTED_VAR",
        ] {
            assert!(!env.contains_key(gone), "{gone}");
        }
        assert_eq!(env["ARGOS_TERMINAL"], "k");
        assert_eq!(env["HOME"], "/Users/v");
        assert_eq!(env["SSH_AUTH_SOCK"], "/tmp/agent");
        assert_eq!(env["PATH"], BASE_PATH);
        assert_eq!(env["TERM"], "xterm-256color");
        assert_eq!(env["COLORTERM"], "truecolor");
    }

    #[test]
    fn terminal_argv_is_a_login_shell_with_no_command() {
        let argv = terminal_argv("/bin/zsh");
        assert_eq!(argv, ["/bin/zsh", "-l", "-i"]);
        assert!(!argv.iter().any(|a| a == "-c"));
    }

    #[test]
    fn is_session_id_takes_a_lowercase_uuid() {
        assert!(is_session_id("f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17"));
        for bad in [
            "",
            "F2A9C4E7-1B3D-4F6E-9A8C-2D4B6F8E0A17",
            "f2a9c4e71b3d4f6e9a8c2d4b6f8e0a17",
            "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a1",
            "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a1z",
            "f2a9c4e7-1b3d-4f6e-9a8c_2d4b6f8e0a17",
        ] {
            assert!(!is_session_id(bad), "{bad}");
        }
    }

    fn folders(list: &[&str]) -> Vec<String> {
        list.iter().map(|f| f.to_string()).collect()
    }

    #[test]
    fn extra_folders_go_each_in_its_add_dir_before_the_name() {
        let two = folders(&["/h/loja", "/h/agente do bar"]);
        assert_eq!(
            claude_command_in(
                &Launch::New {
                    name: "dois",
                    prompt: None
                },
                "claude",
                &two
            ),
            "claude --add-dir '/h/loja' --add-dir '/h/agente do bar' -n 'dois'"
        );
        assert_eq!(
            claude_command_in(
                &Launch::New {
                    name: "dois",
                    prompt: Some("-v")
                },
                "claude",
                &two[..1]
            ),
            "claude --add-dir '/h/loja' -n 'dois' -- '-v'"
        );
        let id = "0b7c2f4e-1a2b-4c3d-8e9f-001122334455";
        assert_eq!(
            claude_command_in(
                &Launch::Resume {
                    claude_session_id: id,
                    name: "dois",
                    auto_title: false,
                },
                "claude",
                &two[..1]
            ),
            format!("claude --add-dir '/h/loja' --resume '{id}' -n 'dois'")
        );
    }

    #[test]
    fn no_extra_folder_leaves_the_command_as_it_was_and_a_central_takes_none() {
        let launch = Launch::New {
            name: "um",
            prompt: None,
        };
        assert_eq!(
            claude_command_in(&launch, "claude", &[]),
            claude_command(&launch, "claude")
        );
        let one = folders(&["/h/loja"]);
        assert_eq!(
            claude_command_in(&Launch::Central { role: None }, "claude", &one),
            claude_command(&Launch::Central { role: None }, "claude")
        );
    }

    #[test]
    fn a_quote_in_an_extra_folder_stays_inside_its_argument() {
        let odd = folders(&["/h/it's"]);
        assert_eq!(
            claude_command_in(
                &Launch::New {
                    name: "um",
                    prompt: None
                },
                "claude",
                &odd
            ),
            "claude --add-dir '/h/it'\\''s' -n 'um'"
        );
    }

    #[test]
    fn extra_folders_are_whole_paths_once_without_the_sessions_own() {
        assert_eq!(
            extra_folders(
                "/h/loja",
                &folders(&["/h/agente/", " /h/agente", "/h/loja/", "", "/h/bar"])
            ),
            Ok(folders(&["/h/agente", "/h/bar"]))
        );
        assert_eq!(
            extra_folders("/h/loja", &folders(&["/"])),
            Ok(folders(&["/"]))
        );
        assert_eq!(extra_folders("/h/loja", &[]), Ok(vec![]));
    }

    #[test]
    fn an_extra_folder_that_is_not_a_whole_path_is_refused() {
        assert_eq!(
            extra_folders("/h/loja", &folders(&["agente"])),
            Err("A pasta a mais pede o caminho inteiro: agente".to_string())
        );
        assert!(extra_folders("/h/loja", &folders(&["~/agente"])).is_err());
    }

    /// A stand-in for the file system: `..` resolved by hand, `/h/link` a link to `/h/estudio/loja`,
    /// and `/h/sumiu` gone.
    fn real(path: &str) -> Option<String> {
        if path.starts_with("/h/sumiu") {
            return None;
        }
        let mut parts: Vec<&str> = Vec::new();
        for part in path.split('/').filter(|p| !p.is_empty() && *p != ".") {
            if part == ".." {
                parts.pop();
            } else {
                parts.push(part);
            }
        }
        let path = format!("/{}", parts.join("/"));
        Some(match path.strip_prefix("/h/link") {
            Some(rest) => format!("/h/estudio/loja{rest}"),
            None => path,
        })
    }

    #[test]
    fn extra_folders_go_by_their_real_path_once_without_the_sessions_own() {
        assert_eq!(
            real_folders(
                "/h/workspace/x",
                &folders(&[
                    "/h/workspace/../estudio/loja",
                    "/h/link",
                    "/h/workspace/./x",
                    "/h/workspace/y"
                ]),
                real
            ),
            Ok(folders(&["/h/estudio/loja", "/h/workspace/y"]))
        );
        assert_eq!(
            real_folders("/h/workspace/x", &folders(&["/h/sumiu"]), real),
            Err("A pasta não existe: /h/sumiu".to_string())
        );
    }

    #[test]
    fn a_dotted_path_or_a_link_into_another_profile_is_refused() {
        let table = ProfileTable::parse(
            "workspace\t/h/workspace\nestudio\t/h/estudio\npadrao\tworkspace\n",
        )
        .unwrap()
        .resolved(real);
        for asked in ["/h/workspace/../estudio/loja", "/h/link"] {
            let found = real_folders("/h/workspace/x", &folders(&[asked]), real).unwrap();
            assert_eq!(
                foreign_folder(Some(&table), "/h/workspace/x", &found),
                Some("A pasta a mais é de outro perfil (estudio): /h/estudio/loja".to_string()),
                "{asked}"
            );
        }
    }

    #[test]
    fn an_extra_folder_of_another_profile_is_refused() {
        let table = ProfileTable::parse("loja\t/h/loja\npadrao\toficina\n").unwrap();
        let same = folders(&["/h/bar", "/h/agente"]);
        assert_eq!(foreign_folder(Some(&table), "/h/oficina", &same), None);
        assert_eq!(
            foreign_folder(Some(&table), "/h/loja/a", &folders(&["/h/loja/b"])),
            None
        );
        assert_eq!(
            foreign_folder(
                Some(&table),
                "/h/oficina",
                &folders(&["/h/bar", "/h/loja/agente"])
            ),
            Some("A pasta a mais é de outro perfil (loja): /h/loja/agente".to_string())
        );
        // From the other side too: the default's folder in a session of another profile.
        assert_eq!(
            foreign_folder(Some(&table), "/h/loja", &folders(&["/h/bar"])),
            Some("A pasta a mais é de outro perfil (oficina): /h/bar".to_string())
        );
        // With no perfis table the shell opens every folder in the default: none is refused.
        assert_eq!(
            foreign_folder(None, "/h/oficina", &folders(&["/h/loja"])),
            None
        );
    }

    #[test]
    fn a_ninth_extra_folder_is_refused() {
        let many: Vec<String> = (0..9).map(|n| format!("/h/p{n}")).collect();
        assert_eq!(extra_folders("/h/loja", &many[..8]).map(|f| f.len()), Ok(8));
        assert_eq!(
            extra_folders("/h/loja", &many),
            Err(FOLDERS_TOO_MANY.to_string())
        );
    }

    #[test]
    fn a_session_is_born_with_the_conversation_id_argos_chose() {
        let id = "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17";
        assert_eq!(
            claude_command_in(
                &Launch::Born {
                    claude_session_id: id,
                    name: "dois",
                    prompt: None,
                    auto_title: false,
                },
                "claude",
                &["/h/loja".to_string()]
            ),
            format!("claude --add-dir '/h/loja' --session-id '{id}' -n 'dois'")
        );
        assert_eq!(
            claude_command(
                &Launch::Born {
                    claude_session_id: id,
                    name: "lembrete",
                    prompt: Some("-v"),
                    auto_title: false,
                },
                "claude"
            ),
            format!("claude --session-id '{id}' -n 'lembrete' -- '-v'")
        );
    }

    #[test]
    fn a_session_that_waits_for_its_title_is_born_and_resumed_with_no_name() {
        // Claude Code titles a conversation from its first prompt only when it has no name.
        let id = "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17";
        assert_eq!(
            claude_command(
                &Launch::Born {
                    claude_session_id: id,
                    name: "loja",
                    prompt: None,
                    auto_title: true,
                },
                "claude"
            ),
            format!("claude --session-id '{id}'")
        );
        assert_eq!(
            claude_command(
                &Launch::Resume {
                    claude_session_id: id,
                    name: "loja",
                    auto_title: true,
                },
                "claude"
            ),
            format!("claude --resume '{id}'")
        );
    }
}
