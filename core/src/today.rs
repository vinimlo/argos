//! The Hoje lens: which of his open requests still wait on him, and why every other one left his
//! screen. Pure: argosd hands in the open requests of a profile, each row's last Estado line, the
//! chiefs' boards and the times of his own messages (never their text), and the window only draws
//! what comes out.
//!
//! One rule says a request is done, for the whole lens. An open request leaves his screen when:
//! - **answered**: he wrote in its conversation (or a repeat's) more than `ANSWER_AFTER` after it
//!   was last asked;
//! - **replaced**: a row said `feito` or `livre` in its conversation after it was last asked;
//! - **repeated**: a check's note names another open request's id: that one stands for both.
//!
//! A request someone still waits on stays, and that weighs more than an answer: a chief that lists
//! its id in `dele` on a board written in the last `CHIEF_FRESH`, or the row that asked it, whose
//! last Estado line waits on him (`espera: ele`) or on the central (`espera: central`, his step,
//! named as the central's to carry) in the conversation of the request. A row with no Estado line
//! read since argosd started (the lines live in memory) holds its newest ask, as not known. A row
//! waits on what it asked only while not answered nor replaced: if it still needs it, it asks
//! again, and the request comes back with the new time. Everything else no one waits on any more: it leaves
//! quietly, and is only counted.
//!
//! What stays is grouped by front, one line each: first what has an hour, by the hour, then the
//! rest from the oldest ask on (his choice, 01/12: the oldest is what gets forgotten).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::company::Line;
use crate::pending::{Answer, Item, Kind, State, answer_of};

/// How long after a request a message of his or a done line counts as about it: the turn that
/// asks and the message that answers are never within the same seconds (the Panorama's).
pub const ANSWER_AFTER: i64 = 5;

/// How old a chief's board may be and still say what waits on him: the chiefs rewrite it daily.
pub const CHIEF_FRESH: i64 = 86_400;

/// A rail row of the profile, with its last Estado line.
#[derive(Debug, Clone)]
pub struct Row {
    pub key: String,
    pub name: String,
    pub line: Option<Line>,
    /// The row is closed on the rail: with no line read, it is said so.
    pub closed: bool,
}

/// A request a chief's board lists as his (`dele` with an id).
#[derive(Debug, Clone)]
pub struct ChiefAsk {
    pub id: String,
    pub sector: String,
    /// The board's front title.
    pub front: String,
    /// When argosd stamped the sector's board.
    pub written_at: i64,
}

/// What the lens reads besides the requests.
pub struct Ctx<'a> {
    pub rows: &'a [Row],
    pub chiefs: &'a [ChiefAsk],
    /// The times of his messages, by conversation.
    pub his: &'a BTreeMap<String, Vec<i64>>,
    pub now: i64,
    /// His clock's distance from UTC, in seconds: a reminder's hour and his day are read in it.
    pub offset: i64,
}

/// Why a request left his screen, with its proof.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum Exit {
    /// He wrote in its conversation at `at`.
    Answered { at: i64 },
    /// Row `name` said its front was done at `at`.
    Replaced { at: i64, name: String },
    /// A check's note, at `at`, names `of`, open, which stands for it.
    Repeated { of: String, at: i64 },
    /// His reminder for `due` had no proof by the end of its day, `at` (his midnight).
    Expired { at: i64, due: i64 },
}

/// Who still waits on him for a request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Who {
    /// The row that asked it waits on him.
    Session { name: String },
    /// The row that asked it passed his step to the central, which carries it to him.
    Central { name: String },
    /// A chief's board lists it, written at `at`.
    Chief { sector: String, at: i64 },
    /// The row that asked it has said no Estado line since argosd started (the lines live in
    /// memory): its newest ask is held, as not known, never as no one's. A closed row says so: it
    /// will not speak again until it is resumed.
    Unread {
        name: String,
        #[serde(default)]
        closed: bool,
    },
    /// He put it back at `at`, after the rule took it off; nobody else waits.
    Kept { at: i64 },
    /// His own reminder (`Item::due`): it waits on him on its day.
    Reminder { due: i64 },
}

/// One request on a line of the lens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    /// The row that asked it first: a click on its line chooses that row.
    pub key: String,
    pub kind: Kind,
    pub title: String,
    pub commands: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommendation: Option<String>,
    /// The head of his answer, for a decision (`pending::answer_of`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<Answer>,
    /// When it was last asked.
    pub asked_at: i64,
}

/// One line of the lens: a front and what waits on him there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub front: String,
    pub who: Who,
    /// `hh:mm`, when one of its requests says an hour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hour: Option<String>,
    /// When its oldest request was first asked.
    pub since: i64,
    pub entries: Vec<Entry>,
    /// `hh:mm`, his reminder's hour, when it passed an hour ago with no proof yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expired: Option<String>,
}

/// Where every open request went.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tally {
    pub open: usize,
    pub waiting: usize,
    pub answered: usize,
    pub replaced: usize,
    pub repeated: usize,
    pub nobody: usize,
}

/// The block "É com você".
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mine {
    pub timed: Vec<Group>,
    pub untimed: Vec<Group>,
    pub tally: Tally,
}

/// The conversations a request was asked in: its own and its repeats'.
fn conversations(item: &Item) -> BTreeSet<&str> {
    item.conversation
        .as_deref()
        .into_iter()
        .chain(
            item.repeats
                .iter()
                .filter_map(|r| r.conversation.as_deref()),
        )
        .collect()
}

/// When it was last asked: by its first or by a repeat.
fn last_asked(item: &Item) -> i64 {
    item.repeats
        .iter()
        .map(|r| r.seen_at)
        .chain(std::iter::once(item.seen_at))
        .max()
        .unwrap_or(item.seen_at)
}

/// When he kept it on his screen (`Pending::keep`), while that is newer than its last ask.
fn kept(item: &Item) -> Option<i64> {
    item.kept_at.filter(|at| *at >= last_asked(item))
}

/// The 16-hex request ids a note names.
fn named_ids(note: &str) -> Vec<&str> {
    note.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| w.len() == 16 && w.chars().all(|c| c.is_ascii_hexdigit()))
        .collect()
}

/// His midnight on the day of `at`.
fn day_of(at: i64, offset: i64) -> i64 {
    crate::morning::day_start(at, offset, 0)
}

/// `at` as `hh:mm` on his clock.
fn hhmm(at: i64, offset: i64) -> String {
    let s = (at + offset).rem_euclid(86_400);
    format!("{:02}:{:02}", s / 3600, s % 3600 / 60)
}

/// His reminder for a day after today: not open yet, so not on his screen nor counted.
fn later(item: &Item, ctx: &Ctx) -> bool {
    item.due
        .is_some_and(|d| day_of(d, ctx.offset) > day_of(ctx.now, ctx.offset))
}

/// How long after his reminder's hour, with no proof, it says it expired.
pub const EXPIRED_AFTER: i64 = 3600;

/// Why `item` left his screen, if it did. `open` holds the ids of every open request. A proof of
/// his reminder counts only after its hour, and one with no proof by the end of its day expired.
pub fn exit_of(item: &Item, ctx: &Ctx, open: &BTreeSet<&str>) -> Option<Exit> {
    if kept(item).is_some() {
        return None;
    }
    if let Some(at) = item.checked_at
        && let Some(of) = item
            .note
            .as_deref()
            .map(named_ids)
            .unwrap_or_default()
            .into_iter()
            .find(|id| *id != item.id && open.contains(id))
    {
        return Some(Exit::Repeated {
            of: of.to_string(),
            at,
        });
    }
    let convs = conversations(item);
    let after = item.due.unwrap_or(i64::MIN).max(last_asked(item)) + ANSWER_AFTER;
    let replaced = ctx
        .rows
        .iter()
        .filter_map(|r| r.line.as_ref().map(|l| (r, l)))
        .filter(|(_, l)| l.word == "feito" || l.word == "livre")
        .filter(|(_, l)| l.at > after)
        .find(|(_, l)| l.conversation.as_deref().is_some_and(|c| convs.contains(c)));
    if let Some((row, line)) = replaced {
        return Some(Exit::Replaced {
            at: line.at,
            name: row.name.clone(),
        });
    }
    let answered = convs
        .iter()
        .filter_map(|c| ctx.his.get(*c))
        .flatten()
        .copied()
        .filter(|t| *t > after)
        .min();
    if let Some(at) = answered {
        return Some(Exit::Answered { at });
    }
    item.due.and_then(|due| {
        let end = day_of(due, ctx.offset) + 86_400;
        (ctx.now >= end).then_some(Exit::Expired { at: end, due })
    })
}

/// When each row last asked something in each conversation: (row, conversation) -> time. A row
/// waits on what its newest asking turn asked, not on what an older turn asked: a turn that asks
/// anew moved on from the last one, and one that still needs an older request asks it again.
pub type Latest = BTreeMap<(String, String), i64>;

/// Each request's asks, by its own row and its repeats' rows: (row, conversation, time).
fn asks_of(item: &Item) -> Vec<(&str, &str, i64)> {
    item.conversation
        .as_deref()
        .map(|c| (item.key.as_str(), c, item.seen_at))
        .into_iter()
        .chain(item.repeats.iter().filter_map(|r| {
            r.conversation
                .as_deref()
                .map(|c| (r.key.as_str(), c, r.seen_at))
        }))
        .collect()
}

/// When each row last asked something in each conversation, among `items`.
pub fn latest_asks<'a>(items: impl IntoIterator<Item = &'a Item>) -> Latest {
    let mut latest = Latest::new();
    for item in items {
        for (key, conv, at) in asks_of(item) {
            let slot = latest
                .entry((key.to_string(), conv.to_string()))
                .or_insert(at);
            *slot = (*slot).max(at);
        }
    }
    latest
}

/// Who still waits on him for `item`, and the front it is on, if anyone does. A chief that lists
/// it names the front, as the board does, whoever waits: the same front never shows twice under
/// the session's word for it and the board's.
pub fn waits_on_him(item: &Item, ctx: &Ctx, latest: &Latest) -> Option<(Who, Option<String>)> {
    // His own reminder waits on him through its day, whoever else speaks.
    if let Some(due) = item.due {
        return (ctx.now < day_of(due, ctx.offset) + 86_400)
            .then_some((Who::Reminder { due }, None));
    }
    let ids: BTreeSet<&str> = std::iter::once(item.id.as_str())
        .chain(item.repeats.iter().map(|r| r.id.as_str()))
        .collect();
    let chief = ctx
        .chiefs
        .iter()
        .filter(|c| ids.contains(c.id.as_str()))
        .filter(|c| ctx.now - c.written_at <= CHIEF_FRESH)
        .max_by_key(|c| c.written_at);
    for (key, conv, at) in asks_of(item) {
        let Some(row) = ctx.rows.iter().find(|r| r.key == key) else {
            continue;
        };
        let Some(line) = &row.line else {
            // No line read since argosd started: what the row asked last, in any conversation,
            // stays his until the row speaks again.
            let newest = latest
                .iter()
                .filter(|((k, _), _)| k == key)
                .max_by_key(|(_, t)| **t);
            if let Some(((_, c), t)) = newest
                && c == conv
                && at + ANSWER_AFTER >= *t
            {
                let who = Who::Unread {
                    name: row.name.clone(),
                    closed: row.closed,
                };
                return Some((who, chief.map(|c| c.front.clone())));
            }
            continue;
        };
        if line.conversation.as_deref() != Some(conv) {
            continue;
        }
        let newest = latest
            .get(&(key.to_string(), conv.to_string()))
            .copied()
            .unwrap_or(at);
        if at + ANSWER_AFTER < newest {
            continue;
        }
        let who = match line.wait.as_deref() {
            Some("ele") => Who::Session {
                name: row.name.clone(),
            },
            Some("central") => Who::Central {
                name: row.name.clone(),
            },
            _ => continue,
        };
        let front = chief
            .map(|c| c.front.clone())
            .or_else(|| line.front.clone());
        return Some((who, front));
    }
    chief.map(|c| {
        (
            Who::Chief {
                sector: c.sector.clone(),
                at: c.written_at,
            },
            Some(c.front.clone()),
        )
    })
}

/// The hour a title gives for itself: "às 17:30", "depois das 22:00", "até 9:00". None for any
/// other number with a colon.
pub fn hour_of(title: &str) -> Option<String> {
    let lower = title.to_lowercase();
    for mark in ["às ", "as ", "depois das ", "até ", "ate "] {
        let mut from = 0;
        while let Some(i) = lower[from..].find(mark) {
            let start = from + i;
            let at_word = start == 0 || !lower[..start].ends_with(|c: char| c.is_alphanumeric());
            let rest = &lower[start + mark.len()..];
            if at_word && let Some(h) = clock(rest) {
                return Some(h);
            }
            from = start + mark.len();
        }
    }
    None
}

/// `h:mm` or `hh:mm` at the start of `text`, as `hh:mm`.
fn clock(text: &str) -> Option<String> {
    let (h, rest) = text.split_once(':')?;
    if h.is_empty() || h.len() > 2 || !h.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let m: String = rest.chars().take(2).collect();
    if m.len() != 2 || !m.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if rest.chars().nth(2).is_some_and(|c| c.is_ascii_digit()) {
        return None;
    }
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

fn entry(item: &Item) -> Entry {
    Entry {
        id: item.id.clone(),
        key: item.key.clone(),
        kind: item.kind,
        title: item.title.clone(),
        commands: item.commands.clone(),
        recommendation: item.recommendation.clone(),
        answer: answer_of(item),
        asked_at: last_asked(item),
    }
}

/// Who still waits on it and under which front, if it stays on his screen; and its exit, if the
/// rule took it off. A chief outweighs his answer; a repeat leaves even so; his keep holds what
/// nobody else waits on.
fn verdict(
    item: &Item,
    ctx: &Ctx,
    open: &BTreeSet<&str>,
    latest: &Latest,
) -> (Option<(Who, Option<String>)>, Option<Exit>) {
    let exit = exit_of(item, ctx, open);
    let waits = waits_on_him(item, ctx, latest);
    let shown = match (&waits, &exit) {
        (_, Some(Exit::Repeated { .. })) => None,
        (Some((who @ Who::Chief { .. }, front)), Some(Exit::Answered { .. }) | None) => {
            Some((who.clone(), front.clone()))
        }
        (Some((who, front)), None) => Some((who.clone(), front.clone())),
        (None, None) => kept(item).map(|at| (Who::Kept { at }, None)),
        _ => None,
    };
    (shown, exit)
}

/// The name of the row that asked it: on the rail, else as it was when it asked.
fn row_name(item: &Item, ctx: &Ctx) -> String {
    ctx.rows
        .iter()
        .find(|r| r.key == item.key)
        .map(|r| r.name.clone())
        .or_else(|| item.session_name.clone())
        .unwrap_or_else(|| item.key.clone())
}

/// When an exit happened, its proof's time.
fn exit_at(exit: &Exit) -> i64 {
    match exit {
        Exit::Answered { at }
        | Exit::Replaced { at, .. }
        | Exit::Repeated { at, .. }
        | Exit::Expired { at, .. } => *at,
    }
}

/// One request the rule took off his screen, with its proof.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Left {
    pub entry: Entry,
    pub exit: Exit,
}

/// What left his screen after `since` (his last look), newest proof first: what nobody waits on
/// any more has no proof, and is only counted.
pub fn left(items: &[Item], ctx: &Ctx, since: i64) -> Vec<Left> {
    let open_items: Vec<&Item> = items
        .iter()
        .filter(|i| i.state == State::Open && !later(i, ctx))
        .collect();
    let open: BTreeSet<&str> = open_items.iter().map(|i| i.id.as_str()).collect();
    let latest = latest_asks(open_items.iter().copied());
    let mut out: Vec<Left> = open_items
        .into_iter()
        .filter_map(|item| match verdict(item, ctx, &open, &latest) {
            (None, Some(exit)) if exit_at(&exit) > since => Some(Left {
                entry: entry(item),
                exit,
            }),
            _ => None,
        })
        .collect();
    out.sort_by_key(|l| std::cmp::Reverse(exit_at(&l.exit)));
    out
}

/// When he last looked at the Hoje of each profile (`~/.argos/today.json`): the window marks it
/// once the lens has been in front for a while.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Looked {
    #[serde(default)]
    pub profiles: BTreeMap<String, i64>,
}

impl Looked {
    pub fn from_json(text: &str) -> Result<Looked, String> {
        serde_json::from_str(text).map_err(|e| e.to_string())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a look serializes")
    }

    /// He looked at `profile`'s Hoje at `at`; never back in time. Whether it moved.
    pub fn mark(&mut self, profile: &str, at: i64) -> bool {
        let mark = self.profiles.entry(profile.to_string()).or_insert(i64::MIN);
        if at > *mark {
            *mark = at;
            true
        } else {
            false
        }
    }

    /// The cut of "desde que você olhou": his last look, else his last message in the profile.
    pub fn since(&self, profile: &str, his_last: Option<i64>) -> Option<i64> {
        self.profiles.get(profile).copied().or(his_last)
    }
}

/// How long a line of "desde que você olhou" may be, in characters.
pub const NEWS_CHARS: usize = 90;

/// How many lines "desde que você olhou" shows at most.
pub const NEWS_MAX: usize = 5;

/// Where a line of "desde que você olhou" comes from: a row's answer to him (a click chooses the
/// row), or what a chief wrote as moved on a board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NewsBy {
    Answer {
        key: String,
    },
    Board {
        sector: String,
    },
    /// A kind a newer argosd sends that this window does not know: the line is dropped, never the
    /// whole `today` message.
    #[serde(other)]
    Other,
}

/// One line of "desde que você olhou": a front and what happened there, in one short sentence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct News {
    pub front: String,
    pub text: String,
    pub at: i64,
    pub by: NewsBy,
}

/// The first sentence of `text`, without marks, cut at a word to fit `NEWS_CHARS` with "…".
pub fn sentence(text: &str) -> String {
    let plain: String = text.chars().filter(|c| !matches!(c, '*' | '`')).collect();
    let words: Vec<&str> = plain.split_whitespace().collect();
    let mut out = String::new();
    for w in words {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
        if w.ends_with(['.', '?', '!']) {
            break;
        }
    }
    clip(out, NEWS_CHARS)
}

/// `text` as it is when it fits `max` characters; else cut at a word, with "…".
fn clip(text: String, max: usize) -> String {
    if text.chars().count() <= max {
        return text;
    }
    let head: String = text.chars().take(max - 1).collect();
    let head = match head.rfind(' ') {
        Some(i) => &head[..i],
        None => head.as_str(),
    };
    format!("{}…", head.trim_end_matches([' ', ',', ';', ':']))
}

/// What happened since his look (`since`), one line per front, newest first, at most `NEWS_MAX`:
/// each answer of a row of the profile he has not seen (its lead, else its first paragraph), named
/// by the board's front that lists the row in `sessoes`, else by the row's front, else by the row;
/// and each board front whose last `andou` moved after it (argosd's `andou_em`, never the time the
/// chief wrote the whole sector again). Only his own questions are in the book (`asks::is_his`), so
/// nothing here is plumbing between sessions.
pub fn news(
    entries: &[&crate::asks::Entry],
    rows: &[Row],
    sheets: &[(String, &crate::board::Sheet)],
    since: i64,
) -> Vec<News> {
    // A row a board's front lists is that front: the chief's title wins, as in "É com você".
    let mut titled: BTreeMap<&str, &str> = BTreeMap::new();
    for (_, sheet) in sheets {
        for f in &sheet.fronts {
            for name in &f.sessions {
                titled.entry(name.as_str()).or_insert(f.title.as_str());
            }
        }
    }
    let mut all: Vec<News> = Vec::new();
    for e in entries {
        let Some(reply) = e.answer.as_ref().filter(|r| r.at > since) else {
            continue;
        };
        let Some(row) = rows.iter().find(|r| r.key == e.key) else {
            continue;
        };
        let lead = match &reply.block {
            Some(b) => b.text.clone(),
            None => crate::asks::first_paragraph(&reply.text),
        };
        let text = sentence(&lead);
        if text.is_empty() {
            continue;
        }
        let front = titled
            .get(row.name.as_str())
            .map(|t| t.to_string())
            .or_else(|| row.line.as_ref().and_then(|l| l.front.clone()))
            .unwrap_or_else(|| row.name.clone());
        all.push(News {
            front,
            text,
            at: reply.at,
            by: NewsBy::Answer { key: e.key.clone() },
        });
    }
    for (sector, sheet) in sheets {
        for f in &sheet.fronts {
            let Some(&at) = sheet.moved_at.get(&f.id) else {
                continue;
            };
            let Some(moved) = f.moved.last().filter(|_| at > since) else {
                continue;
            };
            let text = sentence(moved);
            if text.is_empty() {
                continue;
            }
            all.push(News {
                front: f.title.clone(),
                text,
                at,
                by: NewsBy::Board {
                    sector: sector.clone(),
                },
            });
        }
    }
    all.sort_by_key(|n| std::cmp::Reverse(n.at));
    let mut seen: BTreeSet<String> = BTreeSet::new();
    all.retain(|n| seen.insert(n.front.clone()));
    all.truncate(NEWS_MAX);
    all
}

/// How long a board's front no session of it speaks for counts as moving after its last `andou`.
pub const FRONT_FRESH: i64 = 86_400;

/// One line of "Frentes andando sem você": a board's front that does not wait on him.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrontLine {
    /// The sector's id on the board and the front's id in its sheet: together, the line's
    /// identity. A sheet may hold two fronts of one title (only a repeated id is refused).
    pub sector_id: String,
    pub id: String,
    /// The sector's label, as the company names it.
    pub sector: String,
    pub front: String,
    /// Where it is and what comes (`short_of`).
    pub short: String,
    /// The first row of the front on the rail: a click chooses it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

/// "Frentes andando sem você": the fronts moving, and the count of the stopped and the done today.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fronts {
    pub moving: Vec<FrontLine>,
    pub stopped: usize,
    pub closed: usize,
}

/// A front's line in the Hoje: its `curto`, else its `proximo`, else its `onde`, cut at a word.
pub fn short_of(f: &crate::board::Front) -> String {
    let text = [&f.short, &f.next, &f.at]
        .into_iter()
        .find(|t| !t.trim().is_empty())
        .map(String::as_str)
        .unwrap_or_default();
    let plain: String = text.chars().filter(|c| !matches!(c, '*' | '`')).collect();
    clip(
        plain.split_whitespace().collect::<Vec<_>>().join(" "),
        crate::board::SHORT_MAX,
    )
}

/// "Frentes andando sem você", from the boards of the profile (each with its sector's id and label,
/// in the company's order) and the rows' Estado lines. A front that waits on him is in "É com você" and
/// never here: a line of `mine` names it by its title, or the row that asks him is one of its
/// sessions. The rest is decided by its sessions' last lines: one `andando` and it moves; all
/// `feito`, and it is done (counted when the newest is from `day` on, his midnight); else it is
/// stopped (waiting on others, with a date, free). With no line of a session of it, its last
/// `andou` says: it moves for `FRONT_FRESH` after that, and then it is stopped.
pub fn fronts(
    sheets: &[(String, String, &crate::board::Sheet)],
    rows: &[Row],
    mine: &Mine,
    now: i64,
    day: i64,
) -> Fronts {
    let mut titles: BTreeSet<String> = BTreeSet::new();
    let mut asking: BTreeSet<&str> = BTreeSet::new();
    for g in mine.timed.iter().chain(&mine.untimed) {
        titles.insert(g.front.trim().to_lowercase());
        match &g.who {
            Who::Session { name } | Who::Central { name } | Who::Unread { name, .. } => {
                asking.insert(name.as_str());
            }
            Who::Chief { .. } | Who::Kept { .. } | Who::Reminder { .. } => {}
        }
    }
    let mut out = Fronts::default();
    for (sector_id, sector, sheet) in sheets {
        for f in &sheet.fronts {
            if titles.contains(&f.title.trim().to_lowercase())
                || f.sessions.iter().any(|n| asking.contains(n.as_str()))
            {
                continue;
            }
            let of_it: Vec<&Row> = f
                .sessions
                .iter()
                .filter_map(|n| rows.iter().find(|r| &r.name == n))
                .collect();
            let lines: Vec<&Line> = of_it.iter().filter_map(|r| r.line.as_ref()).collect();
            let moving = if lines.is_empty() {
                sheet
                    .moved_at
                    .get(&f.id)
                    .is_some_and(|&t| now - t < FRONT_FRESH)
            } else if lines.iter().any(|l| l.word == "andando") {
                true
            } else if lines.iter().all(|l| l.word == "feito") {
                if lines.iter().map(|l| l.at).max().is_some_and(|t| t >= day) {
                    out.closed += 1;
                }
                continue;
            } else {
                false
            };
            if !moving {
                out.stopped += 1;
                continue;
            }
            out.moving.push(FrontLine {
                sector_id: sector_id.clone(),
                id: f.id.clone(),
                sector: sector.clone(),
                front: f.title.clone(),
                short: short_of(f),
                key: of_it
                    .iter()
                    .find(|r| !r.closed)
                    .or(of_it.first())
                    .map(|r| r.key.clone()),
            });
        }
    }
    out
}

/// The block "É com você" for a profile's requests.
pub fn mine(items: &[Item], ctx: &Ctx) -> Mine {
    let open_items: Vec<&Item> = items
        .iter()
        .filter(|i| i.state == State::Open && !later(i, ctx))
        .collect();
    let open: BTreeSet<&str> = open_items.iter().map(|i| i.id.as_str()).collect();
    let mut tally = Tally {
        open: open_items.len(),
        ..Tally::default()
    };
    let latest = latest_asks(open_items.iter().copied());
    let mut groups: Vec<Group> = Vec::new();
    for item in open_items {
        let (shown, exit) = verdict(item, ctx, &open, &latest);
        let Some((who, front)) = shown else {
            match exit {
                Some(Exit::Answered { .. }) => tally.answered += 1,
                Some(Exit::Replaced { .. }) => tally.replaced += 1,
                Some(Exit::Repeated { .. }) => tally.repeated += 1,
                Some(Exit::Expired { .. }) | None => tally.nobody += 1,
            }
            continue;
        };
        tally.waiting += 1;
        let front = front.unwrap_or_else(|| match &who {
            Who::Session { name } | Who::Central { name } | Who::Unread { name, .. } => {
                name.clone()
            }
            Who::Chief { sector, .. } => sector.clone(),
            Who::Kept { .. } | Who::Reminder { .. } => row_name(item, ctx),
        });
        // His reminder's hour is its own, on his clock; any other's, what its title says.
        let hour = match item.due {
            Some(due) => Some(hhmm(due, ctx.offset)),
            None => hour_of(&item.title),
        };
        let expired = item
            .due
            .filter(|due| ctx.now >= due + EXPIRED_AFTER)
            .map(|due| hhmm(due, ctx.offset));
        // Each reminder of his is a line of its own, never joined with another request.
        let alone = matches!(who, Who::Reminder { .. });
        match groups
            .iter_mut()
            .find(|g| !alone && g.front == front && !matches!(g.who, Who::Reminder { .. }))
        {
            Some(g) => {
                g.since = g.since.min(item.seen_at);
                g.hour = match (g.hour.take(), hour) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
                g.entries.push(entry(item));
            }
            None => groups.push(Group {
                front,
                who,
                hour,
                since: item.seen_at,
                entries: vec![entry(item)],
                expired,
            }),
        }
    }
    for g in &mut groups {
        g.entries.sort_by_key(|e| e.asked_at);
    }
    let (mut timed, mut untimed): (Vec<Group>, Vec<Group>) =
        groups.into_iter().partition(|g| g.hour.is_some());
    timed.sort_by(|a, b| a.hour.cmp(&b.hour).then(a.since.cmp(&b.since)));
    untimed.sort_by_key(|g| g.since);
    Mine {
        timed,
        untimed,
        tally,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asks::{Block, Entry as AskEntry, Reply};
    use crate::board::{Front as BoardFront, Sheet};
    use serde_json::json;

    fn item(id: &str, key: &str, conv: &str, title: &str, seen_at: i64) -> Item {
        serde_json::from_value(json!({
            "id": id, "key": key, "conversation": conv, "kind": "task", "title": title,
            "body": "", "commands": [], "state": "open", "seen_at": seen_at,
            "arrivals": [], "order": 0
        }))
        .unwrap()
    }

    fn line(word: &str, wait: Option<&str>, conv: &str, front: Option<&str>, at: i64) -> Line {
        Line {
            word: word.into(),
            wait: wait.map(Into::into),
            conversation: Some(conv.into()),
            front: front.map(Into::into),
            at,
            ..Line::default()
        }
    }

    fn row(key: &str, name: &str, line: Option<Line>) -> Row {
        Row {
            closed: false,
            key: key.into(),
            name: name.into(),
            line,
        }
    }

    fn his(pairs: &[(&str, i64)]) -> BTreeMap<String, Vec<i64>> {
        let mut m: BTreeMap<String, Vec<i64>> = BTreeMap::new();
        for (c, t) in pairs {
            m.entry((*c).into()).or_default().push(*t);
        }
        m
    }

    const ID_A: &str = "aaaaaaaaaaaaaaaa";
    const ID_B: &str = "bbbbbbbbbbbbbbbb";

    #[test]
    fn his_message_after_the_ask_answers_it_and_it_leaves() {
        let items = [item(ID_A, "k1", "c1", "Regar a horta", 100)];
        let h = his(&[("c1", 200)]);
        let ctx = Ctx {
            rows: &[],
            chiefs: &[],
            his: &h,
            now: 300,
            offset: 0,
        };
        let m = mine(&items, &ctx);
        assert!(m.timed.is_empty() && m.untimed.is_empty());
        assert_eq!(m.tally.answered, 1);
        assert_eq!(
            exit_of(&items[0], &ctx, &BTreeSet::new()),
            Some(Exit::Answered { at: 200 })
        );
    }

    #[test]
    fn a_message_before_the_ask_or_within_its_seconds_answers_nothing() {
        let items = [item(ID_A, "k1", "c1", "Regar a horta", 100)];
        // Mutation: `t >= seen_at` would take the 103 as an answer.
        let h = his(&[("c1", 90), ("c1", 103), ("c2", 500)]);
        let ctx = Ctx {
            rows: &[],
            chiefs: &[],
            his: &h,
            now: 600,
            offset: 0,
        };
        assert_eq!(exit_of(&items[0], &ctx, &BTreeSet::new()), None);
        assert_eq!(mine(&items, &ctx).tally.nobody, 1);
    }

    #[test]
    fn a_message_in_a_repeats_conversation_answers_the_group() {
        let mut first = item(ID_A, "k1", "c1", "Regar a horta", 100);
        first.repeats = vec![
            serde_json::from_value(json!({
                "id": ID_B, "arrival": "x", "key": "k2", "conversation": "c2",
                "title": "Regar a horta", "seen_at": 150, "by": "relay"
            }))
            .unwrap(),
        ];
        let h = his(&[("c2", 160)]);
        let ctx = Ctx {
            rows: &[],
            chiefs: &[],
            his: &h,
            now: 300,
            offset: 0,
        };
        assert_eq!(
            exit_of(&first, &ctx, &BTreeSet::new()),
            Some(Exit::Answered { at: 160 })
        );
    }

    #[test]
    fn the_row_that_asked_and_waits_on_him_keeps_it() {
        let items = [item(ID_A, "k1", "c1", "Escolher a cor da estufa", 100)];
        let rows = [row(
            "k1",
            "estufa",
            Some(line("esperando", Some("ele"), "c1", Some("a estufa"), 110)),
        )];
        let h = his(&[]);
        let ctx = Ctx {
            rows: &rows,
            chiefs: &[],
            his: &h,
            now: 300,
            offset: 0,
        };
        let m = mine(&items, &ctx);
        assert_eq!(m.untimed.len(), 1);
        assert_eq!(m.untimed[0].front, "a estufa");
        assert_eq!(
            m.untimed[0].who,
            Who::Session {
                name: "estufa".into()
            }
        );
        assert_eq!(m.tally.waiting, 1);
    }

    #[test]
    fn a_step_passed_to_the_central_is_his_with_the_central_named() {
        let items = [item(ID_A, "k1", "c1", "Rodar a linha da feira", 100)];
        let rows = [row(
            "k1",
            "feira",
            Some(line("esperando", Some("central"), "c1", None, 110)),
        )];
        let h = his(&[]);
        let ctx = Ctx {
            rows: &rows,
            chiefs: &[],
            his: &h,
            now: 300,
            offset: 0,
        };
        let m = mine(&items, &ctx);
        assert_eq!(
            m.untimed[0].who,
            Who::Central {
                name: "feira".into()
            }
        );
        // A group with no front written is named by the row.
        assert_eq!(m.untimed[0].front, "feira");
    }

    #[test]
    fn a_row_waiting_in_another_conversation_or_on_someone_else_keeps_nothing() {
        let items = [item(ID_A, "k1", "c1", "Escolher a cor", 100)];
        for l in [
            line("esperando", Some("ele"), "c9", None, 110),
            line("esperando", Some("estufa-2"), "c1", None, 110),
            line("andando", None, "c1", None, 110),
        ] {
            let rows = [row("k1", "estufa", Some(l))];
            let h = his(&[]);
            let ctx = Ctx {
                rows: &rows,
                chiefs: &[],
                his: &h,
                now: 300,
                offset: 0,
            };
            assert_eq!(waits_on_him(&items[0], &ctx, &latest_asks(&items)), None);
        }
    }

    #[test]
    fn the_row_waits_only_while_not_answered() {
        let items = [item(ID_A, "k1", "c1", "Escolher a cor", 100)];
        let rows = [row(
            "k1",
            "estufa",
            Some(line("esperando", Some("ele"), "c1", None, 110)),
        )];
        let h = his(&[("c1", 200)]);
        let ctx = Ctx {
            rows: &rows,
            chiefs: &[],
            his: &h,
            now: 300,
            offset: 0,
        };
        let m = mine(&items, &ctx);
        assert!(m.untimed.is_empty());
        assert_eq!(m.tally.answered, 1);
    }

    #[test]
    fn a_chief_that_lists_it_keeps_it_even_answered_but_not_a_stale_board() {
        let items = [item(ID_A, "k1", "c1", "Contratar o posto da horta?", 100)];
        let h = his(&[("c1", 200)]);
        let fresh = [ChiefAsk {
            id: ID_A.into(),
            sector: "horta".into(),
            front: "Posto da horta".into(),
            written_at: 250,
        }];
        let ctx = Ctx {
            rows: &[],
            chiefs: &fresh,
            his: &h,
            now: 300,
            offset: 0,
        };
        let m = mine(&items, &ctx);
        assert_eq!(m.untimed.len(), 1);
        assert_eq!(
            m.untimed[0].who,
            Who::Chief {
                sector: "horta".into(),
                at: 250
            }
        );
        assert_eq!(m.untimed[0].front, "Posto da horta");
        // Mutation: no freshness test would keep it a day and a second after.
        let ctx = Ctx {
            rows: &[],
            chiefs: &fresh,
            his: &h,
            now: 250 + CHIEF_FRESH + 1,
            offset: 0,
        };
        assert_eq!(mine(&items, &ctx).tally.answered, 1);
    }

    #[test]
    fn a_done_line_of_its_conversation_after_it_replaces_it() {
        let items = [item(ID_A, "k1", "c1", "Escolher a cor", 100)];
        let after = [row(
            "k1",
            "estufa",
            Some(line("feito", None, "c1", None, 200)),
        )];
        let h = his(&[]);
        let ctx = Ctx {
            rows: &after,
            chiefs: &[],
            his: &h,
            now: 300,
            offset: 0,
        };
        assert_eq!(
            exit_of(&items[0], &ctx, &BTreeSet::new()),
            Some(Exit::Replaced {
                at: 200,
                name: "estufa".into()
            })
        );
        let same_turn = [row(
            "k1",
            "estufa",
            Some(line("livre", None, "c1", None, 102)),
        )];
        let ctx = Ctx {
            rows: &same_turn,
            chiefs: &[],
            his: &h,
            now: 300,
            offset: 0,
        };
        assert_eq!(exit_of(&items[0], &ctx, &BTreeSet::new()), None);
        let other = [row(
            "k2",
            "outra",
            Some(line("feito", None, "c2", None, 200)),
        )];
        let ctx = Ctx {
            rows: &other,
            chiefs: &[],
            his: &h,
            now: 300,
            offset: 0,
        };
        assert_eq!(exit_of(&items[0], &ctx, &BTreeSet::new()), None);
    }

    #[test]
    fn a_check_naming_another_open_request_makes_it_a_repeat() {
        let mut a = item(ID_A, "k1", "c1", "Escolher a cor", 100);
        a.checked_at = Some(150);
        a.note = Some(format!("Repetido: é o mesmo pedido {ID_B}."));
        let h = his(&[]);
        let ctx = Ctx {
            rows: &[],
            chiefs: &[],
            his: &h,
            now: 300,
            offset: 0,
        };
        let open: BTreeSet<&str> = [ID_A, ID_B].into();
        assert_eq!(
            exit_of(&a, &ctx, &open),
            Some(Exit::Repeated {
                of: ID_B.into(),
                at: 150
            })
        );
        // A named id that is not open proves nothing.
        assert_eq!(exit_of(&a, &ctx, &[ID_A].into()), None);
        // Without a check, a note is not read.
        a.checked_at = None;
        assert_eq!(exit_of(&a, &ctx, &open), None);
    }

    #[test]
    fn an_hour_in_the_title_goes_first_by_the_hour_the_rest_oldest_first() {
        let items = [
            item(
                "1111111111111111",
                "k1",
                "c1",
                "Testar o notebook depois das 22:00",
                300,
            ),
            item(
                "2222222222222222",
                "k2",
                "c2",
                "Reiniciar o app às 17:30",
                400,
            ),
            item("3333333333333333", "k3", "c3", "Escolher a cor", 200),
            item("4444444444444444", "k4", "c4", "Ler o relatório", 100),
        ];
        let rows: Vec<Row> = ["k1", "k2", "k3", "k4"]
            .iter()
            .enumerate()
            .map(|(n, k)| {
                let c = format!("c{}", n + 1);
                row(k, k, Some(line("esperando", Some("ele"), &c, None, 500)))
            })
            .collect();
        let h = his(&[]);
        let ctx = Ctx {
            rows: &rows,
            chiefs: &[],
            his: &h,
            now: 600,
            offset: 0,
        };
        let m = mine(&items, &ctx);
        let hours: Vec<_> = m.timed.iter().map(|g| g.hour.clone().unwrap()).collect();
        assert_eq!(hours, ["17:30", "22:00"]);
        let fronts: Vec<_> = m.untimed.iter().map(|g| g.front.as_str()).collect();
        assert_eq!(fronts, ["k4", "k3"]);
    }

    #[test]
    fn requests_of_one_front_are_one_line() {
        let items = [
            item(ID_A, "k1", "c1", "Juntar o primeiro", 103),
            item(ID_B, "k1", "c1", "Ver a amostra", 100),
        ];
        let rows = [row(
            "k1",
            "vitrine",
            Some(line("esperando", Some("ele"), "c1", Some("a vitrine"), 300)),
        )];
        let h = his(&[]);
        let ctx = Ctx {
            rows: &rows,
            chiefs: &[],
            his: &h,
            now: 400,
            offset: 0,
        };
        let m = mine(&items, &ctx);
        assert_eq!(m.untimed.len(), 1);
        assert_eq!(m.untimed[0].since, 100);
        let ids: Vec<_> = m.untimed[0].entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, [ID_B, ID_A]);
    }

    #[test]
    fn a_row_waits_on_its_newest_asking_turn_not_an_older_one() {
        let items = [
            item(ID_A, "k1", "c1", "Clicar em Editar na chave", 100),
            item(ID_B, "k1", "c1", "Ligar o pagamento curto", 400),
        ];
        let rows = [row(
            "k1",
            "pagar",
            Some(line("esperando", Some("ele"), "c1", None, 410)),
        )];
        let h = his(&[]);
        let ctx = Ctx {
            rows: &rows,
            chiefs: &[],
            his: &h,
            now: 500,
            offset: 0,
        };
        let m = mine(&items, &ctx);
        assert_eq!(m.untimed.len(), 1);
        let ids: Vec<_> = m.untimed[0].entries.iter().map(|e| e.id.as_str()).collect();
        // Mutation: every request of the row while it waits -> the done clicks of an older turn stay.
        assert_eq!(ids, [ID_B]);
        assert_eq!((m.tally.waiting, m.tally.nobody), (1, 1));
        // Two requests of the same turn are both its newest.
        let same_turn = [
            item(ID_A, "k1", "c1", "Juntar o primeiro", 400),
            item(ID_B, "k1", "c1", "Ver a amostra", 402),
        ];
        assert_eq!(mine(&same_turn, &ctx).tally.waiting, 2);
    }

    #[test]
    fn a_chief_listing_it_names_the_front_even_when_the_row_waits() {
        let items = [item(ID_A, "k1", "c1", "Abrir o PR da fatia A", 100)];
        let rows = [row(
            "k1",
            "ferramenta",
            Some(line(
                "esperando",
                Some("ele"),
                "c1",
                Some("melhorar-a-ferramenta"),
                110,
            )),
        )];
        let chiefs = [ChiefAsk {
            id: ID_A.into(),
            sector: "oficina".into(),
            front: "Cancelar com clareza".into(),
            written_at: 200,
        }];
        let h = his(&[]);
        let ctx = Ctx {
            rows: &rows,
            chiefs: &chiefs,
            his: &h,
            now: 300,
            offset: 0,
        };
        let m = mine(&items, &ctx);
        assert_eq!(m.untimed[0].front, "Cancelar com clareza");
        assert_eq!(
            m.untimed[0].who,
            Who::Session {
                name: "ferramenta".into()
            }
        );
    }

    #[test]
    fn only_open_requests_count() {
        let mut gone = item(ID_A, "k1", "c1", "Regar", 100);
        gone.state = State::Removed;
        let h = his(&[]);
        let ctx = Ctx {
            rows: &[],
            chiefs: &[],
            his: &h,
            now: 300,
            offset: 0,
        };
        assert_eq!(mine(&[gone], &ctx).tally, Tally::default());
    }

    #[test]
    fn hour_of_reads_only_a_clock_after_its_words() {
        assert_eq!(
            hour_of("Reiniciar às 17:30, no iTerm").as_deref(),
            Some("17:30")
        );
        assert_eq!(hour_of("Testar depois das 22:00").as_deref(), Some("22:00"));
        assert_eq!(hour_of("Mandar até 9:00").as_deref(), Some("09:00"));
        assert_eq!(hour_of("Juntar o #12:30 antes"), None);
        assert_eq!(hour_of("Às 25:00 nada"), None);
        assert_eq!(hour_of("Ler as 3 linhas"), None);
        assert_eq!(hour_of("Rodar a linha dela às 10:300"), None);
        assert_eq!(hour_of("Lucas 12:00"), None);
    }

    #[test]
    fn his_look_moves_only_forward_and_reads_back() {
        let mut seen = Looked::default();
        assert!(seen.mark("w", 100));
        // A window behind the clock, or a second one, never moves it back.
        assert!(!seen.mark("w", 90));
        assert!(seen.mark("o", 50));
        let back = Looked::from_json(&seen.to_json()).unwrap();
        assert_eq!(back, seen);
        assert_eq!(back.profiles.get("w"), Some(&100));
        // A file of an older argosd, with nothing, is an empty mark.
        assert_eq!(Looked::from_json("{}").unwrap(), Looked::default());
        assert!(Looked::from_json("[").is_err());
    }

    #[test]
    fn the_cut_is_his_look_else_his_last_message() {
        let mut seen = Looked::default();
        assert_eq!(seen.since("w", None), None);
        assert_eq!(seen.since("w", Some(70)), Some(70));
        seen.mark("w", 120);
        assert_eq!(seen.since("w", Some(70)), Some(120));
        // His message after his look is no cut: he wrote somewhere else, not here.
        assert_eq!(seen.since("w", Some(500)), Some(120));
        assert_eq!(seen.since("o", Some(70)), Some(70));
    }

    #[test]
    fn what_left_after_the_cut_comes_with_its_proof_newest_first() {
        let answered_late = item(ID_A, "k1", "c1", "Regar a horta", 100);
        let answered_early = item(ID_B, "k1", "c2", "Podar a cerca", 100);
        let replaced = item("cccccccccccccccc", "k2", "c3", "Trocar a lona", 100);
        let nobody = item("dddddddddddddddd", "k3", "c4", "Medir o canteiro", 100);
        let mut repeat = item("eeeeeeeeeeeeeeee", "k1", "c5", "Regar de novo", 100);
        repeat.checked_at = Some(260);
        repeat.note = Some(format!("Repetido de {ID_A}."));
        let h = his(&[("c1", 200), ("c2", 140)]);
        let rows = [row(
            "k2",
            "estufa",
            Some(line("feito", None, "c3", None, 230)),
        )];
        let ctx = Ctx {
            rows: &rows,
            chiefs: &[],
            his: &h,
            now: 300,
            offset: 0,
        };
        let items = [answered_late, answered_early, replaced, nobody, repeat];
        let got: Vec<(String, Exit)> = left(&items, &ctx, 150)
            .into_iter()
            .map(|l| (l.entry.id, l.exit))
            .collect();
        assert_eq!(
            got,
            vec![
                (
                    "eeeeeeeeeeeeeeee".into(),
                    Exit::Repeated {
                        of: ID_A.into(),
                        at: 260
                    }
                ),
                (
                    "cccccccccccccccc".into(),
                    Exit::Replaced {
                        at: 230,
                        name: "estufa".into()
                    }
                ),
                (ID_A.into(), Exit::Answered { at: 200 }),
            ]
        );
    }

    #[test]
    fn a_request_he_kept_stays_his_until_it_is_asked_again() {
        let mut kept = item(ID_A, "k1", "c1", "Regar a horta", 100);
        kept.kept_at = Some(250);
        kept.session_name = Some("horta".into());
        let h = his(&[("c1", 200)]);
        let ctx = Ctx {
            rows: &[],
            chiefs: &[],
            his: &h,
            now: 300,
            offset: 0,
        };
        // Answered at 200, and nobody waits: his undo at 250 keeps it on his screen.
        assert_eq!(exit_of(&kept, &ctx, &BTreeSet::new()), None);
        let m = mine(std::slice::from_ref(&kept), &ctx);
        assert_eq!(m.untimed.len(), 1);
        assert_eq!(m.untimed[0].who, Who::Kept { at: 250 });
        assert_eq!(m.untimed[0].front, "horta");
        assert!(left(std::slice::from_ref(&kept), &ctx, 0).is_empty());
        // Asked again after his undo, the rule reads it again: nobody waits, it leaves.
        kept.seen_at = 280;
        let m = mine(&[kept], &ctx);
        assert!(m.untimed.is_empty());
        assert_eq!(m.tally.nobody, 1);
    }

    #[test]
    fn a_row_with_no_estado_read_since_argosd_started_holds_its_newest_ask() {
        // After a restart argosd has read no Estado line yet: "não sei" is not "ninguém".
        let newest = item(ID_A, "k1", "c1", "Escolher a cor", 200);
        let older = item(ID_B, "k1", "c1", "Podar a cerca", 100);
        let other_row = item("cccccccccccccccc", "k9", "c9", "Medir o canteiro", 100);
        let rows = [row("k1", "vitrine", None)];
        let h = his(&[]);
        let ctx = Ctx {
            rows: &rows,
            chiefs: &[],
            his: &h,
            now: 300,
            offset: 0,
        };
        let m = mine(&[newest, older, other_row], &ctx);
        assert_eq!(m.untimed.len(), 1, "{m:?}");
        assert_eq!(
            m.untimed[0].who,
            Who::Unread {
                name: "vitrine".into(),
                closed: false
            }
        );
        assert_eq!(m.untimed[0].front, "vitrine");
        assert_eq!(m.untimed[0].entries[0].id, ID_A);
        // The older turn's ask moved on; a row not on the rail holds nothing.
        assert_eq!((m.tally.waiting, m.tally.nobody), (1, 2));
        // Answered, it leaves even so.
        let h = his(&[("c1", 250)]);
        let ctx = Ctx { his: &h, ..ctx };
        let m = mine(&[item(ID_A, "k1", "c1", "Escolher a cor", 200)], &ctx);
        assert!(m.untimed.is_empty());
        assert_eq!(m.tally.answered, 1);
    }

    #[test]
    fn his_answer_counts_from_the_last_repeat() {
        let mut asked: Item = item(ID_A, "k1", "c1", "Escolher a cor", 100);
        asked.repeats.push(
            serde_json::from_value(json!({
                "id": ID_B, "arrival": "t", "key": "k1", "conversation": "c1",
                "title": "Escolher a cor", "seen_at": 300, "by": "words"
            }))
            .unwrap(),
        );
        let rows = [row(
            "k1",
            "vitrine",
            Some(line("esperando", Some("ele"), "c1", Some("a vitrine"), 310)),
        )];
        let h = his(&[("c1", 200)]);
        let ctx = Ctx {
            rows: &rows,
            chiefs: &[],
            his: &h,
            now: 400,
            offset: 0,
        };
        assert_eq!(exit_of(&asked, &ctx, &BTreeSet::new()), None);
        let m = mine(&[asked], &ctx);
        assert_eq!(m.untimed.len(), 1, "{m:?}");
        assert_eq!(m.tally.waiting, 1);
    }

    #[test]
    fn an_unread_row_holds_only_its_newest_conversation() {
        // Its newest ask is in another conversation, 2 s later: the older one moved on.
        let older_conv = item(ID_A, "k1", "c1", "Escolher a cor", 200);
        let newer_conv = item(ID_B, "k1", "c2", "Podar a cerca", 202);
        let rows = [row("k1", "vitrine", None)];
        let h = his(&[]);
        let ctx = Ctx {
            rows: &rows,
            chiefs: &[],
            his: &h,
            now: 300,
            offset: 0,
        };
        let m = mine(&[older_conv, newer_conv], &ctx);
        let ids: Vec<&str> = m
            .untimed
            .iter()
            .flat_map(|g| g.entries.iter().map(|e| e.id.as_str()))
            .collect();
        assert_eq!(ids, [ID_B]);
        assert_eq!(m.tally.nobody, 1);
    }

    #[test]
    fn a_closed_row_with_no_estado_read_says_it_is_closed() {
        let mut closed = row("k1", "vitrine", None);
        closed.closed = true;
        let rows = [closed];
        let h = his(&[]);
        let ctx = Ctx {
            rows: &rows,
            chiefs: &[],
            his: &h,
            now: 300,
            offset: 0,
        };
        let m = mine(&[item(ID_A, "k1", "c1", "Escolher a cor", 200)], &ctx);
        assert_eq!(
            m.untimed[0].who,
            Who::Unread {
                name: "vitrine".into(),
                closed: true
            }
        );
    }

    #[test]
    fn what_left_counts_from_after_the_cut_and_never_what_a_chief_still_holds() {
        // The cut is his look: a proof at the same second he looked was on his screen.
        let at_cut = item(ID_A, "k1", "c1", "Regar a horta", 100);
        let held = item(ID_B, "k2", "c2", "Podar a cerca", 100);
        let h = his(&[("c1", 150), ("c2", 200)]);
        let chiefs = [ChiefAsk {
            id: ID_B.into(),
            sector: "horta".into(),
            front: "A cerca".into(),
            written_at: 250,
        }];
        let ctx = Ctx {
            rows: &[],
            chiefs: &chiefs,
            his: &h,
            now: 300,
            offset: 0,
        };
        // Answered after the cut, but the chief still asks for it: it stays, it did not leave.
        assert!(left(&[at_cut, held], &ctx, 150).is_empty());
    }

    #[test]
    fn his_keep_at_the_same_second_as_the_ask_still_holds() {
        let mut kept = item(ID_A, "k1", "c1", "Regar a horta", 100);
        kept.kept_at = Some(100);
        let h = his(&[("c1", 200)]);
        let ctx = Ctx {
            rows: &[],
            chiefs: &[],
            his: &h,
            now: 300,
            offset: 0,
        };
        assert_eq!(exit_of(&kept, &ctx, &BTreeSet::new()), None);
    }

    fn asked(key: &str, at: i64, answer: Option<(&str, i64, Option<&str>)>) -> AskEntry {
        AskEntry {
            id: format!("{key}-{at}"),
            key: key.into(),
            conversation: "c1".into(),
            text: "como está?".into(),
            cut: false,
            at,
            answer: answer.map(|(text, at, block)| Reply {
                text: text.into(),
                at,
                block: block.map(|b| Block {
                    label: "Achado".into(),
                    text: b.into(),
                }),
            }),
        }
    }

    fn front(title: &str, moved: &[&str], sessions: &[&str]) -> BoardFront {
        BoardFront {
            id: title.to_string(),
            title: title.to_string(),
            at: "andando".into(),
            moved: moved.iter().map(|m| m.to_string()).collect(),
            next: String::new(),
            short: String::new(),
            his: Vec::new(),
            sessions: sessions.iter().map(|s| s.to_string()).collect(),
            numbers: Vec::new(),
        }
    }

    /// A sector's board written at `at`, where every front with an `andou` moved then.
    fn sheet(at: i64, fronts: &[(&str, &[&str])]) -> Sheet {
        let fronts: Vec<BoardFront> = fronts.iter().map(|(t, m)| front(t, m, &[])).collect();
        let moved_at = fronts
            .iter()
            .filter(|f| !f.moved.is_empty())
            .map(|f| (f.id.clone(), at))
            .collect();
        Sheet {
            at,
            by: "chefe".into(),
            fronts,
            moved_at,
        }
    }

    #[test]
    fn an_answer_he_has_not_seen_comes_as_its_lead_in_one_short_sentence() {
        let rows = [
            row(
                "k1",
                "estufa",
                Some(line("andando", None, "c1", Some("a estufa"), 10)),
            ),
            row("k2", "feira", None),
        ];
        let long = "A lona chegou e foi medida na parede norte inteira, com sobra de dois metros para a porta e para o canteiro novo. Depois o resto.";
        let entries = [
            asked("k1", 100, Some(("Texto.", 200, Some("A lona chegou.")))),
            asked("k2", 100, Some((long, 210, None))),
            // Before his look, and with no answer: nothing new.
            asked("k2", 50, Some(("Velho.", 140, None))),
            asked("k2", 220, None),
            // A row of another profile.
            asked("k9", 100, Some(("De fora.", 230, None))),
        ];
        let refs: Vec<&AskEntry> = entries.iter().collect();
        let got = news(&refs, &rows, &[], 150);
        assert_eq!(
            got.iter()
                .map(|n| (n.front.as_str(), n.text.as_str(), n.at))
                .collect::<Vec<_>>(),
            vec![
                (
                    "feira",
                    "A lona chegou e foi medida na parede norte inteira, com sobra de dois metros para a…",
                    210
                ),
                ("a estufa", "A lona chegou.", 200),
            ]
        );
        assert!(got.iter().all(|n| n.text.chars().count() <= NEWS_CHARS));
        assert_eq!(got[1].by, NewsBy::Answer { key: "k1".into() });
    }

    #[test]
    fn a_board_written_after_his_look_brings_what_moved_one_line_per_front_at_most_five() {
        let rows = [row(
            "k1",
            "estufa",
            Some(line("andando", None, "c1", Some("Lona"), 10)),
        )];
        let entries = [asked("k1", 100, Some(("Pronto.", 300, None)))];
        let refs: Vec<&AskEntry> = entries.iter().collect();
        let fresh = sheet(
            250,
            &[
                ("Lona", &["Medida a parede.", "Comprada a lona."]),
                ("Regador", &["Sensor ligado."]),
                ("Parada", &[]),
            ],
        );
        let old = sheet(100, &[("Cerca", &["Podada."])]);
        let many = sheet(
            260,
            &[
                ("A", &["a."]),
                ("B", &["b."]),
                ("C", &["c."]),
                ("D", &["d."]),
            ],
        );
        let sheets = [("horta".to_string(), &fresh), ("velho".to_string(), &old)];
        let got = news(&refs, &rows, &sheets, 150);
        // The row's answer and the board name the same front: one line, the newest.
        assert_eq!(
            got.iter()
                .map(|n| (n.front.as_str(), n.text.as_str()))
                .collect::<Vec<_>>(),
            vec![("Lona", "Pronto."), ("Regador", "Sensor ligado.")]
        );
        assert_eq!(
            got[1].by,
            NewsBy::Board {
                sector: "horta".into()
            }
        );
        let sheets = [("horta".to_string(), &fresh), ("mais".to_string(), &many)];
        assert_eq!(news(&refs, &rows, &sheets, 150).len(), NEWS_MAX);
    }

    #[test]
    fn a_short_sentence_is_the_first_one_cut_at_a_word() {
        assert_eq!(sentence("Feito. E depois mais."), "Feito.");
        assert_eq!(sentence("Saiu o #258? Sim."), "Saiu o #258?");
        assert_eq!(sentence("  **Pronto** o `make`  "), "Pronto o make");
        assert_eq!(sentence("v1.2 subiu"), "v1.2 subiu");
        let cut = sentence(&"palavra ".repeat(30));
        assert!(
            cut.ends_with('…') && cut.chars().count() <= NEWS_CHARS,
            "{cut}"
        );
    }

    #[test]
    fn a_board_rewritten_after_his_look_brings_only_the_fronts_whose_andou_moved_after_it() {
        let mut fresh = sheet(
            250,
            &[
                ("Lona", &["Medida a parede."]),
                ("Regador", &["Sensor ligado."]),
            ],
        );
        // The chief wrote the whole sector again: the lona's andou is the one of 100.
        fresh.moved_at.insert("Lona".into(), 100);
        let sheets = [("horta".to_string(), &fresh)];
        let got = news(&[], &[], &sheets, 150);
        assert_eq!(
            got.iter()
                .map(|n| (n.front.as_str(), n.at))
                .collect::<Vec<_>>(),
            vec![("Regador", 250)]
        );
        // A board written before the stamp says nothing of when a front moved: no line.
        let mut bare = sheet(250, &[("Cerca", &["Podada."])]);
        bare.moved_at.clear();
        assert!(news(&[], &[], &[("velho".to_string(), &bare)], 150).is_empty());
    }

    #[test]
    fn a_row_a_board_front_lists_is_that_front_one_line_by_its_title() {
        let rows = [row(
            "k1",
            "lona-app",
            Some(line("andando", None, "c1", Some("lona"), 10)),
        )];
        let entries = [asked("k1", 100, Some(("Pronto.", 300, None)))];
        let refs: Vec<&AskEntry> = entries.iter().collect();
        let board = |at: i64| Sheet {
            at,
            by: "chefe".into(),
            fronts: vec![front(
                "A lona da estufa",
                &["Comprada a lona."],
                &["lona-app"],
            )],
            moved_at: BTreeMap::from([("A lona da estufa".to_string(), at)]),
        };
        for at in [250, 100] {
            let b = board(at);
            let got = news(&refs, &rows, &[("horta".to_string(), &b)], 150);
            assert_eq!(
                got.iter()
                    .map(|n| (n.front.as_str(), n.text.as_str()))
                    .collect::<Vec<_>>(),
                vec![("A lona da estufa", "Pronto.")],
                "board written at {at}"
            );
        }
    }

    #[test]
    fn an_answer_from_before_his_look_is_not_news_even_alone_in_its_front() {
        let rows = [row("k2", "feira", None)];
        let entries = [asked("k2", 50, Some(("Velho.", 140, None)))];
        let refs: Vec<&AskEntry> = entries.iter().collect();
        assert!(news(&refs, &rows, &[], 150).is_empty());
    }

    #[test]
    fn an_andou_of_only_marks_takes_no_place() {
        let fresh = sheet(250, &[("Vazia", &["** `` **"]), ("Cheia", &["Andou."])]);
        let got = news(&[], &[], &[("horta".to_string(), &fresh)], 150);
        assert_eq!(
            got.iter().map(|n| n.front.as_str()).collect::<Vec<_>>(),
            vec!["Cheia"]
        );
    }

    #[test]
    fn a_line_from_a_kind_this_window_does_not_know_still_reads() {
        let by: NewsBy = serde_json::from_value(json!({"kind": "novo", "x": 1})).unwrap();
        assert_eq!(by, NewsBy::Other);
    }

    /// A board's front with its sessions, its `proximo` and `curto`, whose last `andou` moved at `moved`.
    fn board_front(title: &str, sessions: &[&str], next: &str, short: &str) -> BoardFront {
        BoardFront {
            next: next.into(),
            short: short.into(),
            ..front(title, &["Andou."], sessions)
        }
    }

    fn board(at: i64, fronts: Vec<BoardFront>, moved: &[(&str, i64)]) -> Sheet {
        Sheet {
            at,
            by: "chefe".into(),
            fronts,
            moved_at: moved.iter().map(|(id, t)| (id.to_string(), *t)).collect(),
        }
    }

    const DAY: i64 = 1_000_000;
    const NOW: i64 = DAY + 50_000;

    #[test]
    fn a_front_moving_without_him_is_one_line_by_sector_and_the_rest_is_counted() {
        let rows = [
            row(
                "k1",
                "loja-app",
                Some(line("andando", None, "c1", Some("vitrine"), NOW - 60)),
            ),
            row(
                "k2",
                "horta-app",
                Some(line(
                    "esperando",
                    Some("fora: o fornecedor"),
                    "c2",
                    None,
                    NOW - 60,
                )),
            ),
            row(
                "k3",
                "feira-app",
                Some(line("feito", None, "c3", None, DAY + 100)),
            ),
            row(
                "k4",
                "cerca-app",
                Some(line("feito", None, "c4", None, DAY - 100)),
            ),
        ];
        let loja = board(
            NOW - 100,
            vec![
                board_front(
                    "Vitrine",
                    &["loja-app"],
                    "o ok dele",
                    "fotos no ar → o ok dele",
                ),
                board_front("Estufa", &["horta-app"], "a lona", ""),
            ],
            &[],
        );
        let feira = board(
            NOW - 100,
            vec![
                board_front("Feira", &["feira-app"], "", ""),
                board_front("Cerca", &["cerca-app"], "", ""),
                // No session of it speaks: the time its andou moved says.
                board_front("Planilha", &[], "somar as notas", ""),
                board_front("Arquivo", &[], "guardar", ""),
            ],
            &[
                ("Planilha", NOW - 3_600),
                ("Arquivo", NOW - 3 * FRONT_FRESH),
            ],
        );
        let sheets = [
            ("loja".to_string(), "A loja".to_string(), &loja),
            ("feira".to_string(), "A feira".to_string(), &feira),
        ];
        let got = fronts(&sheets, &rows, &Mine::default(), NOW, DAY);
        assert_eq!(
            got.moving
                .iter()
                .map(|l| (
                    l.sector.as_str(),
                    l.front.as_str(),
                    l.short.as_str(),
                    l.key.as_deref()
                ))
                .collect::<Vec<_>>(),
            vec![
                ("A loja", "Vitrine", "fotos no ar → o ok dele", Some("k1")),
                ("A feira", "Planilha", "somar as notas", None),
            ]
        );
        // Stopped: the estufa waits on others, the arquivo has not moved for days. Done today: the
        // feira. The cerca was done before today: no longer counted.
        assert_eq!((got.stopped, got.closed), (2, 1));
    }

    #[test]
    fn two_fronts_of_one_title_in_a_sector_are_two_lines_each_with_its_ids() {
        let mut a = board_front("Vitrine", &[], "as fotos", "");
        a.id = "vitrine-1".into();
        let mut b = board_front("Vitrine", &[], "a placa", "");
        b.id = "vitrine-2".into();
        let loja = board(
            NOW - 100,
            vec![a, b],
            &[("vitrine-1", NOW - 60), ("vitrine-2", NOW - 60)],
        );
        // Another sector with the same label and a front of the same title and id.
        let feira = board(
            NOW - 100,
            vec![board_front("Vitrine", &[], "", "")],
            &[("Vitrine", NOW - 60)],
        );
        let sheets = [
            ("loja".to_string(), "A loja".to_string(), &loja),
            ("feira".to_string(), "A loja".to_string(), &feira),
        ];
        let got = fronts(&sheets, &[], &Mine::default(), NOW, DAY);
        assert_eq!(
            got.moving
                .iter()
                .map(|l| (l.sector_id.as_str(), l.id.as_str(), l.front.as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("loja", "vitrine-1", "Vitrine"),
                ("loja", "vitrine-2", "Vitrine"),
                ("feira", "Vitrine", "Vitrine"),
            ]
        );
    }

    #[test]
    fn a_front_that_waits_on_him_is_left_to_the_block_above() {
        let rows = [
            row(
                "k1",
                "loja-app",
                Some(line("andando", None, "c1", None, NOW - 60)),
            ),
            row(
                "k2",
                "horta-app",
                Some(line("andando", None, "c2", None, NOW - 60)),
            ),
            row(
                "k3",
                "feira-app",
                Some(line("andando", None, "c3", None, NOW - 60)),
            ),
        ];
        let sheet = board(
            NOW - 100,
            vec![
                board_front("Vitrine", &["loja-app"], "o ok", ""),
                board_front("Estufa", &["horta-app"], "a lona", ""),
                board_front("Feira", &["feira-app"], "a banca", ""),
            ],
            &[],
        );
        let group = |front: &str, who: Who| Group {
            front: front.into(),
            who,
            hour: None,
            since: 0,
            entries: Vec::new(),
            expired: None,
        };
        let mine = Mine {
            timed: vec![group(
                "Vitrine",
                Who::Chief {
                    sector: "loja".into(),
                    at: NOW,
                },
            )],
            untimed: vec![group(
                "estufa",
                Who::Session {
                    name: "horta-app".into(),
                },
            )],
            tally: Tally::default(),
        };
        let got = fronts(
            &[("loja".to_string(), "A loja".to_string(), &sheet)],
            &rows,
            &mine,
            NOW,
            DAY,
        );
        // By its title, and by the row that asks him: each front shows in one block only.
        assert_eq!(
            got.moving
                .iter()
                .map(|l| l.front.as_str())
                .collect::<Vec<_>>(),
            vec!["Feira"]
        );
        assert_eq!((got.stopped, got.closed), (0, 0));
    }

    #[test]
    fn a_fronts_short_line_is_its_curto_else_its_next_else_where_it_is_cut_at_a_word() {
        let mut f = board_front("Vitrine", &[], "o ok dele", "fotos no ar → o ok dele");
        assert_eq!(short_of(&f), "fotos no ar → o ok dele");
        f.short.clear();
        assert_eq!(short_of(&f), "o ok dele");
        f.next = "**Ler** as partidas de hoje e de ontem, com o painel aberto, antes de dizer o que mudou no Passe".into();
        let cut = short_of(&f);
        assert!(
            cut.ends_with('…')
                && cut.chars().count() <= crate::board::SHORT_MAX
                && !cut.contains('*'),
            "{cut}"
        );
        f.next.clear();
        assert_eq!(short_of(&f), "andando");
    }

    const OFF: i64 = -3 * 3600;

    /// His midnight on the day of `at`, in his clock.
    fn his_day(at: i64) -> i64 {
        crate::morning::day_start(at, OFF, 0)
    }

    fn reminder(id: &str, title: &str, seen_at: i64, due: i64) -> Item {
        let mut i = item(id, "k1", "c1", title, seen_at);
        i.due = Some(due);
        i
    }

    #[test]
    fn his_reminder_shows_by_its_hour_on_its_day_only() {
        let day = his_day(1_796_150_000);
        let now = day + 15 * 3600;
        let rows = [row(
            "k1",
            "oficina",
            Some(line("andando", None, "c1", None, now - 60)),
        )];
        let items = [
            reminder(
                "r1",
                "Testar o app no notebook",
                now - 3600,
                day + 17 * 3600 + 1800,
            ),
            reminder(
                "r2",
                "Ligar para o fornecedor",
                now - 3600,
                day + 86_400 + 9 * 3600,
            ),
        ];
        let his = BTreeMap::new();
        let ctx = |now: i64| Ctx {
            rows: &rows,
            chiefs: &[],
            his: &his,
            now,
            offset: OFF,
        };
        let m = mine(&items, &ctx(now));
        assert_eq!(
            m.timed
                .iter()
                .map(|g| (g.hour.as_deref(), g.entries[0].id.as_str()))
                .collect::<Vec<_>>(),
            vec![(Some("17:30"), "r1")]
        );
        assert_eq!(
            m.timed[0].who,
            Who::Reminder {
                due: day + 17 * 3600 + 1800
            }
        );
        assert!(m.untimed.is_empty());
        // Tomorrow's is not open yet: it shows tomorrow, by its hour.
        assert_eq!(m.tally.open, 1);
        // His day turns at his midnight, not at the UTC one: at 22:00 his (01:00 UTC, already
        // tomorrow there) tomorrow's is still neither on screen nor in the count.
        let night = mine(&items, &ctx(day + 22 * 3600));
        assert_eq!(
            night
                .timed
                .iter()
                .map(|g| g.entries[0].id.as_str())
                .collect::<Vec<_>>(),
            vec!["r1"]
        );
        assert_eq!(night.tally.open, 1);
        // At his midnight it is.
        let midnight = mine(&items[1..], &ctx(day + 86_400));
        assert_eq!(midnight.timed[0].entries[0].id, "r2");
        assert_eq!(midnight.tally.open, 1);
        let tomorrow = mine(&items[1..], &ctx(day + 86_400 + 8 * 3600));
        assert_eq!(tomorrow.timed[0].hour.as_deref(), Some("09:00"));
    }

    #[test]
    fn a_reminder_an_hour_past_says_it_expired_and_leaves_the_next_day() {
        let day = his_day(1_796_150_000);
        let due = day + 10 * 3600;
        let rows = [row("k1", "oficina", None)];
        let items = [reminder("r1", "Mandar a proposta", day + 8 * 3600, due)];
        let his = BTreeMap::new();
        let ctx = |now: i64| Ctx {
            rows: &rows,
            chiefs: &[],
            his: &his,
            now,
            offset: OFF,
        };
        assert_eq!(mine(&items, &ctx(due + 3599)).timed[0].expired, None);
        assert_eq!(
            mine(&items, &ctx(due + 3600 + 60)).timed[0]
                .expired
                .as_deref(),
            Some("10:00")
        );
        // The next day it is off his screen, and left at his midnight: "venceu ontem às 10:00".
        let next = ctx(day + 86_400 + 9 * 3600);
        let m = mine(&items, &next);
        assert!(m.timed.is_empty() && m.untimed.is_empty(), "{m:?}");
        assert_eq!(
            left(&items, &next, day + 20 * 3600)
                .into_iter()
                .map(|l| l.exit)
                .collect::<Vec<_>>(),
            vec![Exit::Expired {
                at: day + 86_400,
                due
            }]
        );
    }

    #[test]
    fn a_reminder_leaves_by_his_answer_after_its_hour_never_before() {
        let day = his_day(1_796_150_000);
        let due = day + 10 * 3600;
        let rows = [row("k1", "oficina", None)];
        let items = [reminder("r1", "Mandar a proposta", day + 8 * 3600, due)];
        let early = his(&[("c1", day + 9 * 3600)]);
        let ctx = Ctx {
            rows: &rows,
            chiefs: &[],
            his: &early,
            now: due + 600,
            offset: OFF,
        };
        assert_eq!(mine(&items, &ctx).timed.len(), 1);
        let after = his(&[("c1", day + 9 * 3600), ("c1", due + 300)]);
        let ctx = Ctx { his: &after, ..ctx };
        let m = mine(&items, &ctx);
        assert!(m.timed.is_empty());
        assert_eq!(m.tally.answered, 1);
    }
}
