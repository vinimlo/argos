//! `argosd list`: the rail as a table for a person, in the rail's own words (`src/lib/labels.ts`).

use crate::janus::Activity;
use crate::proto::SessionView;

const HEADER: [&str; 7] = [
    "nº",
    "nome",
    "estado",
    "perfil",
    "pasta",
    "última entrada",
    "conversa",
];
const NONE: &str = "—";

/// The sessions of `profile`, or all of them with none, in the rail's order.
pub fn of_profile<'a>(rail: &'a [SessionView], profile: Option<&str>) -> Vec<&'a SessionView> {
    rail.iter()
        .filter(|s| profile.is_none_or(|p| s.profile == p))
        .collect()
}

/// A session's state as the rail says it, with why it waits when it does.
pub fn state_words(s: &SessionView) -> String {
    let word = match s.activity {
        _ if s.paused.is_some() => return "pausada".into(),
        _ if !s.open && s.asleep => return "dormindo".into(),
        _ if !s.open => return "fechada".into(),
        None => return "fechada".into(),
        Some(Activity::Starting) => "abrindo",
        Some(Activity::Working) => "trabalhando",
        Some(Activity::Waiting) => "esperando você",
        Some(Activity::Background) => "em segundo plano",
        Some(Activity::Idle) => "parada",
        Some(Activity::Unknown) => "sem estado",
    };
    let why = match s.reason.as_deref() {
        Some("question") if s.activity == Some(Activity::Waiting) => "pergunta",
        Some("permission") if s.activity == Some(Activity::Waiting) => "permissão",
        Some("failed") if s.activity == Some(Activity::Waiting) => "caiu",
        _ => return word.into(),
    };
    format!("{word} ({why})")
}

/// `há 42 s`, `há 10 min`, `há 3 h`, `há 2 d`.
pub fn ago(seconds: i64) -> String {
    let s = seconds.max(0);
    match s {
        0..60 => format!("há {s} s"),
        60..3600 => format!("há {} min", s / 60),
        3600..86_400 => format!("há {} h", s / 3600),
        _ => format!("há {} d", s / 86_400),
    }
}

/// When `s` last got an input, as the rail says it, or `—`.
pub fn last_input(s: &SessionView, now: i64) -> String {
    s.last_input_at
        .map_or_else(|| NONE.to_string(), |t| ago(now - t))
}

/// `cwd` with `~` for `home`.
pub fn folder(cwd: &str, home: &str) -> String {
    match cwd.strip_prefix(home) {
        Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with('/')) => {
            format!("~{rest}")
        }
        _ => cwd.to_string(),
    }
}

/// One line per session under a header: number, name, state, profile, folder (`~` for `home`),
/// when it last got an input, and the first 8 characters of its conversation.
pub fn table(rail: &[&SessionView], now: i64, home: &str) -> String {
    table_with(rail, now, home, false)
}

/// `table`, with the whole conversation id when `full_ids` (what the duck-os talks ask for).
pub fn table_with(rail: &[&SessionView], now: i64, home: &str, full_ids: bool) -> String {
    if rail.is_empty() {
        return "Nenhuma sessão no trilho.\n".into();
    }
    let mut rows: Vec<[String; 7]> = vec![HEADER.map(String::from)];
    rows.extend(rail.iter().map(|s| {
        [
            s.number.to_string(),
            s.name.clone(),
            state_words(s),
            s.profile.clone(),
            folder(&s.cwd, home),
            last_input(s, now),
            s.claude_session_id
                .as_deref()
                .map_or(NONE, |id| {
                    if full_ids {
                        id
                    } else {
                        id.get(..8).unwrap_or(id)
                    }
                })
                .to_string(),
        ]
    }));
    let width = |i: usize| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0);
    let widths: Vec<usize> = (0..HEADER.len()).map(width).collect();
    let mut out = String::new();
    for row in &rows {
        let line: Vec<String> = row
            .iter()
            .zip(&widths)
            .map(|(cell, w)| format!("{cell}{}", " ".repeat(w - cell.chars().count())))
            .collect();
        out.push_str(line.join("  ").trim_end());
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::janus::Activity;
    use crate::reading::Reading;

    fn view(number: u8, name: &str, profile: &str) -> SessionView {
        SessionView {
            key: format!("key-{number}"),
            number,
            name: name.into(),
            cwd: "/Users/v/workspace/apps/forja".into(),
            central: false,
            open: true,
            activity: Some(Activity::Idle),
            reason: None,
            claude_session_id: Some("0c1d2e3f-4a5b-6c7d-8e9f-a0b1c2d3e4f5".into()),
            closed_at: None,
            reading: Reading::Duckos,
            pid: Some(4242),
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

    #[test]
    fn of_profile_keeps_the_rail_order_of_one_profile() {
        let rail = vec![
            view(1, "central", "oficina"),
            view(1, "central", "cliente"),
            view(2, "forja", "oficina"),
        ];
        let names = |v: Vec<&SessionView>| {
            v.iter()
                .map(|s| format!("{}:{}", s.profile, s.name))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(of_profile(&rail, Some("oficina"))),
            ["oficina:central", "oficina:forja"]
        );
        assert_eq!(of_profile(&rail, None).len(), 3);
        assert!(of_profile(&rail, Some("outro")).is_empty());
    }

    #[test]
    fn table_says_each_state_in_the_rails_words() {
        let now = 1_793_000_000;
        let mut working = view(2, "forja", "oficina");
        working.activity = Some(Activity::Working);
        working.last_input_at = Some(now - 42);
        let mut asks = view(3, "gama", "oficina");
        asks.activity = Some(Activity::Waiting);
        asks.reason = Some("permission".into());
        asks.last_input_at = Some(now - 600);
        let mut closed = view(4, "velha", "oficina");
        closed.open = false;
        closed.activity = None;
        closed.claude_session_id = None;
        let mut background = view(5, "dev", "oficina");
        background.activity = Some(Activity::Background);
        background.last_input_at = Some(now - 3 * 3600);
        background.cwd = "/opt/elsewhere".into();
        let rail = [&working, &asks, &closed, &background];
        let text = table(&rail, now, "/Users/v");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 5, "{text}");
        assert!(lines[0].starts_with("nº"), "{text}");
        let cells = |line: &str| {
            line.split("  ")
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .map(String::from)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            cells(lines[1]),
            [
                "2",
                "forja",
                "trabalhando",
                "oficina",
                "~/workspace/apps/forja",
                "há 42 s",
                "0c1d2e3f"
            ]
        );
        assert_eq!(
            cells(lines[2]),
            [
                "3",
                "gama",
                "esperando você (permissão)",
                "oficina",
                "~/workspace/apps/forja",
                "há 10 min",
                "0c1d2e3f"
            ]
        );
        assert_eq!(
            cells(lines[3]),
            [
                "4",
                "velha",
                "fechada",
                "oficina",
                "~/workspace/apps/forja",
                "—",
                "—"
            ]
        );
        assert_eq!(
            cells(lines[4]),
            [
                "5",
                "dev",
                "em segundo plano",
                "oficina",
                "/opt/elsewhere",
                "há 3 h",
                "0c1d2e3f"
            ]
        );
    }

    #[test]
    fn table_lines_up_its_columns() {
        let a = view(1, "central", "oficina");
        let b = view(12, "lembrete-um-nome-bem-mais-longo", "oficina");
        let text = table(&[&a, &b], 0, "/Users/v");
        let lines: Vec<&str> = text.lines().collect();
        // Every column starts at the same character on every line.
        let state_at = |line: &str, word: &str| line[..line.find(word).unwrap()].chars().count();
        assert_eq!(state_at(lines[1], "parada"), state_at(lines[2], "parada"));
        assert_eq!(state_at(lines[0], "estado"), state_at(lines[1], "parada"));
    }

    #[test]
    fn table_with_full_ids_says_the_whole_conversation() {
        let a = view(2, "forja", "oficina");
        let text = table_with(&[&a], 0, "/Users/v", true);
        assert!(
            text.contains("0c1d2e3f-4a5b-6c7d-8e9f-a0b1c2d3e4f5"),
            "{text}"
        );
        assert!(
            !table(&[&a], 0, "/Users/v").contains("0c1d2e3f-4a5b"),
            "the person's table keeps 8"
        );
    }

    #[test]
    fn table_of_no_session_says_so() {
        assert_eq!(table(&[], 0, "/Users/v"), "Nenhuma sessão no trilho.\n");
    }
}
