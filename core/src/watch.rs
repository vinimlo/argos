//! The watcher's rules: fixed rules and no model. Plain facts about a profile's sessions and his
//! requests come in, and what fell out comes back (the duck-os's `central/watch.py`, read from the
//! Argos's own data). Pure: the argosd reads the facts, keeps the book and hands the notice to the
//! profile's central.
//!
//! An exception's id is a hash of the profile, the rule and the subject. Its `facts` are what make
//! it the same exception: it is told once, and again only when they change. `since` is where its
//! age counts from and `label` what the notice calls its session; neither is part of that identity.
//!
//! `notice_text` writes what the central reads from closed fields only: a session's name (`^[a-z0-9-]{1,40}$`),
//! the rule, an age, a request's id and a state word. No free text of a line or a request (a front,
//! a proof's words, a wait's name, a title) goes there: the notice is typed into the central.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::company::Line;
use crate::janus::Activity;

/// A moving line whose session stopped this long ago is `parada`; with a command left running, the
/// longer one.
pub const STOPPED: i64 = 15 * 60;
pub const STOPPED_BACKGROUND: i64 = 2 * 3600;
/// At work in the same turn this long: `presa`.
pub const STUCK: i64 = 2 * 3600;
/// Resumed this long ago with no turn since: `retomada`, for a day at most.
pub const RESUMED: i64 = 5 * 60;
pub const RESUMED_FOR: i64 = 86_400;
/// A request of a session closed this long: `sem-dono`.
pub const NO_OWNER_ASK: i64 = 30 * 60;
/// A wait on a session that is not alive this long: `sem-dono`.
pub const NO_OWNER_WAIT: i64 = 10 * 60;
/// A step ready for his line reaches him within these: `na-central`.
pub const IN_CENTRAL_HAND: i64 = 5 * 60;
/// A line's due this close: `prazo`.
pub const DUE_SOON: i64 = 2 * 3600;
/// Turns without the line, in a session that wrote one: `sem-linha`.
pub const NO_LINE_TURNS: u32 = 3;
/// The window between two notices, which only `na-central` goes through.
pub const NOTICE_EVERY: i64 = 10 * 60;
/// A notice's lines at most, the last one "+N na mesa".
pub const NOTICE_LINES: usize = 12;
/// A due more than this far past is next year's.
const DUE_ROLLS_AFTER: i64 = 180 * 86_400;

/// One row of the profile, as the rules read it.
#[derive(Debug, Clone, Default)]
pub struct Session {
    pub key: String,
    /// The name of its row: what the notice calls it.
    pub name: String,
    /// The profile's central: no session rule reads it.
    pub central: bool,
    /// Open in the rail, or asleep (its line stays, and a message wakes it).
    pub alive: bool,
    pub activity: Option<Activity>,
    /// When its activity began, from its Janus record.
    pub since: Option<i64>,
    pub last_turn_at: Option<i64>,
    /// When its process came back from a resume, in this life of the argosd.
    pub resumed_at: Option<i64>,
    /// The newest sign of life: now for an open row, when it closed for a closed one.
    pub last_alive_at: Option<i64>,
    pub line: Option<Line>,
    /// What `espera:` said in the line before the last one.
    pub previous_wait: Option<String>,
    /// The turn that wrote the last line came from a key of his, not a message or a program.
    pub typed_by_him: bool,
    /// Turns since its last line.
    pub turns_without_line: u32,
    /// The conversation it runs in Claude Code's background, when its window is attached to one
    /// it sent there (a fork): the window keeps the row's name and an inbox no turn reads.
    pub background: Option<String>,
}

/// One open request of his, as the rules read it.
#[derive(Debug, Clone, Default)]
pub struct Ask {
    pub id: String,
    /// The row that asked it.
    pub key: String,
    pub asked_at: i64,
    /// An agent checked it with a note, and it waits for his hand.
    pub noted: bool,
    /// How many times it was asked again.
    pub repeats: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub sessions: Vec<Session>,
    pub asks: Vec<Ask>,
    pub now: i64,
    /// His clock: UTC plus these seconds.
    pub offset: i64,
}

/// One exception that holds now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub rule: &'static str,
    pub subject: String,
    pub label: String,
    pub facts: BTreeMap<String, String>,
    pub since: Option<i64>,
}

/// One exception as the book keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub rule: String,
    pub subject: String,
    pub label: String,
    pub facts: BTreeMap<String, String>,
    pub since: Option<i64>,
    /// When it was first found with these facts.
    pub first_at: i64,
    /// Told to the central.
    pub told: bool,
    /// When it stopped holding, after it was told: kept as gone for `KEEP`, so the same facts back
    /// (a pause and a Retomar) are not told twice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gone_at: Option<i64>,
}

/// How long an exception told and no longer holding is kept, as the duck-os keeps it.
pub const KEEP: i64 = 14 * 86_400;

/// What the watcher of a profile keeps between two rounds: each exception by its id, and when it
/// last told the central.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Book {
    pub items: BTreeMap<String, Kept>,
    pub last_notice: Option<i64>,
    /// What was told (or, in the shadow, would have been), for two days: the count by rule.
    #[serde(default)]
    pub log: Vec<Logged>,
}

/// What the argosd keeps of its watcher between two rounds and two lives (`~/.argos/watch.json`):
/// each profile's book and each row's last line, never a line's text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    #[serde(default)]
    pub books: BTreeMap<String, Book>,
    #[serde(default)]
    pub lines: BTreeMap<String, LineSeen>,
}

/// One exception told, by its rule and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Logged {
    pub at: i64,
    pub rule: String,
}

/// How long the book's log keeps what was told.
pub const LOG_KEEP: i64 = 2 * 86_400;

/// What the watcher remembers of a row's last line between two rounds: when it came and what it
/// waited on, and the same of the line before it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineSeen {
    pub at: i64,
    pub wait: Option<String>,
    pub previous_at: Option<i64>,
    pub previous_wait: Option<String>,
}

/// The row's memory after this round's `line`: the same line keeps it; a new one moves the line
/// it had to the one before.
pub fn seen_next(before: Option<&LineSeen>, line: &Line) -> LineSeen {
    match before {
        Some(b) if b.at == line.at => b.clone(),
        _ => LineSeen {
            at: line.at,
            wait: line.wait.as_deref().map(|w| wait_class(w).to_string()),
            previous_at: before.map(|b| b.at),
            previous_wait: before.and_then(|b| b.wait.clone()),
        },
    }
}

/// What a wait is, without its words: `ele`, `central`, `fora` (something outside) or `sessao`.
pub fn wait_class(wait: &str) -> &'static str {
    let w = wait.trim().to_lowercase();
    if w == "ele" {
        "ele"
    } else if w == "central" {
        "central"
    } else if w.starts_with("fora:") {
        "fora"
    } else {
        "sessao"
    }
}

/// What the Argos's watcher does for a profile: nothing; finds and keeps its exceptions without
/// telling anyone, for a count to set beside the duck-os's Mesa; or tells the profile's central.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Watcher {
    #[default]
    Off,
    Shadow,
    Argos,
}

/// The watcher file's modes (`~/.argos/vigia.json`, `{"<profile>": "off" | "sombra" | "argos"}`),
/// or why it does not read. A profile it does not name is off.
pub fn watchers(json: &str) -> Result<BTreeMap<String, Watcher>, String> {
    let words: BTreeMap<String, String> = serde_json::from_str(json)
        .map_err(|e| format!("O arquivo do vigia não é JSON válido ({e})."))?;
    words
        .into_iter()
        .map(|(profile, word)| {
            let mode = match word.as_str() {
                "off" => Watcher::Off,
                "sombra" => Watcher::Shadow,
                "argos" => Watcher::Argos,
                _ => {
                    return Err(format!(
                        "O vigia de um perfil é off, sombra ou argos: {word}"
                    ));
                }
            };
            Ok((profile, mode))
        })
        .collect()
}

/// Whether his key wrote the turn of the last line: his last key came after the line before it and
/// no later than it.
pub fn typed_by_him(seen: &LineSeen, last_input_at: Option<i64>) -> bool {
    match (seen.previous_at, last_input_at) {
        (Some(before), Some(key)) => before < key && key <= seen.at,
        _ => false,
    }
}

/// How many exceptions of each rule were told (or would have been) from `from` on.
pub fn report(book: &Book, from: i64) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for l in book.log.iter().filter(|l| l.at >= from) {
        *out.entry(l.rule.clone()).or_insert(0) += 1;
    }
    out
}

const DAY: i64 = 86_400;
/// A line that says the work is over.
const CALM: [&str; 2] = ["feito", "livre"];
/// The notice's order: `na-central` first, the step he waits for.
const ALERTS: [&str; 12] = [
    "na-central",
    "no-fundo",
    "parada",
    "presa",
    "retomada",
    "sem-dono",
    "prazo",
    "repetida",
    "feito-sem-prova",
    "sem-segue",
    "sem-linha",
    "destravada",
];

/// A note goes with the next alert and wakes nobody.
fn is_note(rule: &str) -> bool {
    rule == "respondeu"
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// `espera:` names a session: not him, not the central, not something outside.
fn waits_on_session(wait: &str) -> bool {
    let w = wait.trim().to_lowercase();
    !w.is_empty() && w != "ele" && w != "central" && !w.starts_with("fora:")
}

fn found(rule: &'static str, s: &Session, facts: Vec<(&str, String)>, since: Option<i64>) -> Found {
    Found {
        rule,
        subject: format!("session:{}", s.key),
        label: s.name.clone(),
        facts: facts.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
        since,
    }
}

fn session_rules(s: &Session, all: &[Session], now: i64, offset: i64, out: &mut Vec<Found>) {
    let Some(line) = s.line.as_ref() else {
        return;
    };
    let word = line.word.as_str();
    let wait = line.wait.as_deref().map(str::trim);
    let at = ("line", line.at.to_string());

    // A resume with no turn since is `retomada`'s, never `parada`'s.
    let resumed = s
        .resumed_at
        .is_some_and(|back| s.last_turn_at.is_none_or(|t| t < back));
    if word == "andando" && !resumed {
        let stopped = match s.activity {
            Some(Activity::Idle | Activity::Waiting) => Some(STOPPED),
            Some(Activity::Background) => Some(STOPPED_BACKGROUND),
            _ => None,
        };
        if let (Some(after), Some(turn)) = (stopped, s.last_turn_at)
            && now - turn >= after
        {
            let background = if after == STOPPED_BACKGROUND {
                "sim"
            } else {
                "não"
            };
            out.push(found(
                "parada",
                s,
                vec![
                    at.clone(),
                    ("turn", turn.to_string()),
                    ("background", background.into()),
                ],
                Some(turn),
            ));
        }
    }

    if s.activity == Some(Activity::Working)
        && let Some(since) = s.since
        && now - since >= STUCK
    {
        out.push(found(
            "presa",
            s,
            vec![("since", since.to_string())],
            Some(since),
        ));
    }

    if let Some(back) = s.resumed_at
        && s.last_turn_at.is_none_or(|t| t < back)
        && (RESUMED..=RESUMED_FOR).contains(&(now - back))
        && !CALM.contains(&word)
        && !wait.is_some_and(|w| same_name(w, "ele"))
    {
        out.push(found(
            "retomada",
            s,
            vec![("resumed", back.to_string())],
            Some(back),
        ));
    }

    if word == "esperando" && wait.is_some_and(|w| same_name(w, "central")) {
        if now - line.at >= IN_CENTRAL_HAND {
            out.push(found("na-central", s, vec![at.clone()], Some(line.at)));
        }
    } else if word == "esperando"
        && let Some(w) = wait.filter(|w| waits_on_session(w))
    {
        let others: Vec<&Session> = all
            .iter()
            .filter(|o| o.key != s.key && same_name(&o.name, w))
            .collect();
        let live: Vec<&Session> = others.iter().copied().filter(|o| o.alive).collect();
        let newest = others.iter().copied().max_by_key(|o| o.last_alive_at);
        let calm = |o: &&Session| {
            o.line
                .as_ref()
                .is_some_and(|l| CALM.contains(&l.word.as_str()))
        };
        let unblocked = live
            .iter()
            .copied()
            .find(calm)
            .or_else(|| newest.filter(|n| live.is_empty() && calm(n)));
        if let Some(o) = unblocked {
            let other_line = o.line.as_ref().expect("calm has a line");
            out.push(found(
                "destravada",
                s,
                vec![
                    at.clone(),
                    ("other", o.name.clone()),
                    ("word", other_line.word.clone()),
                ],
                Some(other_line.at),
            ));
        } else if live.is_empty() {
            let since = line
                .at
                .max(newest.and_then(|n| n.last_alive_at).unwrap_or(i64::MIN));
            if now - since >= NO_OWNER_WAIT {
                let mut facts = vec![
                    at.clone(),
                    ("waits", crate::pending::fnv(&w.trim().to_lowercase())),
                    ("known", if newest.is_some() { "sim" } else { "não" }.into()),
                ];
                if newest.is_none() && same_name(&s.name, w) {
                    facts.push(("has", "ela mesma".into()));
                }
                out.push(found("sem-dono", s, facts, Some(since)));
            }
        }
    }

    if matches!(word, "andando" | "esperando")
        && let Some(due) = line.due.as_deref().and_then(|d| due_at(d, line.at, offset))
        && (0..=DUE_SOON).contains(&(due - now))
    {
        out.push(found(
            "prazo",
            s,
            vec![at.clone(), ("due", due.to_string())],
            Some(due),
        ));
    }

    if word == "feito"
        && let Some(kind) = line.proof.as_deref().and_then(proof_kind)
        && (kind == "inferi" || kind == "nada")
    {
        out.push(found(
            "feito-sem-prova",
            s,
            vec![at.clone(), ("proof", kind)],
            Some(line.at),
        ));
    }

    if word == "esperando"
        && wait.is_some_and(|w| same_name(w, "ele") || same_name(w, "central"))
        && line.goes_on.is_none()
    {
        out.push(found("sem-segue", s, vec![at.clone()], Some(line.at)));
    }

    if s.turns_without_line >= NO_LINE_TURNS {
        out.push(found("sem-linha", s, vec![at.clone()], s.last_turn_at));
    }

    if s.previous_wait
        .as_deref()
        .is_some_and(|w| same_name(w, "ele"))
        && !wait.is_some_and(|w| same_name(w, "ele"))
        && s.typed_by_him
    {
        let mut f = found(
            "respondeu",
            s,
            vec![at, ("word", word.to_string())],
            Some(line.at),
        );
        f.subject = format!("session:{}:{}", s.key, line.at);
        out.push(f);
    }
}

/// The kind of a proof: its first word, without a `,.;:` right after it, in lower case.
fn proof_kind(proof: &str) -> Option<String> {
    let word = proof.split_whitespace().next()?;
    Some(word.trim_end_matches([',', '.', ';', ':']).to_lowercase())
}

fn ask_rules(f: &Facts, out: &mut Vec<Found>) {
    for a in &f.asks {
        let owner = f.sessions.iter().find(|s| s.key == a.key);
        let label = owner.map_or_else(
            || "uma sessão que saiu do trilho".to_string(),
            |s| s.name.clone(),
        );
        let mk = |rule, facts: Vec<(&str, String)>, since| Found {
            rule,
            subject: format!("ask:{}", a.id),
            label: label.clone(),
            facts: facts.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
            since,
        };
        if a.repeats > 0 {
            out.push(mk(
                "repetida",
                vec![("repeats", a.repeats.to_string())],
                Some(a.asked_at),
            ));
        }
        if a.noted {
            out.push(mk("respondeu", vec![], Some(a.asked_at)));
            continue;
        }
        if owner.is_some_and(|o| o.alive) {
            continue;
        }
        let last = owner.and_then(|o| o.last_alive_at).unwrap_or(a.asked_at);
        if f.now - last >= NO_OWNER_ASK {
            out.push(mk(
                "sem-dono",
                vec![("session", a.key.clone()), ("closed", last.to_string())],
                Some(last),
            ));
        }
    }
}

/// Every exception that holds now. The central and a closed session are read by no session rule;
/// `no-fundo` reads the central alone.
pub fn evaluate(f: &Facts) -> Vec<Found> {
    let mut out = Vec::new();
    for s in f.sessions.iter().filter(|s| s.alive && !s.central) {
        session_rules(s, &f.sessions, f.now, f.offset, &mut out);
    }
    // The central's own: its conversation went into Claude Code's background, where a
    // SendMessage to its name does not reach it. Another line he may have sent there on purpose.
    for s in f.sessions.iter().filter(|s| s.alive && s.central) {
        if let Some(fork) = &s.background {
            out.push(found("no-fundo", s, vec![("conversa", fork.clone())], None));
        }
    }
    ask_rules(f, &mut out);
    out
}

/// Days from 1970-01-01 to a date of the proleptic Gregorian calendar.
pub(crate) fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date of a day counted from 1970-01-01.
pub(crate) fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if m <= 2 {
            yoe + era * 400 + 1
        } else {
            yoe + era * 400
        },
        m,
        d,
    )
}

/// A line's `prazo:`, `dd/mm` or `dd/mm hh:mm` on his clock (UTC plus `offset`), in Unix seconds:
/// a day alone is due at its end. The year is the one the line was written in, or the next when
/// that date is more than 180 days before it; 29/02 waits for the next year that has it. None for
/// anything else.
pub fn due_at(text: &str, written_at: i64, offset: i64) -> Option<i64> {
    let mut parts = text.split_whitespace();
    let date = parts.next()?;
    let time = parts.next();
    if parts.next().is_some() {
        return None;
    }
    let two = |s: &str, max: i64| -> Option<i64> {
        (1..=2).contains(&s.len()).then_some(())?;
        s.bytes().all(|b| b.is_ascii_digit()).then_some(())?;
        s.parse::<i64>().ok().filter(|n| *n <= max)
    };
    let (d, m) = date.split_once('/')?;
    let (d, m) = (two(d, 31)?, two(m, 12)?);
    let (h, mi) = match time {
        None => (23, 59),
        Some(t) => {
            let (h, mi) = t.split_once(':')?;
            (mi.len() == 2).then_some(())?;
            (two(h, 23)?, two(mi, 59)?)
        }
    };
    let (year, _, _) = civil_from_days((written_at + offset).div_euclid(DAY));
    (year..year + 5).find_map(|y| {
        let days = days_from_civil(y, m, d);
        (d >= 1 && m >= 1 && civil_from_days(days) == (y, m, d)).then_some(())?;
        let due = days * DAY + h * 3600 + mi * 60 - offset;
        (due >= written_at - DUE_ROLLS_AFTER).then_some(due)
    })
}

/// An exception's id: the profile, the rule and the subject, hashed.
pub fn id(profile: &str, rule: &str, subject: &str) -> String {
    crate::pending::fnv(&format!("{profile}\0{rule}\0{subject}"))
}

/// One round of the watcher: the book with what holds now, and what to tell the central now. An
/// exception with the same facts keeps its first hour and whether it was told; one whose facts
/// changed is new; what no longer holds leaves. The untold alerts are told when the window of the
/// last notice passed, or at once when one of them is `na-central`; the untold notes go with them.
pub fn step(book: &Book, profile: &str, found: Vec<Found>, now: i64) -> (Book, Vec<Kept>) {
    let mut next = Book {
        items: BTreeMap::new(),
        last_notice: book.last_notice,
        log: book
            .log
            .iter()
            .filter(|l| now - l.at < LOG_KEEP)
            .cloned()
            .collect(),
    };
    for f in found {
        let key = id(profile, f.rule, &f.subject);
        let before = book.items.get(&key).filter(|k| k.facts == f.facts);
        next.items.insert(
            key,
            Kept {
                rule: f.rule.to_string(),
                subject: f.subject,
                label: f.label,
                facts: f.facts,
                since: f.since,
                first_at: before.map_or(now, |k| k.first_at),
                told: before.is_some_and(|k| k.told),
                gone_at: None,
            },
        );
    }
    // What no longer holds: told, it stays as gone for KEEP; a note not yet told waits for the
    // alert that carries it; anything else leaves.
    for (key, k) in &book.items {
        if next.items.contains_key(key) {
            continue;
        }
        let keep = if k.told {
            let gone = k.gone_at.unwrap_or(now);
            (now - gone < KEEP).then(|| Kept {
                gone_at: Some(gone),
                ..k.clone()
            })
        } else {
            is_note(&k.rule).then(|| k.clone())
        };
        if let Some(k) = keep {
            next.items.insert(key.clone(), k);
        }
    }
    let alerts: Vec<&Kept> = next
        .items
        .values()
        .filter(|k| !k.told && !is_note(&k.rule))
        .collect();
    // A last notice in the future is a clock that went back: it holds nothing.
    let open = book
        .last_notice
        .is_none_or(|t| t > now || now - t >= NOTICE_EVERY);
    let through = alerts.iter().any(|k| k.rule == "na-central");
    if alerts.is_empty() || !(open || through) {
        return (next, Vec::new());
    }
    let mut told = Vec::new();
    for k in next.items.values_mut().filter(|k| !k.told) {
        k.told = true;
        told.push(k.clone());
        next.log.push(Logged {
            at: now,
            rule: k.rule.clone(),
        });
    }
    next.last_notice = Some(now);
    (next, told)
}

/// "7 min", "3 h", "1 dia", "2 dias".
fn age(secs: i64) -> String {
    match secs.max(0) / 60 {
        m if m < 60 => format!("{m} min"),
        m if m < 24 * 60 => format!("{} h", m / 60),
        m if m < 2 * 24 * 60 => "1 dia".into(),
        m => format!("{} dias", m / (24 * 60)),
    }
}

fn id8(subject: &str) -> &str {
    let id = subject.split_once(':').map_or(subject, |(_, rest)| rest);
    id.get(..8).unwrap_or(id)
}

/// What an exception says after its session's name, from closed fields only.
fn detail(k: &Kept, now: i64) -> String {
    let since = k.since.map_or(0, |s| now - s);
    let fact = |name: &str| k.facts.get(name).map(String::as_str);
    match k.rule.as_str() {
        "na-central" => format!("na mão da central há {}", age(since)),
        "no-fundo" => {
            "a conversa está no fundo do Claude Code, e um SendMessage a ela fica retido".into()
        }
        "parada" => format!(
            "parada há {} · dizia andando{}",
            age(since),
            if fact("background") == Some("sim") {
                ", com segundo plano"
            } else {
                ""
            }
        ),
        "presa" => format!("presa · trabalhando há {} no mesmo turno", age(since)),
        "retomada" => format!("retomada há {} · nenhum turno desde então", age(since)),
        "sem-dono" if k.subject.starts_with("ask:") => format!(
            "sem dono · pedido {}, sessão fechada há {}",
            id8(&k.subject),
            age(since)
        ),
        "sem-dono" if fact("has") == Some("ela mesma") => format!(
            "sem dono · espera há {} o próprio nome; o que não é sessão se escreve fora:",
            age(since)
        ),
        "sem-dono" if fact("known") == Some("não") => format!(
            "sem dono · espera há {} um nome que nenhuma sessão tem; o que não é sessão se escreve fora:",
            age(since)
        ),
        "sem-dono" => format!(
            "sem dono · espera uma sessão que não está viva há {}",
            age(since)
        ),
        "prazo" => format!("prazo em {}", age(k.since.map_or(0, |s| s - now))),
        "repetida" => format!("repetida · pedido {} pedido de novo", id8(&k.subject)),
        "feito-sem-prova" => match fact("proof") {
            Some(p @ ("inferi" | "nada")) => format!("feito sem prova · prova {p}"),
            _ => "feito sem prova".into(),
        },
        "sem-segue" => format!(
            "sem segue · espera por ele há {} sem dizer o que faz enquanto isso",
            age(since)
        ),
        "sem-linha" => format!("sem linha · {NO_LINE_TURNS} turnos ou mais sem a linha de estado"),
        "destravada" => match (fact("other"), fact("word")) {
            (Some(o), Some(w)) => format!("destravada · esperava {o}, que passou a {w}"),
            _ => "destravada".into(),
        },
        "respondeu" => "respondeu".into(),
        other => other.to_string(),
    }
}

/// `Vigia · N exceções desde HH:MM`, one line per alert in the rules' order (the requests with no
/// owner in one line when there are several), at most `NOTICE_LINES` with the rest as "+N na
/// mesa", and the notes as a count.
pub fn notice_text(items: &[Kept], now: i64, offset: i64) -> String {
    let order = |r: &str| ALERTS.iter().position(|a| *a == r).unwrap_or(ALERTS.len());
    let mut alerts: Vec<&Kept> = items.iter().filter(|k| !is_note(&k.rule)).collect();
    alerts.sort_by_key(|k| (order(&k.rule), k.since.unwrap_or(now)));
    let notes = items.len() - alerts.len();
    let orphan = |k: &Kept| k.rule == "sem-dono" && k.subject.starts_with("ask:");
    let orphans: Vec<&Kept> = alerts.iter().copied().filter(|k| orphan(k)).collect();
    let mut lines = Vec::new();
    let mut joined = false;
    for k in &alerts {
        if orphan(k) && orphans.len() > 1 {
            if !joined {
                joined = true;
                let oldest = orphans.iter().filter_map(|o| o.since).min().unwrap_or(now);
                let mut closed: Vec<&str> = orphans
                    .iter()
                    .filter_map(|o| o.facts.get("session").map(String::as_str))
                    .collect();
                closed.sort_unstable();
                closed.dedup();
                let n = closed.len();
                lines.push(format!(
                    "- {} pedidos sem dono · de {n} {}, o mais velho há {}",
                    orphans.len(),
                    if n == 1 {
                        "sessão fechada"
                    } else {
                        "sessões fechadas"
                    },
                    age(now - oldest)
                ));
            }
            continue;
        }
        lines.push(format!("- {} · {}", k.label, detail(k, now)));
    }
    let total = lines.len();
    if total > NOTICE_LINES {
        lines.truncate(NOTICE_LINES - 1);
        lines.push(format!("- +{} na mesa", total - (NOTICE_LINES - 1)));
    }
    let first = alerts.iter().map(|k| k.first_at).min().unwrap_or(now);
    let clock = (first + offset).rem_euclid(DAY);
    let head = format!(
        "Vigia · {total} {} desde {:02}:{:02}",
        if total == 1 {
            "exceção"
        } else {
            "exceções"
        },
        clock / 3600,
        clock % 3600 / 60
    );
    let mut tail = "Detalhes em argos_round.".to_string();
    if notes > 0 {
        tail = format!(
            "Notas: {notes} {}. {tail}",
            if notes == 1 { "resposta" } else { "respostas" }
        );
    }
    let mut out = vec![head];
    out.extend(lines);
    out.push(tail);
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;
    const MIN: i64 = 60;
    const H: i64 = 3600;
    /// Salvador: UTC-3.
    const OFFSET: i64 = -3 * H;

    fn line(word: &str, wait: Option<&str>, ago: i64) -> Line {
        Line {
            word: word.into(),
            front: Some("uma frente inventada".into()),
            next: Some("um passo inventado".into()),
            wait: wait.map(Into::into),
            at: NOW - ago,
            goes_on: Some("o passo seguinte".into()),
            ..Line::default()
        }
    }

    fn session(key: &str, l: Option<Line>) -> Session {
        Session {
            key: key.into(),
            name: format!("sessao-{key}"),
            alive: true,
            activity: Some(Activity::Idle),
            last_turn_at: l.as_ref().map(|l| l.at),
            last_alive_at: Some(NOW),
            line: l,
            ..Session::default()
        }
    }

    fn facts(sessions: Vec<Session>, asks: Vec<Ask>) -> Facts {
        Facts {
            sessions,
            asks,
            now: NOW,
            offset: OFFSET,
        }
    }

    fn rules(f: &Facts) -> Vec<(&'static str, String)> {
        let mut out: Vec<_> = evaluate(f)
            .into_iter()
            .map(|x| (x.rule, x.subject))
            .collect();
        out.sort();
        out
    }

    fn one(rule: &'static str, key: &str) -> Vec<(&'static str, String)> {
        vec![(rule, format!("session:{key}"))]
    }

    #[test]
    fn a_calm_session_finds_nothing() {
        let f = facts(
            vec![
                session("a", Some(line("andando", None, 2 * MIN))),
                session("b", Some(line("feito", None, 3 * H))),
                session("c", Some(line("esperando", Some("ele"), 5 * H))),
            ],
            vec![],
        );
        assert_eq!(rules(&f), []);
    }

    #[test]
    fn no_fundo_while_the_central_s_conversation_runs_in_claude_code_s_background() {
        // 01/12, 19:29: a slash command sent the central's conversation into Claude Code's
        // background, and for two hours a SendMessage to "central" was held in a window no turn
        // reads. The central is told, with the conversation that runs there: a later trip to the
        // background is another one, told again.
        const FORK: &str = "9e3c1a57-2f4b-4e8d-a6c0-1d3f5b7e9a24";
        let central = |background: Option<&str>| Session {
            central: true,
            background: background.map(String::from),
            ..session("c", None)
        };
        let f = facts(vec![central(Some(FORK))], vec![]);
        assert_eq!(rules(&f), one("no-fundo", "c"));
        let found = evaluate(&f);
        assert_eq!(
            found[0].facts.get("conversa").map(String::as_str),
            Some(FORK)
        );
        // In its own window: nothing.
        assert_eq!(rules(&facts(vec![central(None)], vec![])), []);
        // Closed, the window is attached to nothing.
        let closed = Session {
            alive: false,
            ..central(Some(FORK))
        };
        assert_eq!(rules(&facts(vec![closed], vec![])), []);
        // Another line he may have sent there on purpose.
        let line = Session {
            background: Some(FORK.into()),
            ..session("a", None)
        };
        assert_eq!(rules(&facts(vec![line], vec![])), []);
    }

    #[test]
    fn the_notice_says_the_central_is_in_the_background_from_closed_fields() {
        let items = [kept("no-fundo", "session:c", "central", None)];
        assert_eq!(
            notice_text(&items, NOW, OFFSET),
            "Vigia · 1 exceção desde 04:30\n\
             - central · a conversa está no fundo do Claude Code, e um SendMessage a ela fica retido\n\
             Detalhes em argos_round."
        );
    }

    #[test]
    fn na_central_after_five_minutes_of_a_step_in_the_central_s_hand() {
        let at = |ago| {
            facts(
                vec![session("a", Some(line("esperando", Some("central"), ago)))],
                vec![],
            )
        };
        assert_eq!(rules(&at(4 * MIN)), []);
        assert_eq!(rules(&at(5 * MIN)), one("na-central", "a"));
        // `fora: central` is something outside, not the central.
        let outside = facts(
            vec![session(
                "a",
                Some(line("esperando", Some("fora: central"), H)),
            )],
            vec![],
        );
        assert_eq!(rules(&outside), []);
    }

    #[test]
    fn parada_when_a_moving_line_stopped_fifteen_minutes_ago_two_hours_with_a_command() {
        let stopped = |activity, ago| {
            let mut s = session("a", Some(line("andando", None, ago)));
            s.activity = Some(activity);
            facts(vec![s], vec![])
        };
        assert_eq!(rules(&stopped(Activity::Idle, 14 * MIN)), []);
        assert_eq!(
            rules(&stopped(Activity::Idle, 15 * MIN)),
            one("parada", "a")
        );
        assert_eq!(
            rules(&stopped(Activity::Waiting, 15 * MIN)),
            one("parada", "a")
        );
        assert_eq!(rules(&stopped(Activity::Working, 3 * H)), []);
        assert_eq!(rules(&stopped(Activity::Background, 119 * MIN)), []);
        assert_eq!(
            rules(&stopped(Activity::Background, 2 * H)),
            one("parada", "a")
        );
        let found = evaluate(&stopped(Activity::Background, 2 * H));
        assert_eq!(
            found[0].facts.get("background").map(String::as_str),
            Some("sim")
        );
    }

    #[test]
    fn presa_after_two_hours_at_work_in_the_same_turn() {
        let working = |since_ago| {
            let mut s = session("a", Some(line("andando", None, 3 * H)));
            s.activity = Some(Activity::Working);
            s.since = Some(NOW - since_ago);
            facts(vec![s], vec![])
        };
        assert_eq!(rules(&working(119 * MIN)), []);
        assert_eq!(rules(&working(2 * H)), one("presa", "a"));
    }

    #[test]
    fn retomada_five_minutes_after_a_resume_with_no_turn() {
        let resumed = |ago, turn_ago: Option<i64>, l: Line| {
            let mut s = session("a", Some(l));
            s.resumed_at = Some(NOW - ago);
            s.last_turn_at = turn_ago.map(|t| NOW - t);
            facts(vec![s], vec![])
        };
        let moving = || line("andando", None, 3 * H);
        assert_eq!(rules(&resumed(4 * MIN, Some(3 * H), moving())), []);
        assert_eq!(
            rules(&resumed(5 * MIN, Some(3 * H), moving())),
            one("retomada", "a")
        );
        assert_eq!(
            rules(&resumed(5 * MIN, None, moving())),
            one("retomada", "a")
        );
        // A turn after the resume, a calm line, a wait on him or a resume of more than a day: no.
        assert_eq!(rules(&resumed(5 * MIN, Some(MIN), moving())), []);
        assert_eq!(
            rules(&resumed(5 * MIN, None, line("feito", None, 3 * H))),
            []
        );
        assert_eq!(
            rules(&resumed(
                5 * MIN,
                None,
                line("esperando", Some("ele"), 3 * H)
            )),
            []
        );
        assert_eq!(rules(&resumed(25 * H, None, moving())), []);
    }

    #[test]
    fn sem_dono_when_the_session_waited_on_is_not_alive_for_ten_minutes() {
        let waits = |other_alive: bool, closed_ago: i64| {
            let a = session("a", Some(line("esperando", Some("sessao-b"), 3 * H)));
            let mut b = session("b", Some(line("andando", None, MIN)));
            b.alive = other_alive;
            b.last_alive_at = Some(NOW - closed_ago);
            facts(vec![a, b], vec![])
        };
        assert_eq!(rules(&waits(true, 0)), []);
        assert_eq!(rules(&waits(false, 9 * MIN)), []);
        assert_eq!(rules(&waits(false, 10 * MIN)), one("sem-dono", "a"));
        // A name no session ever had, and its own name: told apart in the facts.
        let nobody = facts(
            vec![session(
                "a",
                Some(line("esperando", Some("ninguem"), 3 * H)),
            )],
            vec![],
        );
        let found = evaluate(&nobody);
        assert_eq!(found[0].rule, "sem-dono");
        assert_eq!(found[0].facts.get("known").map(String::as_str), Some("não"));
        let itself = facts(
            vec![session(
                "a",
                Some(line("esperando", Some("sessao-a"), 3 * H)),
            )],
            vec![],
        );
        assert_eq!(
            evaluate(&itself)[0].facts.get("has").map(String::as_str),
            Some("ela mesma")
        );
    }

    #[test]
    fn destravada_when_the_session_waited_on_is_done_alive_or_gone() {
        let waits = |other_alive: bool| {
            let a = session("a", Some(line("esperando", Some("sessao-b"), 3 * H)));
            let mut b = session("b", Some(line("feito", None, MIN)));
            b.alive = other_alive;
            b.last_alive_at = Some(NOW - H);
            facts(vec![a, b], vec![])
        };
        assert_eq!(rules(&waits(true)), one("destravada", "a"));
        assert_eq!(rules(&waits(false)), one("destravada", "a"));
    }

    #[test]
    fn prazo_within_two_hours_of_the_line_s_due() {
        // NOW is 2027-01-15 08:00 UTC, 05:00 in Salvador.
        let due = |word: &str, text: &str| {
            let mut l = line(word, None, MIN);
            l.due = Some(text.into());
            facts(vec![session("a", Some(l))], vec![])
        };
        assert_eq!(rules(&due("andando", "15/01 07:00")), one("prazo", "a"));
        assert_eq!(rules(&due("esperando", "15/01 05:00")), one("prazo", "a"));
        assert_eq!(rules(&due("andando", "15/01 07:01")), []);
        assert_eq!(rules(&due("andando", "15/01 04:59")), []);
        assert_eq!(rules(&due("feito", "15/01 06:00")), []);
        assert_eq!(rules(&due("andando", "nao e data")), []);
    }

    #[test]
    fn a_due_reads_as_salvador_time_this_year_or_the_next() {
        let written = NOW;
        // 15/01/2027 23:59 in Salvador is 16/01 02:59 UTC, and NOW is 15/01 08:00 UTC.
        assert_eq!(
            due_at("15/01", written, OFFSET),
            Some(NOW + 18 * H + 59 * MIN)
        );
        assert_eq!(
            due_at("15/01 14:00", written, OFFSET),
            due_at("15/01", written, OFFSET).map(|d| d - 9 * H - 59 * MIN)
        );
        // Written in August: a date more than 180 days past rolls to the next year; less stays.
        let august = NOW + 200 * 24 * H;
        let january = due_at("01/01", august, OFFSET).unwrap();
        assert!(january > august, "{january}");
        let june = due_at("01/06", august, OFFSET).unwrap();
        assert!(june < august && june > august - 180 * 24 * H, "{june}");
        // 29/02 waits for the next year that has it (2028).
        let leap = due_at("29/02", written, OFFSET).unwrap();
        assert!(leap > written + 365 * 24 * H, "{leap}");
        for wrong in [
            "31/02",
            "32/01",
            "1/13",
            "15/01 24:00",
            "15/01 10:60",
            "amanhã",
            "",
        ] {
            assert_eq!(due_at(wrong, written, OFFSET), None, "{wrong}");
        }
    }

    #[test]
    fn feito_sem_prova_when_the_proof_is_inferred_or_none() {
        let proof = |text: Option<&str>| {
            let mut l = line("feito", None, MIN);
            l.proof = text.map(Into::into);
            facts(vec![session("a", Some(l))], vec![])
        };
        assert_eq!(
            rules(&proof(Some("inferi, nenhum vigia avisou"))),
            one("feito-sem-prova", "a")
        );
        assert_eq!(rules(&proof(Some("Nada"))), one("feito-sem-prova", "a"));
        assert_eq!(rules(&proof(Some("rodei a suíte"))), []);
        assert_eq!(rules(&proof(Some("vi o #140"))), []);
        assert_eq!(rules(&proof(None)), []);
    }

    #[test]
    fn sem_segue_when_a_wait_on_him_does_not_say_what_goes_on() {
        let wait = |on: &str, goes_on: Option<&str>| {
            let mut l = line("esperando", Some(on), MIN);
            l.goes_on = goes_on.map(Into::into);
            facts(vec![session("a", Some(l))], vec![])
        };
        assert_eq!(rules(&wait("ele", None)), one("sem-segue", "a"));
        assert_eq!(rules(&wait("ele", Some("o passo 3"))), []);
        assert_eq!(
            rules(&wait("sessao-b", None))
                .iter()
                .filter(|r| r.0 == "sem-segue")
                .count(),
            0
        );
    }

    #[test]
    fn sem_linha_after_three_turns_without_one_from_a_session_that_wrote_one() {
        let turns = |n, l: Option<Line>| {
            let mut s = session("a", l);
            s.turns_without_line = n;
            facts(vec![s], vec![])
        };
        let l = || Some(line("andando", None, MIN));
        assert_eq!(rules(&turns(2, l())), []);
        assert_eq!(rules(&turns(3, l())), one("sem-linha", "a"));
        assert_eq!(rules(&turns(9, None)), []);
    }

    #[test]
    fn respondeu_when_his_key_took_a_wait_off_him() {
        let answered = |previous: Option<&str>, typed: bool| {
            let mut s = session("a", Some(line("andando", None, MIN)));
            s.previous_wait = previous.map(Into::into);
            s.typed_by_him = typed;
            facts(vec![s], vec![])
        };
        let found = evaluate(&answered(Some("ele"), true));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].rule, "respondeu");
        assert_eq!(found[0].subject, format!("session:a:{}", NOW - MIN));
        assert_eq!(rules(&answered(Some("ele"), false)), []);
        assert_eq!(rules(&answered(Some("central"), true)), []);
    }

    #[test]
    fn the_central_and_a_closed_session_are_read_by_no_session_rule() {
        let mut central = session("c", Some(line("esperando", Some("central"), H)));
        central.central = true;
        let mut closed = session("d", Some(line("esperando", Some("central"), H)));
        closed.alive = false;
        assert_eq!(rules(&facts(vec![central, closed], vec![])), []);
    }

    fn ask(id: &str, key: &str, ago: i64) -> Ask {
        Ask {
            id: id.into(),
            key: key.into(),
            asked_at: NOW - ago,
            ..Ask::default()
        }
    }

    #[test]
    fn a_request_of_a_session_closed_for_thirty_minutes_has_no_owner() {
        let of = |alive: bool, closed_ago: i64| {
            let mut s = session("a", Some(line("feito", None, 3 * H)));
            s.alive = alive;
            s.last_alive_at = Some(NOW - closed_ago);
            facts(vec![s], vec![ask("1111222233334444", "a", 5 * H)])
        };
        assert_eq!(rules(&of(true, 0)), []);
        assert_eq!(rules(&of(false, 29 * MIN)), []);
        assert_eq!(
            rules(&of(false, 30 * MIN)),
            [("sem-dono", "ask:1111222233334444".to_string())]
        );
        // An asleep row is alive: its request waits for it, however long ago it fell asleep.
        let mut asleep = session("a", Some(line("andando", None, 4 * H)));
        asleep.activity = None;
        asleep.last_alive_at = Some(NOW - 4 * H);
        let f = facts(vec![asleep], vec![ask("1111222233334444", "a", 5 * H)]);
        assert_eq!(rules(&f), []);
        // A row gone from the rail: from when it was asked.
        let gone = facts(vec![], vec![ask("1111222233334444", "x", 31 * MIN)]);
        assert_eq!(
            rules(&gone),
            [("sem-dono", "ask:1111222233334444".to_string())]
        );
        // A request an agent checked has its proof and only waits for his hand.
        let mut noted = ask("1111222233334444", "x", 31 * MIN);
        noted.noted = true;
        assert_eq!(
            rules(&facts(vec![], vec![noted])),
            [("respondeu", "ask:1111222233334444".to_string())]
        );
    }

    #[test]
    fn a_request_asked_again_is_a_repeat() {
        let mut a = ask("1111222233334444", "a", MIN);
        a.repeats = 2;
        let f = facts(
            vec![session("a", Some(line("andando", None, MIN)))],
            vec![a],
        );
        assert_eq!(
            rules(&f),
            [("repetida", "ask:1111222233334444".to_string())]
        );
    }

    #[test]
    fn an_exception_s_id_is_its_profile_rule_and_subject_and_its_facts_are_what_make_it_the_same() {
        assert_eq!(
            id("oficina", "parada", "session:a"),
            id("oficina", "parada", "session:a")
        );
        assert_ne!(
            id("oficina", "parada", "session:a"),
            id("outro", "parada", "session:a")
        );
        assert_ne!(
            id("oficina", "parada", "session:a"),
            id("oficina", "presa", "session:a")
        );
        assert_ne!(
            id("oficina", "parada", "session:a"),
            id("oficina", "parada", "session:b")
        );
        assert_eq!(id("oficina", "parada", "session:a").len(), 16);

        let stopped = |ago| {
            let mut s = session("a", Some(line("andando", None, ago)));
            s.last_turn_at = Some(NOW - 20 * MIN);
            facts(vec![s], vec![])
        };
        let (book, told) = step(&Book::default(), "oficina", evaluate(&stopped(H)), NOW);
        assert_eq!(told.len(), 1);
        // The same facts later: kept, not told again.
        let later = NOW + 30 * MIN;
        let (book2, told) = step(&book, "oficina", evaluate(&stopped(H)), later);
        assert_eq!(told.len(), 0);
        assert_eq!(book2.items.len(), 1);
        assert_eq!(
            book2.items.values().next().map(|k| k.first_at),
            Some(NOW),
            "the same facts keep the hour they were first found"
        );
        // A new line under the same rule: its facts change, and it is told again.
        let (_, told) = step(&book2, "oficina", evaluate(&stopped(2 * MIN)), later);
        assert_eq!(told.len(), 1);
        // What no longer holds and was told is kept as gone, for KEEP: back with the same facts
        // (a pause and a Retomar), it is not told again.
        let (gone, _) = step(&book2, "oficina", vec![], later);
        assert_eq!(
            gone.items.values().next().and_then(|k| k.gone_at),
            Some(later)
        );
        let back = later + 20 * MIN;
        let (again, told) = step(&gone, "oficina", evaluate(&stopped(H)), back);
        assert_eq!(told.len(), 0, "the same facts back are never told twice");
        assert_eq!(again.items.values().next().and_then(|k| k.gone_at), None);
        // Back with other facts, it is news.
        let (_, told) = step(&gone, "oficina", evaluate(&stopped(3 * MIN)), back);
        assert_eq!(told.len(), 1);
        // Gone for longer than KEEP, it is forgotten.
        let (forgot, _) = step(&gone, "oficina", vec![], later + KEEP);
        assert!(forgot.items.is_empty());
        // What was never told and no longer holds leaves at once.
        let hand = facts(
            vec![session(
                "c",
                Some(line("esperando", Some("central"), 6 * MIN)),
            )],
            vec![],
        );
        let (held, told) = step(&book, "oficina", evaluate(&hand), NOW + MIN);
        assert_eq!(told.len(), 1);
        let untold = Book {
            last_notice: Some(NOW + MIN),
            ..held
        };
        let stop2 = facts(vec![session("d", Some(line("andando", None, H)))], vec![]);
        let (inside, told) = step(&untold, "oficina", evaluate(&stop2), NOW + 2 * MIN);
        assert_eq!(told.len(), 0, "inside the window");
        let (left, _) = step(&inside, "oficina", vec![], NOW + 3 * MIN);
        assert!(
            left.items.values().all(|k| k.subject != "session:d"),
            "never told, gone at once"
        );
    }

    #[test]
    fn a_note_waits_in_the_book_until_an_alert_carries_it() {
        // He answers at 10:00; the session's next line comes at 10:03, and the alert at 10:20
        // carries the note.
        let ten = NOW;
        let mut answered = session("a", Some(line("andando", None, 0)));
        answered.previous_wait = Some("ele".into());
        answered.typed_by_him = true;
        answered.activity = Some(Activity::Working);
        let (book, told) = step(
            &Book::default(),
            "p",
            evaluate(&facts(vec![answered], vec![])),
            ten,
        );
        assert_eq!(told.len(), 0, "a note wakes nobody");
        let mut next = session("a", Some(line("andando", None, -3 * MIN)));
        next.activity = Some(Activity::Working);
        let at = |f: Facts, t: i64| Facts { now: t, ..f };
        let (book, told) = step(
            &book,
            "p",
            evaluate(&at(facts(vec![next.clone()], vec![]), ten + 3 * MIN)),
            ten + 3 * MIN,
        );
        assert_eq!(told.len(), 0);
        let mut stopped = session("b", Some(line("andando", None, 0)));
        stopped.last_turn_at = Some(ten);
        let (book, told) = step(
            &book,
            "p",
            evaluate(&at(facts(vec![next, stopped], vec![]), ten + 20 * MIN)),
            ten + 20 * MIN,
        );
        let mut rules: Vec<&str> = told.iter().map(|k| k.rule.as_str()).collect();
        rules.sort_unstable();
        assert_eq!(rules, ["parada", "respondeu"]);
        // A note told that stops holding is kept as gone like any other, for KEEP: the same answer
        // back after a pause and a Retomar is not told again with the next alert.
        let (later, _) = step(&book, "p", vec![], ten + 30 * MIN);
        let note = later
            .items
            .values()
            .find(|k| k.rule == "respondeu")
            .expect("the note told, gone");
        assert_eq!(note.gone_at, Some(ten + 30 * MIN));
        let mut again = session("a", Some(line("andando", None, 0)));
        again.previous_wait = Some("ele".into());
        again.typed_by_him = true;
        again.activity = Some(Activity::Working);
        let mut other = session("d", Some(line("andando", None, 0)));
        other.last_turn_at = Some(ten);
        let (_, told) = step(
            &later,
            "p",
            evaluate(&at(facts(vec![again, other], vec![]), ten + 40 * MIN)),
            ten + 40 * MIN,
        );
        let rules: Vec<&str> = told.iter().map(|k| k.rule.as_str()).collect();
        assert_eq!(rules, ["parada"], "the note told is not told twice");
        let (forgot, _) = step(&later, "p", vec![], ten + 30 * MIN + KEEP);
        assert!(forgot.items.values().all(|k| k.rule != "respondeu"));
    }

    #[test]
    fn na_central_already_told_opens_no_window_for_another_alert() {
        let hand = session("c", Some(line("esperando", Some("central"), 6 * MIN)));
        let (book, told) = step(
            &Book::default(),
            "p",
            evaluate(&facts(vec![hand.clone()], vec![])),
            NOW,
        );
        assert_eq!(told.len(), 1);
        let mut stopped = session("a", Some(line("andando", None, H)));
        stopped.last_turn_at = Some(NOW - 20 * MIN);
        let (_, told) = step(
            &book,
            "p",
            evaluate(&facts(vec![hand, stopped], vec![])),
            NOW + MIN,
        );
        assert_eq!(told.len(), 0, "the window holds the new parada");
    }

    #[test]
    fn a_clock_that_went_back_does_not_hold_the_alerts() {
        let mut stopped = session("a", Some(line("andando", None, H)));
        stopped.last_turn_at = Some(NOW - 20 * MIN);
        let ahead = Book {
            last_notice: Some(NOW + H),
            ..Book::default()
        };
        let (_, told) = step(&ahead, "p", evaluate(&facts(vec![stopped], vec![])), NOW);
        assert_eq!(told.len(), 1);
    }

    #[test]
    fn the_words_of_a_wait_read_in_any_case_and_with_spaces() {
        let wait = |on: &str| {
            facts(
                vec![session("a", Some(line("esperando", Some(on), 6 * MIN)))],
                vec![],
            )
        };
        assert_eq!(rules(&wait(" Central ")), one("na-central", "a"));
        let mut l = line("esperando", Some("Ele"), MIN);
        l.goes_on = None;
        assert_eq!(
            rules(&facts(vec![session("a", Some(l))], vec![])),
            one("sem-segue", "a")
        );
        // A resume waiting on him, in any case, is no `retomada`.
        let mut s = session("a", Some(line("esperando", Some(" ELE "), 3 * H)));
        s.resumed_at = Some(NOW - 10 * MIN);
        s.last_turn_at = Some(NOW - 3 * H);
        assert_eq!(rules(&facts(vec![s], vec![])), []);
    }

    #[test]
    fn sem_segue_also_when_the_step_waits_in_the_central_s_hand() {
        let mut l = line("esperando", Some("central"), MIN);
        l.goes_on = None;
        assert_eq!(
            rules(&facts(vec![session("a", Some(l))], vec![])),
            one("sem-segue", "a")
        );
    }

    #[test]
    fn destravada_says_the_state_the_other_passed_to_and_a_new_one_is_news() {
        let waits = |word: &str| {
            let a = session("a", Some(line("esperando", Some("sessao-b"), 3 * H)));
            let b = session("b", Some(line(word, None, MIN)));
            facts(vec![a, b], vec![])
        };
        let (book, told) = step(&Book::default(), "p", evaluate(&waits("feito")), NOW);
        assert!(
            notice_text(&told, NOW, OFFSET)
                .contains("- sessao-a · destravada · esperava sessao-b, que passou a feito"),
        );
        let (_, told) = step(&book, "p", evaluate(&waits("livre")), NOW + H);
        assert_eq!(told.len(), 1, "livre after feito is news");
    }

    #[test]
    fn the_notice_puts_the_older_of_one_rule_first() {
        let items = [
            kept("parada", "session:a", "sessao-a", Some(NOW - 20 * MIN)),
            kept("parada", "session:b", "sessao-b", Some(NOW - 40 * MIN)),
        ];
        let text = notice_text(&items, NOW, OFFSET);
        let a = text.find("sessao-a").unwrap();
        let b = text.find("sessao-b").unwrap();
        assert!(b < a, "{text}");
    }

    #[test]
    fn alerts_wait_for_the_ten_minute_window_but_na_central_does_not_and_notes_never_wake() {
        let parada = |key: &str| {
            let mut s = session(key, Some(line("andando", None, H)));
            s.last_turn_at = Some(NOW - 20 * MIN);
            s
        };
        let (book, told) = step(
            &Book::default(),
            "p",
            evaluate(&facts(vec![parada("a")], vec![])),
            NOW,
        );
        assert_eq!(told.len(), 1);
        assert_eq!(book.last_notice, Some(NOW));

        let both = facts(vec![parada("a"), parada("b")], vec![]);
        let (book, told) = step(&book, "p", evaluate(&both), NOW + 9 * MIN);
        assert_eq!(told.len(), 0, "inside the window");
        let (book, told) = step(&book, "p", evaluate(&both), NOW + 10 * MIN);
        assert_eq!(told.len(), 1, "the window passed");
        assert_eq!(told[0].subject, "session:b");

        let hand = session("c", Some(line("esperando", Some("central"), 5 * MIN)));
        let with_hand = facts(vec![parada("a"), parada("b"), hand], vec![]);
        let (book, told) = step(&book, "p", evaluate(&with_hand), NOW + 11 * MIN);
        assert_eq!(told.len(), 1, "na-central goes through the window");
        assert_eq!(told[0].rule, "na-central");

        let mut noted = ask("1111222233334444", "a", MIN);
        noted.noted = true;
        let mut a = parada("a");
        a.last_turn_at = Some(NOW - 20 * MIN);
        let notes = facts(vec![a.clone(), parada("b")], vec![noted.clone()]);
        let (book, told) = step(&book, "p", evaluate(&notes), NOW + 40 * MIN);
        assert_eq!(told.len(), 0, "a note alone wakes nobody");
        let more = facts(vec![a, parada("b"), parada("d")], vec![noted]);
        let (_, told) = step(&book, "p", evaluate(&more), NOW + 41 * MIN);
        let mut what: Vec<&str> = told.iter().map(|k| k.rule.as_str()).collect();
        what.sort_unstable();
        assert_eq!(
            what,
            ["parada", "respondeu"],
            "the note goes with the next alert"
        );
    }

    #[test]
    fn the_watcher_file_names_each_profile_s_mode_and_absent_is_off() {
        let modes = watchers(r#"{"casa": "sombra", "obra": "argos", "rua": "off"}"#).unwrap();
        assert_eq!(modes.get("casa"), Some(&Watcher::Shadow));
        assert_eq!(modes.get("obra"), Some(&Watcher::Argos));
        assert_eq!(modes.get("rua"), Some(&Watcher::Off));
        assert_eq!(watchers("{}").unwrap(), BTreeMap::new());
        assert_eq!(
            watchers(r#"{"casa": "ligado"}"#).err().as_deref(),
            Some("O vigia de um perfil é off, sombra ou argos: ligado")
        );
        assert!(watchers("{nao e json").is_err());
        assert!(watchers(r#"{"casa": 1}"#).is_err());
    }

    #[test]
    fn a_wait_is_kept_by_its_class_never_its_words() {
        assert_eq!(wait_class(" Ele "), "ele");
        assert_eq!(wait_class("central"), "central");
        assert_eq!(wait_class("fora: o banco abrir"), "fora");
        assert_eq!(wait_class("sessao-b"), "sessao");
        let seen = seen_next(None, &line("esperando", Some("fora: o banco abrir"), H));
        assert_eq!(seen.wait.as_deref(), Some("fora"));
        let kept = serde_json::to_string(&seen_next(
            Some(&seen),
            &line("esperando", Some("sessao-b"), MIN),
        ))
        .unwrap();
        assert!(
            !kept.contains("banco") && !kept.contains("sessao-b"),
            "{kept}"
        );
        // A wait on a session keeps it the same exception by a hash of its name, not the name.
        let waits = facts(
            vec![session(
                "a",
                Some(line("esperando", Some("Nome-Que-Nao-Vai"), 3 * H)),
            )],
            vec![],
        );
        let found = evaluate(&waits);
        let text = format!("{:?}", found[0].facts);
        assert!(!text.to_lowercase().contains("nome-que-nao-vai"), "{text}");
    }

    #[test]
    fn a_new_line_moves_the_wait_it_had_to_the_one_before() {
        let first = seen_next(None, &line("esperando", Some("ele"), 2 * H));
        assert_eq!(first.previous_wait, None);
        // The same line again (an `igual` keeps it): nothing moves.
        let same = seen_next(Some(&first), &line("esperando", Some("ele"), 2 * H));
        assert_eq!(same, first);
        let answered = seen_next(Some(&first), &line("andando", None, MIN));
        assert_eq!(answered.previous_wait.as_deref(), Some("ele"));
        assert_eq!(answered.previous_at, Some(NOW - 2 * H));
        assert_eq!((answered.at, answered.wait.as_deref()), (NOW - MIN, None));
    }

    #[test]
    fn his_key_between_the_two_lines_wrote_the_turn() {
        let first = seen_next(None, &line("esperando", Some("ele"), 2 * H));
        let answered = seen_next(Some(&first), &line("andando", None, MIN));
        assert!(typed_by_him(&answered, Some(NOW - H)));
        assert!(typed_by_him(&answered, Some(NOW - MIN)));
        assert!(
            !typed_by_him(&answered, Some(NOW - 3 * H)),
            "a key before the line he answered"
        );
        assert!(
            !typed_by_him(&answered, Some(NOW)),
            "a key after the new line"
        );
        assert!(!typed_by_him(&answered, None));
        assert!(!typed_by_him(&first, Some(NOW - H)), "no line before");
    }

    #[test]
    fn the_shadow_counts_by_rule_what_would_have_been_told() {
        let stopped = |key: &str| {
            let mut s = session(key, Some(line("andando", None, H)));
            s.last_turn_at = Some(NOW - 20 * MIN);
            s
        };
        let hand = session("c", Some(line("esperando", Some("central"), 6 * MIN)));
        let f = facts(vec![stopped("a"), stopped("b"), hand], vec![]);
        let (book, told) = step(&Book::default(), "p", evaluate(&f), NOW);
        assert_eq!(told.len(), 3);
        let (book, _) = step(&book, "p", evaluate(&f), NOW + H);
        let count = report(&book, NOW - MIN);
        assert_eq!(count.get("parada"), Some(&2));
        assert_eq!(count.get("na-central"), Some(&1));
        assert!(report(&book, NOW + MIN).is_empty(), "nothing told since");
        // Two days later the log has forgotten them.
        let (old, _) = step(&book, "p", vec![], NOW + 3 * 24 * H);
        assert!(old.log.is_empty());
    }

    fn kept(rule: &str, subject: &str, label: &str, since: Option<i64>) -> Kept {
        Kept {
            rule: rule.into(),
            subject: subject.into(),
            label: label.into(),
            facts: BTreeMap::new(),
            since,
            first_at: NOW - 30 * MIN,
            told: false,
            gone_at: None,
        }
    }

    #[test]
    fn the_notice_says_closed_fields_only_in_the_rules_order() {
        let mut no_owner = kept(
            "sem-dono",
            "ask:1111222233334444",
            "sessao-x",
            Some(NOW - 2 * H),
        );
        no_owner.facts.insert("session".into(), "x".into());
        let items = [
            kept("parada", "session:a", "sessao-a", Some(NOW - 20 * MIN)),
            kept("na-central", "session:b", "sessao-b", Some(NOW - 6 * MIN)),
            no_owner,
            kept("respondeu", "ask:5555666677778888", "sessao-c", Some(NOW)),
        ];
        assert_eq!(
            notice_text(&items, NOW, OFFSET),
            "Vigia · 3 exceções desde 04:30\n\
             - sessao-b · na mão da central há 6 min\n\
             - sessao-a · parada há 20 min · dizia andando\n\
             - sessao-x · sem dono · pedido 11112222, sessão fechada há 2 h\n\
             Notas: 1 resposta. Detalhes em argos_round."
        );
    }

    #[test]
    fn the_notice_joins_requests_with_no_owner_and_keeps_to_twelve_lines() {
        let mut items: Vec<Kept> = (0..3)
            .map(|n| {
                let mut k = kept(
                    "sem-dono",
                    &format!("ask:{n}000000000000000"),
                    "sessao-x",
                    Some(NOW - (n + 1) * H),
                );
                k.facts
                    .insert("session".into(), if n == 0 { "x" } else { "y" }.into());
                k
            })
            .collect();
        let text = notice_text(&items, NOW, OFFSET);
        assert!(
            text.contains("- 3 pedidos sem dono · de 2 sessões fechadas, o mais velho há 3 h"),
            "{text}"
        );
        assert!(text.starts_with("Vigia · 1 exceção desde"), "{text}");

        items = (0..14)
            .map(|n| {
                kept(
                    "parada",
                    &format!("session:{n}"),
                    &format!("sessao-{n}"),
                    Some(NOW - 20 * MIN),
                )
            })
            .collect();
        let text = notice_text(&items, NOW, OFFSET);
        let lines: Vec<&str> = text.lines().filter(|l| l.starts_with("- ")).collect();
        assert_eq!(lines.len(), NOTICE_LINES);
        assert_eq!(lines.last(), Some(&"- +3 na mesa"));
        assert!(text.starts_with("Vigia · 14 exceções"), "{text}");
    }

    #[test]
    fn every_rule_has_its_words_in_the_notice() {
        let cases = [
            ("presa", "presa · trabalhando há 2 h no mesmo turno"),
            ("retomada", "retomada há 2 h · nenhum turno desde então"),
            (
                "sem-dono",
                "sem dono · espera uma sessão que não está viva há 2 h",
            ),
            ("prazo", "prazo em 2 h"),
            ("repetida", "repetida · pedido 11112222 pedido de novo"),
            ("feito-sem-prova", "feito sem prova"),
            (
                "sem-segue",
                "sem segue · espera por ele há 2 h sem dizer o que faz enquanto isso",
            ),
            (
                "sem-linha",
                "sem linha · 3 turnos ou mais sem a linha de estado",
            ),
            (
                "destravada",
                "destravada · esperava sessao-b, que passou a feito",
            ),
        ];
        for (rule, words) in cases {
            let subject = if rule == "repetida" {
                "ask:1111222233334444"
            } else {
                "session:a"
            };
            let since = if rule == "prazo" {
                NOW + 2 * H
            } else {
                NOW - 2 * H
            };
            let mut k = kept(rule, subject, "sessao-a", Some(since));
            if rule == "destravada" {
                k.facts.insert("other".into(), "sessao-b".into());
                k.facts.insert("word".into(), "feito".into());
            }
            let text = notice_text(&[k], NOW, OFFSET);
            assert!(
                text.contains(&format!("- sessao-a · {words}")),
                "{rule}: {text}"
            );
        }
    }

    #[test]
    fn no_free_text_of_a_line_or_a_request_reaches_the_notice() {
        let mut l = line("esperando", Some("central"), H);
        l.front = Some("frente-que-nao-vai".into());
        l.next = Some("passo-que-nao-vai".into());
        l.proof = Some("inferi texto-que-nao-vai".into());
        let mut s = session("a", Some(l));
        s.turns_without_line = 5;
        let waits = session("b", Some(line("esperando", Some("nome-que-nao-vai"), H)));
        let mut done = line("feito", None, H);
        done.proof = Some("inferi texto-que-nao-vai".into());
        let f = facts(vec![s, waits, session("e", Some(done))], vec![]);
        let (_, told) = step(&Book::default(), "p", evaluate(&f), NOW);
        let text = notice_text(&told, NOW, OFFSET);
        for free in [
            "frente-que-nao-vai",
            "passo-que-nao-vai",
            "texto-que-nao-vai",
            "nome-que-nao-vai",
        ] {
            assert!(!text.contains(free), "{free}: {text}");
        }
    }
}
