//! The book of his asks (livro de pedidos, slice 1): every message he types in a rail session,
//! kept with the answer it got, and the questions section drawn from it. No IO: argosd fills the
//! `Book` from the plugin's live path (`ask`, then the turn), and the window reads the Volta.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::pending::fnv;

/// Characters of his message the book keeps.
pub const PROMPT_KEPT: usize = 8_000;
/// Characters of the answer the book keeps as the excerpt.
pub const ANSWER_KEPT: usize = 2_000;
/// Characters of one line in the questions section, the ellipsis included.
const LINE_MAX: usize = 160;
/// Characters of an answer's lead block the book keeps.
pub const BLOCK_KEPT: usize = 400;
/// How far into a pasted text the mark of a message the Argos kept is looked for.
const PASTE_MARK_WITHIN: usize = 200;

/// What a message starts with when it is not his (after leading whitespace).
const NOT_HIS: &[&str] = &[
    "<cross-session-message",
    "Recado de ",
    "<task-notification",
    "<system-reminder",
    "<local-command-stdout",
    "<command-name>",
    "[Request interrupted",
    "<local-command-caveat",
    "<command-message",
    "<bash-input",
    "<bash-stdout",
    "<bash-stderr",
    // Another session's or a subagent's message, as Claude Code hands it to the session.
    "<agent-message",
    // Claude Code's notices about other sessions (idle, delivery).
    "[Cross-session ",
    // What Claude Code types to go on when the plan's limit comes back.
    "Your claude.ai usage limit has reset.",
];

/// Whether a message in a session is his own typing: not empty, not another session's message,
/// not what the Argos typed, not a notification, reminder, command output or slash command.
pub fn is_his(text: &str) -> bool {
    let text = text.trim_start();
    if text.is_empty() || NOT_HIS.iter().any(|marker| text.starts_with(marker)) {
        return false;
    }
    // A reminder a routine typed into the session, or what the Argos kept and typed.
    if text.starts_with("Lembrete do agente (") || kept_by_the_argos(text) {
        return false;
    }
    if is_kept_mark(text) || table_notice(text) {
        return false;
    }
    // What argosd itself typed.
    if typed_by_argosd(text) {
        return false;
    }
    if slash_command(text) {
        return false;
    }
    !(text.starts_with("A empresa do setor ") && text.contains(" está ligada."))
}

/// A slash command as the hook hears it (`/segue …`, `/exit`): the first word is `/` and a name
/// of letters, digits, `:`, `_` or `-`, with no other `/` in it. A path (`/Users/x/a.png`) is his.
fn slash_command(text: &str) -> bool {
    let word = text.split_whitespace().next().unwrap_or("");
    word.strip_prefix('/').is_some_and(|name| {
        !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-'))
    })
}

/// One of the messages argosd itself types into a session as a prompt: a post's morning wake,
/// a chief's close, or a chief's wake (whose sector sits inside its fixed words).
fn typed_by_argosd(text: &str) -> bool {
    use crate::company::{CLOSE_CHIEF, WAKE_POST, wake_chief};
    const WAKE_HEAD: &str = "A empresa do setor ";
    let text = text.trim();
    if text == WAKE_POST || text == CLOSE_CHIEF {
        return true;
    }
    let wake = wake_chief("");
    let tail = wake.strip_prefix(WAKE_HEAD).unwrap_or(&wake);
    text.starts_with(WAKE_HEAD) && text.ends_with(tail.trim_start())
}

/// A message the Argos kept for a sleeping row: it types it as a bracketed paste, and Claude Code
/// wraps that in `<pasted_content …>` (the closing tag may be missing).
fn kept_by_the_argos(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("<pasted_content") else {
        return false;
    };
    let Some(end) = rest.find('>') else {
        return false;
    };
    is_kept_mark(rest[end + 1..].trim_start())
}

/// A message or a reminder the Argos kept and typed (`mail::typed`, `mail::opening`): it opens
/// with who it is from and says, near the start, that the Argos kept it.
fn is_kept_mark(text: &str) -> bool {
    (text.starts_with("Recado de ") || text.starts_with("Lembrete de "))
        && first_chars(text, PASTE_MARK_WITHIN).contains("guardado pelo Argos")
}

/// The table's notice a watcher types into the central: `Mesa · N exceções desde HH:MM` from the
/// duck-os, or `Vigia · …` from the Argos's own (`watch::notice_text`), one line per exception,
/// and the closing line naming where the details are.
fn table_notice(text: &str) -> bool {
    let text = text.trim();
    let first = text.lines().next().unwrap_or("");
    let counted = ["Mesa · ", "Vigia · "].iter().any(|head| {
        first.strip_prefix(head).is_some_and(|rest| {
            let digits = rest.chars().take_while(char::is_ascii_digit).count();
            digits > 0 && rest[digits..].starts_with(" exceç")
        })
    });
    counted
        && (text.ends_with("Detalhes em duck_fronts.")
            || text.ends_with("Detalhes em argos_round."))
}

/// The id of an entry: 16 hex characters over the conversation, the instant and the whole text
/// (before any cut), so the same message kept twice is one entry.
pub fn entry_id(conversation: &str, at: i64, text: &str) -> String {
    fnv(&format!("{conversation}\0{at}\0{text}"))
}

/// The excerpt of the answer a message got.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Reply {
    pub text: String,
    pub at: i64,
    /// The first labeled quote of the turn (`block_of`): what the window shows first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<Block>,
}

/// A labeled quote of an answer (`> **Atenção:** …`), its marks taken out.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Block {
    pub label: String,
    pub text: String,
}

/// An entry as the store writes it: everything but the answer, which has its own line.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AskLine {
    pub id: String,
    pub key: String,
    pub conversation: String,
    pub text: String,
    pub cut: bool,
    pub at: i64,
}

impl AskLine {
    pub fn of(entry: &Entry) -> AskLine {
        AskLine {
            id: entry.id.clone(),
            key: entry.key.clone(),
            conversation: entry.conversation.clone(),
            text: entry.text.clone(),
            cut: entry.cut,
            at: entry.at,
        }
    }

    pub fn into_entry(self) -> Entry {
        Entry {
            id: self.id,
            key: self.key,
            conversation: self.conversation,
            text: self.text,
            cut: self.cut,
            at: self.at,
            answer: None,
        }
    }
}

/// One line of a day file of the store: `{"op":"ask",…}` or `{"op":"answer","id","text","at"}`,
/// the answer with its `block` when it has one (an older line without it still reads).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Line {
    Ask(AskLine),
    Answer {
        id: String,
        text: String,
        at: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        block: Option<Block>,
    },
}

/// One message of his, with the answer it got once there is one.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub key: String,
    pub conversation: String,
    pub text: String,
    /// The text was longer than `PROMPT_KEPT` and the rest was dropped.
    pub cut: bool,
    pub at: i64,
    pub answer: Option<Reply>,
}

/// Every message of his, oldest first within a conversation.
#[derive(Default)]
pub struct Book {
    pub entries: Vec<Entry>,
}

const ESTADO_MARK: &str = "> **Estado:**";

/// The text without its Estado lines (a line that, after leading whitespace, starts with
/// `> **Estado:**`), trimmed: the Estado line is never the excerpt of an answer.
fn without_estado(text: &str) -> String {
    let kept: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim_start().starts_with(ESTADO_MARK))
        .collect();
    kept.join("\n").trim().to_string()
}

/// The first `count` characters of `text`, all of it when it is shorter.
pub(crate) fn first_chars(text: &str, count: usize) -> &str {
    match text.char_indices().nth(count) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

/// The reply a finished turn gives: the text without its Estado lines, cut to the excerpt, and
/// the block. `None` when only Estado lines were left. The one path every answer takes.
fn reply_of(text: &str, block: Option<Block>, at: i64) -> Option<Reply> {
    let text = without_estado(text);
    (!text.is_empty()).then(|| Reply {
        text: first_chars(&text, ANSWER_KEPT).to_string(),
        at,
        block,
    })
}

/// Labels whose quote is never an answer's lead: they say where the session is, not what it found.
const NOT_A_LEAD: [&str; 2] = ["Estado", "Foco"];

/// The line without up to 3 spaces before it, or `None` with 4 or more (code, not a block).
fn indented(line: &str) -> Option<&str> {
    let spaces = line.len() - line.trim_start_matches(' ').len();
    (spaces <= 3).then(|| &line[spaces..])
}

/// What a top-level quote's line says inside the quote, or `None` for a line out of a quote.
fn quoted(line: &str) -> Option<&str> {
    let rest = indented(line)?.strip_prefix('>')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

/// The marks of a code fence a line opens or closes: its character and how many.
fn fence_of(line: &str) -> Option<(char, usize)> {
    let rest = indented(line)?;
    let mark = rest.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let len = rest.chars().take_while(|c| *c == mark).count();
    (len >= 3).then_some((mark, len))
}

/// A label line inside a quote (`**Label:**` or `**Label**:`): the label and the rest.
fn labeled(inner: &str) -> Option<(&str, &str)> {
    let rest = inner.trim().strip_prefix("**")?;
    let (label, after) = rest.split_once(":**").or_else(|| rest.split_once("**:"))?;
    let label = label.trim();
    (!label.is_empty() && !label.contains('*')).then_some((label, after))
}

/// A line as the terminal shows it: no heading, bold or code marks.
fn unmarked(line: &str) -> String {
    let line = line.trim();
    let line = match line.trim_start_matches('#') {
        rest if rest.len() < line.len() && (rest.is_empty() || rest.starts_with(' ')) => rest,
        _ => line,
    };
    line.replace("**", "").replace('`', "").trim().to_string()
}

/// Lines without their marks, the empty ones left out, joined by a space.
fn joined<'a>(lines: impl Iterator<Item = &'a str>) -> String {
    lines
        .map(unmarked)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The lead of a finished turn: its first quote at the top level, outside code fences, opened by
/// `> **<Label>:**` with a label other than Estado or Foco. The text is the rest of that line and
/// the quote's next lines up to another label, without marks, joined by spaces and cut at
/// `BLOCK_KEPT` characters. `None` when the turn has no such quote.
pub fn block_of(full_turn_text: &str) -> Option<Block> {
    let lines: Vec<&str> = full_turn_text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let mut fence: Option<(char, usize)> = None;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        if let Some((mark, len)) = fence {
            // Closed by marks alone, as many or more, nothing after them.
            let closes = fence_of(line).is_some_and(|(m, l)| m == mark && l >= len)
                && indented(line).is_some_and(|r| r.trim_start_matches(mark).trim().is_empty());
            if closes {
                fence = None;
            }
            continue;
        }
        if let Some(open) = fence_of(line) {
            fence = Some(open);
            continue;
        }
        let Some((label, head)) = quoted(line).and_then(labeled) else {
            continue;
        };
        if NOT_A_LEAD.contains(&label) {
            continue;
        }
        let mut rest = vec![head];
        while let Some(inner) = lines.get(i).and_then(|l| quoted(l)) {
            if labeled(inner).is_some() {
                break;
            }
            rest.push(inner);
            i += 1;
        }
        let text = joined(rest.into_iter());
        if text.is_empty() {
            continue;
        }
        return Some(Block {
            label: label.to_string(),
            text: first_chars(&text, BLOCK_KEPT).to_string(),
        });
    }
    None
}

/// An ATX heading: up to 3 spaces, 1 to 6 `#`, then a space or the end.
fn heading(line: &str) -> bool {
    let Some(rest) = indented(line) else {
        return false;
    };
    let marks = rest.chars().take_while(|c| *c == '#').count();
    (1..=6).contains(&marks)
        && rest[marks..]
            .chars()
            .next()
            .is_none_or(|c| c == ' ' || c == '\t')
}

/// A thematic break: up to 3 spaces, then 3 or more of one of `-`, `*` or `_`, spaces between.
fn thematic_break(line: &str) -> bool {
    let Some(rest) = indented(line) else {
        return false;
    };
    let marks: Vec<char> = rest.chars().filter(|c| !c.is_whitespace()).collect();
    marks.len() >= 3 && matches!(marks[0], '-' | '*' | '_') && marks.iter().all(|c| *c == marks[0])
}

/// The line without the marker of a list item it opens (`- `, `* `, `+ `, `1. `, `1) `, up to 3
/// spaces before it and a space or a tab after it); the line itself when it opens none.
fn without_list_marker(line: &str) -> &str {
    let Some(rest) = indented(line) else {
        return line;
    };
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    let after = if digits == 0 {
        rest.strip_prefix(['-', '*', '+'])
    } else if digits <= 9 {
        rest[digits..].strip_prefix(['.', ')'])
    } else {
        None
    };
    match after {
        Some(after) if after.starts_with([' ', '\t']) => after,
        _ => line,
    }
}

/// The first paragraph of `text` with words in it, without marks, its lines joined by a space;
/// empty when there is none. The window's lead when an answer has no block.
pub fn first_paragraph(text: &str) -> String {
    let mut lines: Vec<&str> = Vec::new();
    for line in text.lines() {
        // A heading or a thematic break is never the lead, and ends a paragraph.
        let line = if heading(line) || thematic_break(line) {
            line
        } else {
            without_list_marker(line)
        };
        let words = !unmarked(line).is_empty() && !heading(line) && !thematic_break(line);
        if words {
            lines.push(line);
        } else if !lines.is_empty() {
            break;
        }
    }
    joined(lines.into_iter())
}

impl Book {
    /// Puts back an entry as it was stored, answer included. False when the id is already there,
    /// or when, by today's rule, it is not his: a store from before a rule keeps such entries.
    pub fn restore(&mut self, entry: Entry) -> bool {
        if !is_his(&entry.text) || self.entries.iter().any(|e| e.id == entry.id) {
            return false;
        }
        self.entries.push(entry);
        true
    }

    /// Keeps a message of his. `None` when it is not his or the book already has it; else the id.
    pub fn ask(&mut self, key: &str, conversation: &str, text: &str, at: i64) -> Option<String> {
        if !is_his(text) {
            return None;
        }
        let id = entry_id(conversation, at, text);
        if self.entries.iter().any(|entry| entry.id == id) {
            return None;
        }
        let kept = first_chars(text, PROMPT_KEPT);
        self.entries.push(Entry {
            id: id.clone(),
            key: key.to_string(),
            conversation: conversation.to_string(),
            text: kept.to_string(),
            cut: kept.len() < text.len(),
            at,
            answer: None,
        });
        Some(id)
    }

    /// Gives a finished turn, with its lead `block`, to the message `id`, when the book has it and
    /// it has no answer yet; whether it took it. The store's replay names the message by id.
    pub fn answer_to(&mut self, id: &str, text: &str, block: Option<Block>, at: i64) -> bool {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.id == id && e.answer.is_none())
        else {
            return false;
        };
        let Some(reply) = reply_of(text, block, at) else {
            return false;
        };
        entry.answer = Some(reply);
        true
    }

    /// Gives a finished turn to the oldest message of the conversation still without an answer
    /// that came before it: queued messages take the turns in order. Returns that message's id.
    pub fn answer(&mut self, conversation: &str, text: &str, at: i64) -> Option<String> {
        let reply = reply_of(text, None, at)?;
        let entry = self
            .entries
            .iter_mut()
            .filter(|e| e.conversation == conversation && e.answer.is_none() && e.at <= at)
            .min_by_key(|e| e.at)?;
        entry.answer = Some(reply);
        Some(entry.id.clone())
    }

    /// The live turn (argosd's `turn`): every message of the conversation still without an
    /// answer, from `at` or before, gets this one. A turn he interrupted sends none, so what he
    /// asked then is answered by the next. The ids that took it, oldest first.
    pub fn answer_open(
        &mut self,
        conversation: &str,
        text: &str,
        block: Option<Block>,
        at: i64,
    ) -> Vec<String> {
        let Some(reply) = reply_of(text, block, at) else {
            return Vec::new();
        };
        let mut open: Vec<&mut Entry> = self
            .entries
            .iter_mut()
            .filter(|e| e.conversation == conversation && e.answer.is_none() && e.at <= at)
            .collect();
        open.sort_by_key(|e| e.at);
        open.into_iter()
            .map(|entry| {
                entry.answer = Some(reply.clone());
                entry.id.clone()
            })
            .collect()
    }
}

/// A row of the rail as the section needs it.
pub struct RowSeen {
    pub key: String,
    pub name: String,
    /// When he last typed in the row, Unix seconds.
    pub last_input_at: Option<i64>,
}

/// One line of the questions section.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Question {
    pub id: String,
    pub hour: String,
    pub text: String,
    pub answer: Option<String>,
    pub answered_hour: Option<String>,
    /// The answer arrived after he last typed in that row.
    pub unseen: bool,
    pub waiting: Option<String>,
    pub session: String,
}

/// Whitespace collapsed into single spaces, and at most `LINE_MAX` characters with an ellipsis.
fn one_line(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= LINE_MAX {
        return line;
    }
    format!("{}…", first_chars(&line, LINE_MAX - 1))
}

/// Local `HH:MM` for a Unix instant, `offset` seconds east of UTC.
fn hour(at: i64, offset: i64) -> String {
    let day = (at + offset).rem_euclid(86_400);
    format!("{:02}:{:02}", day / 3_600, day % 3_600 / 60)
}

fn waiting(since: i64, now: i64) -> String {
    let minutes = (now - since).max(0) / 60;
    if minutes < 60 {
        format!("sem resposta há {minutes} min")
    } else {
        format!("sem resposta há {} h", minutes / 60)
    }
}

/// The questions of the rows shown, newest first, from `since` on.
pub fn questions(
    book: &Book,
    rows: &[RowSeen],
    since: i64,
    now: i64,
    offset: i64,
) -> Vec<Question> {
    let mut found: Vec<&Entry> = book.entries.iter().filter(|e| e.at >= since).collect();
    found.sort_by_key(|e| std::cmp::Reverse(e.at));
    // His last input in a row: what argosd saw him type, or his newest message the book has,
    // whichever is later, so "not seen" survives an argosd restart.
    let mut newest: HashMap<&str, i64> = HashMap::new();
    for e in &book.entries {
        let at = newest.entry(e.key.as_str()).or_insert(e.at);
        *at = (*at).max(e.at);
    }
    let last_input = |row: &RowSeen| row.last_input_at.max(newest.get(row.key.as_str()).copied());
    found
        .into_iter()
        .filter_map(|entry| {
            let row = rows.iter().find(|row| row.key == entry.key)?;
            let last = last_input(row);
            let reply = entry.answer.as_ref();
            Some(Question {
                id: entry.id.clone(),
                hour: hour(entry.at, offset),
                text: one_line(&entry.text),
                answer: reply.map(|r| one_line(&r.text)),
                answered_hour: reply.map(|r| hour(r.at, offset)),
                unseen: reply.is_some_and(|r| last.is_none_or(|last| r.at > last)),
                waiting: reply.is_none().then(|| waiting(entry.at, now)),
                session: row.name.clone(),
            })
        })
        .collect()
}

/// Characters of an item's lead in the Volta.
pub const LEAD_KEPT: usize = 400;
/// How far back the Volta looks.
pub const VOLTA_SINCE: i64 = 86_400;

/// One item of the Volta lens: his question as one line, with the hour he asked it, and the
/// answer's lead, or how long it has waited. The row's key is only for the click.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct VoltaItem {
    pub id: String,
    pub key: String,
    pub hour: String,
    pub question: String,
    /// The label of the answer's lead block (`Decisão sua`, `Para você`, `Atenção`, …).
    pub label: Option<String>,
    /// The block's text, else the answer's first paragraph; none without an answer.
    pub lead: Option<String>,
    /// `Sem resposta há 40 min`, only without an answer.
    pub waiting: Option<String>,
}

/// What the Volta lens shows (livro de pedidos): the answers he has not seen, newest answer
/// first, then his questions without an answer, oldest first, all of them (the window shows the
/// first few); and the answers he has seen, folded, newest answer first.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Volta {
    /// The unseen answers and the questions without one.
    pub title_count: usize,
    pub items: Vec<VoltaItem>,
    pub seen: Vec<VoltaItem>,
}

/// An answer's text with the quote of an Estado or a Foco line taken out (the labeled line and
/// the quote's lines after it), and the other quotes' marks: what its first paragraph is read from.
fn without_state_quotes(text: &str) -> String {
    let mut kept: Vec<&str> = Vec::new();
    let mut skipping = false;
    for line in text.lines() {
        let inner = quoted(line);
        if skipping && inner.is_some_and(|i| labeled(i).is_none()) {
            continue;
        }
        skipping = inner
            .and_then(labeled)
            .is_some_and(|(label, _)| NOT_A_LEAD.contains(&label));
        if skipping {
            // Still a break between the paragraphs around it.
            kept.push("");
            continue;
        }
        kept.push(inner.unwrap_or(line));
    }
    kept.join("\n")
}

/// The lead of a reply: its block, labeled, else its first paragraph; cut at `LEAD_KEPT`.
fn lead_of(reply: &Reply) -> (Option<String>, Option<String>) {
    let (label, text) = match &reply.block {
        Some(block) => (Some(block.label.clone()), block.text.clone()),
        None => (None, first_paragraph(&without_state_quotes(&reply.text))),
    };
    let text = first_chars(&text, LEAD_KEPT).to_string();
    (label, (!text.is_empty()).then_some(text))
}

/// The Volta of the rows shown (one profile's), from a day before `now`. Which questions enter
/// and which answers he has not seen is `questions`'s rule.
pub fn volta(book: &Book, rows: &[RowSeen], now: i64, offset: i64) -> Volta {
    let by_id: HashMap<&str, &Entry> = book.entries.iter().map(|e| (e.id.as_str(), e)).collect();
    let mut unseen: Vec<(i64, VoltaItem)> = Vec::new();
    let mut waiting: Vec<(i64, VoltaItem)> = Vec::new();
    let mut seen: Vec<(i64, VoltaItem)> = Vec::new();
    for q in questions(book, rows, now - VOLTA_SINCE, now, offset) {
        let Some(entry) = by_id.get(q.id.as_str()) else {
            continue;
        };
        let (label, lead) = entry.answer.as_ref().map(lead_of).unwrap_or_default();
        let item = VoltaItem {
            id: q.id,
            key: entry.key.clone(),
            hour: q.hour,
            question: q.text,
            label,
            lead,
            waiting: q.waiting.map(|w| capitalized(&w)),
        };
        match &entry.answer {
            None => waiting.push((entry.at, item)),
            Some(reply) if q.unseen => unseen.push((reply.at, item)),
            Some(reply) => seen.push((reply.at, item)),
        }
    }
    unseen.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    waiting.sort_by_key(|(at, _)| *at);
    seen.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let items: Vec<VoltaItem> = unseen.into_iter().chain(waiting).map(|(_, i)| i).collect();
    Volta {
        title_count: items.len(),
        items,
        seen: seen.into_iter().map(|(_, i)| i).collect(),
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_his_never_enters() {
        for t in [
            "<cross-session-message from=\"x\">oi</cross-session-message>",
            "Recado de central, guardado pelo Argos enquanto você dormia: x",
            "A empresa do setor loja está ligada. Faça o despertar do seu papel",
            "<task-notification>x</task-notification>",
            "<system-reminder>x</system-reminder>",
            "<local-command-stdout>x</local-command-stdout>",
            "<command-name>/compact</command-name>",
            "[Request interrupted by user]",
            "[Request interrupted by user for tool use]",
            "<local-command-caveat>x</local-command-caveat>",
            "<command-message>x</command-message>",
            "<bash-input>ls</bash-input>",
            "<bash-stdout>x</bash-stdout>",
            " <bash-stderr>x</bash-stderr>",
            "  \n ",
            "",
        ] {
            assert!(!is_his(t), "{t}");
        }
        assert!(is_his("cadê o estado do argos?"));
        assert!(is_his("  \n cadê o estado do argos?"));
    }

    #[test]
    fn queued_prompts_take_answers_in_order() {
        let mut b = Book::default();
        let one = b.ask("k", "c", "primeira", 100).unwrap();
        let two = b.ask("k", "c", "segunda", 110).unwrap();
        assert_eq!(b.answer("c", "resposta A", 120), Some(one));
        assert_eq!(b.answer("c", "resposta B", 130), Some(two));
        assert_eq!(b.answer("c", "sobra", 140), None);
    }

    #[test]
    fn an_answer_before_the_prompt_answers_nothing() {
        let mut b = Book::default();
        b.ask("k", "c", "pergunta", 200).unwrap();
        assert_eq!(b.answer("c", "velha", 150), None);
    }

    #[test]
    fn an_answer_goes_only_to_its_conversation() {
        let mut b = Book::default();
        b.ask("k", "c", "pergunta", 100).unwrap();
        assert_eq!(b.answer("outra", "x", 200), None);
    }

    #[test]
    fn the_same_prompt_twice_is_one_entry() {
        let mut b = Book::default();
        assert!(b.ask("k", "c", "oi", 1).is_some());
        assert!(b.ask("k", "c", "oi", 1).is_none());
        assert_eq!(b.entries.len(), 1);
    }

    #[test]
    fn a_long_prompt_is_cut_and_marked() {
        let mut b = Book::default();
        b.ask("k", "c", &"é".repeat(9_000), 1).unwrap();
        assert_eq!(b.entries[0].text.chars().count(), PROMPT_KEPT);
        assert!(b.entries[0].cut);
        b.ask("k", "c", "curto", 2).unwrap();
        assert!(!b.entries[1].cut);
    }

    #[test]
    fn the_id_is_over_the_whole_text_and_sixteen_hex() {
        let long = "é".repeat(9_000);
        let mut b = Book::default();
        let id = b.ask("k", "c", &long, 1).unwrap();
        assert_eq!(id, entry_id("c", 1, &long));
        assert_eq!(id.len(), 16);
        assert!(
            id.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert_ne!(entry_id("c", 1, "a"), entry_id("c", 2, "a"));
    }

    #[test]
    fn an_answer_is_cut_to_its_excerpt() {
        let mut b = Book::default();
        b.ask("k", "c", "p", 1).unwrap();
        b.answer("c", &"ã".repeat(3_000), 2).unwrap();
        assert_eq!(
            b.entries[0].answer.as_ref().unwrap().text.chars().count(),
            ANSWER_KEPT
        );
    }

    #[test]
    fn answer_to_gives_the_reply_to_that_entry_only() {
        let mut b = Book::default();
        let one = b.ask("k", "c", "primeira", 100).unwrap();
        let two = b.ask("k", "c", "segunda", 110).unwrap();
        // Not the oldest without an answer: the one named.
        assert!(b.answer_to(&two, &"ã".repeat(3_000), None, 120));
        assert!(b.entries[0].answer.is_none());
        let reply = b.entries[1].answer.as_ref().unwrap();
        assert_eq!(reply.text.chars().count(), ANSWER_KEPT);
        assert_eq!(reply.at, 120);
        assert!(!b.answer_to("0000000000000000", "x", None, 130));
        // An entry that has a reply keeps it.
        assert!(!b.answer_to(&two, "outra", None, 140));
        assert_eq!(b.entries[1].answer.as_ref().unwrap().at, 120);
        assert!(b.answer_to(&one, "resposta", None, 150));
        assert_eq!(b.entries[0].answer.as_ref().unwrap().text, "resposta");
    }

    #[test]
    fn the_section_says_unseen_and_waiting() {
        let mut b = Book::default();
        b.ask("k", "c", "cadê o estado do argos?", 1_000).unwrap();
        b.answer("c", "Está assim.", 1_300);
        b.ask("k", "c", "e o governador?", 2_000).unwrap();
        let rows = [RowSeen {
            key: "k".into(),
            name: "central".into(),
            last_input_at: Some(2_000),
        }];
        let q = questions(&b, &rows, 0, 2_000 + 12 * 60, 0);
        assert_eq!(q[0].text, "e o governador?");
        assert_eq!(q[0].waiting.as_deref(), Some("sem resposta há 12 min"));
        assert_eq!(q[0].session, "central");
        assert_eq!(q[1].answer.as_deref(), Some("Está assim."));
        assert!(!q[1].unseen); // answered at 1300, he typed again at 2000
        assert_eq!(q[1].waiting, None);
        let other = [RowSeen {
            key: "outra".into(),
            name: "x".into(),
            last_input_at: None,
        }];
        assert!(questions(&b, &other, 0, 3_000, 0).is_empty());
    }

    #[test]
    fn an_answer_after_his_last_input_is_unseen() {
        let mut b = Book::default();
        b.ask("k", "c", "p", 1_000).unwrap();
        b.answer("c", "r", 1_300);
        let seen = |last| {
            [RowSeen {
                key: "k".into(),
                name: "n".into(),
                last_input_at: last,
            }]
        };
        assert!(questions(&b, &seen(Some(1_000)), 0, 2_000, 0)[0].unseen);
        assert!(questions(&b, &seen(None), 0, 2_000, 0)[0].unseen);
        assert!(!questions(&b, &seen(Some(1_400)), 0, 2_000, 0)[0].unseen);
    }

    #[test]
    fn waiting_turns_to_hours_at_sixty_minutes() {
        let mut b = Book::default();
        b.ask("k", "c", "p", 0).unwrap();
        let rows = [RowSeen {
            key: "k".into(),
            name: "n".into(),
            last_input_at: None,
        }];
        let w = |now| questions(&b, &rows, 0, now, 0)[0].waiting.clone().unwrap();
        assert_eq!(w(59 * 60 + 59), "sem resposta há 59 min");
        assert_eq!(w(60 * 60), "sem resposta há 1 h");
        assert_eq!(w(5 * 3600 + 3599), "sem resposta há 5 h");
    }

    #[test]
    fn since_filters_and_newest_comes_first() {
        let mut b = Book::default();
        b.ask("k", "c", "velha", 10).unwrap();
        b.ask("k", "c", "meio", 20).unwrap();
        b.ask("k", "c", "nova", 30).unwrap();
        let rows = [RowSeen {
            key: "k".into(),
            name: "n".into(),
            last_input_at: None,
        }];
        let q = questions(&b, &rows, 20, 40, 0);
        let texts: Vec<_> = q.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, ["nova", "meio"]);
    }

    #[test]
    fn lines_are_one_line_and_at_most_160() {
        let mut b = Book::default();
        b.ask("k", "c", "uma\n\n  duas   linhas\tjuntas ", 1)
            .unwrap();
        b.ask("k", "c", &"ç".repeat(200), 2).unwrap();
        b.answer("c", "a\nb", 3).unwrap();
        let rows = [RowSeen {
            key: "k".into(),
            name: "n".into(),
            last_input_at: None,
        }];
        let q = questions(&b, &rows, 0, 10, 0);
        assert_eq!(q[0].text.chars().count(), 160);
        assert!(q[0].text.ends_with('…'));
        assert_eq!(q[1].text, "uma duas linhas juntas");
        let exact = "x".repeat(160);
        let mut b2 = Book::default();
        b2.ask("k", "c", &exact, 1).unwrap();
        assert_eq!(questions(&b2, &rows, 0, 10, 0)[0].text, exact);
    }

    #[test]
    fn hours_are_local() {
        let mut b = Book::default();
        // 1970-01-02 02:30:00 UTC
        let at = 86_400 + 2 * 3600 + 30 * 60;
        b.ask("k", "c", "p", at).unwrap();
        b.answer("c", "r", at + 3600).unwrap();
        let rows = [RowSeen {
            key: "k".into(),
            name: "n".into(),
            last_input_at: None,
        }];
        let q = &questions(&b, &rows, 0, at + 7200, -3 * 3600)[0];
        assert_eq!(q.hour, "23:30");
        assert_eq!(q.answered_hour.as_deref(), Some("00:30"));
    }

    const ESTADO: &str = "> **Estado:** feito · frente: x · prova: vi";

    #[test]
    fn an_answer_that_is_only_the_estado_line_gives_nothing() {
        let mut book = Book::default();
        let id = book.ask("k", "c", "faz isso", 10).unwrap();
        assert!(!book.answer_to(&id, ESTADO, None, 20));
        assert!(book.entries[0].answer.is_none());
        assert_eq!(book.answer("c", &format!("  {ESTADO}\n"), 20), None);
    }

    #[test]
    fn an_estado_line_at_the_start_or_end_is_left_out() {
        let mut book = Book::default();
        let a = book.ask("k", "c", "um", 10).unwrap();
        let b = book.ask("k", "c", "dois", 11).unwrap();
        assert!(book.answer_to(&a, &format!("{ESTADO}\nO resto."), None, 20));
        assert!(book.answer_to(&b, &format!("O começo.\n  {ESTADO}"), None, 21));
        assert_eq!(book.entries[0].answer.as_ref().unwrap().text, "O resto.");
        assert_eq!(book.entries[1].answer.as_ref().unwrap().text, "O começo.");
    }

    #[test]
    fn a_restored_entry_keeps_everything_and_is_not_added_twice() {
        let mut book = Book::default();
        let entry = Entry {
            id: "abc".into(),
            key: "k".into(),
            conversation: "c".into(),
            text: "cortado".into(),
            cut: true,
            at: 5,
            answer: None,
        };
        assert!(book.restore(entry.clone()));
        assert!(!book.restore(entry.clone()));
        assert_eq!(book.entries, vec![entry]);
    }

    #[test]
    fn a_store_line_round_trips_in_the_documented_shape() {
        let entry = Entry {
            id: "a1".into(),
            key: "k".into(),
            conversation: "c".into(),
            text: "oi".into(),
            cut: true,
            at: 7,
            answer: Some(Reply {
                text: "x".into(),
                at: 9,
                block: None,
            }),
        };
        let ask = Line::Ask(AskLine::of(&entry));
        let json = serde_json::to_string(&ask).unwrap();
        assert_eq!(
            json,
            r#"{"op":"ask","id":"a1","key":"k","conversation":"c","text":"oi","cut":true,"at":7}"#
        );
        assert_eq!(serde_json::from_str::<Line>(&json).unwrap(), ask);
        let answer = Line::Answer {
            id: "a1".into(),
            text: "x".into(),
            at: 9,
            block: None,
        };
        let json = serde_json::to_string(&answer).unwrap();
        assert_eq!(json, r#"{"op":"answer","id":"a1","text":"x","at":9}"#);
        assert_eq!(serde_json::from_str::<Line>(&json).unwrap(), answer);
        assert_eq!(AskLine::of(&entry).into_entry().answer, None);
    }

    #[test]
    fn a_recado_wrapped_as_a_paste_is_not_his() {
        let typed = "<pasted_content n=\"1\">Recado de central, guardado pelo Argos enquanto você dormia: olhe a loja inventada</pasted_content>";
        assert!(!is_his(typed));
        // Claude Code may leave the wrapper open, and the inner text may start after a newline.
        assert!(!is_his(
            "  <pasted_content>\nRecado de loja, guardado pelo Argos enquanto você dormia: x"
        ));
        // Past the first 200 characters, the mark does not make it the Argos's.
        let far = format!(
            "<pasted_content>Recado de {} guardado pelo Argos</pasted_content>",
            "x".repeat(250)
        );
        assert!(is_his(&far));
    }

    #[test]
    fn the_note_of_the_pause_typed_by_the_mail_queue_is_not_his() {
        let letter = crate::mail::Letter {
            id: 1,
            to: "k".into(),
            from: "Argos".into(),
            text: crate::pause::back_note(1_764_280_000, 1_764_289_000, -3 * 3600),
            at: 1_764_289_000,
            due: None,
            folder: None,
            fork: None,
            from_key: None,
        };
        let typed = crate::mail::typed(&letter);
        let inner = typed
            .strip_prefix("\x1b[200~")
            .and_then(|t| t.strip_suffix("\x1b[201~"))
            .expect("one bracketed paste");
        assert!(inner.starts_with("Recado de Argos, guardado pelo Argos até você voltar: "));
        // As Claude Code hands it to the hook, wrapped or not.
        assert!(!is_his(inner));
        assert!(!is_his(&format!(
            "<pasted_content n=\"1\">{inner}</pasted_content>"
        )));
        assert!(!is_his(&format!("<pasted_content>\n{inner}")));
    }

    #[test]
    fn an_agent_reminder_is_not_his() {
        assert!(!is_his(
            "Lembrete do agente (rotina inventada): confira a vitrine."
        ));
        assert!(!is_his("\n Lembrete do agente (x): y"));
        assert!(is_his("Lembrete do agente sem parêntese é dele"));
    }

    #[test]
    fn the_plumbing_between_sessions_is_not_his() {
        for t in [
            "<agent-message from=\"a0f\">\n[Subagent hand-back] The text below is invented.",
            "[Cross-session idle notice] \"loja-inventada\", which you asked about, is idle now.",
            "[Cross-session delivery notice] Your message to another session was held.",
            "Lembrete de loja-inventada, guardado pelo Argos para agora: regar a horta",
            "<pasted_content id=\"ab12\">\nLembrete de horta, guardado pelo Argos para agora: x",
            "Mesa · 2 exceções desde 08:39\n- horta · parada há 5 min\nDetalhes em duck_fronts.",
            "Mesa · 1 exceção desde 08:39\n- horta · x\nNotas: 1 resposta dele. Detalhes em duck_fronts.",
            "Vigia · 3 exceções desde 04:30\n- horta · x\nDetalhes em argos_round.",
            "/effort high",
            "Your claude.ai usage limit has reset. Continue the task you were working on.",
        ] {
            assert!(!is_his(t), "{t}");
        }
        for t in [
            "[Image #2] olha a horta inventada",
            "Lembrete de amanhã: comprar sementes",
            "Mesa · a minha mesa de trabalho\nDetalhes depois",
            "Cross-session é o nome que eu dei",
        ] {
            assert!(is_his(t), "{t}");
        }
    }

    #[test]
    fn a_stored_entry_that_is_not_his_stays_out_of_the_book() {
        let mut b = Book::default();
        let entry = Entry {
            id: "0123456789abcdef".into(),
            key: "k".into(),
            conversation: "c".into(),
            text: "<agent-message from=\"a1\">\n[Subagent hand-back] inventado".into(),
            cut: false,
            at: 100,
            answer: None,
        };
        assert!(!b.restore(entry));
        assert!(b.entries.is_empty());
    }

    #[test]
    fn a_paste_of_his_is_his() {
        assert!(is_his(
            "<pasted_content n=\"2\">um log qualquer</pasted_content>"
        ));
        assert!(is_his(
            "<pasted_content>Recado de mim mesmo</pasted_content>"
        ));
    }

    fn row(last: Option<i64>) -> [RowSeen; 1] {
        [RowSeen {
            key: "k".into(),
            name: "n".into(),
            last_input_at: last,
        }]
    }

    #[test]
    fn an_answer_after_his_last_message_is_unseen_without_last_input() {
        // After an argosd restart the row has no last input: his last message stands for it.
        let mut b = Book::default();
        b.ask("k", "c", "primeira", 1_000).unwrap();
        b.answer("c", "Resposta.", 1_300).unwrap();
        assert!(questions(&b, &row(None), 0, 2_000, 0)[0].unseen);
        // A last input older than his last message counts the message.
        assert!(questions(&b, &row(Some(500)), 0, 2_000, 0)[0].unseen);
    }

    #[test]
    fn an_answer_he_typed_after_is_seen_without_last_input() {
        let mut b = Book::default();
        b.ask("k", "c", "primeira", 1_000).unwrap();
        b.answer("c", "Resposta.", 1_300).unwrap();
        b.ask("k", "c", "segunda", 1_400).unwrap();
        let q = questions(&b, &row(None), 0, 2_000, 0);
        assert_eq!(q[1].text, "primeira");
        assert!(!q[1].unseen);
        // Another row's message says nothing about this one.
        let mut other = Book::default();
        other.ask("k", "c", "primeira", 1_000).unwrap();
        other.answer("c", "Resposta.", 1_300).unwrap();
        other.ask("outra", "d", "de lá", 1_400).unwrap();
        assert!(questions(&other, &row(None), 0, 2_000, 0)[0].unseen);
    }

    #[test]
    fn the_lead_block_is_the_first_labeled_quote() {
        let text = "Olhei a vitrine inventada.\n\n> **Atenção:** o `make deploy` ainda **não** rodou;\n> falta a chave.\n>\n> Depois disso, pronto.\n\n> **Para você:** rodar o roteiro.\n";
        assert_eq!(
            block_of(text),
            Some(Block {
                label: "Atenção".into(),
                text: "o make deploy ainda não rodou; falta a chave. Depois disso, pronto.".into(),
            })
        );
        // The label alone on its line: the text is the lines under it.
        assert_eq!(
            block_of("> **Decisão sua:**\n> Junto o PR inventado?"),
            Some(Block {
                label: "Decisão sua".into(),
                text: "Junto o PR inventado?".into(),
            })
        );
        // A quote with no label is no block; an indented one (code) neither.
        assert_eq!(block_of("> só uma citação\n\n    > **Achado:** x"), None);
        // Cut at 400 characters on a character.
        let long = format!("> **Achado:** {}", "ã".repeat(500));
        assert_eq!(block_of(&long).unwrap().text.chars().count(), 400);
        assert_eq!(block_of("Nada citado."), None);
    }

    #[test]
    fn estado_and_foco_are_never_the_block() {
        let text = "> **Foco:** a vitrine\n\nTexto.\n\n> **Estado:** feito · frente: x\n";
        assert_eq!(block_of(text), None);
        let after = "> **Foco:** a vitrine\n\n> **Achado:** a chave venceu.\n";
        assert_eq!(block_of(after).unwrap().label, "Achado");
    }

    #[test]
    fn a_quote_inside_a_code_fence_is_not_a_block() {
        let text = "Exemplo:\n\n```md\n> **Atenção:** dentro do bloco\n```\n\n> **Para você:** fora dele.\n";
        assert_eq!(
            block_of(text),
            Some(Block {
                label: "Para você".into(),
                text: "fora dele.".into(),
            })
        );
        assert_eq!(block_of("~~~\n> **Atenção:** x\n~~~"), None);
    }

    #[test]
    fn the_first_paragraph_is_one_line_without_marks() {
        // A heading or a thematic break is never the lead.
        assert_eq!(
            first_paragraph("\n\n## Feito\n\nO `PR` inventado\n**subiu** hoje.\n\nResto."),
            "O PR inventado subiu hoje."
        );
        assert_eq!(first_paragraph("---\n***\n _ _ _\nDepois."), "Depois.");
        assert_eq!(first_paragraph("Antes.\n# Título\nDepois."), "Antes.");
        assert_eq!(first_paragraph("#hashtag inventada"), "#hashtag inventada");
        assert_eq!(first_paragraph("-- dois traços"), "-- dois traços");
        assert_eq!(first_paragraph("## \n---"), "");
        assert_eq!(
            first_paragraph("O `PR` inventado\n**subiu** hoje.\n\nResto."),
            "O PR inventado subiu hoje."
        );
        assert_eq!(first_paragraph("  \n \n"), "");
    }

    #[test]
    fn a_list_marker_never_leads() {
        assert_eq!(
            first_paragraph("- O PR inventado subiu.\n- A suíte passou."),
            "O PR inventado subiu. A suíte passou."
        );
        assert_eq!(
            first_paragraph("* Um item inventado."),
            "Um item inventado."
        );
        assert_eq!(first_paragraph("+ Outro item."), "Outro item.");
        assert_eq!(first_paragraph("1. Primeiro passo."), "Primeiro passo.");
        assert_eq!(first_paragraph("  12) Décimo segundo."), "Décimo segundo.");
        assert_eq!(first_paragraph("-\tCom tab."), "Com tab.");
        // What only looks like a marker stays text.
        assert_eq!(first_paragraph("-- dois traços"), "-- dois traços");
        assert_eq!(
            first_paragraph("1.5 milhão inventado"),
            "1.5 milhão inventado"
        );
        assert_eq!(first_paragraph("-sem espaço"), "-sem espaço");
        assert_eq!(first_paragraph("- "), "");
        assert_eq!(first_paragraph("    - código"), "- código");
    }

    #[test]
    fn an_answer_line_round_trips_with_and_without_block() {
        let with = Line::Answer {
            id: "a1".into(),
            text: "x".into(),
            at: 9,
            block: Some(Block {
                label: "Atenção".into(),
                text: "y".into(),
            }),
        };
        let json = serde_json::to_string(&with).unwrap();
        assert_eq!(
            json,
            r#"{"op":"answer","id":"a1","text":"x","at":9,"block":{"label":"Atenção","text":"y"}}"#
        );
        assert_eq!(serde_json::from_str::<Line>(&json).unwrap(), with);
        let old = r#"{"op":"answer","id":"a1","text":"x","at":9}"#;
        let read = serde_json::from_str::<Line>(old).unwrap();
        assert!(matches!(read, Line::Answer { block: None, .. }));
        assert_eq!(serde_json::to_string(&read).unwrap(), old);
    }

    #[test]
    fn answer_to_keeps_the_block() {
        let mut b = Book::default();
        let id = b.ask("k", "c", "como está?", 10).unwrap();
        let block = Block {
            label: "Atenção".into(),
            text: "a chave venceu.".into(),
        };
        assert!(b.answer_to(&id, "Olhei.", Some(block.clone()), 20));
        assert_eq!(b.entries[0].answer.as_ref().unwrap().block, Some(block));
    }

    #[test]
    fn a_turn_answers_every_open_message_of_its_conversation_before_it() {
        let mut b = Book::default();
        let one = b.ask("k", "c", "primeira", 100).unwrap();
        let two = b.ask("k", "c", "segunda", 110).unwrap();
        let later = b.ask("k", "c", "depois", 300).unwrap();
        let other = b.ask("k2", "d", "de outra conversa", 100).unwrap();
        let given = b.answer_open("c", "Feito.\n> **Estado:** feito", None, 200);
        assert_eq!(given, vec![one.clone(), two.clone()]);
        for id in [&one, &two] {
            let e = b.entries.iter().find(|e| &e.id == id).unwrap();
            assert_eq!(e.answer.as_ref().unwrap().text, "Feito.");
        }
        for id in [&later, &other] {
            assert!(
                b.entries
                    .iter()
                    .find(|e| &e.id == id)
                    .unwrap()
                    .answer
                    .is_none()
            );
        }
        // An answered one keeps its answer; only Estado gives nothing.
        assert!(b.answer_open("c", "Outra.", None, 250).is_empty());
        assert!(
            b.answer_open("c", "> **Estado:** feito", None, 400)
                .is_empty()
        );
    }

    #[test]
    fn what_argosd_types_is_not_his() {
        use crate::company::{CLOSE_CHIEF, WAKE_POST, wake_chief};
        for text in [
            wake_chief("loja-inventada"),
            WAKE_POST.into(),
            CLOSE_CHIEF.into(),
        ] {
            assert!(!is_his(&text), "{text}");
            assert!(!is_his(&format!("  {text}\n")), "{text}");
        }
        // The chief's wake with another sector name is the same shape.
        assert!(!is_his(&wake_chief("outro setor inventado")));
        // His own words that only start like them stay his.
        assert!(is_his("Novo dia: o que fazemos com a vitrine inventada?"));
        assert!(is_his("A empresa vai desligar amanhã?"));
    }

    #[test]
    fn a_slash_command_is_not_his() {
        for text in [
            "/segue",
            "/segue com a vitrine",
            " /exit",
            "/effort high",
            "/plugin:cmd x",
            "/rename nome-novo",
        ] {
            assert!(!is_his(text), "{text}");
        }
        for text in [
            "/Users/inventado/arquivo.png olha isso",
            "/tmp/a b",
            "/ sozinha",
            "/segue/mais",
            "olha /segue",
        ] {
            assert!(is_his(text), "{text}");
        }
    }

    /// A row with what he last typed in it.
    fn volta_row(key: &str, last: Option<i64>) -> RowSeen {
        RowSeen {
            key: key.into(),
            name: format!("nome-{key}"),
            last_input_at: last,
        }
    }

    const NOW: i64 = 10 * 86_400;

    #[test]
    fn only_unseen_answers_and_unanswered_questions_are_shown() {
        let mut b = Book::default();
        // Rows a and b: answered after he last typed there (unseen), b's answer the newest.
        b.ask("a", "ca", "pergunta inventada a", NOW - 3_000)
            .unwrap();
        b.answer("ca", "Resposta a.", NOW - 2_000).unwrap();
        b.ask("b", "cb", "pergunta inventada b", NOW - 2_900)
            .unwrap();
        b.answer("cb", "Resposta b.", NOW - 1_000).unwrap();
        // Rows c and d: no answer yet, c's asked first.
        b.ask("c", "cc", "pergunta inventada c", NOW - 1_500)
            .unwrap();
        b.ask("d", "cd", "pergunta inventada d", NOW - 600).unwrap();
        // Row e: answered, then he typed there again (seen).
        b.ask("e", "ce", "pergunta inventada e", NOW - 5_000)
            .unwrap();
        b.answer("ce", "Resposta e.", NOW - 4_000).unwrap();
        // Older than a day: never enters.
        b.ask("a", "ca", "pergunta velha", NOW - 90_000).unwrap();
        let rows = ["a", "b", "c", "d"]
            .map(|k| volta_row(k, None))
            .into_iter()
            .chain([volta_row("e", Some(NOW - 3_000))])
            .collect::<Vec<_>>();
        let v = volta(&b, &rows, NOW, 0);
        assert_eq!(v.title_count, 4);
        let questions: Vec<&str> = v.items.iter().map(|i| i.question.as_str()).collect();
        assert_eq!(
            questions,
            [
                "pergunta inventada b",
                "pergunta inventada a",
                "pergunta inventada c",
                "pergunta inventada d"
            ]
        );
        assert_eq!(v.items[0].key, "b");
        assert!(v.items[0].waiting.is_none());
        assert!(v.items[2].lead.is_none() && v.items[2].waiting.is_some());
        assert_eq!(v.seen.len(), 1);
        assert_eq!(v.seen[0].question, "pergunta inventada e");
    }

    #[test]
    fn the_same_words_asked_twice_with_different_answers_both_show() {
        let mut b = Book::default();
        b.ask("a", "ca", "sim", NOW - 5_000).unwrap();
        b.answer("ca", "Resposta um.", NOW - 4_900).unwrap();
        b.ask("a", "ca", "sim", NOW - 3_000).unwrap();
        b.answer("ca", "Resposta dois.", NOW - 2_900).unwrap();
        let v = volta(&b, &[volta_row("a", None)], NOW, 0);
        let leads: Vec<&str> = v
            .items
            .iter()
            .chain(&v.seen)
            .filter_map(|i| i.lead.as_deref())
            .collect();
        assert_eq!(leads, ["Resposta dois.", "Resposta um."], "{v:?}");
    }

    #[test]
    fn seen_answers_are_folded_not_listed() {
        let mut b = Book::default();
        b.ask("a", "ca", "primeira inventada", NOW - 5_000).unwrap();
        b.answer("ca", "Resposta um.", NOW - 4_500).unwrap();
        b.ask("b", "cb", "segunda inventada", NOW - 4_000).unwrap();
        b.answer("cb", "Resposta dois.", NOW - 3_500).unwrap();
        let rows = [
            volta_row("a", Some(NOW - 100)),
            volta_row("b", Some(NOW - 100)),
        ];
        let v = volta(&b, &rows, NOW, 0);
        assert_eq!(v.title_count, 0);
        assert!(v.items.is_empty());
        // Newest answer first, each with its lead and the hour he asked.
        let seen: Vec<_> = v
            .seen
            .iter()
            .map(|i| (i.question.as_str(), i.lead.as_deref(), i.hour.as_str()))
            .collect();
        assert_eq!(
            seen,
            [
                ("segunda inventada", Some("Resposta dois."), "22:53"),
                ("primeira inventada", Some("Resposta um."), "22:36"),
            ]
        );
    }

    #[test]
    fn a_question_without_answer_says_how_long() {
        let mut b = Book::default();
        b.ask("a", "ca", "faz pouco", NOW - 40 * 60).unwrap();
        b.ask("b", "cb", "faz tempo", NOW - 150 * 60).unwrap();
        let rows = [volta_row("a", None), volta_row("b", None)];
        let v = volta(&b, &rows, NOW, 0);
        let waiting: Vec<_> = v.items.iter().map(|i| i.waiting.as_deref()).collect();
        assert_eq!(
            waiting,
            [Some("Sem resposta há 2 h"), Some("Sem resposta há 40 min")]
        );
        assert!(
            v.items
                .iter()
                .all(|i| i.lead.is_none() && i.label.is_none())
        );
        assert_eq!(v.title_count, 2);
    }

    #[test]
    fn the_lead_is_the_block_else_the_first_paragraph() {
        let mut b = Book::default();
        b.ask("a", "ca", "com bloco", NOW - 900).unwrap();
        let turn =
            "Li o caso inventado.\n\n> **Decisão sua:** Sigo com a opção um?\n> Ela custa pouco.";
        b.answer_open("ca", turn, block_of(turn), NOW - 800);
        b.ask("b", "cb", "sem bloco", NOW - 700).unwrap();
        b.answer(
            "cb",
            "## Feito\n\n- O PR inventado\nsubiu.\n\nResto.",
            NOW - 600,
        )
        .unwrap();
        b.ask("c", "cc", "longa", NOW - 500).unwrap();
        b.answer("cc", &"ã".repeat(1_000), NOW - 400).unwrap();
        let rows = [
            volta_row("a", None),
            volta_row("b", None),
            volta_row("c", None),
        ];
        let v = volta(&b, &rows, NOW, 0);
        let by = |q: &str| v.items.iter().find(|i| i.question == q).unwrap().clone();
        let block = by("com bloco");
        assert_eq!(block.label.as_deref(), Some("Decisão sua"));
        assert_eq!(
            block.lead.as_deref(),
            Some("Sigo com a opção um? Ela custa pouco.")
        );
        let plain = by("sem bloco");
        assert_eq!(plain.label, None);
        assert_eq!(plain.lead.as_deref(), Some("O PR inventado subiu."));
        assert_eq!(by("longa").lead.unwrap().chars().count(), LEAD_KEPT);
    }

    #[test]
    fn estado_and_foco_never_lead() {
        let mut b = Book::default();
        b.ask("a", "ca", "pergunta inventada", NOW - 900).unwrap();
        let turn = "> **Foco:** a frente inventada\n> segue aqui\n\n> O achado inventado.\n\n> **Estado:** feito · frente: x";
        b.answer_open("ca", turn, block_of(turn), NOW - 800);
        b.ask("b", "cb", "só estado e foco", NOW - 700).unwrap();
        b.answer("cb", "> **Foco:** nada\n> **Estado:** livre", NOW - 600)
            .unwrap();
        let rows = [volta_row("a", None), volta_row("b", None)];
        let v = volta(&b, &rows, NOW, 0);
        let item = v.items.iter().find(|i| i.key == "a").unwrap();
        assert_eq!(item.label, None);
        assert_eq!(item.lead.as_deref(), Some("O achado inventado."));
        let empty = v.items.iter().find(|i| i.key == "b").unwrap();
        assert_eq!(empty.lead, None);
        assert!(empty.waiting.is_none());
    }

    #[test]
    fn another_profiles_rows_never_enter() {
        let mut b = Book::default();
        b.ask("meu", "c1", "minha pergunta", NOW - 900).unwrap();
        b.ask("outro", "c2", "pergunta de outro perfil", NOW - 800)
            .unwrap();
        b.answer("c2", "Resposta de outro perfil.", NOW - 700)
            .unwrap();
        let v = volta(&b, &[volta_row("meu", None)], NOW, 0);
        assert_eq!(v.title_count, 1);
        assert_eq!(v.items.len(), 1);
        assert_eq!(v.items[0].key, "meu");
        assert!(v.seen.is_empty());
    }

    #[test]
    fn the_volta_goes_on_the_wire_whole() {
        let mut b = Book::default();
        b.ask("a", "ca", "pergunta inventada", NOW - 900).unwrap();
        let v = volta(&b, &[volta_row("a", None)], NOW, 0);
        let json = serde_json::to_string(&v).unwrap();
        assert_eq!(serde_json::from_str::<Volta>(&json).unwrap(), v);
        assert!(json.contains(r#""title_count":1"#), "{json}");
        assert!(json.contains(r#""label":null"#), "{json}");
    }
}
