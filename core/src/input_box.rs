//! Whether Claude Code is at work with its input box on a session's screen. The box takes his
//! prompt: a rule, a row that starts with `❯` and another rule, with only the footer below it.
//! Claude Code draws a question or a permission in place of the box, and while it works it draws
//! its spinner over the box (`✶ Doodling… (3m 12s)`). So a permission still on file with the box
//! back and the spinner over it was answered (defect of 16/11: the line said "permissão" for as
//! long as the granted command ran, since no hook fires between the grant and the tool's end).
//! A permission refused with Esc brings the box back with no spinner: the turn stopped, and no
//! hook says so either.

/// The most rows with text below the box: the status line, the mode and the notices under it.
/// More (a menu of slash commands, say) and the box is not told apart: the record stands.
pub const FOOTER_MAX: usize = 8;

/// How many rows over the box the spinner may be: the tip under it, a blank row and the messages
/// he queued in between.
pub const SPINNER_ABOVE: usize = 6;

/// The fewest `─` a rule has: one row of the box's frame, perhaps with the session's name in it.
const RULE_MIN: usize = 10;

/// The prompt mark at the start of the box's first row.
const MARK: char = '❯';

fn rule(row: &str) -> bool {
    let row = row.trim_end();
    row.starts_with('─')
        && row.ends_with('─')
        && row.chars().filter(|&c| c == '─').count() >= RULE_MIN
}

/// The spinner's row: a glyph at the first column, a space and a word that ends in `…`.
fn spinner(row: &str) -> bool {
    let mut chars = row.chars();
    let glyph = chars
        .next()
        .is_some_and(|c| !c.is_alphanumeric() && !c.is_whitespace());
    let rest = chars.as_str();
    glyph
        && rest.starts_with(' ')
        && rest
            .split_whitespace()
            .next()
            .is_some_and(|word| word.ends_with('…'))
}

/// The row of the box's top rule when the input box is the last thing on the screen `rows` (its
/// visible rows, as text): the last two rules frame a first row that starts with the prompt mark,
/// at the first column, and at most `FOOTER_MAX` rows with text follow the second.
fn top_of_box(rows: &[String]) -> Option<usize> {
    let rules: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| rule(row))
        .map(|(at, _)| at)
        .collect();
    let [.., top, bottom] = rules[..] else {
        return None;
    };
    let footer = rows[bottom + 1..]
        .iter()
        .filter(|r| !r.trim().is_empty())
        .count();
    (bottom > top + 1 && rows[top + 1].starts_with(MARK) && footer <= FOOTER_MAX).then_some(top)
}

/// What only Claude Code's agent view draws in its box and under it (2.1.334): the box's
/// suggestion and the hint of the list. `claude attach` goes back to that view with a ←, and the
/// window of a row attached to a conversation in the background may show it.
const AGENT_VIEW: [&str; 2] = ["describe a task for a new session", "space to reply"];

/// The session's name in the top rule of the box at the end of the screen `rows`
/// (`──── name ─`), as Claude Code draws a named conversation's: what tells a conversation
/// attached in the background from the agent view, whose box has the same frame and mark but no
/// name. None with no box at the end, or a rule of dashes alone.
pub fn box_name(rows: &[String]) -> Option<String> {
    let top = top_of_box(rows)?;
    let name = rows[top].trim().trim_matches('─').trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Whether the box's label `name` (`box_name`) names the row `row`: its name, or its name with
/// the " (n)" Claude Code adds to a background session whose name was taken (the central's was
/// "central (4)" on 01/12). Anything else is another session's box, or a view that put a word in
/// its rule.
pub fn names_row(name: &str, row: &str) -> bool {
    if name == row {
        return true;
    }
    name.strip_prefix(row)
        .and_then(|rest| rest.strip_prefix(" ("))
        .and_then(|rest| rest.strip_suffix(')'))
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// Whether the screen `rows` ends with Claude Code's agent view instead of a conversation. Its
/// box has a conversation's frame and mark, but a prompt and Enter there start a new background
/// session: argos types nothing into it (01/12, a letter typed there went to the wrong session).
pub fn agent_view(rows: &[String]) -> bool {
    top_of_box(rows).is_some_and(|top| {
        rows[top..]
            .iter()
            .any(|row| AGENT_VIEW.iter().any(|mark| row.contains(mark)))
    })
}

/// Whether the screen `rows` shows Claude Code at work with its input box: the box is the last
/// thing on it, and the spinner is at most `SPINNER_ABOVE` rows over it.
pub fn working(rows: &[String]) -> bool {
    top_of_box(rows).is_some_and(|top| {
        rows[top.saturating_sub(SPINNER_ABOVE)..top]
            .iter()
            .any(|row| spinner(row))
    })
}

/// What `argosd screen` and `argos_read` call what Claude Code offers in the box: the suggestion
/// the Tab takes, or an empty box's placeholder. Read as his, it made sessions say he typed what
/// he never did (his complaint of 18/11/2026).
pub const SUGGESTED: &str = "sugestão do Claude Code, não digitada";

/// A screen row as drawn: its text, and for each of its characters whether it was drawn faint
/// (SGR 2), as Claude Code draws its suggestion.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Drawn {
    pub text: String,
    pub faint: Vec<bool>,
}

/// What the input box shows, row by row without the prompt mark or the indent: what he typed,
/// drawn plain, and what Claude Code offers, drawn faint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contents {
    pub typed: String,
    pub suggested: String,
}

/// What the input box holds when it is the last thing on the screen `rows`, or None when the
/// box is not told apart.
/// A space belongs to neither: Claude Code moves the cursor over plain cells between the words of
/// its suggestion (recorded on 18/11/2026).
pub fn contents(rows: &[Drawn]) -> Option<Contents> {
    let texts: Vec<String> = rows.iter().map(|r| r.text.trim_end().to_string()).collect();
    let top = top_of_box(&texts)?;
    let bottom = (top + 1..texts.len()).find(|&at| rule(&texts[at]))?;
    let (mut typed, mut suggested) = (Vec::new(), Vec::new());
    for (n, row) in rows[top + 1..bottom].iter().enumerate() {
        let (mut plain, mut faint) = (String::new(), String::new());
        let flags = row.faint.iter().copied().chain(std::iter::repeat(false));
        // The first row opens with the prompt mark.
        for (c, dim) in row.text.chars().zip(flags).skip(usize::from(n == 0)) {
            if c.is_whitespace() {
                plain.push(' ');
                faint.push(' ');
            } else if dim {
                faint.push(c);
            } else {
                plain.push(c);
            }
        }
        typed.push(plain.trim().to_string());
        suggested.push(faint.trim().to_string());
    }
    let lines = |v: Vec<String>| {
        v.into_iter()
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    };
    Some(Contents {
        typed: lines(typed),
        suggested: lines(suggested),
    })
}

/// `lines`, a screen as text, with the box's rows as he typed them and what Claude Code offers
/// in it marked after them, so nobody reads it as his. The box is the last row that opens with
/// the prompt mark, up to the next rule. With nothing offered, `lines` as they were.
pub fn marked(mut lines: Vec<String>, contents: &Contents) -> Vec<String> {
    if contents.suggested.is_empty() {
        return lines;
    }
    let Some(first) = lines.iter().rposition(|l| l.starts_with(MARK)) else {
        return lines;
    };
    let end = (first + 1..lines.len())
        .find(|&at| rule(&lines[at]))
        .unwrap_or(lines.len());
    let mut rows: Vec<String> = contents
        .typed
        .lines()
        .enumerate()
        .map(|(n, l)| format!("{} {l}", if n == 0 { "❯" } else { " " }))
        .collect();
    let offered = format!(
        "[{SUGGESTED}: {}]",
        contents.suggested.lines().collect::<Vec<_>>().join(" ")
    );
    match rows.last_mut() {
        Some(last) => *last = format!("{last} {offered}"),
        None => rows.push(format!("{MARK} {offered}")),
    }
    lines.splice(first..end, rows);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str) -> Vec<String> {
        text.lines().map(String::from).collect()
    }

    const RULE: &str = "──────────────────────────────────────────";

    /// Claude Code's agent view as `claude attach` draws it after a ← (2.1.334, read live on a
    /// throwaway background session on 01/12): the list of sessions, then a box that looks like a
    /// conversation's, whose Enter starts a new background session.
    fn agent_view_screen(footer: &str) -> Vec<String> {
        rows(&format!(
            "   Revisar o painel                        stopped                        2h\n\
             \x20  alguma-sessao                          Open in a terminal              9m\n\n\
             {RULE}\n❯ describe a task for a new session\n{RULE}\n  {footer}"
        ))
    }

    #[test]
    fn the_agent_view_is_told_apart_from_a_conversation() {
        // 01/12: a letter typed there became the prompt of a new background session, in the
        // wrong conversation. Its box has the same frame and mark as a conversation's.
        let hint = "enter to return · space to reply · hold space to speak · ctrl+x to remove";
        assert!(agent_view(&agent_view_screen(hint)));
        // With a session chosen in the list, the hint says "open"; the box says what it is.
        assert!(agent_view(&agent_view_screen(
            "enter to open · space to reply · ctrl+x to remove"
        )));
        assert!(agent_view(&agent_view_screen("")));
        // A conversation attached in the background: the session's name in the top rule.
        let conversation = rows(&format!(
            "⏺ PRONTO\n\n──────────────── prova ─\n❯ \n{RULE}\n  pasta · main · 81k/600k\n  \
             ⏵⏵ auto mode on (shift+tab to cycle) · ← 9 agents"
        ));
        assert!(!agent_view(&conversation));
        assert!(!agent_view(&rows("")));
    }

    #[test]
    fn a_box_names_the_row_by_its_name_or_the_number_claude_code_adds() {
        // A conversation sent into the background is named after the row, with " (n)" when the
        // name was taken (the central's was "central (4)" on 01/12). Any other label is another
        // session's box, or a view that put a word in its rule.
        assert!(names_row("central", "central"));
        assert!(names_row("central (4)", "central"));
        assert!(names_row("central (12)", "central"));
        assert!(!names_row("central (x)", "central"));
        assert!(!names_row("central ()", "central"));
        assert!(!names_row("central-2", "central"));
        assert!(!names_row("outra-sessao", "central"));
        assert!(!names_row("agents", "central"));
        assert!(!names_row("", "central"));
    }

    #[test]
    fn only_a_conversation_names_its_box() {
        // A conversation attached in the background has the session's name in its box's top
        // rule; the agent view's box has none, whatever its words: a later Claude Code that words
        // it otherwise is still no conversation, and nothing is typed into it.
        let conversation = rows(&format!(
            "⏺ PRONTO\n\n──────────────── central (4) ─\n❯ \n{RULE}\n  pasta · main"
        ));
        assert_eq!(box_name(&conversation).as_deref(), Some("central (4)"));
        let hint = "enter to return · space to reply · ctrl+x to remove";
        assert_eq!(box_name(&agent_view_screen(hint)), None);
        let reworded = rows(&format!(
            "   alguma-sessao   stopped   2h\n\n{RULE}\n❯ start something new\n{RULE}\n  \
             press enter to go back"
        ));
        assert!(!agent_view(&reworded));
        assert_eq!(box_name(&reworded), None);
        // No box at the end: no name either.
        assert_eq!(
            box_name(&rows("──────────────── central ─\nsaída de um comando")),
            None
        );
    }

    #[test]
    fn the_spinner_over_the_box_with_its_footer_is_work() {
        let screen = rows(&format!(
            "⏺ Bash(make test)\n  ⎿  Running… (4m 28s · timeout 6m 40s)\n\n\
             ✶ Doodling… (31m 41s · ↓ 26.8k tokens)\n  ⎿  Tip: a tip\n\n\
             ───────────────────────── nome-da-sessao ─\n❯\n{RULE}\n  ▼ projeto · main\n  ⏵⏵ auto mode on\n"
        ));
        assert!(working(&screen));
    }

    #[test]
    fn a_draft_of_many_rows_is_still_the_box() {
        let screen = rows(&format!(
            "✻ Pondering… (3s)\n\n{RULE}\n❯ primeira linha\n  segunda linha\n{RULE}\n  ⏸ manual mode on"
        ));
        assert!(working(&screen));
    }

    #[test]
    fn the_box_with_no_spinner_over_it_is_a_stopped_turn() {
        // A permission refused with Esc: the turn stopped and waits for his prompt.
        let screen = rows(&format!(
            "⏺ Bash(touch marca)\n  ⎿  Interrupted · What should Claude do instead?\n\n{RULE}\n❯\n{RULE}\n  ? for shortcuts"
        ));
        assert!(!working(&screen));
    }

    #[test]
    fn a_spinner_far_over_the_box_is_not_its_own() {
        let mut screen = rows("✶ Doodling… (3s)");
        screen.extend((0..SPINNER_ABOVE).map(|_| "  linha".to_string()));
        screen.extend(rows(&format!("{RULE}\n❯\n{RULE}")));
        assert!(!working(&screen));
        screen.remove(1);
        assert!(working(&screen));
    }

    #[test]
    fn a_tool_row_or_a_line_under_it_is_no_spinner() {
        for over in ["⏺ Bash(sleep 30)", "  ⎿  Running… (4s)", "Doodling… (3s)"] {
            assert!(
                !working(&rows(&format!("{over}\n{RULE}\n❯\n{RULE}"))),
                "{over}"
            );
        }
    }

    #[test]
    fn a_permission_drawn_in_place_of_the_box_is_not_work() {
        let screen = rows(&format!(
            "✶ Doodling… (3s)\n\n{RULE}\n Bash command\n\n   touch marca\n\n Do you want to proceed?\n \
             ❯ 1. Yes\n   2. No\n\n Esc to cancel"
        ));
        assert!(!working(&screen));
    }

    #[test]
    fn a_box_left_above_a_permission_is_not_it() {
        // A box that scrolled out of reach of the redraw, with the question drawn under it.
        let screen = rows(&format!(
            "✶ Doodling… (3s)\n{RULE}\n❯\n{RULE}\n\n{RULE}\n Bash command\n   touch marca\n \
             Do you want to proceed?\n ❯ 1. Yes\n   2. No\n{RULE}"
        ));
        assert!(!working(&screen));
    }

    #[test]
    fn a_box_with_too_much_under_it_is_not_told_apart() {
        let mut screen = rows(&format!("✶ Doodling… (3s)\n{RULE}\n❯ /\n{RULE}"));
        screen.extend((0..=FOOTER_MAX).map(|i| format!("  /comando-{i}")));
        assert!(!working(&screen));
        screen.pop();
        assert!(working(&screen));
    }

    #[test]
    fn the_mark_must_open_the_row() {
        assert!(!working(&rows(&format!(
            "✶ Doodling… (3s)\n{RULE}\n  ❯ 1. Yes\n{RULE}"
        ))));
        assert!(!working(&rows(&format!(
            "✶ Doodling… (3s)\n{RULE}\n{RULE}"
        ))));
    }

    #[test]
    fn short_dashes_are_no_rule() {
        assert!(!working(&rows("✶ Doodling… (3s)\n─────\n❯\n─────")));
    }

    #[test]
    fn an_empty_screen_has_no_box() {
        assert!(!working(&[]));
    }

    /// Rows as drawn from a markup: what is between `[` and `]` is drawn faint, but its spaces,
    /// which Claude Code leaves as cursor moves over plain cells (recorded on 18/11/2026).
    fn drawn(text: &str) -> Vec<Drawn> {
        text.lines()
            .map(|line| {
                let mut row = Drawn::default();
                let mut faint = false;
                for c in line.chars() {
                    match c {
                        '[' => faint = true,
                        ']' => faint = false,
                        c => {
                            row.text.push(c);
                            row.faint.push(faint && !c.is_whitespace());
                        }
                    }
                }
                row
            })
            .collect()
    }

    fn holds(typed: &str, suggested: &str) -> Option<Contents> {
        Some(Contents {
            typed: typed.into(),
            suggested: suggested.into(),
        })
    }

    #[test]
    fn a_box_with_only_the_suggestion_holds_nothing_typed() {
        let screen = drawn(&format!(
            "⏺ Pronto.\n\n{RULE}\n❯\u{a0}[pode seguir com o resto]\n{RULE}\n  ⏵⏵ auto mode on"
        ));
        assert_eq!(contents(&screen), holds("", "pode seguir com o resto"));
    }

    #[test]
    fn what_he_typed_is_drawn_plain_and_the_suggestion_faint() {
        let typed = drawn(&format!("{RULE}\n❯\u{a0}rascunho dele\n{RULE}"));
        assert_eq!(contents(&typed), holds("rascunho dele", ""));
        let completed = drawn(&format!("{RULE}\n❯\u{a0}/re[name]\n{RULE}"));
        assert_eq!(contents(&completed), holds("/re", "name"));
    }

    #[test]
    fn an_empty_box_holds_nothing() {
        let screen = drawn(&format!("{RULE}\n❯\u{a0}\n{RULE}\n  ? for shortcuts"));
        assert_eq!(contents(&screen), holds("", ""));
    }

    #[test]
    fn a_draft_of_many_rows_is_read_row_by_row() {
        let screen = drawn(&format!(
            "{RULE}\n❯ primeira linha\n  segunda linha\n{RULE}\n  ⏸ manual mode on"
        ));
        assert_eq!(
            contents(&screen),
            holds("primeira linha\nsegunda linha", "")
        );
    }

    #[test]
    fn a_screen_with_no_box_at_its_end_holds_nothing_known() {
        let screen = drawn(&format!(
            "{RULE}\n Bash command\n\n   touch marca\n\n Do you want to proceed?\n \
             ❯ 1. Yes\n   2. No\n\n Esc to cancel"
        ));
        assert_eq!(contents(&screen), None);
    }

    #[test]
    fn the_suggestion_is_marked_and_never_read_as_typed() {
        let lines = |text: &str| rows(&text.replace("RULE", RULE));
        let screen = lines("⏺ Pronto.\nRULE\n❯ pode seguir com o resto\nRULE\n  ⏵⏵ auto mode on");
        assert_eq!(
            marked(
                screen,
                &Contents {
                    typed: String::new(),
                    suggested: "pode seguir com o resto".into()
                }
            ),
            lines(&format!(
                "⏺ Pronto.\nRULE\n❯ [{SUGGESTED}: pode seguir com o resto]\nRULE\n  ⏵⏵ auto mode on"
            ))
        );
        let screen = lines("RULE\n❯ /rename\nRULE");
        assert_eq!(
            marked(
                screen,
                &Contents {
                    typed: "/re".into(),
                    suggested: "name".into()
                }
            ),
            lines(&format!("RULE\n❯ /re [{SUGGESTED}: name]\nRULE"))
        );
        // With nothing faint in the box, the screen stays as it was.
        let screen = lines("RULE\n❯ primeira linha\n  segunda linha\nRULE");
        assert_eq!(
            marked(
                screen.clone(),
                &Contents {
                    typed: "primeira linha\nsegunda linha".into(),
                    suggested: String::new()
                }
            ),
            screen
        );
    }
}
