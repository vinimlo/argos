//! `argosd end`: which session a name or key means, why it may not end now, and the line it
//! prints when it does.

use crate::janus::Activity;
use crate::launch::add_dirs;
use crate::proto::SessionView;
use crate::terminal::RUNNING;

/// The session `target` names on the rail: a key, else a name.
pub fn pick<'a>(rail: &'a [SessionView], target: &str) -> Result<&'a SessionView, String> {
    rail.iter()
        .find(|s| s.key == target)
        .or_else(|| rail.iter().find(|s| s.name == target))
        .ok_or_else(|| format!("Nenhuma sessão no trilho com esse nome ou chave: {target}"))
}

/// Why `s` may not end now, or None. The central never ends from here, and a row whose terminal runs
/// a command, open or closed, needs `force`. An open session ends without
/// `force` only at rest: one at work, or one that left a command running, which closes with it, or
/// one whose state is unknown, needs `force`. So does one on a conversation its window sent into
/// Claude Code's background, at rest or not: its `/exit` only detaches the window, and the
/// conversation keeps running there.
pub fn refusal(s: &SessionView, force: bool) -> Option<String> {
    if s.central {
        return Some("A central não se encerra por aqui.".into());
    }
    if !force && s.terminal.as_ref().is_some_and(|t| t.busy) {
        return Some(RUNNING.into());
    }
    if !s.open || force {
        return None;
    }
    let name = &s.name;
    if s.forked {
        return Some(format!(
            "{name} está numa conversa no fundo do Claude Code, que não fecha com ela. Com --force ela sai do trilho, e a conversa segue rodando lá."
        ));
    }
    match s.activity {
        Some(Activity::Idle) => None,
        Some(Activity::Background) => Some(format!(
            "{name} deixou um comando rodando em segundo plano, que fecha junto. Com --force ela encerra assim mesmo."
        )),
        Some(Activity::Starting | Activity::Working | Activity::Waiting) => Some(format!(
            "{name} está no meio de um turno. Com --force ela encerra assim mesmo."
        )),
        Some(Activity::Unknown) | None => Some(format!(
            "Não sei se {name} está no meio de um turno. Com --force ela encerra assim mesmo."
        )),
    }
}

/// What `end` prints once `s` ended and left the rail: how to resume its conversation, in its folder
/// and with the folders it worked in beyond it.
pub fn ended_line(s: &SessionView) -> String {
    let head = format!("Encerrada: {} (sessão {})", s.name, s.number);
    match &s.claude_session_id {
        Some(id) => format!(
            "{head}. Para retomar: cd '{}' && claude{} --resume {id}",
            s.cwd.replace('\'', r"'\''"),
            add_dirs(&s.folders)
        ),
        None => format!("{head}, sem conversa para retomar."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::TerminalView;
    use crate::reading::Reading;
    use crate::terminal::RUNNING;

    fn view(key: &str, name: &str) -> SessionView {
        SessionView {
            key: key.into(),
            number: 3,
            name: name.into(),
            cwd: "/h/workspace".into(),
            central: false,
            open: true,
            activity: Some(Activity::Idle),
            reason: None,
            claude_session_id: Some("0ca5e7d1-aaaa".into()),
            closed_at: None,
            reading: Reading::Duckos,
            pid: Some(42),
            arriving: false,
            profile: "workspace".into(),
            last_input_at: None,
            terminal: None,
            folders: Vec::new(),
            forked: false,
            pending: 0,
            queued: false,
            asleep: false,
            mail: 0,
            empty: false,
            paused: None,
            group: None,
            title: None,
        }
    }

    #[test]
    fn a_key_or_a_name_picks_the_session() {
        let rail = [view("k1", "monca"), view("k2", "highbar")];
        assert_eq!(pick(&rail, "k2").unwrap().name, "highbar");
        assert_eq!(pick(&rail, "monca").unwrap().key, "k1");
        assert_eq!(
            pick(&rail, "olympia").unwrap_err(),
            "Nenhuma sessão no trilho com esse nome ou chave: olympia"
        );
    }

    #[test]
    fn the_central_never_ends_from_here() {
        let central = SessionView {
            central: true,
            ..view("c", "central")
        };
        assert_eq!(
            refusal(&central, true).as_deref(),
            Some("A central não se encerra por aqui.")
        );
    }

    #[test]
    fn a_session_with_no_state_ends_only_with_force() {
        // Mutation: Unknown read as at work -> it says "está no meio de um turno", which nobody knows.
        let s = SessionView {
            activity: Some(Activity::Unknown),
            ..view("k", "monca")
        };
        assert_eq!(
            refusal(&s, false).as_deref(),
            Some("Não sei se monca está no meio de um turno. Com --force ela encerra assim mesmo.")
        );
        assert_eq!(refusal(&s, true), None);
    }

    #[test]
    fn a_session_at_work_ends_only_with_force() {
        for activity in [Activity::Starting, Activity::Working, Activity::Waiting] {
            let busy = SessionView {
                activity: Some(activity),
                ..view("k", "monca")
            };
            assert_eq!(
                refusal(&busy, false).as_deref(),
                Some("monca está no meio de um turno. Com --force ela encerra assim mesmo."),
                "{activity:?}"
            );
            assert_eq!(refusal(&busy, true), None);
        }
        let unknown = SessionView {
            activity: None,
            ..view("k", "monca")
        };
        assert!(refusal(&unknown, false).unwrap().contains("--force"));
    }

    #[test]
    fn a_command_left_running_ends_only_with_force() {
        let background = SessionView {
            activity: Some(Activity::Background),
            ..view("k", "monca")
        };
        assert_eq!(
            refusal(&background, false).as_deref(),
            Some(
                "monca deixou um comando rodando em segundo plano, que fecha junto. Com --force ela encerra assim mesmo."
            )
        );
        assert_eq!(refusal(&background, true), None);
    }

    #[test]
    fn a_line_on_a_conversation_in_claude_code_s_background_ends_only_with_force() {
        // Mutation: no refusal -> a line at rest whose window only attaches to a conversation it
        // sent into Claude Code's background leaves the rail at once, its `/exit` only detaches
        // the window, and the conversation keeps running where nobody sees it (review of #68).
        let forked = SessionView {
            forked: true,
            ..view("k", "monca")
        };
        let phrase = "monca está numa conversa no fundo do Claude Code, que não fecha com ela. Com --force ela sai do trilho, e a conversa segue rodando lá.";
        assert_eq!(refusal(&forked, false).as_deref(), Some(phrase));
        assert_eq!(refusal(&forked, true), None);
        // At work too: what the force leaves running is the same.
        let working = SessionView {
            activity: Some(Activity::Working),
            ..forked.clone()
        };
        assert_eq!(refusal(&working, false).as_deref(), Some(phrase));
        // A busy terminal is said first, as for any line.
        let busy = SessionView {
            terminal: Some(TerminalView {
                open: true,
                busy: true,
            }),
            ..forked.clone()
        };
        assert_eq!(refusal(&busy, false).as_deref(), Some(RUNNING));
        // Closed, the line has no window to detach.
        let closed = SessionView {
            open: false,
            activity: None,
            closed_at: Some(5),
            ..forked
        };
        assert_eq!(refusal(&closed, false), None);
    }

    #[test]
    fn a_session_at_rest_or_closed_ends_without_force() {
        assert_eq!(refusal(&view("k", "monca"), false), None);
        let closed = SessionView {
            open: false,
            activity: None,
            closed_at: Some(5),
            ..view("k", "monca")
        };
        assert_eq!(refusal(&closed, false), None);
    }

    fn with_terminal(open: bool, busy: bool, row_open: bool) -> SessionView {
        SessionView {
            open: row_open,
            activity: if row_open { Some(Activity::Idle) } else { None },
            closed_at: if row_open { None } else { Some(5) },
            terminal: Some(TerminalView { open, busy }),
            folders: Vec::new(),
            ..view("k", "padaria")
        }
    }

    #[test]
    fn a_busy_terminal_is_refused_without_force() {
        let s = with_terminal(true, true, true);
        assert_eq!(refusal(&s, false).as_deref(), Some(RUNNING));
        assert_eq!(refusal(&s, true), None);
    }

    #[test]
    fn a_closed_row_with_a_busy_terminal_is_refused_without_force() {
        let s = with_terminal(true, true, false);
        assert_eq!(refusal(&s, false).as_deref(), Some(RUNNING));
        assert_eq!(refusal(&s, true), None);
    }

    #[test]
    fn the_central_keeps_its_own_phrase_with_a_busy_terminal() {
        let central = SessionView {
            central: true,
            ..with_terminal(true, true, true)
        };
        for force in [false, true] {
            assert_eq!(
                refusal(&central, force).as_deref(),
                Some("A central não se encerra por aqui.")
            );
        }
    }

    #[test]
    fn no_terminal_or_an_idle_one_does_not_refuse_on_its_own() {
        assert_eq!(refusal(&view("k", "padaria"), false), None);
        assert_eq!(refusal(&with_terminal(true, false, true), false), None);
        assert_eq!(refusal(&with_terminal(true, false, false), false), None);
    }

    #[test]
    fn the_line_says_how_to_resume_it() {
        assert_eq!(
            ended_line(&view("k", "monca")),
            "Encerrada: monca (sessão 3). Para retomar: cd '/h/workspace' && claude --resume 0ca5e7d1-aaaa"
        );
        let quoted = SessionView {
            cwd: "/h/it's here".into(),
            ..view("k", "monca")
        };
        assert!(ended_line(&quoted).contains(r"cd '/h/it'\''s here' &&"));
        // The folders it worked in beyond its own go with it, each in its own --add-dir.
        let more = SessionView {
            folders: vec!["/h/loja".into(), "/h/it's".into()],
            ..view("k", "monca")
        };
        assert_eq!(
            ended_line(&more),
            r"Encerrada: monca (sessão 3). Para retomar: cd '/h/workspace' && claude --add-dir '/h/loja' --add-dir '/h/it'\''s' --resume 0ca5e7d1-aaaa"
        );
        let none = SessionView {
            claude_session_id: None,
            ..view("k", "monca")
        };
        assert_eq!(
            ended_line(&none),
            "Encerrada: monca (sessão 3), sem conversa para retomar."
        );
    }
}
