//! The session's name, read from the title Claude Code writes in the terminal (OSC 0), and the
//! title it gives a conversation born with no name.

use crate::name::validate_name;

/// Claude Code 2.1.312 writes `✳ <name>` at rest and `◐ <name>` working (measured on 28/10 with
/// `claude -n argos-titulo-teste`). A first character that is not ASCII alphanumeric followed by
/// a space is the status mark; the rest is the name if it follows the name rule.
pub fn name_from_title(title: &str) -> Option<String> {
    let rest = unmarked(title);
    validate_name(rest).ok().map(|()| rest.to_string())
}

/// The title without its status mark (`✳`, `◐`, `◑`…), when it has one.
fn unmarked(title: &str) -> &str {
    let mut chars = title.chars();
    match (chars.next(), chars.next()) {
        (Some(mark), Some(' ')) if !mark.is_ascii_alphanumeric() => chars.as_str(),
        _ => title,
    }
}

/// The longest title the rail keeps, in characters.
pub const LABEL_MAX: usize = 60;

/// What Claude Code writes before it has a title of its own.
const NO_TITLE: &str = "Claude Code";

/// The title Claude Code gives a conversation born with no `-n`, from its first prompt: measured
/// on 01/12 with `claude --session-id <id>` and no name, the terminal went from `✳ Claude Code`
/// to `◐ Login no Safari com sessão expirada` 0.7 s after the prompt. Its words, without the
/// mark and the control characters, cut to `LABEL_MAX` on a space. None before it has one
/// (`Claude Code`) and for a name (a session born or renamed with one says its name there).
pub fn label_from_title(title: &str) -> Option<String> {
    let words: String = unmarked(title)
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() || words == NO_TITLE || validate_name(&words).is_ok() {
        return None;
    }
    if words.chars().count() <= LABEL_MAX {
        return Some(words);
    }
    let cut: String = words.chars().take(LABEL_MAX + 1).collect();
    let cut = match cut.rfind(' ') {
        Some(at) if at > 0 => &cut[..at],
        _ => {
            &cut[..cut
                .char_indices()
                .nth(LABEL_MAX)
                .map_or(cut.len(), |(i, _)| i)]
        }
    };
    Some(cut.trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_read_from_the_title() {
        assert_eq!(
            name_from_title("✳ argos-titulo-teste"),
            Some("argos-titulo-teste".into())
        );
        assert_eq!(name_from_title("◐ forja-x"), Some("forja-x".into()));
        assert_eq!(name_from_title("forja-x"), Some("forja-x".into()));
        assert_eq!(name_from_title(""), None);
        assert_eq!(name_from_title("✳ Algo Maiúsculo"), None);
    }

    #[test]
    fn the_title_of_a_conversation_with_no_name_is_its_words() {
        assert_eq!(
            label_from_title("◐ Login no Safari com sessão expirada"),
            Some("Login no Safari com sessão expirada".into())
        );
        assert_eq!(
            label_from_title("◑  Revisar\tPR 70 "),
            Some("Revisar PR 70".into())
        );
        assert_eq!(
            label_from_title("Corrigir webhook"),
            Some("Corrigir webhook".into())
        );
    }

    #[test]
    fn before_its_title_and_for_a_name_there_is_none() {
        assert_eq!(label_from_title("Claude Code"), None);
        assert_eq!(label_from_title("✳ Claude Code"), None);
        assert_eq!(label_from_title("◐ "), None);
        assert_eq!(label_from_title(""), None);
        assert_eq!(label_from_title("✳ loja-2"), None);
    }

    #[test]
    fn a_long_title_is_cut_on_a_space() {
        let long = format!("◐ {}", "palavra ".repeat(12));
        let label = label_from_title(&long).unwrap();
        assert!(label.chars().count() <= LABEL_MAX, "{label}");
        assert!(label.ends_with("palavra"), "{label}");
        let one = "x".repeat(80);
        assert_eq!(label_from_title(&one).unwrap().chars().count(), LABEL_MAX);
    }
}
