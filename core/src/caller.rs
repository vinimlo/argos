//! Who calls a tool of `argosd mcp`, and the profile it acts in: a session sees and touches only the
//! sessions of its own profile (his choice, 05/11).

use crate::profile::ProfileTable;
use crate::proto::SessionView;

/// The session a call comes from: the one `ARGOS_SESSION` names, else the one whose process is
/// among the caller's ancestors (Claude Code may not hand its environment to the server).
pub fn caller<'a>(
    rail: &'a [SessionView],
    key: Option<&str>,
    ancestors: &[u32],
) -> Option<&'a SessionView> {
    key.and_then(|k| rail.iter().find(|s| s.key == k))
        .or_else(|| {
            ancestors
                .iter()
                .find_map(|pid| rail.iter().find(|s| s.open && s.pid == Some(*pid)))
        })
}

/// The profile a caller acts in: its session's, else its folder's by the table.
pub fn scope(caller: Option<&SessionView>, table: &ProfileTable, cwd: &str) -> String {
    caller.map_or_else(|| table.of(cwd).to_string(), |s| s.profile.clone())
}

/// The session `target` (a key, else a name) among the sessions of `scope`.
pub fn pick_in<'a>(
    rail: &'a [SessionView],
    scope: &str,
    target: &str,
) -> Result<&'a SessionView, String> {
    let mine = |s: &&SessionView| s.profile == scope;
    rail.iter()
        .filter(mine)
        .find(|s| s.key == target)
        .or_else(|| rail.iter().filter(mine).find(|s| s.name == target))
        .ok_or_else(|| format!("Nenhuma sessão do seu perfil com esse nome ou chave: {target}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::janus::Activity;
    use crate::reading::Reading;

    fn view(key: &str, name: &str, profile: &str, pid: u32) -> SessionView {
        SessionView {
            key: key.into(),
            number: 2,
            name: name.into(),
            cwd: "/Users/v/oficina/app".into(),
            central: false,
            open: true,
            activity: Some(Activity::Idle),
            reason: None,
            claude_session_id: None,
            closed_at: None,
            reading: Reading::Duckos,
            pid: Some(pid),
            arriving: false,
            profile: profile.into(),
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

    fn table() -> ProfileTable {
        ProfileTable::parse(
            "oficina\t/Users/v/oficina\ncliente\t/Users/v/cliente\npadrao\toficina\n",
        )
        .unwrap()
    }

    #[test]
    fn caller_is_the_session_the_environment_names() {
        let rail = [
            view("k1", "forja", "oficina", 10),
            view("k2", "gama", "cliente", 20),
        ];
        assert_eq!(caller(&rail, Some("k2"), &[]).unwrap().name, "gama");
    }

    #[test]
    fn caller_without_the_environment_is_the_session_above_it() {
        let rail = [
            view("k1", "forja", "oficina", 10),
            view("k2", "gama", "cliente", 20),
        ];
        // The server's parent is Claude Code, whose parent is the session's shell.
        assert_eq!(caller(&rail, None, &[777, 20, 1]).unwrap().name, "gama");
        // A key that is not on the rail falls back to the processes too.
        assert_eq!(caller(&rail, Some("gone"), &[10]).unwrap().name, "forja");
        assert!(caller(&rail, None, &[777, 1]).is_none());
    }

    #[test]
    fn scope_is_the_callers_profile_else_its_folders() {
        let rail = [view("k2", "gama", "cliente", 20)];
        assert_eq!(
            scope(Some(&rail[0]), &table(), "/Users/v/oficina"),
            "cliente"
        );
        assert_eq!(scope(None, &table(), "/Users/v/cliente/x"), "cliente");
        assert_eq!(scope(None, &table(), "/tmp"), "oficina");
    }

    #[test]
    fn pick_in_sees_only_its_profile() {
        let mut central = view("kc", "central", "cliente", 30);
        central.central = true;
        let rail = [
            view("k1", "forja", "oficina", 10),
            view("k2", "gama", "cliente", 20),
            view("ko", "central", "oficina", 40),
            central,
        ];
        assert_eq!(pick_in(&rail, "cliente", "gama").unwrap().key, "k2");
        assert_eq!(pick_in(&rail, "cliente", "k2").unwrap().key, "k2");
        // Every profile has a central of the same name: the name means the one of the scope.
        assert_eq!(pick_in(&rail, "cliente", "central").unwrap().key, "kc");
        assert_eq!(
            pick_in(&rail, "cliente", "forja").unwrap_err(),
            "Nenhuma sessão do seu perfil com esse nome ou chave: forja"
        );
        assert!(pick_in(&rail, "cliente", "k1").is_err());
    }
}
