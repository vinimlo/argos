//! What `argos_read` tells about a session: its state on the rail, its last turns and state line,
//! and the end of its screen, where a question or a permission it waits on shows. Never the Claude
//! Code JSONL. The turns are the answers `argosd` keeps for the row first; the duck-os mirror
//! (`GET /api/terminal/sessions/<id>/entries`, from the leitura mod) only when it keeps none
//! (plan 2026-11-26, PR 6a: `turns`).

use serde::Deserialize;

use crate::list::{folder, last_input, state_words};
use crate::proto::{Answer, SessionView};

/// The most of one answer the reading carries; the whole one is on the reading page.
pub const ANSWER_MAX: usize = 3000;

/// One turn of the mirror: what he asked (none for a message relayed from another session) and the
/// session's last answer in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub asked: Option<String>,
    pub answer: Option<String>,
}

/// What the mirror says of a session.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mirror {
    /// Its last `> **Estado:**` line, as the duck-os read it.
    pub state: Option<String>,
    pub turns: Vec<Turn>,
    /// The turns are the answers `argosd` kept, with no prompt of his in them, not the mirror's.
    pub local: bool,
}

/// Why `argos_read` has no turns when `argosd` kept no answer of the row and no provider is asked.
pub const NO_TURNS: &str = "o Argos ainda não guardou resposta desta sessão";

/// The turns `argos_read` shows (plan 2026-11-26, PR 6a): the answers `argosd` kept for the row,
/// when it kept any, and then `provider` is never called, so no connection leaves; otherwise the
/// provider's `entries` answer, or why there is none. A provider that fails gives its reason, never
/// an empty list.
pub fn turns<F>(local: &[Answer], n: usize, provider: Option<F>) -> Result<Mirror, String>
where
    F: FnOnce() -> Result<String, String>,
{
    if !local.is_empty() {
        return Ok(from_answers(local, n));
    }
    match provider {
        Some(fetch) => fetch().and_then(|body| mirror(&body, n)),
        None => Err(NO_TURNS.to_string()),
    }
}

#[derive(Deserialize)]
struct Entries {
    session: Mirrored,
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mirrored {
    #[serde(default)]
    last_state: Option<StateLine>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StateLine {
    state: Option<String>,
    front: Option<String>,
    next: Option<String>,
    waits_on: Option<String>,
    proof_kind: Option<String>,
    proof_text: Option<String>,
    due_at: Option<String>,
}

#[derive(Deserialize)]
struct Entry {
    kind: String,
    /// Missing or null reads as no text.
    #[serde(default)]
    text: Option<String>,
}

/// The last `n` turns and the state line of an `entries` answer of the duck-os. A turn runs from a
/// prompt of his to the next one, and its answer is the last text in it, as the reading page has
/// it: an answer to a message relayed later in the same turn lands there too. A compaction closes
/// a turn, and answers with no prompt before them make a turn of their own.
pub fn mirror(json: &str, n: usize) -> Result<Mirror, String> {
    let parsed: Entries =
        serde_json::from_str(json).map_err(|_| "o duck-os respondeu outra coisa".to_string())?;
    let mut turns: Vec<Turn> = Vec::new();
    let mut open: Option<Turn> = None;
    for e in parsed.entries {
        let text = e.text.unwrap_or_default();
        match e.kind.as_str() {
            "user" => {
                turns.extend(open.take());
                open = Some(Turn {
                    asked: Some(text),
                    answer: None,
                });
            }
            "assistant" if !text.trim().is_empty() => {
                open.get_or_insert(Turn {
                    asked: None,
                    answer: None,
                })
                .answer = Some(text);
            }
            "marker" => turns.extend(open.take()),
            _ => {}
        }
    }
    turns.extend(open);
    let skip = turns.len().saturating_sub(n);
    Ok(Mirror {
        state: parsed.session.last_state.as_ref().map(state_line),
        turns: turns.split_off(skip),
        local: false,
    })
}

/// The last `n` answers a row's turns left in `argosd` (spec §4.6): no prompt in them, and the
/// state line is the last `> **Estado:**` line of the newest answer that has one, as the mirror
/// gives it (without the label).
pub fn from_answers(answers: &[Answer], n: usize) -> Mirror {
    let skip = answers.len().saturating_sub(n);
    let state = answers.iter().rev().find_map(|a| {
        a.text.lines().rev().find_map(|line| {
            line.trim()
                .strip_prefix("> **Estado:**")
                .map(|rest| rest.trim().to_string())
        })
    });
    Mirror {
        state,
        turns: answers[skip..]
            .iter()
            .map(|a| Turn {
                asked: None,
                answer: Some(a.text.clone()),
            })
            .collect(),
        local: !answers.is_empty(),
    }
}

/// `esperando · frente: … · próximo: … · espera: ele · prova: vi … · prazo: …`, with only the
/// fields the line had.
fn state_line(l: &StateLine) -> String {
    let field = |label: &str, v: &Option<String>| v.as_ref().map(|v| format!("{label}: {v}"));
    let proof = match (&l.proof_kind, &l.proof_text) {
        (Some(k), Some(t)) => Some(format!("prova: {k} {t}")),
        (Some(k), None) => Some(format!("prova: {k}")),
        (None, Some(t)) => Some(format!("prova: {t}")),
        (None, None) => None,
    };
    [
        l.state.clone(),
        field("frente", &l.front),
        field("próximo", &l.next),
        field("espera", &l.waits_on),
        proof,
        field("prazo", &l.due_at),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

fn cut(text: &str) -> String {
    if text.chars().count() <= ANSWER_MAX {
        return text.to_string();
    }
    let head: String = text.chars().take(ANSWER_MAX).collect();
    format!("{head}\n  (cortada; a resposta inteira está na Leitura)")
}

/// The text `argos_read` returns. `mirror` is the mirror or why there is none; `screen`, the last
/// lines of the screen, or why there are none.
pub fn render(
    s: &SessionView,
    now: i64,
    home: &str,
    mirror: &Result<Mirror, String>,
    screen: &Result<Vec<String>, String>,
) -> String {
    let mut out = format!(
        "{} · sessão {} · {}\nPasta: {} · perfil: {} · última entrada: {} · conversa: {}\n",
        s.name,
        s.number,
        state_words(s),
        folder(&s.cwd, home),
        s.profile,
        last_input(s, now),
        s.claude_session_id.as_deref().unwrap_or("—"),
    );
    match mirror {
        Ok(m) => {
            match &m.state {
                Some(line) => out.push_str(&format!("\nEstado: {line}\n")),
                None => out.push_str("\nEstado: a sessão ainda não escreveu linha de Estado.\n"),
            }
            if m.local {
                // His prompts are not kept in argosd: one line per answer, and no question made up.
                out.push_str("\nÚltimos turnos (respostas guardadas pelo Argos):\n");
                for t in &m.turns {
                    if let Some(answer) = &t.answer {
                        out.push_str(&format!("- Resposta: {}\n", cut(answer)));
                    }
                }
            } else {
                out.push_str("\nÚltimos turnos (espelho do duck-os):\n");
                if m.turns.is_empty() {
                    out.push_str("- nenhum turno espelhado ainda\n");
                }
                for t in &m.turns {
                    match &t.asked {
                        Some(asked) => out.push_str(&format!("- Ele: {}\n", cut(asked))),
                        None => out.push_str("- (sem pedido dele: recado de outra sessão)\n"),
                    }
                    match &t.answer {
                        Some(answer) => out.push_str(&format!("  Resposta: {}\n", cut(answer))),
                        None => out.push_str("  (sem resposta ainda)\n"),
                    }
                }
            }
        }
        Err(why) => out.push_str(&format!("\nTurnos: {why}.\n")),
    }
    match screen {
        Ok(lines) => {
            out.push_str("\nTela agora:\n");
            for l in lines {
                out.push_str(l);
                out.push('\n');
            }
        }
        Err(why) => out.push_str(&format!("\nTela: {why}.\n")),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::janus::Activity;
    use crate::reading::Reading;

    const ENTRIES: &str = r#"{
      "session": {"id": "c0ffee00-1111-2222-3333-444455556666", "lastState": {"state": "esperando",
        "front": "relatório de teste", "next": "mandar o resumo", "waitsOn": "ele", "waitsKind": "he",
        "proofKind": "vi", "proofText": "a suíte verde", "dueAt": null, "at": "2026-11-05T14:00:00Z"}},
      "entries": [
        {"position": 0, "kind": "user", "marker": null, "text": "monte o relatório", "tools": []},
        {"position": 1, "kind": "assistant", "marker": null, "text": "", "tools": [{}]},
        {"position": 2, "kind": "assistant", "marker": null, "text": "Primeira versão pronta.", "tools": []},
        {"position": 3, "kind": "marker", "marker": "compacted", "text": "", "tools": []},
        {"position": 4, "kind": "assistant", "marker": null, "text": "Recado da central lido.", "tools": []},
        {"position": 5, "kind": "user", "marker": null, "text": "agora o resumo", "tools": []},
        {"position": 6, "kind": "assistant", "marker": null, "text": "Lendo.", "tools": []},
        {"position": 7, "kind": "assistant", "marker": null, "text": "Resumo feito.", "tools": []},
        {"position": 8, "kind": "user", "marker": null, "text": "continue", "tools": []}
      ],
      "work": []
    }"#;

    #[test]
    fn mirror_groups_the_entries_into_turns() {
        let m = mirror(ENTRIES, 10).unwrap();
        assert_eq!(
            m.turns,
            [
                Turn {
                    asked: Some("monte o relatório".into()),
                    answer: Some("Primeira versão pronta.".into())
                },
                // Answers after the compaction marker, with no prompt of his: a relayed message.
                Turn {
                    asked: None,
                    answer: Some("Recado da central lido.".into())
                },
                Turn {
                    asked: Some("agora o resumo".into()),
                    answer: Some("Resumo feito.".into())
                },
                // Asked and not answered yet.
                Turn {
                    asked: Some("continue".into()),
                    answer: None
                },
            ]
        );
        assert_eq!(
            m.state.as_deref(),
            Some(
                "esperando · frente: relatório de teste · próximo: mandar o resumo · espera: ele · prova: vi a suíte verde"
            )
        );
    }

    #[test]
    fn mirror_reads_an_entry_with_a_null_text() {
        let json = r#"{"session": {}, "entries": [{"kind": "user", "text": "oi"}, {"kind": "assistant", "text": null}, {"kind": "assistant", "text": "olá"}]}"#;
        let m = mirror(json, 3).unwrap();
        assert_eq!(m.turns[0].answer.as_deref(), Some("olá"));
        assert_eq!(m.state, None);
    }

    #[test]
    fn mirror_keeps_the_last_turns() {
        let m = mirror(ENTRIES, 2).unwrap();
        assert_eq!(m.turns.len(), 2);
        assert_eq!(m.turns[0].asked.as_deref(), Some("agora o resumo"));
    }

    #[test]
    fn mirror_refuses_what_is_not_an_entries_answer() {
        assert!(mirror("<html>", 3).is_err());
        assert!(mirror(r#"{"detail":"sessão não encontrada"}"#, 3).is_err());
    }

    fn session() -> SessionView {
        SessionView {
            key: "k2".into(),
            number: 3,
            name: "gama".into(),
            cwd: "/Users/v/oficina/gama".into(),
            central: false,
            open: true,
            activity: Some(Activity::Waiting),
            reason: Some("permission".into()),
            claude_session_id: Some("c0ffee00-1111-2222-3333-444455556666".into()),
            closed_at: None,
            reading: Reading::Duckos,
            pid: Some(20),
            arriving: false,
            profile: "oficina".into(),
            last_input_at: Some(1_000 - 600),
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
    fn from_answers_takes_the_last_n_and_the_state_line() {
        let answers: Vec<Answer> = (1..=4)
            .map(|i| Answer {
                conversation: "c-inventada".into(),
                text: format!("Resposta {i}.\n\n> **Estado:** feito · frente: f{i} · prova: vi"),
                at: i,
            })
            .collect();
        let m = from_answers(&answers, 2);
        assert_eq!(m.turns.len(), 2);
        assert!(m.turns[0].asked.is_none());
        assert!(
            m.turns[1]
                .answer
                .as_deref()
                .unwrap()
                .starts_with("Resposta 4.")
        );
        assert_eq!(m.state.as_deref(), Some("feito · frente: f4 · prova: vi"));
        assert_eq!(from_answers(&[], 3), Mirror::default());
    }

    fn kept(i: i64) -> Answer {
        Answer {
            conversation: "c-inventada".into(),
            text: format!("Resposta {i}.\n\n> **Estado:** andando · frente: f{i} · prova: vi"),
            at: i,
        }
    }

    type Fetch = fn() -> Result<String, String>;

    #[test]
    fn no_turn_provider_uses_local_answers() {
        // With answers kept in argosd, the provider is never asked.
        let local = [kept(1), kept(2)];
        let asked = std::cell::Cell::new(false);
        let m = turns(
            &local,
            3,
            Some(|| {
                asked.set(true);
                Ok(ENTRIES.to_string())
            }),
        )
        .unwrap();
        assert!(!asked.get(), "the provider was asked");
        assert!(m.local);
        assert_eq!(m.turns.len(), 2);
        assert!(m.turns.iter().all(|t| t.asked.is_none()), "{m:?}");
        assert_eq!(m.state.as_deref(), Some("andando · frente: f2 · prova: vi"));
        // Nothing kept and no provider: why, never an empty list.
        assert_eq!(turns::<Fetch>(&[], 3, None), Err(NO_TURNS.to_string()));
        // A provider that fails: its reason.
        assert_eq!(
            turns(&[], 3, Some(|| Err("o duck-os não respondeu".to_string()))),
            Err("o duck-os não respondeu".to_string())
        );
        // A valid mirror keeps his question, the answer and the state line.
        let m = turns(&[], 2, Some(|| Ok(ENTRIES.to_string()))).unwrap();
        assert!(!m.local);
        assert_eq!(m.turns[0].asked.as_deref(), Some("agora o resumo"));
        assert_eq!(m.turns[0].answer.as_deref(), Some("Resumo feito."));
        assert!(
            m.state
                .as_deref()
                .unwrap()
                .starts_with("esperando · frente: relatório de teste"),
            "{m:?}"
        );
    }

    #[test]
    fn render_of_local_answers_invents_no_question() {
        let m = Ok(turns::<Fetch>(&[kept(1)], 3, None).unwrap());
        let text = render(
            &session(),
            1_000,
            "/Users/v",
            &m,
            &Err("a sessão está fechada".into()),
        );
        assert!(
            text.contains("Últimos turnos (respostas guardadas pelo Argos):"),
            "{text}"
        );
        assert!(text.contains("- Resposta: Resposta 1."), "{text}");
        assert!(!text.contains("Ele:"), "{text}");
        assert!(!text.contains("recado de outra sessão"), "{text}");
        assert!(!text.contains("duck-os"), "{text}");
    }

    #[test]
    fn render_says_state_turns_and_screen() {
        let m = mirror(ENTRIES, 2).map(|mut m| {
            m.turns[0].answer = Some("x".repeat(ANSWER_MAX + 10));
            m
        });
        let screen = Ok(vec![
            "Do you want to make this edit?".to_string(),
            "❯ 1. Yes".to_string(),
        ]);
        let text = render(&session(), 1_000, "/Users/v", &m, &screen);
        assert!(
            text.starts_with("gama · sessão 3 · esperando você (permissão)\n"),
            "{text}"
        );
        assert!(text.contains("~/oficina/gama"), "{text}");
        assert!(text.contains("há 10 min"), "{text}");
        assert!(
            text.contains("c0ffee00-1111-2222-3333-444455556666"),
            "{text}"
        );
        assert!(
            text.contains("Estado: esperando · frente: relatório de teste"),
            "{text}"
        );
        assert!(text.contains("Ele: agora o resumo"), "{text}");
        assert!(text.contains("Ele: continue"), "{text}");
        assert!(text.contains("(sem resposta ainda)"), "{text}");
        // A long answer is cut, and says where the rest is.
        assert!(!text.contains(&"x".repeat(ANSWER_MAX + 1)), "cut");
        assert!(
            text.contains("(cortada; a resposta inteira está na Leitura)"),
            "{text}"
        );
        assert!(
            text.ends_with("Do you want to make this edit?\n❯ 1. Yes\n"),
            "{text}"
        );
    }

    #[test]
    fn render_without_mirror_or_screen_says_why() {
        let text = render(
            &session(),
            1_000,
            "/Users/v",
            &Err("o duck-os não respondeu".into()),
            &Err("a sessão está fechada".into()),
        );
        assert!(text.contains("Turnos: o duck-os não respondeu."), "{text}");
        assert!(text.contains("Tela: a sessão está fechada."), "{text}");
    }
}
