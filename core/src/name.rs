//! The name of a session: the rule it follows and the suggestion that starts from its folder.

/// The longest name a session can have (the rule of `abrir-sessao`: `^[a-z0-9-]{1,40}$`).
pub const NAME_MAX: usize = 40;

/// The suggestion is cut here, so a few characters stay for the person to finish it.
const SUGGEST_MAX: usize = 30;

/// The one name no session can take: it belongs to the central.
const RESERVED: &str = "central";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    Rule,
    Reserved,
}

impl NameError {
    pub fn message(&self) -> &'static str {
        match self {
            NameError::Rule => {
                "O nome usa só letras minúsculas, números e hífen, até 40 caracteres."
            }
            NameError::Reserved => "Esse nome é da central.",
        }
    }
}

/// `^[a-z0-9-]{1,40}$`, and never `central`.
pub fn validate_name(name: &str) -> Result<(), NameError> {
    let follows = !name.is_empty()
        && name.len() <= NAME_MAX
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !follows {
        return Err(NameError::Rule);
    }
    if name == RESERVED {
        return Err(NameError::Reserved);
    }
    Ok(())
}

/// `base` when it is free, else `base-2`, `base-3`… up to `base-99`, the base cut so the whole
/// name keeps to 40 characters (and never ends in `-` before the suffix). None when all are taken.
pub fn free_name(base: &str, taken: impl Fn(&str) -> bool) -> Option<String> {
    if !taken(base) {
        return Some(base.to_string());
    }
    (2..=99).find_map(|n| {
        let suffix = format!("-{n}");
        let room = NAME_MAX - suffix.len();
        let cut = base
            .get(..room.min(base.len()))
            .unwrap_or(base)
            .trim_end_matches('-');
        let name = format!("{cut}{suffix}");
        (!taken(&name)).then_some(name)
    })
}

/// The accented letters of Portuguese (and their neighbours) without the accent.
fn unaccent(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        other => other,
    }
}

/// The start of a name, from the last component of the folder: lowercase, without accents,
/// anything outside `[a-z0-9]` as one hyphen, no hyphen at the ends, cut at 30 and ending in
/// `-` for the person to finish. The home folder itself (or a folder with nothing usable in its
/// name) suggests nothing.
pub fn suggest_name(cwd: &str, home: &str) -> String {
    let cwd = cwd.trim_end_matches('/');
    if cwd.is_empty() || cwd == home.trim_end_matches('/') {
        return String::new();
    }
    let last = cwd.rsplit('/').next().unwrap_or("");
    let mut out = String::new();
    for c in last.chars().flat_map(char::to_lowercase).map(unaccent) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let mut out: String = out.chars().take(SUGGEST_MAX).collect();
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        return out;
    }
    out.push('-');
    out
}

/// The name a title gives (`title::label_from_title`): lowercase, without accents, anything
/// outside `[a-z0-9]` as one hyphen, no hyphen at the ends, cut to 40 on a hyphen, as the window's
/// `titleSuggestion`. None when nothing of it is usable.
pub fn name_from_label(label: &str) -> Option<String> {
    let mut out = String::new();
    for c in label.chars().flat_map(char::to_lowercase).map(unaccent) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let mut out = out.trim_end_matches('-').to_string();
    if out.len() > NAME_MAX {
        let cut = &out[..=NAME_MAX];
        let at = cut.rfind('-').filter(|&at| at > 0).unwrap_or(NAME_MAX);
        out = out[..at].trim_end_matches('-').to_string();
    }
    (!out.is_empty() && out != RESERVED).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_gives_a_name() {
        assert_eq!(
            name_from_label("Login no Safari com sessão expirada").as_deref(),
            Some("login-no-safari-com-sessao-expirada")
        );
        assert_eq!(
            name_from_label("  Revisar PR #70!  ").as_deref(),
            Some("revisar-pr-70")
        );
        assert_eq!(
            name_from_label("Ação: preço 🚀").as_deref(),
            Some("acao-preco")
        );
        assert_eq!(name_from_label("🚀"), None);
        assert_eq!(name_from_label("Central"), None);
        let long =
            name_from_label("Corrigir a integração do pagamento com o cartão de crédito").unwrap();
        assert!(long.len() <= NAME_MAX && !long.ends_with('-'), "{long}");
        assert_eq!(long, "corrigir-a-integracao-do-pagamento-com-o");
        assert!(validate_name(&long).is_ok());
    }

    #[test]
    fn validate_name_accepts_the_rule() {
        for ok in ["forja", "olympia-e1-4", "a", &"x".repeat(40)] {
            assert!(validate_name(ok).is_ok(), "{ok}");
        }
    }

    #[test]
    fn validate_name_refuses_outside_the_rule() {
        for bad in [
            "",
            "Forja",
            "ação",
            "duas palavras",
            "under_score",
            &"x".repeat(41),
        ] {
            assert_eq!(validate_name(bad), Err(NameError::Rule), "{bad}");
        }
        assert_eq!(
            NameError::Rule.message(),
            "O nome usa só letras minúsculas, números e hífen, até 40 caracteres."
        );
    }

    #[test]
    fn validate_name_refuses_central() {
        assert_eq!(validate_name("central"), Err(NameError::Reserved));
    }

    #[test]
    fn suggest_name_starts_from_the_folder() {
        let h = "/Users/v";
        assert_eq!(
            suggest_name("/Users/v/workspace/apps/olympia", h),
            "olympia-"
        );
        assert_eq!(suggest_name("/Users/v/workspace", h), "workspace-");
        assert_eq!(
            suggest_name("/Users/v/Documents/Ação Final", h),
            "acao-final-"
        );
        assert_eq!(suggest_name("/Users/v", h), "");
    }

    #[test]
    fn free_name_counts_up_and_fits_forty() {
        let taken = |names: &'static [&'static str]| move |n: &str| names.contains(&n);
        assert_eq!(
            free_name("lembrete", taken(&[])).as_deref(),
            Some("lembrete")
        );
        assert_eq!(
            free_name("lembrete", taken(&["lembrete"])).as_deref(),
            Some("lembrete-2")
        );
        assert_eq!(
            free_name("lembrete", taken(&["lembrete", "lembrete-2"])).as_deref(),
            Some("lembrete-3")
        );
        let forty = "a".repeat(40);
        let got = free_name(&forty, |n: &str| n == "a".repeat(40)).unwrap();
        assert_eq!(got, format!("{}-2", "a".repeat(38)));
        assert_eq!(free_name("x", |_: &str| true), None);
    }
}
