//! `pending`: Argos's own requests, the "Para você" and "Decisão sua" a session wrote, kept until
//! he takes each off (spec 2026-11-17-argos-app-com-plugins §4.3). Only he takes one off; an agent
//! only checks it, with a note. The daemon keeps the list on disk; this is the rule.

use std::collections::{HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::answer;
use crate::repeats::{self, Words};

/// A proof for a request that is no Para você an agent checked (the duck-os's `prove`).
pub const ONLY_CHECKED: &str = "Só um Para você conferido sai por prova.";
/// A proof in which nothing the note cites held, and no file or time is cited.
pub const NOT_CONFIRMED: &str = "A prova não confere: nenhum PR ou commit citado foi confirmado.";

pub const UNKNOWN: &str = "Esse pedido não existe mais.";
/// Parting one that went under no other (the duck-os's "esse pedido não é repetido").
pub const NOT_A_REPEAT: &str = "Esse pedido não é repetido.";
/// Characters a check's note may have.
pub const NOTE_MAX: usize = 500;
pub const NOTE_TOO_LONG: &str = "A nota passa de 500 caracteres.";
/// A check of one that already left his list.
pub const LEFT: &str = "Esse pedido já saiu da lista.";
/// Days a request stays in the fold before it is taken off, the duck-os's `RETENTION`
/// (`backend/app/terminal/common.py`).
pub const FOLD_DAYS: i64 = 14;

/// What a check did with the request it named.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Settled {
    /// It left his list, into the fold.
    Left,
    /// It cites a PR or a commit, for the session's `gh` to confirm (`prove_in`): it stays checked
    /// until then.
    Waits,
    /// It proves nothing the Argos reads: it stays checked, for him to take off.
    Stays,
}

/// What a check's note proves for a request of `kind` (the duck-os's `_settle`).
/// A note longer than a check takes today (`NOTE_MAX`), kept on disk from before, is read as no
/// proof, and so is one a pattern cannot read (`proof::Unread`): the cost of a read stays bounded.
pub fn settles(kind: Kind, note: &str) -> Settled {
    if note.chars().count() > NOTE_MAX {
        return Settled::Stays;
    }
    match kind {
        // A decision leaves only with his answer (`proof::answer`).
        Kind::Decision => match crate::proof::answer(note) {
            Ok(true) => Settled::Left,
            _ => Settled::Stays,
        },
        Kind::Task => match crate::proof::read(note) {
            Ok(p) if !p.needs.is_empty() => Settled::Waits,
            Ok(p) if p.plain => Settled::Left,
            _ => Settled::Stays,
        },
    }
}

/// A request's commands as the duck-os's `_command_set`: each squeezed, in no order.
fn command_set(commands: &[String]) -> std::collections::BTreeSet<String> {
    commands
        .iter()
        .map(|c| c.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}
/// How long after he took one off it can be put back.
pub const RESTORE_SECS: i64 = 10;

/// A Para você is a task, a Decisão sua a decision.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Task,
    Decision,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Open,
    Removed,
    /// An agent's check with a proof took it off his list, into the fold "Saiu porque foi feito"
    /// (the duck-os's `CLEARED`).
    Cleared,
}

/// A request as a session's terminal showed it: what the window reports.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    /// The row of the rail.
    pub key: String,
    /// The Claude Code conversation, when the row knows it yet.
    #[serde(default)]
    pub conversation: Option<String>,
    pub kind: Kind,
    /// Its first sentence.
    pub title: String,
    /// Its other paragraphs, one per line.
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub commands: Vec<String>,
    /// The profile its row is of as it is seen, filled by the argosd from the table (the window
    /// sends none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<AskedIn>,
    /// The name of its row on the rail, filled by the argosd as `profile` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A request kept: what it said, its state and his or an agent's marks on it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub key: String,
    #[serde(default)]
    pub conversation: Option<String>,
    pub kind: Kind,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub commands: Vec<String>,
    pub state: State,
    pub seen_at: i64,
    #[serde(default)]
    pub removed_at: Option<i64>,
    /// What an agent saw that says it was done (`argos_pending_check`).
    #[serde(default)]
    pub note: Option<String>,
    /// When the note came.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<i64>,
    /// The row whose session checked it, when the check said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_by: Option<String>,
    /// When a proof took it into the fold (`State::Cleared`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleared_at: Option<i64>,
    /// The group a repeat left alone on a proof, for his undo to put it back under its first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_from: Option<LeftFrom>,
    /// The arrivals by turn that landed on it (`arrival_id`): the same turn again is no news.
    #[serde(default)]
    pub arrivals: Vec<String>,
    /// A decision's recommendation as the duck-os card reads it, from the turn's markdown
    /// (`answer::Asked`); none for one the window saw, whose first line of body is read instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommendation: Option<String>,
    /// How the window words his answer to it (`answer_of`): only in the message to the window,
    /// filled as it is sent, never in the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<Answer>,
    /// The requests asked again that joined it, oldest first (`arrive_among`): his line shows
    /// them as one, and each keeps what it said, to stand on its own again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repeats: Vec<Repeat>,
    /// Its place in the answer it came in (`answer::Asked::order`), for two of one turn to keep
    /// the order the answer gave them, as the duck-os's `block_order`; 0 for one the window saw.
    #[serde(default)]
    pub order: u32,
    /// The profile of the row that asked it, as it was asked (the duck-os's `TerminalJob.profile`):
    /// a list reads it, and a change of the table never moves it to another profile. None for
    /// one kept before the field, read by its row's profile now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<AskedIn>,
    /// The name its row had on the rail when it was asked (the duck-os's `session_title`): the
    /// window names it so once the row has left the rail. None for one kept before the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_name: Option<String>,
    /// When he put it back on the Hoje after the rule took it off (`keep`): it stays his until it
    /// is asked again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_at: Option<i64>,
    /// His reminder's time (`argos_remind` with `dele`), in Unix seconds: the Hoje shows it by
    /// this hour on its day only, and a proof counts only after it. None for every other request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<i64>,
}

/// A request that repeats an open one, kept under it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Repeat {
    pub id: String,
    /// Its arrival by turn (`arrival_id`): the same turn again is no news.
    pub arrival: String,
    pub key: String,
    #[serde(default)]
    pub conversation: Option<String>,
    /// Its own kind: a relay joins whatever kind it names, as the duck-os's `_relayed_first`. A
    /// repeat kept before it had one reads as its first's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub commands: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommendation: Option<String>,
    pub seen_at: i64,
    /// Its place in its answer, as `Item::order`.
    #[serde(default)]
    pub order: u32,
    pub by: Joined,
    /// The profile of the row that asked it, as `Item::profile`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<AskedIn>,
    /// The name its row had when it asked, as `Item::session_name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_name: Option<String>,
}

/// The group a repeat left by a proof: its first and how it had joined.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LeftFrom {
    pub first: String,
    pub by: Joined,
}

/// How a repeat was found, as the duck-os's `joined_by`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Joined {
    /// The block named the id of the one it repeats.
    Relay,
    /// Its words are the other's (`repeats::same_request`).
    Words,
}

/// The profile a request was asked in, as the duck-os keeps it (`profiles.canonical`): the
/// default, whatever its id is now, or another profile by its id. A request asked in the default
/// with no table of profiles is still the default's when the first table names it otherwise, or
/// when the default is renamed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AskedIn {
    Default,
    Named(String),
}

impl AskedIn {
    /// The profile `cwd` is of in `table` (the default with no table: `ProfileTable::default`).
    pub fn of(table: &crate::profile::ProfileTable, cwd: &str) -> AskedIn {
        let id = table.of(cwd);
        if id == table.default_id() {
            AskedIn::Default
        } else {
            AskedIn::Named(id.to_string())
        }
    }
}

/// What a request of a row may repeat besides its own row's: the duck-os joins across the
/// sessions of a profile, never across profiles or clients.
#[derive(Clone, Debug, Default)]
pub struct Near {
    /// The rows whose open requests it may join, its own among them.
    pub rows: HashSet<String>,
    /// The words projects are named by (`repeats::names`).
    pub names: Words,
    /// The profile of the row that asks, kept on each request it asks (`Item::profile`).
    pub profile: Option<AskedIn>,
    /// The id the table gives the default now: a request kept as `Named` with it is the
    /// default's (`canon`), so it joins only a request of the profile the row asks in now.
    pub default: Option<String>,
    /// The name of the row that asks on the rail, kept on each request it asks
    /// (`Item::session_name`), filled by the argosd.
    pub name: Option<String>,
}

/// The folder each client has its own under, as the duck-os's `CLIENTS`: a request of one
/// client's folder never repeats one of another's, nor one of the rest.
const CLIENTS: &str = "/negocios/clientes/";

/// The client of the folder that holds them all: a name no folder can have, since what is
/// opened there may be any of them (the duck-os's `CLIENTS_ROOT`).
const CLIENTS_ROOT: &str = "/";

/// The client a folder is of: the part right after `CLIENTS`, the folder of them all a client of
/// its own, or none outside them (the duck-os's `client_of`).
pub fn client_of(folder: &str) -> Option<&str> {
    use std::path::is_separator;
    // Where `\` separates too (Windows), the folder is read with each separator as `/`: one byte
    // for one, so a place in it is the same place in `folder`. On Unix only `/` separates, and the
    // folder is read as written.
    let read: std::borrow::Cow<str> = if folder.chars().any(|c| c != '/' && is_separator(c)) {
        folder
            .chars()
            .map(|c| if is_separator(c) { '/' } else { c })
            .collect::<String>()
            .into()
    } else {
        folder.into()
    };
    let at = read
        .find(CLIENTS)
        .map(|at| at + CLIENTS.len())
        .or_else(|| {
            // The folder that holds them all, written without its last slash.
            read.ends_with(&CLIENTS[..CLIENTS.len() - 1])
                .then_some(read.len())
        })?;
    let name = folder[at..].split(is_separator).next().unwrap_or("");
    Some(if name.is_empty() { CLIENTS_ROOT } else { name })
}

/// The rows of the rail with the profile each is of now (`AskedIn::of`), and the id the table
/// gives the default now. A profile kept as `Named` with that id is the default's: the duck-os
/// compares a stored profile against the default of now (`profiles.same`, `where`), and a
/// stored value never changes, so a request goes back with the default when it moves back.
#[derive(Clone, Copy, Debug)]
pub struct Rail<'a> {
    pub rows: &'a [(&'a str, AskedIn)],
    /// None: no profile's id is the default's (`view`, and the rows a test names).
    pub default: Option<&'a str>,
}

impl<'a> From<&'a [(&'a str, AskedIn)]> for Rail<'a> {
    fn from(rows: &'a [(&'a str, AskedIn)]) -> Rail<'a> {
        Rail {
            rows,
            default: None,
        }
    }
}

impl<'a, const N: usize> From<&'a [(&'a str, AskedIn); N]> for Rail<'a> {
    fn from(rows: &'a [(&'a str, AskedIn); N]) -> Rail<'a> {
        Rail::from(&rows[..])
    }
}

impl<'a> From<&'a Vec<(&'a str, AskedIn)>> for Rail<'a> {
    fn from(rows: &'a Vec<(&'a str, AskedIn)>) -> Rail<'a> {
        Rail::from(&rows[..])
    }
}

/// Each row of the rail, by key, with the profile it is of now, and the default's id now.
struct Of<'a> {
    rows: HashMap<&'a str, &'a AskedIn>,
    default: Option<&'a str>,
}

static DEFAULT: AskedIn = AskedIn::Default;

/// A profile as the default of now reads it: `Named` with the default's id is `Default`.
fn canon<'a>(p: &'a AskedIn, default: Option<&str>) -> &'a AskedIn {
    match p {
        AskedIn::Named(id) if default == Some(id.as_str()) => &DEFAULT,
        p => p,
    }
}

fn rail_of<'a>(rail: Rail<'a>) -> Of<'a> {
    Of {
        rows: rail.rows.iter().map(|(k, p)| (*k, p)).collect(),
        default: rail.default,
    }
}

/// The profile a request or a repeat was asked in: the one it keeps or, kept before the field,
/// its row's now (`of`).
fn asked<'a>(stored: &'a Option<AskedIn>, row: &str, of: &Of<'a>) -> Option<&'a AskedIn> {
    stored
        .as_ref()
        .map(|p| canon(p, of.default))
        .or_else(|| of.rows.get(row).copied())
}

/// A group's profile: its first's or, for one kept before the field with that row off the rail,
/// its oldest repeat's on it.
fn group_of<'a>(item: &'a Item, of: &Of<'a>) -> Option<&'a AskedIn> {
    asked(&item.profile, &item.key, of).or_else(|| {
        item.repeats
            .iter()
            .find_map(|r| asked(&r.profile, &r.key, of))
    })
}

/// Whether repeat `r` of `item` was asked in another profile than its group's: it does not
/// count under it, as the duck-os's `crossed`, and stands as its own line in its own profile.
fn crossed<'a>(item: &'a Item, r: &'a Repeat, of: &Of<'a>) -> bool {
    asked(&r.profile, &r.key, of).is_some_and(|p| group_of(item, of).is_some_and(|g| p != g))
}

/// A repeat as its own open request, with what it said, its arrival and when it was seen: parted
/// (`separate`), or in a profile its first is not of (`view_in`). Its kind is its own, or, kept
/// before it had one, its first's.
fn standing(again: Repeat, first_kind: Kind) -> Item {
    Item {
        id: again.id,
        key: again.key,
        conversation: again.conversation,
        kind: again.kind.unwrap_or(first_kind),
        title: again.title,
        body: again.body,
        commands: again.commands,
        state: State::Open,
        seen_at: again.seen_at,
        removed_at: None,
        note: None,
        checked_at: None,
        checked_by: None,
        cleared_at: None,
        left_from: None,
        arrivals: vec![again.arrival],
        recommendation: again.recommendation,
        answer: None,
        repeats: Vec::new(),
        order: again.order,
        profile: again.profile,
        session_name: again.session_name,
        kept_at: None,
        due: None,
    }
}

/// What a request of row `key` may repeat, from the rail's rows as `(key, folder)` and the
/// profile a folder is of: the rows of its profile and of its client, and the words projects are
/// named by, from every row's folder, its last part (the duck-os's `names` of the sessions'
/// projects). A row not on the rail has only itself.
pub fn near_of(
    rows: &[(&str, &str)],
    key: &str,
    profile_of: impl Fn(&str) -> AskedIn,
    default: Option<&str>,
) -> Near {
    let names = repeats::names(
        rows.iter()
            .filter_map(|(_, folder)| folder.trim_end_matches('/').rsplit('/').next()),
    );
    let Some((_, mine)) = rows.iter().find(|(k, _)| *k == key) else {
        return Near {
            names,
            ..Near::alone(key)
        };
    };
    let (profile, client) = (profile_of(mine), client_of(mine));
    Near {
        rows: rows
            .iter()
            .filter(|(_, folder)| profile_of(folder) == profile && client_of(folder) == client)
            .map(|(k, _)| k.to_string())
            .collect(),
        names,
        profile: Some(profile),
        default: default.map(str::to_string),
        name: None,
    }
}

impl Near {
    /// Only its own row, and no project names.
    pub fn alone(key: &str) -> Near {
        Near {
            rows: HashSet::from([key.to_string()]),
            names: Words::new(),
            profile: None,
            default: None,
            name: None,
        }
    }
}

/// The cap of what the window pastes as his answer, in UTF-16 units: the window's `ANSWER_MAX`
/// (`src/lib/column.ts`), which counts a string's `length`.
pub const ANSWER_MAX: usize = 4000;

/// What the window pastes before his words when he answers a decision, and how much room the cap
/// leaves them, in UTF-16 units.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub head: String,
    pub room: usize,
}

/// His answer to a decision as the duck-os words it (`message` in its `PendingColumn.svelte`):
/// "Sobre a decisão: <title>", "Você recomendou: <recommendation>" when one is written, then
/// "Minha resposta: ", and his words after it. No control character but the line break: an
/// escape would end the paste. None for a task, or when the head leaves no room for his words.
pub fn answer_of(item: &Item) -> Option<Answer> {
    if item.kind != Kind::Decision {
        return None;
    }
    let mut head = format!("Sobre a decisão: {}\n", item.title);
    if let Some(advice) = recommendation(item) {
        head.push_str(&format!("Você recomendou: {advice}\n"));
    }
    head.push_str("Minha resposta: ");
    let head: String = head.chars().filter(|c| !control(*c)).collect();
    let used = head.encode_utf16().count();
    (used < ANSWER_MAX).then(|| Answer {
        room: ANSWER_MAX - used,
        head,
    })
}

fn control(c: char) -> bool {
    c != '\n' && (c <= '\u{1f}' || ('\u{7f}'..='\u{9f}').contains(&c))
}

/// A decision's recommendation: the one read from its turn (`Item::recommendation`), or, for one
/// the window saw (slice 1), whose body has a paragraph a line, its first line, on one line.
fn recommendation(item: &Item) -> Option<String> {
    if !item.arrivals.is_empty() {
        return item.recommendation.clone();
    }
    let first = item.body.lines().next()?;
    if answer::starts_block(first) {
        return None;
    }
    let line = first.split_whitespace().collect::<Vec<_>>().join(" ");
    (!line.is_empty()).then_some(line)
}

/// What a window shows for a row: its open requests, then every other row's of its profile.
#[derive(Debug)]
pub struct View {
    pub here: Vec<Item>,
    pub elsewhere: Vec<Item>,
    /// The fold "Saiu porque foi feito": what left on a proof, every row's of the profile,
    /// newest first.
    pub cleared: Vec<Item>,
}

/// A line of a profile's list (`Pending::lines`).
enum Line<'a> {
    /// A group, with its repeats asked in its profile.
    Group(&'a Item, Vec<&'a Repeat>),
    /// A repeat asked in another profile than its group's, standing as its own, with its group's
    /// kind for one kept before it had its own.
    Crossed(&'a Repeat, Kind),
}

impl Line<'_> {
    /// Whether it is row `key`'s: a group its first or one of its repeats asked, as the duck-os's
    /// page_view owns a line by its first's session or a repeat's.
    fn owned_by(&self, key: &str) -> bool {
        match self {
            Line::Group(item, kept) => item.key == key || kept.iter().any(|r| r.key == key),
            Line::Crossed(r, _) => r.key == key,
        }
    }

    fn item(self) -> Item {
        match self {
            Line::Group(item, kept) => Item {
                repeats: kept.into_iter().cloned().collect(),
                ..item.clone()
            },
            Line::Crossed(r, kind) => standing(r.clone(), kind),
        }
    }
}

/// His reminder with no words.
pub const EMPTY_REMINDER: &str = "O lembrete está vazio.";

/// Every request kept, in the order seen; the taken off ones stay, so the same text seen again
/// is never news.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Pending {
    #[serde(default)]
    pub items: Vec<Item>,
    /// The conversations that sent a finished turn: the window's reports of them are no news,
    /// so one request never enters by two ways (spec §4.3, one source).
    #[serde(default)]
    pub turned: Vec<String>,
    /// The pairs he parted, each sorted (the duck-os's `TerminalJobParting`), for good: no path
    /// joins them again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parted: Vec<[String; 2]>,
}

/// The text with every whitespace character out: the terminal wraps a line at its width, with a
/// break or with spaces, and the same request at two widths is one request.
pub fn squeeze(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// What `see` did with a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// A new one, with its id.
    New(String),
    /// An open one said more (its body or its commands changed): drawn again, as Claude Code
    /// does when a command takes its color after the rest.
    Updated(String),
    /// It repeats an open one, of this row or of another near it, and went under it: the id is
    /// the one it joined.
    Joined(String),
    /// Nothing new: the same, or one he took off.
    Same,
}

impl Change {
    /// The id of a new or updated one; empty for `Same`. For tests and logs.
    pub fn id(&self) -> String {
        match self {
            Change::New(id) | Change::Updated(id) | Change::Joined(id) => id.clone(),
            Change::Same => String::new(),
        }
    }
}

/// What a request asks besides its first sentence, squeezed: its body and its commands.
fn content(body: &str, commands: &[String]) -> String {
    let mut all = squeeze(body);
    for c in commands {
        all.push('\0');
        all.push_str(&squeeze(c));
    }
    all
}

/// The id of a request (slice 1): 16 hex characters of FNV-1a 64 over its row, its kind, its
/// first sentence and what else it asks, all squeezed. Not its conversation: a row's conversation
/// changes under the same screen (a fork), and what that screen shows is the same request.
pub fn identity(seen: &Seen) -> String {
    salted(seen, 0)
}

fn salted(seen: &Seen, salt: u32) -> String {
    let kind = match seen.kind {
        Kind::Task => "task",
        Kind::Decision => "decision",
    };
    let whole = format!(
        "{}\0{}\0{}\0{}\0{}",
        seen.key,
        kind,
        squeeze(&seen.title),
        content(&seen.body, &seen.commands),
        salt
    );
    fnv(&whole)
}

/// 16 hex characters of FNV-1a 64.
pub(crate) fn fnv(whole: &str) -> String {
    format!("{:016x}", fnv_on(FNV_START, whole))
}

const FNV_START: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a goes byte by byte: the hash of a text read on from where another stopped.
fn fnv_on(mut hash: u64, part: &str) -> u64 {
    for byte in part.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// The id of a request that arrived by a finished turn (slice 2, duck-os `job_id`): its
/// conversation, the whole answer and the request's order in it. The same answer sent again has
/// the same ids.
pub fn arrival_id(conversation: &str, text: &str, order: u32) -> String {
    arrival_of(arrivals_from(conversation, text), order)
}

/// The part of `arrival_id` every request of one answer shares, hashed once.
fn arrivals_from(conversation: &str, text: &str) -> u64 {
    let hash = fnv_on(FNV_START, conversation);
    let hash = fnv_on(hash, "\0");
    let hash = fnv_on(hash, text);
    fnv_on(hash, "\0")
}

fn arrival_of(from: u64, order: u32) -> String {
    format!("{:016x}", fnv_on(from, &order.to_string()))
}

/// A title as two ways of reading it agree on: squeezed, without its final periods (the window
/// keeps the period, the turn drops it).
pub fn named(title: &str) -> String {
    squeeze(title).trim_end_matches('.').to_string()
}

impl Pending {
    pub fn from_json(text: &str) -> Result<Pending, String> {
        serde_json::from_str(text).map_err(|e| e.to_string())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a list always serializes")
    }

    /// Keeps a request seen at `now`. A request is its row, its kind and its first sentence:
    /// - an open one with them is the same request; when it asks something else (another reading
    ///   of its rest, as when Claude Code draws its command in color after the rest), it takes the
    ///   new body and commands;
    /// - one he took off with them and asking the same is the same request, and stays off, in any
    ///   conversation of the row (a redraw of the history);
    /// - anything else is a new one.
    pub fn see(&mut self, seen: Seen, now: i64) -> Change {
        if seen
            .conversation
            .as_ref()
            .is_some_and(|c| self.turned.contains(c))
        {
            return Change::Same;
        }
        let title = squeeze(&seen.title);
        let asks = content(&seen.body, &seen.commands);
        let same =
            |i: &Item| i.key == seen.key && i.kind == seen.kind && squeeze(&i.title) == title;
        if let Some(open) = self
            .items
            .iter_mut()
            .find(|i| i.state == State::Open && same(i))
        {
            if content(&open.body, &open.commands) == asks {
                return Change::Same;
            }
            open.body = seen.body;
            open.commands = seen.commands;
            return Change::Updated(open.id.clone());
        }
        if self.items.iter().any(|i| {
            matches!(i.state, State::Removed | State::Cleared)
                && same(i)
                && content(&i.body, &i.commands) == asks
        }) {
            return Change::Same;
        }
        let mut salt = 0;
        let id = loop {
            let id = salted(&seen, salt);
            if self
                .items
                .iter()
                .all(|i| i.id != id && i.repeats.iter().all(|r| r.id != id))
            {
                break id;
            }
            salt += 1;
        };
        self.items.push(Item {
            id: id.clone(),
            key: seen.key,
            conversation: seen.conversation,
            kind: seen.kind,
            title: seen.title,
            body: seen.body,
            commands: seen.commands,
            state: State::Open,
            seen_at: now,
            removed_at: None,
            note: None,
            checked_at: None,
            checked_by: None,
            cleared_at: None,
            left_from: None,
            arrivals: Vec::new(),
            recommendation: None,
            answer: None,
            repeats: Vec::new(),
            order: 0,
            profile: seen.profile,
            session_name: seen.name,
            kept_at: None,
            due: None,
        });
        Change::New(id)
    }

    /// The requests of a finished turn of `conversation`, on row `key` (spec §4.3, slice 2; duck-os
    /// `create_from_answer`), each only with its own row near (`arrive_among`).
    pub fn arrive(&mut self, key: &str, conversation: &str, text: &str, now: i64) -> Vec<Change> {
        self.arrive_among(key, conversation, text, now, &Near::alone(key))
    }

    /// The requests of a finished turn of `conversation`, on row `key`, one change each, in order
    /// (duck-os `create_from_answer`, `_relayed_first`, `_first_like`):
    /// - one whose arrival id landed already is no news, whatever its state (the same turn again);
    /// - else, when its block names an id, the open request of a row `near` holds that has the id,
    ///   or that holds the repeat with it, takes it as a repeat: no word needs to match, and a
    ///   checked one too, since the repeat leaves with it. Never one he took off;
    /// - else an open one of the row, of its kind, with its title and its commands, takes it: the
    ///   body and commands it says now, the arrival id added;
    /// - else the oldest open one of a row `near` holds, of its kind, whose words are the same
    ///   request's (`repeats::same_request`, two shared words in its conversation and three in
    ///   another), takes it as a repeat;
    /// - else a new one, open.
    ///
    /// The last two never take one an agent checked (under a note that says done, a new ask would
    /// leave with it), and none takes one another request of this same answer took or made: two
    /// alike in one answer were meant. A repeat keeps what it said, under the one it joined.
    ///
    /// From now on the window's reports of this conversation are no news.
    pub fn arrive_among(
        &mut self,
        key: &str,
        conversation: &str,
        text: &str,
        now: i64,
        near: &Near,
    ) -> Vec<Change> {
        if !self.turned.iter().any(|c| c == conversation) {
            self.turned.push(conversation.to_string());
        }
        // Each request of a long turn looks at the whole list: what the list knows is read
        // once here, so the turn costs the requests times the list, never more.
        let from = arrivals_from(conversation, text);
        let mut known: HashSet<String> = HashSet::new();
        let mut ids: HashSet<String> = HashSet::new();
        // Where each id is, a repeat's at its first: a relay names either.
        let mut at_of: HashMap<String, usize> = HashMap::new();
        for (at, i) in self.items.iter().enumerate() {
            known.extend(i.arrivals.iter().cloned());
            ids.insert(i.id.clone());
            at_of.insert(i.id.clone(), at);
            for r in &i.repeats {
                known.insert(r.arrival.clone());
                ids.insert(r.id.clone());
                at_of.insert(r.id.clone(), at);
            }
        }
        // The open ones of the line that a request can join, by kind, title and commands, all
        // squeezed, oldest first: a request joins one with the same commands, one by one.
        type Alike = (Kind, String, Vec<String>);
        let alike_of = |kind: Kind, title: &str, commands: &[String]| -> Alike {
            (
                kind,
                named(title),
                commands.iter().map(|c| squeeze(c)).collect(),
            )
        };
        let mut alike: HashMap<Alike, VecDeque<usize>> = HashMap::new();
        // The open ones of the rows near that a request's words can join: each by its words,
        // and by every word, so a request only weighs the ones it shares a word with.
        let mut words_at: HashMap<usize, Words> = HashMap::new();
        let mut by_word: HashMap<String, Vec<usize>> = HashMap::new();
        // A request joins only one of a row near and of the profile it is asked in now, as the
        // duck-os's `profiles.same` in `_first_like`, `_relayed_first` and `candidates.pick`: one
        // kept as another profile's stays its own, whatever its row is now. One kept before the
        // field goes by its row.
        let of_mine = |i: &Item| {
            (i.key == key || near.rows.contains(&i.key))
                && match (&i.profile, &near.profile) {
                    (Some(p), Some(mine)) => canon(p, near.default.as_deref()) == mine,
                    _ => true,
                }
        };
        for (at, i) in self.items.iter().enumerate() {
            if i.state != State::Open || i.note.is_some() || !of_mine(i) {
                continue;
            }
            if i.key == key {
                alike
                    .entry(alike_of(i.kind, &i.title, &i.commands))
                    .or_default()
                    .push_back(at);
            }
            {
                let words = repeats::words(&i.title);
                for word in &words {
                    by_word.entry(word.clone()).or_default().push(at);
                }
                words_at.insert(at, words);
            }
        }
        // The ones a request of this answer took: none takes it again.
        let mut taken: HashSet<usize> = HashSet::new();
        let mut changes = Vec::new();
        for asked in answer::requests(text) {
            let arrival = arrival_of(from, asked.order);
            if known.contains(&arrival) {
                changes.push(Change::Same);
                continue;
            }
            known.insert(arrival.clone());
            let mut id = arrival.clone();
            let mut salt = 0u32;
            while ids.contains(&id) {
                salt += 1;
                id = fnv(&format!("{arrival}\0{salt}"));
            }
            let relayed = asked
                .relayed
                .as_ref()
                .and_then(|named| at_of.get(named).copied())
                .filter(|&at| {
                    let first = &self.items[at];
                    first.state == State::Open && of_mine(first)
                });
            if let Some(at) = relayed {
                taken.insert(at);
                changes.push(self.repeat(
                    at,
                    id.clone(),
                    arrival,
                    key,
                    conversation,
                    asked,
                    now,
                    Joined::Relay,
                    near,
                ));
                ids.insert(id.clone());
                at_of.insert(id, at);
                continue;
            }
            // A request joins the oldest alike open one not joined yet in this answer: the
            // one it joins leaves its bucket, and two alike in one answer are two.
            let joins = alike
                .get_mut(&alike_of(asked.kind, &asked.title, &asked.commands))
                .and_then(|open| {
                    std::iter::from_fn(|| open.pop_front()).find(|at| !taken.contains(at))
                });
            if let Some(at) = joins {
                taken.insert(at);
                let open = &mut self.items[at];
                open.arrivals.push(arrival);
                if content(&open.body, &open.commands) == content(&asked.body, &asked.commands) {
                    changes.push(Change::Same);
                } else {
                    open.body = asked.body;
                    open.commands = asked.commands;
                    changes.push(Change::Updated(open.id.clone()));
                }
                open.recommendation = asked.recommendation;
                continue;
            }
            let mine = repeats::words(&asked.title);
            let mut sharing: Vec<usize> = mine
                .iter()
                .filter_map(|word| by_word.get(word))
                .flatten()
                .copied()
                .filter(|at| !taken.contains(at))
                .collect();
            sharing.sort_unstable();
            sharing.dedup();
            let like = sharing.into_iter().find(|&at| {
                let first = &self.items[at];
                first.kind == asked.kind
                    && repeats::same_request(
                        &words_at[&at],
                        &mine,
                        first.conversation.as_deref() == Some(conversation),
                        &near.names,
                        (&first.commands, &asked.commands),
                    )
            });
            if let Some(at) = like {
                taken.insert(at);
                changes.push(self.repeat(
                    at,
                    id.clone(),
                    arrival,
                    key,
                    conversation,
                    asked,
                    now,
                    Joined::Words,
                    near,
                ));
                ids.insert(id.clone());
                at_of.insert(id, at);
                continue;
            }
            ids.insert(id.clone());
            at_of.insert(id.clone(), self.items.len());
            self.items.push(Item {
                id: id.clone(),
                key: key.to_string(),
                conversation: Some(conversation.to_string()),
                kind: asked.kind,
                title: asked.title,
                body: asked.body,
                commands: asked.commands,
                state: State::Open,
                seen_at: now,
                removed_at: None,
                note: None,
                checked_at: None,
                checked_by: None,
                cleared_at: None,
                left_from: None,
                arrivals: vec![arrival],
                recommendation: asked.recommendation,
                answer: None,
                repeats: Vec::new(),
                order: asked.order,
                profile: near.profile.clone(),
                session_name: near.name.clone(),
                kept_at: None,
                due: None,
            });
            changes.push(Change::New(id));
        }
        changes
    }

    /// `asked` goes under the open request at `at`, as a repeat.
    #[allow(clippy::too_many_arguments)]
    fn repeat(
        &mut self,
        at: usize,
        id: String,
        arrival: String,
        key: &str,
        conversation: &str,
        asked: answer::Asked,
        now: i64,
        by: Joined,
        near: &Near,
    ) -> Change {
        let first = &mut self.items[at];
        first.repeats.push(Repeat {
            id,
            arrival,
            key: key.to_string(),
            conversation: Some(conversation.to_string()),
            kind: Some(asked.kind),
            title: asked.title,
            body: asked.body,
            commands: asked.commands,
            recommendation: asked.recommendation,
            seen_at: now,
            order: asked.order,
            by,
            profile: near.profile.clone(),
            session_name: near.name.clone(),
        });
        Change::Joined(first.id.clone())
    }

    /// A finished turn of `conversation` in an account whose Pendências are the duck-os' (the
    /// plugin's `pendencias`): he sees and takes its requests off there, so none is kept here,
    /// and the window's reports of it are no news either (spec §4.3, one source). What the list
    /// already holds stays: taking it off is his. Says whether the conversation is new to the list,
    /// for the file to keep it.
    pub fn elsewhere(&mut self, conversation: &str) -> bool {
        if self.turned.iter().any(|c| c == conversation) {
            return false;
        }
        self.turned.push(conversation.to_string());
        true
    }

    /// He parted a repeat the rule got wrong (the duck-os's `separate`): it is its own open
    /// request again, with what it said, its arrival and when it was seen, in the list's order
    /// by when it was seen. The first keeps its state and its note, which were about the group.
    /// Says the rows of the first and of the one parted.
    pub fn separate(&mut self, id: &str) -> Result<(String, String), String> {
        if self.open(id).is_some() {
            return Err(NOT_A_REPEAT.to_string());
        }
        let (first_id, first_key, own_key) =
            self.take_out(id).ok_or_else(|| UNKNOWN.to_string())?;
        let mut pair = [first_id, id.to_string()];
        pair.sort();
        if !self.parted.contains(&pair) {
            self.parted.push(pair);
        }
        Ok((first_key, own_key))
    }

    /// Repeat `id` of an open first out of its group, as its own open request, in the list's
    /// order by when it was seen and, in its own turn, by its place in the answer. Says the first's
    /// id and row and its own row; none for an id no open first holds.
    fn take_out(&mut self, id: &str) -> Option<(String, String, String)> {
        let (at, under) = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.state == State::Open)
            .find_map(|(at, i)| i.repeats.iter().position(|r| r.id == id).map(|r| (at, r)))?;
        let first = &mut self.items[at];
        let again = first.repeats.remove(under);
        let (first_id, first_key, kind) = (first.id.clone(), first.key.clone(), first.kind);
        let own_key = again.key.clone();
        let item = standing(again, kind);
        let place = self
            .items
            .iter()
            .position(|i| {
                i.seen_at > item.seen_at || (i.seen_at == item.seen_at && i.order > item.order)
            })
            .unwrap_or(self.items.len());
        self.items.insert(place, item);
        Some((first_id, first_key, own_key))
    }

    /// The rows whose lists hold request `id`: those of the open group it is the first or a
    /// repeat of, first's first.
    pub fn rows_of(&self, id: &str) -> Vec<String> {
        let mut rows: Vec<String> = Vec::new();
        for item in self.items.iter().filter(|i| i.state == State::Open) {
            let named = item.id == id || item.repeats.iter().any(|r| r.id == id);
            if named {
                rows.push(item.key.clone());
                rows.extend(item.repeats.iter().map(|r| r.key.clone()));
            }
        }
        let mut seen = HashSet::new();
        rows.retain(|k| seen.insert(k.clone()));
        rows
    }

    /// His reminder (`argos_remind` with `dele`), asked by row `key` in `conversation`: a request
    /// of his with its time (`Item::due`), kept like any other. The same reminder again is the same
    /// request: its id comes from the conversation, the time and the text.
    pub fn remind_his(
        &mut self,
        key: &str,
        conversation: &str,
        text: &str,
        due: i64,
        now: i64,
        near: &Near,
    ) -> Result<String, String> {
        let title = text.trim().lines().next().unwrap_or_default().trim();
        if title.is_empty() {
            return Err(EMPTY_REMINDER.into());
        }
        let id = arrival_id(conversation, &format!("{due}\0{text}"), 0);
        if self.items.iter().any(|i| i.id == id) {
            return Ok(id);
        }
        self.items.push(Item {
            id: id.clone(),
            key: key.to_string(),
            conversation: Some(conversation.to_string()),
            kind: Kind::Task,
            title: title.to_string(),
            body: String::new(),
            commands: Vec::new(),
            state: State::Open,
            seen_at: now,
            removed_at: None,
            note: None,
            checked_at: None,
            checked_by: None,
            cleared_at: None,
            left_from: None,
            arrivals: vec![id.clone()],
            recommendation: None,
            answer: None,
            repeats: Vec::new(),
            order: 0,
            profile: near.profile.clone(),
            session_name: near.name.clone(),
            kept_at: None,
            due: Some(due),
        });
        Ok(id)
    }

    /// He took it off. A repeat that stands as its own line, in a profile its first is not of
    /// (`view_in`), leaves its group and is taken off alone.
    pub fn remove(&mut self, id: &str, now: i64) -> Result<(), String> {
        if self.open(id).is_none() {
            self.take_out(id);
        }
        let item = self.open_mut(id)?;
        item.state = State::Removed;
        item.removed_at = Some(now);
        Ok(())
    }

    /// He put an open request back on the Hoje after its rule took it off (`today::exit_of`): it
    /// stays his until it is asked again.
    pub fn keep(&mut self, id: &str, now: i64) -> Result<(), String> {
        self.open_mut(id)?.kept_at = Some(now);
        Ok(())
    }

    /// He put back one he took off up to `RESTORE_SECS` ago, or one in the fold at any time (the
    /// duck-os's `restore`): open again, with no check. A group that left together is one item
    /// and comes back whole; a repeat that left alone goes back under its first while that first
    /// is open, else it is its own line; a first that left alone is its own line, because its
    /// group took a new first.
    pub fn restore(&mut self, id: &str, now: i64) -> Result<(), String> {
        if let Some(at) = self
            .items
            .iter()
            .position(|i| i.id == id && i.state == State::Cleared)
        {
            let item = &mut self.items[at];
            item.state = State::Open;
            item.cleared_at = None;
            item.note = None;
            item.checked_at = None;
            item.checked_by = None;
            let Some(left) = item.left_from.take() else {
                return Ok(());
            };
            let Some(first_at) = self
                .items
                .iter()
                .position(|i| i.id == left.first && i.state == State::Open)
            else {
                return Ok(());
            };
            let item = self.items.remove(at);
            let first_at = if first_at > at {
                first_at - 1
            } else {
                first_at
            };
            let again = Repeat {
                arrival: item
                    .arrivals
                    .first()
                    .cloned()
                    .unwrap_or_else(|| item.id.clone()),
                id: item.id,
                key: item.key,
                conversation: item.conversation,
                kind: Some(item.kind),
                title: item.title,
                body: item.body,
                commands: item.commands,
                recommendation: item.recommendation,
                seen_at: item.seen_at,
                order: item.order,
                by: left.by,
                profile: item.profile,
                session_name: item.session_name,
            };
            let repeats = &mut self.items[first_at].repeats;
            let place = repeats
                .iter()
                .position(|r| (r.seen_at, r.order) > (again.seen_at, again.order))
                .unwrap_or(repeats.len());
            repeats.insert(place, again);
            return Ok(());
        }
        let item = self
            .items
            .iter_mut()
            .find(|i| i.id == id && i.state == State::Removed)
            .filter(|i| i.removed_at.is_some_and(|at| now - at <= RESTORE_SECS))
            .ok_or_else(|| UNKNOWN.to_string())?;
        item.state = State::Open;
        item.removed_at = None;
        Ok(())
    }

    /// An agent saw it done: the note goes on it, and it stays for him to take off.
    pub fn check(&mut self, id: &str, note: &str) -> Result<Settled, String> {
        self.check_in(id, note, None, Rail::from(&[][..]), 0)
    }

    /// `check`, with the rail's rows and their profiles now (`view_in`). The note is the group's,
    /// as the duck-os checks a request's whole group: a repeat's goes on its first. A repeat that
    /// stands as its own line, asked in another profile than its group's (`crossed`), is checked
    /// alone, as the duck-os's `_group` of a crossed row is that row: it leaves its group.
    pub fn check_in<'a>(
        &mut self,
        id: &str,
        note: &str,
        by: Option<&str>,
        rail: impl Into<Rail<'a>>,
        now: i64,
    ) -> Result<Settled, String> {
        let rail = rail.into();
        if note.chars().count() > NOTE_MAX {
            return Err(NOTE_TOO_LONG.into());
        }
        let in_fold = self.items.iter().any(|i| {
            i.state == State::Cleared && (i.id == id || i.repeats.iter().any(|r| r.id == id))
        });
        if in_fold {
            return Err(LEFT.into());
        }
        let mut target = id.to_string();
        if self.open(id).is_none() {
            let of = rail_of(rail);
            let under = self
                .items
                .iter()
                .filter(|i| i.state == State::Open)
                .find_map(|i| {
                    let r = i.repeats.iter().find(|r| r.id == id)?;
                    Some((i.id.clone(), crossed(i, r, &of)))
                });
            match under {
                Some((_, true)) => {
                    self.take_out(id);
                }
                Some((first, false)) => target = first,
                None => {}
            }
        }
        let first = self.open_mut(&target)?;
        first.note = Some(note.to_string());
        first.checked_at = Some(now);
        first.checked_by = by.map(str::to_string);
        let kind = if first.id == id {
            first.kind
        } else {
            first
                .repeats
                .iter()
                .find(|r| r.id == id)
                .and_then(|r| r.kind)
                .unwrap_or(first.kind)
        };
        let settled = settles(kind, note);
        if settled == Settled::Left {
            self.leave(id, &target, rail, now);
        }
        Ok(settled)
    }

    /// What `gh` said of the PRs and commits a checked task's note cites, weighed as the duck-os's
    /// `prove`: it leaves into the fold, with its group as a check would (`leave`), when at least
    /// one it cites held, or the note also cites a file or a time, and no PR it cites was found
    /// unmerged. A PR found open says the work is not done; a need found nowhere says nothing.
    /// Only a Para você an agent checked leaves by proof.
    pub fn prove_in<'a>(
        &mut self,
        id: &str,
        confirmed: &[crate::proof::Need],
        contradicted: &[crate::proof::Need],
        rail: impl Into<Rail<'a>>,
        now: i64,
    ) -> Result<(), String> {
        let rail = rail.into();
        let in_fold = self.items.iter().any(|i| {
            i.state == State::Cleared && (i.id == id || i.repeats.iter().any(|r| r.id == id))
        });
        if in_fold {
            return Err(LEFT.into());
        }
        // the request the check left its note on: the named one, or the first a repeat is under
        let target = if self.open(id).is_some() {
            id.to_string()
        } else {
            self.items
                .iter()
                .filter(|i| i.state == State::Open)
                .find(|i| i.repeats.iter().any(|r| r.id == id))
                .map(|i| i.id.clone())
                .ok_or_else(|| UNKNOWN.to_string())?
        };
        let first = self.open(&target).ok_or_else(|| UNKNOWN.to_string())?;
        let kind = if first.id == id {
            first.kind
        } else {
            first
                .repeats
                .iter()
                .find(|r| r.id == id)
                .and_then(|r| r.kind)
                .unwrap_or(first.kind)
        };
        let Some(note) = first.note.clone().filter(|_| kind == Kind::Task) else {
            return Err(ONLY_CHECKED.into());
        };
        let proof = (note.chars().count() <= NOTE_MAX)
            .then(|| crate::proof::read(&note).ok())
            .flatten()
            .ok_or_else(|| NOT_CONFIRMED.to_string())?;
        let against: Vec<String> = proof
            .needs
            .iter()
            .filter(|n| n.kind == crate::proof::NeedKind::Pr && contradicted.contains(n))
            .map(|n| format!("o PR #{} não está mesclado", n.reference))
            .collect();
        if !against.is_empty() {
            return Err(format!("A prova não confere: {}.", against.join(", ")));
        }
        if !proof.needs.iter().any(|n| confirmed.contains(n)) && !proof.plain {
            return Err(NOT_CONFIRMED.into());
        }
        self.leave(id, &target, rail, now);
        Ok(())
    }

    /// The one place a request leaves by proof (the duck-os's `_clear`): the whole group when
    /// every one of it asks the same commands, or none; else only `named`. A repeat that leaves
    /// alone stands as its own line, with the group's check; a first that leaves alone hands the
    /// group to its oldest repeat, which keeps the check. A repeat in another profile than its
    /// group's (`crossed`) is no member: it stays open, as its own line.
    fn leave(&mut self, named: &str, first: &str, rail: Rail<'_>, now: i64) {
        let crossed_ids: Vec<String> = {
            let of = rail_of(rail);
            let Some(item) = self.open(first) else {
                return;
            };
            item.repeats
                .iter()
                .filter(|r| crossed(item, r, &of))
                .map(|r| r.id.clone())
                .collect()
        };
        for id in &crossed_ids {
            self.take_out(id);
        }
        let Ok(item) = self.open_mut(first) else {
            return;
        };
        let sets: std::collections::BTreeSet<_> = std::iter::once(command_set(&item.commands))
            .chain(item.repeats.iter().map(|r| command_set(&r.commands)))
            .collect();
        let check = (item.note.clone(), item.checked_at, item.checked_by.clone());
        let into_fold = |item: &mut Item| {
            item.state = State::Cleared;
            item.cleared_at = Some(now);
            (item.note, item.checked_at, item.checked_by) = check.clone();
        };
        if sets.len() == 1 {
            into_fold(item);
            return;
        }
        if named != first {
            let by = item.repeats.iter().find(|r| r.id == named).map(|r| r.by);
            self.take_out(named);
            if let Some(alone) = self
                .items
                .iter_mut()
                .find(|i| i.id == named && i.state == State::Open)
            {
                into_fold(alone);
                alone.left_from = by.map(|by| LeftFrom {
                    first: first.to_string(),
                    by,
                });
            }
            return;
        }
        let mut rest = std::mem::take(&mut item.repeats);
        into_fold(item);
        rest.sort_by_key(|r| (r.seen_at, r.order));
        let mut rest = rest.into_iter();
        let Some(oldest) = rest.next() else {
            return;
        };
        let mut new_first = standing(oldest, item.kind);
        new_first.repeats = rest.collect();
        (new_first.note, new_first.checked_at, new_first.checked_by) = check;
        let place = self
            .items
            .iter()
            .position(|i| {
                i.seen_at > new_first.seen_at
                    || (i.seen_at == new_first.seen_at && i.order > new_first.order)
            })
            .unwrap_or(self.items.len());
        self.items.insert(place, new_first);
    }

    /// His "Limpar" on the fold (the duck-os's `clear_fold`): each named one still in it is taken
    /// off, with no undo; anything else named stays as it is. How many were taken off.
    pub fn clear(&mut self, ids: &[&str], now: i64) -> usize {
        let _ = now;
        let mut taken = 0;
        for item in self
            .items
            .iter_mut()
            .filter(|i| i.state == State::Cleared && ids.contains(&i.id.as_str()))
        {
            item.state = State::Removed;
            item.removed_at = None;
            taken += 1;
        }
        taken
    }

    /// The fold's `FOLD_DAYS` (the duck-os's `prune`): each one in it longer is taken off, with
    /// no undo. Their ids.
    pub fn prune(&mut self, now: i64) -> Vec<String> {
        let mut gone = Vec::new();
        for item in self.items.iter_mut().filter(|i| {
            i.state == State::Cleared
                && i.cleared_at
                    .is_some_and(|at| now - at > FOLD_DAYS * 24 * 60 * 60)
        }) {
            item.state = State::Removed;
            item.removed_at = None;
            gone.push(item.id.clone());
        }
        gone
    }

    /// The rail's and the map's count of row `key`, the length of its list's `here` by the same
    /// rule (`view_in`).
    pub fn count_in<'a>(&self, key: &str, rail: impl Into<Rail<'a>>) -> usize {
        self.lines(key, rail.into())
            .iter()
            .filter(|line| line.owned_by(key))
            .count()
    }

    /// The open requests a window shows for row `key` (duck-os `page_view`), from the rows of the
    /// rail with the profile each is of now: `here`, the row's, and `elsewhere`, every other row's
    /// of its profile; each in the order asked, and two asked in the same second in the order
    /// they came. A row off the rail shows nothing, and another profile's request never enters.
    pub fn view_in<'a>(&self, key: &str, rail: impl Into<Rail<'a>>) -> View {
        let rail = rail.into();
        let (here, elsewhere): (Vec<Line>, Vec<Line>) = self
            .lines(key, rail)
            .into_iter()
            .partition(|line| line.owned_by(key));
        let items = |lines: Vec<Line>| {
            let mut items: Vec<Item> = lines.into_iter().map(Line::item).collect();
            items.sort_by_key(|i| i.seen_at);
            items
        };
        let of = rail_of(rail);
        let mut cleared: Vec<Item> = match of.rows.get(key) {
            Some(&mine) => self
                .items
                .iter()
                .filter(|i| i.state == State::Cleared && group_of(i, &of) == Some(mine))
                .cloned()
                .collect(),
            None => Vec::new(),
        };
        cleared.sort_by_key(|i| std::cmp::Reverse(i.cleared_at));
        View {
            here: items(here),
            elsewhere: items(elsewhere),
            cleared,
        }
    }

    /// The lines of the list of row `key`'s profile, as the duck-os's page_view filters by the
    /// profile a request was asked in (`Item::profile`) and never by its first's session. One
    /// kept before the field reads its row's profile now and, with that row off the rail, its
    /// oldest repeat's on it. A repeat of another profile than its group's does not count under
    /// it, as the duck-os's `crossed`: it stands as its own line in its own profile, and the
    /// group goes on without it. None for a row off the rail.
    fn lines<'a>(&'a self, key: &str, rail: Rail<'a>) -> Vec<Line<'a>> {
        let of = rail_of(rail);
        let Some(&mine) = of.rows.get(key) else {
            return Vec::new();
        };
        let mut lines = Vec::new();
        for item in self.items.iter().filter(|i| i.state == State::Open) {
            if group_of(item, &of) == Some(mine) {
                let kept = item
                    .repeats
                    .iter()
                    .filter(|r| !crossed(item, r, &of))
                    .collect();
                lines.push(Line::Group(item, kept));
            }
            for r in item.repeats.iter().filter(|r| crossed(item, r, &of)) {
                if asked(&r.profile, &r.key, &of) == Some(mine) {
                    lines.push(Line::Crossed(r, item.kind));
                }
            }
        }
        lines
    }

    /// An open request by id.
    pub fn open(&self, id: &str) -> Option<&Item> {
        self.items
            .iter()
            .find(|i| i.id == id && i.state == State::Open)
    }

    /// Takes off, at once, the open requests a sweep names (`argosd pending sweep`, run by him
    /// with the background process stopped), each with the sweep's note. Like his own Tirar,
    /// nothing is deleted: the same text seen again stays no news.
    pub fn sweep(&mut self, list: &SweepList, now: i64) -> Swept {
        let open = |p: &Pending| p.items.iter().filter(|i| i.state == State::Open).count();
        let before = open(self);
        let (mut taken, mut already, mut unknown) = (0, 0, 0);
        let mut done: Vec<&str> = Vec::new();
        for id in &list.ids {
            if done.contains(&id.as_str()) {
                continue;
            }
            done.push(id);
            match self.items.iter_mut().find(|i| &i.id == id) {
                Some(item) if item.state == State::Open => {
                    item.state = State::Removed;
                    item.removed_at = Some(now);
                    item.note = Some(list.note.clone());
                    taken += 1;
                }
                Some(_) => already += 1,
                None => unknown += 1,
            }
        }
        Swept {
            before,
            after: open(self),
            taken,
            already,
            unknown,
        }
    }

    fn open_mut(&mut self, id: &str) -> Result<&mut Item, String> {
        self.items
            .iter_mut()
            .find(|i| i.id == id && i.state == State::Open)
            .ok_or_else(|| UNKNOWN.to_string())
    }
}

/// The file a sweep reads: the note each item taken off gets, and the ids.
#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SweepList {
    pub note: String,
    pub ids: Vec<String>,
}

pub const SWEEP_NOT_A_LIST: &str =
    "O arquivo da limpeza não é {\"note\": \"…\", \"ids\": [\"…\"]}.";
pub const SWEEP_NO_NOTE: &str = "A limpeza pede uma nota.";
pub const SWEEP_BAD_ID: &str = "Um id da limpeza não é de um pedido: ";

/// What a sweep did. `taken`, `already` and `unknown` add up to the distinct ids of the list.
#[derive(Debug, PartialEq, Eq)]
pub struct Swept {
    /// Open before and after.
    pub before: usize,
    pub after: usize,
    /// Open, now taken off.
    pub taken: usize,
    /// Taken off before the sweep: left as they were.
    pub already: usize,
    /// No item with that id.
    pub unknown: usize,
}

impl Swept {
    /// The line `argosd pending sweep` prints: counts only, never a request's text.
    pub fn report(&self, aside: &str) -> String {
        format!(
            "Pendências do Argos: {} abertos antes, {} tirados, {} já tirados, {} que a lista não tem; {} abertos depois. A lista de antes ficou em {aside}.",
            self.before, self.taken, self.already, self.unknown, self.after
        )
    }
}

/// A sweep's file, read: the form, a note and ids that look like a request's (16 lowercase hex,
/// as `identity` and `arrival_id` make them). Anything else refuses the whole file, which is a
/// mistake of whoever wrote it.
pub fn sweep_list(text: &str) -> Result<SweepList, String> {
    let list: SweepList = serde_json::from_str(text).map_err(|_| SWEEP_NOT_A_LIST.to_string())?;
    if list.note.trim().is_empty() {
        return Err(SWEEP_NO_NOTE.into());
    }
    if list.note.chars().count() > NOTE_MAX {
        return Err(NOTE_TOO_LONG.into());
    }
    let id_like =
        |id: &str| id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if let Some(bad) = list.ids.iter().find(|id| !id_like(id)) {
        return Err(format!("{SWEEP_BAD_ID}{bad}"));
    }
    Ok(list)
}

/// Where the list of before a sweep is kept, beside `pending.json`: named by the local day,
/// `pending.json.antes-dd-mm`.
pub fn aside_name(now: i64, offset: i64) -> String {
    let day = crate::front::stamp(now, offset);
    format!("pending.json.antes-{}", day[..5].replace('/', "-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_written_before_recommendations_reads() {
        // A pending.json from before the recommendation: read as it was, none kept.
        let old = r#"{"items":[{"id":"0123456789abcdef","key":"k1","conversation":"c-inventada",
            "kind":"decision","title":"Trocar?","body":"Recomendo depois.","commands":[],
            "state":"open","seen_at":100,"arrivals":["aaaaaaaaaaaaaaaa"]}],"turned":[]}"#;
        let p = Pending::from_json(old).unwrap();
        assert_eq!(p.items[0].recommendation, None);
        assert_eq!(
            answer_of(&p.items[0]).unwrap().head,
            "Sobre a decisão: Trocar?\nMinha resposta: "
        );
    }

    #[test]
    fn his_keep_marks_an_open_request_and_nothing_else() {
        let mut p = Pending::default();
        let id = p.arrive(
            "k1",
            "c-inventada",
            "> **Para você:** Regar a horta.\n",
            100,
        )[0]
        .id();
        p.keep(&id, 250).unwrap();
        assert_eq!(p.open(&id).unwrap().kept_at, Some(250));
        let back = Pending::from_json(&p.to_json()).unwrap();
        assert_eq!(back.open(&id).unwrap().kept_at, Some(250));
        assert_eq!(p.keep("ffffffffffffffff", 260), Err(UNKNOWN.into()));
        p.remove(&id, 270).unwrap();
        assert_eq!(p.keep(&id, 280), Err(UNKNOWN.into()));
    }

    #[test]
    fn a_turn_that_joins_brings_its_recommendation() {
        let mut p = Pending::default();
        let first = "> **Decisão sua:** Trocar agora?\n> Recomendo depois.\n";
        let id = p.arrive("k1", "c-inventada", first, 100)[0].id();
        let again =
            "Outra resposta.\n\n> **Decisão sua:** Trocar agora?\n> Recomendo no fim do mês.\n";
        let changes = p.arrive("k1", "c-inventada", again, 200);
        assert_eq!(changes[0].id(), id, "it joins the open one");
        assert_eq!(
            p.open(&id).unwrap().recommendation.as_deref(),
            Some("Recomendo no fim do mês.")
        );
    }

    #[test]
    fn a_seen_decision_whose_first_line_opens_a_list_has_no_recommendation() {
        let mut p = Pending::default();
        let mut seen = seen("k1", None, "Qual?");
        seen.kind = Kind::Decision;
        seen.body = "- um\n- outro".into();
        let id = p.see(seen, 100).id();
        assert_eq!(
            answer_of(p.open(&id).unwrap()).unwrap().head,
            "Sobre a decisão: Qual?\nMinha resposta: "
        );
    }

    #[test]
    fn a_turn_of_many_short_decisions_arrives_in_bounded_time() {
        // A turn of 256 KiB holds some 8000 short decisions, and arrive runs under the argosd's
        // lock of every session: its work grows with the requests times the list, never worse.
        let text: String = (0..8000)
            .map(|i| format!("> **Decisão sua:** P{i}?\n\n"))
            .collect();
        assert!(text.len() <= 256 * 1024, "{}", text.len());
        let mut p = Pending::default();
        let bound = std::time::Duration::from_secs(if cfg!(debug_assertions) { 20 } else { 2 });
        let started = std::time::Instant::now();
        let first = p.arrive("k1", "c-inventada", &text, 100);
        assert!(started.elapsed() < bound, "{:?}", started.elapsed());
        assert_eq!(first.len(), 8000);
        assert!(first.iter().all(|c| matches!(c, Change::New(_))));
        let ids: std::collections::HashSet<_> = p.items.iter().map(|i| i.id.clone()).collect();
        assert_eq!(ids.len(), 8000);
        assert_eq!(p.items[7].id, arrival_id("c-inventada", &text, 7));
        // Hashed in parts, the id is the one of the whole, as the duck-os's job_id is.
        assert_eq!(
            arrival_id("c-inventada", &text, 7),
            fnv(&format!("c-inventada\0{text}\0{}", 7))
        );
        // The same turn again, and a new turn asking the same: every one is known or joins.
        let started = std::time::Instant::now();
        let again = p.arrive("k1", "c-inventada", &text, 200);
        let joined = p.arrive("k1", "c-inventada", &format!("Outra.\n\n{text}"), 300);
        assert!(started.elapsed() < bound * 2, "{:?}", started.elapsed());
        assert!(again.iter().all(|c| *c == Change::Same));
        assert!(joined.iter().all(|c| *c == Change::Same));
        assert_eq!(p.items.len(), 8000);
        assert!(p.items.iter().all(|i| i.arrivals.len() == 2));
        // The same title 8000 times: each joins the next one in turn.
        let same: String = "> **Decisão sua:** Igual?\n\n".repeat(8000);
        let mut p = Pending::default();
        let started = std::time::Instant::now();
        p.arrive("k1", "c-inventada", &same, 100);
        let joined = p.arrive("k1", "c-inventada", &format!("Outra.\n\n{same}"), 200);
        assert!(started.elapsed() < bound * 2, "{:?}", started.elapsed());
        assert_eq!(p.items.len(), 8000);
        assert!(joined.iter().all(|c| *c == Change::Same));
        assert!(p.items.iter().all(|i| i.arrivals.len() == 2));
        // The same title 8000 times with another command than the 8000 open: none joins, and
        // none looks at the open ones of the other command.
        let with = |command: &str| "> **Para você:** I.\n>\n> `".to_string() + command + "`\n\n";
        let a: String = with("a").repeat(8000);
        let b: String = with("b").repeat(8000);
        assert!(a.len() <= 256 * 1024, "{}", a.len());
        let mut p = Pending::default();
        p.arrive("k1", "c-inventada", &a, 100);
        let started = std::time::Instant::now();
        let other = p.arrive("k1", "c-inventada", &b, 200);
        assert!(started.elapsed() < bound, "{:?}", started.elapsed());
        assert!(other.iter().all(|c| matches!(c, Change::New(_))));
        assert_eq!(p.items.len(), 16_000);
    }

    #[test]
    fn the_same_commands_in_another_order_are_a_repeat() {
        // The duck-os reads a request's commands as a set (`repeats._acts`): in another order
        // they are the same acts, and the same words make it the same request asked again.
        let mut p = Pending::default();
        let ab = "> **Para você:** Rodar os dois.\n>\n> `bash a.sh`\n>\n> `bash b.sh`\n";
        let ba = "Outra.\n\n> **Para você:** Rodar os dois.\n>\n> `bash b.sh`\n>\n> `bash a.sh`\n";
        let first = p.arrive("k1", "c-inventada", ab, 100)[0].id();
        assert_eq!(p.items[0].commands.len(), 2, "{:?}", p.items[0].commands);
        assert_eq!(
            p.arrive("k1", "c-inventada", ba, 200),
            vec![Change::Joined(first.clone())]
        );
        assert_eq!(p.items.len(), 1);
        let open = p.open(&first).unwrap();
        assert_eq!(open.commands, ["bash a.sh", "bash b.sh"]);
        assert_eq!(open.repeats[0].commands, ["bash b.sh", "bash a.sh"]);
    }

    fn near(rows: &[&str]) -> Near {
        Near {
            rows: rows.iter().map(|r| r.to_string()).collect(),
            names: Words::new(),
            profile: None,
            default: None,
            name: None,
        }
    }

    /// The list of row `key` with every row of `rows` in the default, through the rail as the
    /// argosd builds it (`Rail`, with the default's id).
    fn list_of(p: &Pending, key: &str, rows: &[&str]) -> View {
        let rail: Vec<(&str, AskedIn)> = rows.iter().map(|k| (*k, AskedIn::Default)).collect();
        p.view_in(
            key,
            Rail {
                rows: &rail,
                default: Some("padrao-inventado"),
            },
        )
    }

    /// A row's own list, alone on the rail.
    fn open_for(p: &Pending, key: &str) -> Vec<Item> {
        list_of(p, key, &[key]).here
    }

    /// `near`, with the profile its requests are asked in.
    fn near_in(rows: &[&str], profile: &str) -> Near {
        Near {
            profile: Some(named(profile)),
            ..near(rows)
        }
    }

    fn named(profile: &str) -> AskedIn {
        AskedIn::Named(profile.to_string())
    }

    /// Rows of the rail, each of a profile by its id.
    fn rail(rows: &[(&'static str, &str)]) -> Vec<(&'static str, AskedIn)> {
        rows.iter().map(|(k, p)| (*k, named(p))).collect()
    }

    fn task_text(title: &str) -> String {
        format!("> **Para você:** {title}.\n")
    }

    fn line_ids(items: &[Item]) -> Vec<String> {
        items.iter().map(|i| i.id.clone()).collect()
    }

    /// A Para você that asks `command`, naming the request `of` it repeats when there is one.
    fn asking(title: &str, of: Option<&str>, command: &str) -> String {
        let relay = of.map(|id| format!(" (pedido {id})")).unwrap_or_default();
        format!("> **Para você:** {title}{relay}.\n>\n> `{command}`\n")
    }

    #[test]
    fn a_note_past_the_cap_proves_nothing() {
        let plain = "Gravei em /tmp/saida.txt.";
        assert_eq!(settles(Kind::Task, plain), Settled::Left);
        let at_cap = format!("{plain}{}", " ".repeat(NOTE_MAX - plain.chars().count()));
        assert_eq!(at_cap.chars().count(), NOTE_MAX);
        assert_eq!(settles(Kind::Task, &at_cap), Settled::Left);
        // Kept on disk longer than a check takes today: read as no proof, never past the cap.
        let past = format!("{at_cap}é");
        assert_eq!(settles(Kind::Task, &past), Settled::Stays);
        assert_eq!(settles(Kind::Decision, "Ele aprovou a A."), Settled::Left);
        let answered_past = format!("Ele aprovou a A.{}", " ".repeat(NOTE_MAX));
        assert_eq!(settles(Kind::Decision, &answered_past), Settled::Stays);
    }

    #[test]
    fn a_check_with_a_plain_proof_leaves_into_the_fold() {
        let one = rail(&[("k1", "a"), ("k9", "b")]);
        let at = near_in(&["k1"], "a");
        let mut p = Pending::default();
        let file = p.arrive_among("k1", "c-um", &task_text("Gerar o relatório"), 100, &at)[0].id();
        let pr = p.arrive_among("k1", "c-um", &task_text("Abrir o conserto"), 110, &at)[0].id();
        let looked = p.arrive_among("k1", "c-um", &task_text("Olhar a fila"), 120, &at)[0].id();
        let decide = p.arrive_among(
            "k1",
            "c-um",
            "> **Decisão sua:** Qual painel fica?\n",
            130,
            &at,
        )[0]
        .id();
        let note = "Gravei em /tmp/saida.txt.";
        assert_eq!(
            p.check_in(&file, note, Some("k1"), &one, 200),
            Ok(Settled::Left)
        );
        // A PR waits for whoever confirms it, with the note on it.
        let cited = "Subiu no PR #12, gravei em /tmp/saida.txt.";
        assert_eq!(p.check_in(&pr, cited, None, &one, 210), Ok(Settled::Waits));
        assert_eq!(
            p.check_in(&looked, "vi feito", None, &one, 220),
            Ok(Settled::Stays)
        );
        // A decision leaves only with his answer: a time is none.
        let time = "Às 14:05 o painel abriu.";
        assert_eq!(
            p.check_in(&decide, time, None, &one, 230),
            Ok(Settled::Stays)
        );
        let answered = "Ele aprovou a A.";
        assert_eq!(
            p.check_in(&decide, answered, None, &one, 240),
            Ok(Settled::Left)
        );

        let v = p.view_in("k1", &one);
        assert_eq!(line_ids(&v.here), [pr.clone(), looked.clone()]);
        assert_eq!(p.count_in("k1", &one), 2);
        assert_eq!(
            line_ids(&v.cleared),
            [decide.clone(), file.clone()],
            "newest first"
        );
        let left = &v.cleared[1];
        assert_eq!(
            (left.state, left.cleared_at, left.checked_at),
            (State::Cleared, Some(200), Some(200))
        );
        assert_eq!(
            (left.checked_by.as_deref(), left.note.as_deref()),
            (Some("k1"), Some(note))
        );
        assert_eq!(p.open(&pr).unwrap().note.as_deref(), Some(cited));
        assert_eq!(p.open(&pr).unwrap().checked_at, Some(210));
        // Off the list: no row holds it, and a check of it again is refused.
        assert!(p.rows_of(&file).is_empty());
        assert_eq!(p.check_in(&file, note, None, &one, 250), Err(LEFT.into()));
        // Another profile's fold never shows it.
        assert!(p.view_in("k9", &one).cleared.is_empty());
        // The file keeps it.
        let back = Pending::from_json(&p.to_json()).unwrap();
        assert_eq!(back.items, p.items);
        // One the window saw, in the fold, seen again in a redraw: no news, as one taken off.
        let shown = p.see(seen("k1", None, "Trocar o cabo."), 300).id();
        p.check_in(&shown, note, None, &one, 310).unwrap();
        assert_eq!(p.see(seen("k1", None, "Trocar o cabo."), 320), Change::Same);
        assert_eq!(line_ids(&p.view_in("k1", &one).cleared)[0], shown);
    }

    #[test]
    fn a_proof_in_a_group_takes_the_whole_group_only_when_all_ask_the_same() {
        let one = rail(&[("k1", "a"), ("k2", "a"), ("k3", "a")]);
        let at = near_in(&["k1", "k2", "k3"], "a");
        let proof = "Gravei em /tmp/saida.txt.";

        // All ask the same command: a check of a repeat takes the whole group.
        let mut p = Pending::default();
        let first = p.arrive_among(
            "k1",
            "c-um",
            &asking("Limpar a fila", None, "make limpa"),
            100,
            &at,
        )[0]
        .id();
        p.arrive_among(
            "k2",
            "c-dois",
            &asking("Ver a fila", Some(&first), "make limpa"),
            110,
            &at,
        );
        let again = p.open(&first).unwrap().repeats[0].id.clone();
        assert_eq!(
            p.check_in(&again, proof, None, &one, 200),
            Ok(Settled::Left)
        );
        let v = p.view_in("k2", &one);
        assert!(v.here.is_empty());
        assert_eq!(line_ids(&v.cleared), [first.as_str()]);
        assert_eq!(v.cleared[0].repeats.len(), 1, "the group left as one");

        // Another command in the group: only the one named leaves.
        let mut p = Pending::default();
        let first = p.arrive_among(
            "k1",
            "c-um",
            &asking("Limpar a fila", None, "make limpa"),
            100,
            &at,
        )[0]
        .id();
        p.arrive_among(
            "k2",
            "c-dois",
            &asking("Ver a fila", Some(&first), "make ver"),
            110,
            &at,
        );
        p.arrive_among(
            "k3",
            "c-tres",
            &asking("Medir a fila", Some(&first), "make mede"),
            120,
            &at,
        );
        let (two, three) = {
            let r = &p.open(&first).unwrap().repeats;
            (r[0].id.clone(), r[1].id.clone())
        };
        // A repeat named: it leaves as its own line; the group keeps the check.
        assert_eq!(p.check_in(&two, proof, None, &one, 200), Ok(Settled::Left));
        let v = p.view_in("k2", &one);
        assert_eq!(line_ids(&v.cleared), [two.as_str()]);
        assert!(v.cleared[0].repeats.is_empty());
        let group = p.open(&first).unwrap();
        assert_eq!(
            group
                .repeats
                .iter()
                .map(|r| r.id.clone())
                .collect::<Vec<_>>(),
            [three.as_str()]
        );
        assert_eq!(
            group.note.as_deref(),
            Some(proof),
            "the check stays on the group"
        );
        assert!(
            line_ids(&p.view_in("k2", &one).here).is_empty(),
            "k2 holds nothing open now"
        );

        // The first named: it leaves alone, and its oldest repeat is the group's first.
        let mut p = Pending::default();
        let first = p.arrive_among(
            "k1",
            "c-um",
            &asking("Limpar a fila", None, "make limpa"),
            100,
            &at,
        )[0]
        .id();
        p.arrive_among(
            "k2",
            "c-dois",
            &asking("Ver a fila", Some(&first), "make ver"),
            110,
            &at,
        );
        p.arrive_among(
            "k3",
            "c-tres",
            &asking("Medir a fila", Some(&first), "make mede"),
            120,
            &at,
        );
        let (two, three) = {
            let r = &p.open(&first).unwrap().repeats;
            (r[0].id.clone(), r[1].id.clone())
        };
        assert_eq!(
            p.check_in(&first, proof, None, &one, 200),
            Ok(Settled::Left)
        );
        let v = p.view_in("k1", &one);
        assert_eq!(line_ids(&v.cleared), [first.as_str()]);
        assert!(v.cleared[0].repeats.is_empty());
        let now_first = p.open(&two).unwrap();
        assert_eq!(
            now_first
                .repeats
                .iter()
                .map(|r| r.id.clone())
                .collect::<Vec<_>>(),
            [three.as_str()]
        );
        assert_eq!(now_first.commands, ["make ver"]);
        assert_eq!(
            now_first.note.as_deref(),
            Some(proof),
            "it was checked with the group"
        );
        assert_eq!(line_ids(&p.view_in("k3", &one).here), [two.as_str()]);
        assert!(line_ids(&p.view_in("k1", &one).here).is_empty());
    }

    #[test]
    fn a_crossed_repeat_stays_open_when_its_group_leaves() {
        // A group kept before requests kept their profile, whose rows the table now puts in two
        // profiles: the crossed repeat is no member (the duck-os's `_group`), so a proof that takes
        // the group leaves it open, as its own line in its own profile.
        let mut p = Pending::default();
        let at = near(&["k1", "k2"]);
        let first = p.arrive_among(
            "k1",
            "c-um",
            &asking("Limpar a fila", None, "make limpa"),
            100,
            &at,
        )[0]
        .id();
        p.arrive_among(
            "k2",
            "c-dois",
            &asking("Ver a fila", Some(&first), "make limpa"),
            110,
            &at,
        );
        let again = p.open(&first).unwrap().repeats[0].id.clone();
        let two = rail(&[("k1", "a"), ("k2", "b")]);
        let proof = "Gravei em /tmp/saida.txt.";
        assert_eq!(
            p.check_in(&first, proof, None, &two, 200),
            Ok(Settled::Left)
        );
        assert_eq!(line_ids(&p.view_in("k1", &two).cleared), [first.as_str()]);
        assert!(p.view_in("k1", &two).cleared[0].repeats.is_empty());
        assert_eq!(line_ids(&p.view_in("k2", &two).here), [again.as_str()]);
        assert_eq!(p.open(&again).unwrap().state, State::Open);
    }

    #[test]
    fn a_request_keeps_the_name_of_the_session_that_asked_it() {
        // The duck-os's `session_title`: a row that left the rail still names its requests,
        // by the name its session had when it asked, a repeat by its own.
        let one = rail(&[("k1", "a"), ("k2", "a")]);
        let of = |name: &str| Near {
            name: Some(name.to_string()),
            ..near_in(&["k1", "k2"], "a")
        };
        let mut p = Pending::default();
        let first = p.arrive_among(
            "k1",
            "c-um",
            &asking("Limpar a fila", None, "make limpa"),
            100,
            &of("teste-um"),
        )[0]
        .id();
        p.arrive_among(
            "k2",
            "c-dois",
            &asking("Ver a fila", Some(&first), "make outra"),
            110,
            &of("teste-dois"),
        );
        let named_as = |p: &Pending, id: &str| {
            p.items
                .iter()
                .find(|i| i.id == id)
                .and_then(|i| i.session_name.clone())
        };
        assert_eq!(named_as(&p, &first).as_deref(), Some("teste-um"));
        let again = p.open(&first).unwrap().repeats[0].clone();
        assert_eq!(again.session_name.as_deref(), Some("teste-dois"));
        // Its own proof takes the repeat alone into the fold, as its own line, with its name.
        let proof = "Gravei em /tmp/saida.txt.";
        assert_eq!(
            p.check_in(&again.id, proof, None, &one, 200),
            Ok(Settled::Left)
        );
        assert_eq!(named_as(&p, &again.id).as_deref(), Some("teste-dois"));
        // Desfazer puts it back under its first, with its name; separar parts it, with its name.
        p.restore(&again.id, 300).unwrap();
        let back = &p.open(&first).unwrap().repeats[0];
        assert_eq!(back.session_name.as_deref(), Some("teste-dois"));
        p.separate(&again.id).unwrap();
        assert_eq!(named_as(&p, &again.id).as_deref(), Some("teste-dois"));
        // What the window saw keeps the name the argosd filled.
        let window = Seen {
            name: Some("teste-tres".into()),
            ..seen("k3", None, "Rodar o roteiro.")
        };
        let seen_id = p.see(window, 400).id();
        assert_eq!(named_as(&p, &seen_id).as_deref(), Some("teste-tres"));
    }

    #[test]
    fn the_fold_undoes_clears_and_ages_out() {
        let one = rail(&[("k1", "a"), ("k2", "a"), ("k3", "a")]);
        let at = near_in(&["k1", "k2", "k3"], "a");
        let proof = "Gravei em /tmp/saida.txt.";
        let mut p = Pending::default();
        let first = p.arrive_among(
            "k1",
            "c-um",
            &asking("Limpar a fila", None, "make limpa"),
            100,
            &at,
        )[0]
        .id();
        p.arrive_among(
            "k2",
            "c-dois",
            &asking("Ver a fila", Some(&first), "make ver"),
            110,
            &at,
        );
        p.arrive_among(
            "k3",
            "c-tres",
            &asking("Medir a fila", Some(&first), "make mede"),
            120,
            &at,
        );
        let two = p.open(&first).unwrap().repeats[0].id.clone();

        // His undo, with no time limit: a repeat that left alone goes back under its first,
        // open and with no check of its own.
        p.check_in(&two, proof, None, &one, 200).unwrap();
        let day = 24 * 60 * 60;
        p.restore(&two, 200 + 3 * day).unwrap();
        let group = p.open(&first).unwrap();
        assert_eq!(
            group
                .repeats
                .iter()
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>()[0],
            two
        );
        assert!(p.view_in("k2", &one).cleared.is_empty());
        assert_eq!(line_ids(&p.view_in("k2", &one).here), [first.as_str()]);

        // A first that left alone comes back as its own line: the group took a new first.
        p.check_in(&first, proof, None, &one, 300).unwrap();
        p.restore(&first, 400).unwrap();
        let back = p.open(&first).unwrap();
        assert!(
            (
                back.repeats.is_empty(),
                back.note.is_none(),
                back.checked_at.is_none()
            ) == (true, true, true)
        );
        assert!(back.cleared_at.is_none());
        assert!(p.open(&two).is_some(), "the new first stays");

        // Limpar: what is still in the fold is taken off, as his Tirar; the rest is untouched.
        p.check_in(&first, proof, None, &one, 500).unwrap();
        assert_eq!(
            p.clear(&[first.as_str(), two.as_str(), "0000000000000000"], 600),
            1
        );
        assert_eq!(
            p.items.iter().find(|i| i.id == first).unwrap().state,
            State::Removed
        );
        assert!(p.open(&two).is_some(), "an open one named is untouched");
        assert!(p.view_in("k1", &one).cleared.is_empty());

        // 14 days in the fold: it is taken off, as the duck-os's prune; a younger one stays.
        let mut p = Pending::default();
        let old = p.arrive_among("k1", "c-um", &task_text("Gerar o relatório"), 100, &at)[0].id();
        let young = p.arrive_among("k1", "c-um", &task_text("Abrir o conserto"), 110, &at)[0].id();
        p.check_in(&old, proof, None, &one, 1_000).unwrap();
        p.check_in(&young, proof, None, &one, 1_000 + day).unwrap();
        assert!(
            p.prune(1_000 + FOLD_DAYS * day).is_empty(),
            "14 days to the second stays"
        );
        assert_eq!(p.prune(1_000 + FOLD_DAYS * day + 1), [old.as_str()]);
        assert_eq!(
            p.items.iter().find(|i| i.id == old).unwrap().state,
            State::Removed
        );
        assert_eq!(line_ids(&p.view_in("k1", &one).cleared), [young.as_str()]);
        assert!(p.prune(1_000 + FOLD_DAYS * day + 1).is_empty(), "once");
        // Undone after the prune: no longer in the fold.
        assert!(p.restore(&old, 1_000 + FOLD_DAYS * day + 2).is_err());
    }

    #[test]
    fn near_is_the_rows_of_the_profile_and_of_the_client() {
        assert_eq!(client_of("/u/casa/apps/loja"), None);
        assert_eq!(
            client_of("/u/casa/negocios/clientes/alfa-inventada"),
            Some("alfa-inventada")
        );
        assert_eq!(
            client_of("/u/casa/negocios/clientes/alfa-inventada/site/x"),
            Some("alfa-inventada")
        );
        assert_eq!(client_of("/u/casa/negocios/clientes"), Some(CLIENTS_ROOT));
        assert_eq!(client_of("/u/casa/negocios/clientes/"), Some(CLIENTS_ROOT));
        assert_eq!(client_of("/u/casa/negocios/clientes-velhos/x"), None);
        let rows = [
            ("k1", "/u/casa/apps/loja-inventada"),
            ("k2", "/u/casa/apps/pomar"),
            ("k3", "/u/outra-casa/horta"),
            ("k4", "/u/casa/negocios/clientes/alfa-inventada/site"),
            ("k5", "/u/casa/negocios/clientes/alfa-inventada"),
            ("k6", "/u/casa/negocios/clientes/beta-inventada"),
            ("k7", "/u/casa/negocios/clientes"),
        ];
        let profile = |folder: &str| {
            if folder.starts_with("/u/casa/") || folder == "/u/casa" {
                AskedIn::Default
            } else {
                named("perfil-b")
            }
        };
        let of = |key: &str| {
            let mut got: Vec<String> = near_of(&rows, key, profile, None)
                .rows
                .into_iter()
                .collect();
            got.sort();
            got
        };
        assert_eq!(of("k1"), ["k1", "k2"]);
        assert_eq!(of("k3"), ["k3"]);
        assert_eq!(of("k4"), ["k4", "k5"]);
        assert_eq!(of("k6"), ["k6"]);
        assert_eq!(of("k7"), ["k7"]);
        assert_eq!(of("k9"), ["k9"], "a row off the rail has only itself");
        // The profile of the row that asks goes on each request it asks.
        assert_eq!(
            near_of(&rows, "k1", profile, None).profile,
            Some(AskedIn::Default)
        );
        assert_eq!(
            near_of(&rows, "k3", profile, None).profile,
            Some(named("perfil-b"))
        );
        assert_eq!(near_of(&rows, "k9", profile, None).profile, None);
        let names = near_of(&rows, "k1", profile, None).names;
        for name in ["loja", "pomar", "horta"] {
            assert!(names.contains(name), "{name} in {names:?}");
        }
    }

    #[test]
    fn a_row_that_repeated_holds_the_first_as_its_own() {
        // As the duck-os's page_view: a line is a session's when its first or one of its
        // repeats is (review of #216: argos_pending of the row that repeated lost the request,
        // and its id).
        let mut p = Pending::default();
        let profile = near(&["k1", "k2", "k3"]);
        let title = "Publicar o relatório mensal de vendas";
        let first = p.arrive_among("k1", "c-um", &task_text(title), 100, &profile)[0].id();
        let text = task_text("Publicar relatório mensal das vendas agora");
        p.arrive_among("k2", "c-dois", &text, 110, &profile);
        let other =
            p.arrive_among("k3", "c-tres", &task_text("Medir a fila"), 120, &profile)[0].id();
        let ids = |items: Vec<Item>| items.into_iter().map(|i| i.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(open_for(&p, "k1")), [first.as_str()]);
        assert_eq!(ids(open_for(&p, "k2")), [first.as_str()]);
        assert_eq!(ids(open_for(&p, "k3")), [other.as_str()]);
        let rows = ["k1", "k2", "k3"];
        let view = list_of(&p, "k2", &rows);
        assert_eq!(ids(view.here), [first.as_str()]);
        assert_eq!(ids(view.elsewhere), [other.as_str()]);
        assert_eq!(ids(list_of(&p, "k1", &rows).here), [first.as_str()]);
        // Parted, the row holds its own again, and the first is the other row's.
        let again = p.open(&first).unwrap().repeats[0].id.clone();
        p.separate(&again).unwrap();
        assert_eq!(ids(open_for(&p, "k2")), [again.as_str()]);
        assert_eq!(
            ids(list_of(&p, "k2", &rows).elsewhere),
            [first.as_str(), other.as_str()]
        );
    }

    #[test]
    fn a_repeat_parted_is_its_own_request_again_for_good() {
        let mut p = Pending::default();
        let profile = near(&["k1", "k2"]);
        let title = "Publicar o relatório mensal de vendas";
        let first = p.arrive_among("k1", "c-um", &task_text(title), 100, &profile)[0].id();
        let text = task_text("Publicar relatório mensal das vendas agora");
        assert_eq!(
            p.arrive_among("k2", "c-dois", &text, 120, &profile),
            vec![Change::Joined(first.clone())]
        );
        let later = p.arrive_among("k1", "c-um", &task_text("Medir a fila"), 125, &profile)[0].id();
        p.check(&first, "vi feito").unwrap();
        let again = p.open(&first).unwrap().repeats[0].id.clone();
        assert_eq!(p.separate(&first), Err(NOT_A_REPEAT.to_string()));
        assert_eq!(p.separate("ffffffffffffffff"), Err(UNKNOWN.to_string()));
        assert_eq!(p.separate(&again), Ok(("k1".into(), "k2".into())));
        let own = p.open(&again).unwrap();
        assert_eq!(
            (
                own.key.as_str(),
                own.conversation.as_deref(),
                own.title.as_str()
            ),
            (
                "k2",
                Some("c-dois"),
                "Publicar relatório mensal das vendas agora"
            )
        );
        assert_eq!(
            (own.kind, own.state, own.seen_at),
            (Kind::Task, State::Open, 120)
        );
        assert_eq!(own.arrivals, vec![again.as_str()]);
        assert_eq!(
            own.note, None,
            "the note was about the group: it stays with the first"
        );
        let kept = p.open(&first).unwrap();
        assert!(kept.repeats.is_empty());
        assert_eq!(kept.note.as_deref(), Some("vi feito"));
        // In the order seen: after the first, before the later one.
        let ids: Vec<&str> = p.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, [first.as_str(), again.as_str(), later.as_str()]);
        let mut pair = [first.clone(), again.clone()];
        pair.sort();
        assert_eq!(p.parted, vec![pair]);
        // The same turn again is no news, and it never goes back under the first.
        assert_eq!(
            p.arrive_among("k2", "c-dois", &text, 130, &profile),
            vec![Change::Same]
        );
        assert!(p.open(&first).unwrap().repeats.is_empty());
        assert_eq!(p.separate(&again), Err(NOT_A_REPEAT.to_string()));
        // The file keeps the pair.
        assert_eq!(Pending::from_json(&p.to_json()).unwrap(), p);
        // One under a first he took off is gone with it.
        let mut q = Pending::default();
        let gone = q.arrive_among("k1", "c-um", &task_text(title), 100, &profile)[0].id();
        q.arrive_among("k2", "c-dois", &text, 110, &profile);
        let under = q.items[0].repeats[0].id.clone();
        q.remove(&gone, 120).unwrap();
        assert_eq!(q.separate(&under), Err(UNKNOWN.to_string()));
    }

    #[test]
    fn a_parted_decision_comes_back_a_decision_with_what_it_said() {
        // Review of #217: a relay joins whatever kind it names, as the duck-os's
        // `_relayed_first`, and a repeat kept no kind of its own, so a decision parted from a
        // task came back a task, without its "responder".
        let mut p = Pending::default();
        let profile = near(&["k1", "k2"]);
        let task = task_text("Rodar a migração do banco");
        let first = p.arrive_among("k1", "c-um", &task, 100, &profile)[0].id();
        let relay = format!(
            "> **Decisão sua:** Rodo agora ou amanhã? (pedido {first})\n\
             > Recomendo amanhã, com a fila vazia.\n\
             >\n\
             > A janela de manutenção é curta.\n\
             >\n\
             > `make -C ~/lugar/inventado migrar`\n"
        );
        assert_eq!(
            p.arrive_among("k2", "c-dois", &relay, 110, &profile),
            vec![Change::Joined(first.clone())]
        );
        let again = p.open(&first).unwrap().repeats[0].id.clone();
        p.separate(&again).unwrap();
        let own = p.open(&again).unwrap();
        assert_eq!(
            (own.kind, own.title.as_str()),
            (Kind::Decision, "Rodo agora ou amanhã?")
        );
        assert_eq!(
            own.recommendation.as_deref(),
            Some("Recomendo amanhã, com a fila vazia.")
        );
        assert!(
            own.body.contains("A janela de manutenção é curta."),
            "{own:?}"
        );
        assert_eq!(own.commands, ["make -C ~/lugar/inventado migrar"]);
        assert!(answer_of(own).is_some(), "it is answered as a decision");
        assert_eq!(p.open(&first).unwrap().kind, Kind::Task);
        // A repeat kept before it had a kind of its own reads as its first's.
        let old = r#"{"items":[{"id":"aaaaaaaaaaaaaaaa","key":"k1","kind":"decision",
            "title":"Trocar?","state":"open","seen_at":100,"repeats":[{"id":"bbbbbbbbbbbbbbbb",
            "arrival":"bbbbbbbbbbbbbbbb","key":"k2","title":"Trocar já?","seen_at":110,
            "by":"words"}]}]}"#;
        let mut q = Pending::from_json(old).unwrap();
        q.separate("bbbbbbbbbbbbbbbb").unwrap();
        assert_eq!(q.open("bbbbbbbbbbbbbbbb").unwrap().kind, Kind::Decision);
    }

    #[test]
    fn a_parted_one_goes_back_in_its_answer_s_order() {
        // As the duck-os orders a list (asked_at, position, block_order): parted, a repeat
        // stands where its answer put it among the requests of that same turn (review of #217:
        // it went after the new one of its own turn).
        for repeat_first in [true, false] {
            let mut p = Pending::default();
            let profile = near(&["k1", "k2"]);
            let title = "Publicar o relatório mensal de vendas";
            let first = p.arrive_among("k1", "c-um", &task_text(title), 100, &profile)[0].id();
            let (repeat, new, other) = (
                task_text("Publicar relatório mensal das vendas agora"),
                task_text("Medir a fila"),
                task_text("Trocar o disco"),
            );
            let text = if repeat_first {
                format!("{repeat}\n{new}\n{other}")
            } else {
                format!("{new}\n{other}\n{repeat}")
            };
            let changes = p.arrive_among("k2", "c-dois", &text, 110, &profile);
            let fresh: Vec<String> = changes
                .iter()
                .filter_map(|c| match c {
                    Change::New(id) => Some(id.clone()),
                    _ => None,
                })
                .collect();
            let again = p.open(&first).unwrap().repeats[0].id.clone();
            p.separate(&again).unwrap();
            let ids: Vec<&str> = p.items.iter().map(|i| i.id.as_str()).collect();
            let (a, b) = (fresh[0].as_str(), fresh[1].as_str());
            let want = if repeat_first {
                [first.as_str(), again.as_str(), a, b]
            } else {
                [first.as_str(), a, b, again.as_str()]
            };
            assert_eq!(ids, want, "repeat first: {repeat_first}");
            assert_eq!(
                list_of(&p, "k2", &["k1", "k2"])
                    .here
                    .iter()
                    .map(|i| i.id.as_str())
                    .collect::<Vec<_>>(),
                want[1..],
                "repeat first: {repeat_first}"
            );
        }
    }

    #[test]
    fn a_group_counts_and_lists_alike_with_its_first_s_row_off_the_rail() {
        // As the duck-os's page_view, which reads the profile and never the first's session: a
        // group is in a list when any of it is (review of #217: with k1 off the rail, the rail
        // and the map counted 1 for k2, and its list and argos_pending were empty).
        let mut p = Pending::default();
        let profile = near(&["k1", "k2", "k3"]);
        let title = "Publicar o relatório mensal de vendas";
        let first = p.arrive_among("k1", "c-um", &task_text(title), 100, &profile)[0].id();
        let text = task_text("Publicar relatório mensal das vendas agora");
        p.arrive_among("k2", "c-dois", &text, 110, &profile);
        let rows = ["k2", "k3"];
        let ids = |items: Vec<Item>| items.into_iter().map(|i| i.id.clone()).collect::<Vec<_>>();
        let here = ids(list_of(&p, "k2", &rows).here);
        assert_eq!(here, [first.as_str()]);
        assert_eq!(ids(open_for(&p, "k2")), here, "the count is the list's");
        assert_eq!(ids(list_of(&p, "k3", &rows).elsewhere), [first.as_str()]);
        // Nothing of the group on the rail: in no list.
        assert!(list_of(&p, "k3", &["k3"]).elsewhere.is_empty());
    }

    #[test]
    fn a_group_kept_before_its_profile_crossed_into_two_is_each_side_s_own_line() {
        // A group kept before a request stored the profile it was asked in reads each row's
        // profile now. As the duck-os's `crossed`, a join whose ends sit in different profiles
        // does not count, and each stands as its own line in its own profile's list (review of
        // #217: after the profile table moved k2 away from k1, k2's profile listed k1's first).
        let mut p = Pending::default();
        let profile = near(&["k1", "k2", "k4"]);
        let title = "Publicar o relatório mensal de vendas";
        let first = p.arrive_among("k1", "c-um", &task_text(title), 100, &profile)[0].id();
        let text = task_text("Publicar relatório mensal das vendas agora");
        p.arrive_among("k2", "c-dois", &text, 110, &profile);
        let near_k4 = task_text("Publicar relatório mensal de vendas hoje");
        p.arrive_among("k4", "c-quatro", &near_k4, 120, &profile);
        let under = &p.open(&first).unwrap().repeats;
        let (again, kept) = (under[0].id.clone(), under[1].id.clone());
        let ids = |items: &[Item]| items.iter().map(|i| i.id.clone()).collect::<Vec<_>>();
        // One profile: one line, with both under it.
        let one = rail(&[("k1", "a"), ("k2", "a"), ("k3", "a"), ("k4", "a")]);
        let view = p.view_in("k2", &one);
        assert_eq!(ids(&view.here), [first.as_str()]);
        assert_eq!(view.here[0].repeats.len(), 2);
        // The table moves k2 and k3 to another profile.
        let two = rail(&[("k1", "a"), ("k2", "b"), ("k3", "b"), ("k4", "a")]);
        let a = p.view_in("k1", &two);
        assert_eq!(ids(&a.here), [first.as_str()]);
        let left: Vec<&str> = a.here[0].repeats.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            left,
            [kept.as_str()],
            "only its own profile's repeat stays under it"
        );
        assert_eq!(ids(&p.view_in("k4", &two).here), [first.as_str()]);
        let b = p.view_in("k2", &two);
        assert_eq!(ids(&b.here), [again.as_str()]);
        let own = &b.here[0];
        assert_eq!(
            (own.key.as_str(), own.title.as_str(), own.seen_at),
            ("k2", "Publicar relatório mensal das vendas agora", 110)
        );
        assert!(own.repeats.is_empty());
        assert_eq!(ids(&p.view_in("k3", &two).elsewhere), [again.as_str()]);
        for (key, count) in [("k1", 1), ("k2", 1), ("k3", 0), ("k4", 1)] {
            assert_eq!(p.count_in(key, &two), count, "{key}");
        }
        // The rows that hold each, for the daemon to tell.
        assert_eq!(p.rows_of(&first), ["k1", "k2", "k4"]);
        assert_eq!(p.rows_of(&again), ["k1", "k2", "k4"]);
        assert!(p.rows_of("ffffffffffffffff").is_empty());
        // His Tirar on a crossed line takes that request off alone, and its desfazer brings it
        // back as its own line.
        p.remove(&again, 200).unwrap();
        assert_eq!(p.rows_of(&first), ["k1", "k4"]);
        assert!(p.view_in("k2", &two).here.is_empty());
        let still: Vec<&str> = p
            .open(&first)
            .unwrap()
            .repeats
            .iter()
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(still, [kept.as_str()]);
        p.restore(&again, 205).unwrap();
        assert_eq!(ids(&p.view_in("k2", &two).here), [again.as_str()]);
        assert!(
            p.open(&first)
                .unwrap()
                .repeats
                .iter()
                .all(|r| r.id != again)
        );
        // An agent's check on a crossed line checks it alone, as the duck-os's `_group` of a
        // crossed row is that row (review of #219: the line could only leave by his Tirar).
        let mut q = Pending::default();
        let first = q.arrive_among("k1", "c-um", &task_text(title), 100, &profile)[0].id();
        q.arrive_among("k2", "c-dois", &text, 110, &profile);
        let again = q.open(&first).unwrap().repeats[0].id.clone();
        q.check_in(&again, "vi feito", None, &two, 0).unwrap();
        let own = q.view_in("k2", &two).here;
        assert_eq!(ids(&own), [again.as_str()]);
        assert_eq!(own[0].note.as_deref(), Some("vi feito"));
        let kept = q.open(&first).unwrap();
        assert!(kept.repeats.is_empty() && kept.note.is_none(), "{kept:?}");
        // A repeat kept before it had a kind of its own stands with its first's.
        let old = r#"{"items":[{"id":"aaaaaaaaaaaaaaaa","key":"k1","kind":"decision",
            "title":"Trocar?","state":"open","seen_at":100,"repeats":[{"id":"bbbbbbbbbbbbbbbb",
            "arrival":"bbbbbbbbbbbbbbbb","key":"k2","title":"Trocar já?","seen_at":110,
            "by":"words"}]}]}"#;
        let r = Pending::from_json(old).unwrap();
        let crossed = r.view_in("k2", &rail(&[("k1", "a"), ("k2", "b")])).here;
        assert_eq!(ids(&crossed), ["bbbbbbbbbbbbbbbb"]);
        assert_eq!(crossed[0].kind, Kind::Decision);
    }

    #[test]
    fn a_request_asked_in_the_default_is_the_default_s_whatever_its_id() {
        // As the duck-os keeps the default as no profile (`profiles.canonical`): a request asked
        // with no table kept the built-in id, and the first table, with a default of another id,
        // hid it (review of #219). The default is the default whatever it is called.
        let mut p = Pending::default();
        let asked = Near {
            profile: Some(AskedIn::Default),
            ..near(&["k1", "k2"])
        };
        let first = p.arrive_among("k1", "c-um", &task_text("Medir a fila"), 100, &asked)[0].id();
        let ids = |items: &[Item]| items.iter().map(|i| i.id.clone()).collect::<Vec<_>>();
        let default = [("k1", AskedIn::Default), ("k2", AskedIn::Default)];
        assert_eq!(ids(&p.view_in("k2", &default).elsewhere), [first.as_str()]);
        assert_eq!(p.count_in("k1", &default), 1);
        // Its row moves to a profile of its own: the request stays the default's.
        let moved = [("k1", named("a")), ("k2", AskedIn::Default)];
        assert_eq!(p.count_in("k1", &moved), 0);
        assert_eq!(ids(&p.view_in("k2", &moved).elsewhere), [first.as_str()]);
        // The file says "default", and reads back.
        assert!(
            p.to_json().contains(r#""profile": "default""#),
            "{}",
            p.to_json()
        );
        assert_eq!(Pending::from_json(&p.to_json()).unwrap(), p);
    }

    #[test]
    fn a_profile_that_becomes_the_default_keeps_its_requests() {
        // Review of #219 at e0cb690: a request kept as `Named("outro")` vanished from every list
        // when the table made "outro" the default. The duck-os compares a stored profile against
        // the default of now (`profiles.same`); the stored value never changes.
        use crate::profile::ProfileTable;
        let mut p = Pending::default();
        let asked = Near {
            profile: Some(named("outro")),
            ..near(&["k1", "k2"])
        };
        let first = p.arrive_among("k1", "c-um", &task_text("Medir a fila"), 100, &asked)[0].id();
        p.arrive_among(
            "k2",
            "c-dois",
            &format!("> **Para você:** Ver a fila (pedido {first}).\n"),
            110,
            &asked,
        );
        let ids = |items: &[Item]| items.iter().map(|i| i.id.clone()).collect::<Vec<_>>();
        let rows_of = |table: &ProfileTable| -> Vec<(&'static str, AskedIn)> {
            vec![
                ("k1", AskedIn::of(table, "/u/outro/a")),
                ("k2", AskedIn::of(table, "/u/outro/b")),
                ("k3", AskedIn::of(table, "/u/casa/c")),
            ]
        };
        for (table, default) in [
            ("outro\t/u/outro\ncasa\t/u/casa\npadrao\tcasa\n", "casa"),
            ("outro\t/u/outro\ncasa\t/u/casa\npadrao\toutro\n", "outro"),
            ("outro\t/u/outro\ncasa\t/u/casa\npadrao\tcasa\n", "casa"),
        ] {
            let table = ProfileTable::parse(table).unwrap();
            assert_eq!(table.default_id(), default);
            let rows = rows_of(&table);
            let rail = Rail {
                rows: &rows,
                default: Some(table.default_id()),
            };
            assert_eq!(p.count_in("k1", rail), 1, "{default}");
            assert_eq!(
                ids(&p.view_in("k1", rail).here),
                [first.as_str()],
                "{default}"
            );
            // The group, and its repeat with it: no crossed line.
            assert_eq!(p.view_in("k1", rail).here[0].repeats.len(), 1, "{default}");
            assert_eq!(
                ids(&p.view_in("k2", rail).here),
                [first.as_str()],
                "{default}"
            );
            assert!(p.view_in("k3", rail).elsewhere.is_empty(), "{default}");
        }
        // A request the window saw, crossed by a stored default of another id: the same reading.
        assert_eq!(canon(&named("outro"), Some("outro")), &AskedIn::Default);
        assert_eq!(canon(&named("outro"), Some("casa")), &named("outro"));
        assert_eq!(canon(&named("outro"), None), &named("outro"));
    }

    #[test]
    fn a_request_joins_only_one_of_the_profile_it_is_asked_in_now() {
        // Review of #219 at 70aa5c5: a request joined by its row on the rail now, never by the
        // profile the first was kept in. The duck-os checks `profiles.same` at all three joins
        // (`_first_like`, `_relayed_first`, `candidates.pick`).
        use crate::profile::ProfileTable;
        let table = ProfileTable::parse("outro\t/u/outro\ncasa\t/u/casa\npadrao\tcasa\n").unwrap();
        let near_at = |rows: &[(&str, &str)], key: &str| {
            near_of(
                rows,
                key,
                |f| AskedIn::of(&table, f),
                Some(table.default_id()),
            )
        };
        let mut p = Pending::default();
        let asked = task_text("Trocar a chave da horta");
        let before = [("k1", "/u/outro/loja"), ("k2", "/u/casa/b")];
        let first = p.arrive_among("k1", "c-um", &asked, 100, &near_at(&before, "k1"))[0].id();
        assert_eq!(p.open(&first).unwrap().profile, Some(named("outro")));
        // (h) k1's folder moves to casa, and it asks the same again: a request of its own in
        // casa, never the outro one again.
        let after = [("k1", "/u/casa/loja"), ("k2", "/u/casa/b")];
        let again = format!("Outra vez.\n\n{asked}");
        let got = p.arrive_among("k1", "c-um", &again, 110, &near_at(&after, "k1"));
        let mine = match &got[0] {
            Change::New(id) => id.clone(),
            other => panic!("{other:?}"),
        };
        let rows: Vec<(&str, AskedIn)> = after
            .iter()
            .map(|(k, f)| (*k, AskedIn::of(&table, f)))
            .collect();
        let ids = |items: &[Item]| items.iter().map(|i| i.id.clone()).collect::<Vec<_>>();
        let rail = Rail {
            rows: &rows,
            default: Some(table.default_id()),
        };
        assert_eq!(p.count_in("k1", rail), 1);
        assert_eq!(ids(&p.view_in("k1", rail).here), [mine.as_str()]);
        // (g) Another row of casa asks something alike: it joins casa's, never the outro one.
        let alike = task_text("Trocar a chave da horta agora");
        assert_eq!(
            p.arrive_among("k2", "c-dois", &alike, 120, &near_at(&after, "k2")),
            vec![Change::Joined(mine.clone())]
        );
        // The id of the outro one, cited: no join either.
        let cited = format!("> **Para você:** Ver a chave (pedido {first}).\n");
        let got = p.arrive_among("k2", "c-dois", &cited, 130, &near_at(&after, "k2"));
        assert!(matches!(&got[0], Change::New(_)), "{got:?}");
        // He takes the outro one off: casa's requests stay, listed and counted.
        p.remove(&first, 140).unwrap();
        assert_eq!(p.count_in("k2", rail), 2);
        assert_eq!(p.count_in("k1", rail), 1);
        // A request kept in outro, when outro is the default now, is the default's: a row of
        // outro asking something alike joins it.
        let mut q = Pending::default();
        let rows = [("k1", "/u/outro/loja"), ("k2", "/u/outro/x")];
        let kept = q.arrive_among("k1", "c-um", &asked, 100, &near_at(&rows, "k1"))[0].id();
        let now = ProfileTable::parse("outro\t/u/outro\ncasa\t/u/casa\npadrao\toutro\n").unwrap();
        let near_now = near_of(
            &rows,
            "k2",
            |f| AskedIn::of(&now, f),
            Some(now.default_id()),
        );
        assert_eq!(near_now.profile, Some(AskedIn::Default));
        assert_eq!(
            q.arrive_among("k2", "c-dois", &alike, 110, &near_now),
            vec![Change::Joined(kept)]
        );
    }

    #[test]
    fn a_folder_is_of_the_default_by_whatever_id_the_table_gives_it() {
        use crate::profile::ProfileTable;
        let none = ProfileTable::default();
        assert_eq!(AskedIn::of(&none, "/u/casa/loja"), AskedIn::Default);
        let first = ProfileTable::parse("outro\t/u/outro\npadrao\tcasa\n").unwrap();
        assert_eq!(AskedIn::of(&first, "/u/casa/loja"), AskedIn::Default);
        assert_eq!(AskedIn::of(&first, "/u/outro/x"), named("outro"));
        let renamed = ProfileTable::parse("outro\t/u/outro\npadrao\tlar\n").unwrap();
        assert_eq!(AskedIn::of(&renamed, "/u/casa/loja"), AskedIn::Default);
    }

    #[test]
    fn a_request_stays_in_the_profile_it_was_asked_in() {
        // As the duck-os keeps a request's profile from its birth (`TerminalJob.profile`) and its
        // page reads it: a change of the table never moves a request into another profile's list
        // (review of #219: with its first's row off the rail, a group went to the profile of
        // whoever repeated it first).
        let mut p = Pending::default();
        let profile = near_in(&["k1", "k2", "k4"], "a");
        let title = "Publicar o relatório mensal de vendas";
        let first = p.arrive_among("k1", "c-um", &task_text(title), 100, &profile)[0].id();
        let text = task_text("Publicar relatório mensal das vendas agora");
        p.arrive_among("k2", "c-dois", &text, 110, &profile);
        let near_k4 = task_text("Publicar relatório mensal de vendas hoje");
        p.arrive_among("k4", "c-quatro", &near_k4, 120, &profile);
        let group = p.open(&first).unwrap();
        assert_eq!(group.profile, Some(named("a")));
        assert!(group.repeats.iter().all(|r| r.profile == Some(named("a"))));
        let ids = |items: &[Item]| items.iter().map(|i| i.id.clone()).collect::<Vec<_>>();
        // The table moves k2 and k3 to another profile: the group stays whole in its own.
        let two = rail(&[("k1", "a"), ("k2", "b"), ("k3", "b"), ("k4", "a")]);
        let a = p.view_in("k1", &two);
        assert_eq!(ids(&a.here), [first.as_str()]);
        assert_eq!(a.here[0].repeats.len(), 2);
        assert_eq!(ids(&p.view_in("k4", &two).here), [first.as_str()]);
        let b = p.view_in("k2", &two);
        assert!(b.here.is_empty() && b.elsewhere.is_empty(), "{b:?}");
        assert!(p.view_in("k3", &two).elsewhere.is_empty());
        for (key, count) in [("k1", 1), ("k2", 0), ("k3", 0), ("k4", 1)] {
            assert_eq!(p.count_in(key, &two), count, "{key}");
        }
        // With the first's row off the rail too, it never goes to the other profile.
        let off = rail(&[("k2", "b"), ("k3", "b"), ("k4", "a")]);
        assert!(p.view_in("k2", &off).here.is_empty());
        assert!(p.view_in("k3", &off).elsewhere.is_empty());
        assert_eq!(ids(&p.view_in("k4", &off).here), [first.as_str()]);
        // An agent's check of a repeat asked in its group's profile is the group's, as the
        // duck-os checks a whole group: the group stays whole (review of #219: any client undid
        // a join only the window may part).
        let again = p.open(&first).unwrap().repeats[0].id.clone();
        p.check_in(&again, "vi feito", None, &two, 0).unwrap();
        let group = p.open(&first).unwrap();
        assert_eq!(
            (group.repeats.len(), group.note.as_deref()),
            (2, Some("vi feito"))
        );
        assert!(p.open(&again).is_none() && p.parted.is_empty());
        // One the window saw keeps the profile the argosd gave it.
        let mut asked = seen("k3", Some("c-tres"), "Medir a fila.");
        asked.profile = Some(named("b"));
        let id = p.see(asked, 130).id();
        assert_eq!(p.open(&id).unwrap().profile, Some(named("b")));
        let back = rail(&[("k1", "a"), ("k3", "a")]);
        assert!(p.view_in("k1", &back).elsewhere.iter().all(|i| i.id != id));
    }

    #[test]
    fn a_repeat_joins_the_oldest_open_alike_across_rows_of_the_profile() {
        let mut p = Pending::default();
        let profile = near(&["k1", "k2", "k3"]);
        let title = "Publicar o relatório mensal de vendas";
        // Another profile's, the oldest: never joined.
        let foreign =
            p.arrive_among("k9", "c-nove", &task_text(title), 100, &near(&["k9"]))[0].id();
        let first = p.arrive_among("k1", "c-um", &task_text(title), 110, &profile)[0].id();
        assert_ne!(first, foreign);
        assert_eq!(p.items.len(), 2);
        // Another session of the profile, in other words: it goes under the first.
        let text = task_text("Publicar relatório mensal das vendas agora");
        assert_eq!(
            p.arrive_among("k2", "c-dois", &text, 120, &profile),
            vec![Change::Joined(first.clone())]
        );
        assert_eq!(p.items.len(), 2);
        let open = p.open(&first).unwrap();
        assert_eq!(open.title, title, "the first keeps what it said");
        let r = &open.repeats[0];
        assert_eq!(
            (r.key.as_str(), r.conversation.as_deref(), r.title.as_str()),
            (
                "k2",
                Some("c-dois"),
                "Publicar relatório mensal das vendas agora"
            )
        );
        assert_eq!((r.by, r.seen_at), (Joined::Words, 120));
        assert_eq!(r.id, arrival_id("c-dois", &text, 0));
        assert_eq!(r.arrival, r.id);
        // The same turn again is no news.
        assert_eq!(
            p.arrive_among("k2", "c-dois", &text, 130, &profile),
            vec![Change::Same]
        );
        // A third session joins the oldest of the profile, never the foreign one.
        let third = task_text("Publicar o relatório de vendas mensal");
        assert_eq!(
            p.arrive_among("k3", "c-tres", &third, 140, &profile),
            vec![Change::Joined(first.clone())]
        );
        assert_eq!(p.open(&first).unwrap().repeats.len(), 2);
        assert!(p.open(&foreign).unwrap().repeats.is_empty());
        // Across sessions two shared words are not enough; in the same conversation they are.
        let two = p.arrive_among(
            "k1",
            "c-um",
            &task_text("Atualizar o painel"),
            150,
            &profile,
        )[0]
        .id();
        let across = p.arrive_among(
            "k2",
            "c-dois",
            &task_text("Atualizar painel já"),
            160,
            &profile,
        );
        assert!(matches!(&across[0], Change::New(_)), "{across:?}");
        assert_eq!(
            p.arrive_among(
                "k1",
                "c-um",
                &task_text("Atualizar painel já"),
                170,
                &profile
            ),
            vec![Change::Joined(two)]
        );
        // A word that names another project on each side keeps them two.
        let mut named = near(&["k1", "k2"]);
        named.names = repeats::names(["loja-inventada", "pomar"]);
        let mut q = Pending::default();
        q.arrive_among(
            "k1",
            "c-um",
            &task_text("Publicar o relatório mensal da loja"),
            100,
            &named,
        );
        let other = q.arrive_among(
            "k2",
            "c-dois",
            &task_text("Publicar o relatório mensal do pomar"),
            110,
            &named,
        );
        assert!(matches!(&other[0], Change::New(_)), "{other:?}"); // Of two open ones it repeats, born apart, the oldest takes it (review of #216).
        let mut o = Pending::default();
        let alone = |key: &str| near(&[key]);
        let older = o.arrive_among("k1", "c-um", &task_text(title), 100, &alone("k1"))[0].id();
        let newer_text = task_text("Publicar relatório mensal das vendas");
        let newer = o.arrive_among("k3", "c-tres", &newer_text, 110, &alone("k3"))[0].id();
        assert_ne!(older, newer);
        assert_eq!(
            o.arrive_among("k2", "c-dois", &third, 120, &profile),
            vec![Change::Joined(older)]
        );
    }

    #[test]
    fn a_repeat_never_joins_a_checked_a_removed_another_kind_or_another_command() {
        let mut p = Pending::default();
        let profile = near(&["k1", "k2"]);
        let title = "Revisar a planilha trimestral de custos";
        let checked = p.arrive_among("k1", "c-um", &task_text(title), 100, &profile)[0].id();
        p.check(&checked, "vi feito").unwrap();
        let again = format!("Outra.\n\n{}", task_text(title));
        let removed = p.arrive_among("k1", "c-um", &again, 110, &profile)[0].id();
        assert_ne!(removed, checked, "never under a checked one");
        p.remove(&removed, 115).unwrap();
        let decision = format!("> **Decisão sua:** {title}?\n");
        let other_kind = p.arrive_among("k1", "c-um", &decision, 120, &profile);
        assert!(matches!(&other_kind[0], Change::New(_)), "{other_kind:?}");
        let later = task_text("Revisar planilha trimestral dos custos");
        let none = p.arrive_among("k2", "c-dois", &later, 130, &profile);
        assert!(matches!(&none[0], Change::New(_)), "{none:?}");
        assert!(p.items.iter().all(|i| i.repeats.is_empty()));
        // Each its own command: two; the same command in other words: one.
        let with =
            |title: &str, command: &str| format!("> **Para você:** {title}.\n>\n> `{command}`\n");
        let one = p.arrive_among(
            "k1",
            "c-um",
            &with("Rodar o roteiro semanal de backup", "bash um.sh"),
            140,
            &profile,
        )[0]
        .id();
        let two = p.arrive_among(
            "k2",
            "c-dois",
            &with("Rodar o roteiro semanal de backup", "bash dois.sh"),
            150,
            &profile,
        );
        assert!(matches!(&two[0], Change::New(_)), "{two:?}");
        assert_eq!(
            p.arrive_among(
                "k2",
                "c-dois",
                &with("Rodar de novo o roteiro semanal do backup", "bash um.sh"),
                160,
                &profile
            ),
            vec![Change::Joined(one)]
        );
    }

    #[test]
    fn a_relayed_id_joins_the_one_it_names_checked_too_never_one_taken_off() {
        let mut p = Pending::default();
        let profile = near(&["k1", "k2"]);
        let first = p.arrive_among(
            "k1",
            "c-um",
            &task_text("Instalar o painel novo"),
            100,
            &profile,
        )[0]
        .id();
        p.check(&first, "vi feito").unwrap();
        // No word in common: the id says it is the same request, checked or not.
        let relay = format!("> **Para você:** Conferir a tela (pedido {first}).\n");
        assert_eq!(
            p.arrive_among("k2", "c-dois", &relay, 110, &profile),
            vec![Change::Joined(first.clone())]
        );
        let r = p.open(&first).unwrap().repeats[0].clone();
        assert_eq!((r.by, r.title.as_str()), (Joined::Relay, "Conferir a tela"));
        // Naming a repeat, it joins that repeat's first.
        let to_repeat = format!("> **Para você:** Ver a outra coisa (pedido {}).\n", r.id);
        assert_eq!(
            p.arrive_among("k2", "c-dois", &to_repeat, 120, &profile),
            vec![Change::Joined(first.clone())]
        );
        // Another profile's: never.
        let foreign = p.arrive_among(
            "k9",
            "c-nove",
            &task_text("Medir a fila"),
            130,
            &near(&["k9"]),
        )[0]
        .id();
        let to_foreign = format!("> **Para você:** Contar de novo (pedido {foreign}).\n");
        let got = p.arrive_among("k1", "c-um", &to_foreign, 140, &profile);
        assert!(matches!(&got[0], Change::New(_)), "{got:?}");
        // One he took off: never.
        p.remove(&first, 150).unwrap();
        let after = format!("> **Para você:** Abrir o mapa (pedido {first}).\n");
        let got = p.arrive_among("k2", "c-dois", &after, 160, &profile);
        assert!(matches!(&got[0], Change::New(_)), "{got:?}");
        assert!(
            p.items
                .iter()
                .find(|i| i.id == first)
                .unwrap()
                .repeats
                .len()
                == 2
        );
    }

    #[test]
    fn two_repeats_in_one_answer_join_two_and_never_one_of_their_answer() {
        let mut p = Pending::default();
        let profile = near(&["k1", "k2"]);
        let a = p.arrive_among(
            "k1",
            "c-um",
            &task_text("Publicar o relatório mensal de vendas"),
            100,
            &profile,
        )[0]
        .id();
        // Two asks of one answer that repeat it: one joins it, and the other is its own, since
        // two alike in one answer were meant; it never joins its sibling either.
        let both = format!(
            "{}\n{}",
            task_text("Publicar relatório mensal das vendas"),
            task_text("Publicar relatório das vendas mensal")
        );
        let changes = p.arrive_among("k2", "c-dois", &both, 110, &profile);
        assert_eq!(changes[0], Change::Joined(a));
        assert!(matches!(&changes[1], Change::New(_)), "{changes:?}");
        let mut q = Pending::default();
        let twice = format!(
            "{}\n{}",
            task_text("Medir a fila de pedidos"),
            task_text("Medir a fila dos pedidos")
        );
        let changes = q.arrive_among("k1", "c-um", &twice, 100, &near(&["k1"]));
        assert!(
            changes.iter().all(|c| matches!(c, Change::New(_))),
            "{changes:?}"
        );
        assert_eq!(q.items.len(), 2); // One the answer took by its id is not taken again by the alike one of the row.
        let mut r = Pending::default();
        let x = r.arrive_among(
            "k1",
            "c-um",
            &task_text("Rodar o roteiro"),
            100,
            &near(&["k1"]),
        )[0]
        .id();
        let answer = format!(
            "> **Para você:** Ver a tela (pedido {x}).\n\n{}",
            task_text("Rodar o roteiro")
        );
        let changes = r.arrive_among("k1", "c-um", &answer, 110, &near(&["k1"]));
        assert_eq!(changes[0], Change::Joined(x.clone()));
        assert!(
            matches!(&changes[1], Change::New(new) if *new != x),
            "{changes:?}"
        );
        assert_eq!(r.open(&x).unwrap().arrivals.len(), 1);
    }

    #[test]
    fn a_request_joins_the_oldest_of_two_alike_open_ones() {
        let mut p = Pending::default();
        let two = "> **Para você:** Rodar.\n\n> **Para você:** Rodar.\n";
        let ids: Vec<String> = p
            .arrive("k1", "c-inventada", two, 100)
            .iter()
            .map(Change::id)
            .collect();
        assert_eq!(ids.len(), 2);
        let again = "Outra.\n\n> **Para você:** Rodar.\n";
        assert_eq!(
            p.arrive("k1", "c-inventada", again, 200),
            vec![Change::Same]
        );
        assert_eq!(p.open(&ids[0]).unwrap().arrivals.len(), 2);
        assert_eq!(p.open(&ids[1]).unwrap().arrivals.len(), 1);
    }

    #[test]
    fn a_turn_joins_only_an_alike_open_one_of_its_line_with_its_commands() {
        let mut p = Pending::default();
        let first = "> **Para você:** Rodar o roteiro.\n>\n> `bash um.sh`\n";
        let id = p.arrive("k1", "c-inventada", first, 100)[0].id();
        // Another line asking the same is its own request.
        let other_line = p.arrive("k2", "c-outra", first, 110);
        assert!(matches!(&other_line[0], Change::New(new) if *new != id));
        // The same title with another command is a request of its own.
        let other_command = "Mais.\n\n> **Para você:** Rodar o roteiro.\n>\n> `bash dois.sh`\n";
        assert!(matches!(
            &p.arrive("k1", "c-inventada", other_command, 120)[0],
            Change::New(new) if *new != id
        ));
        // The same request in a new turn of the line joins it.
        let again = format!("Outra vez.\n\n{first}");
        assert_eq!(
            p.arrive("k1", "c-inventada", &again, 130),
            vec![Change::Same]
        );
        assert_eq!(p.open(&id).unwrap().arrivals.len(), 2);
        // One the window saw, its command with the spaces the screen drew, is the same command
        // as the turn's.
        let mut window = seen("k3", Some("c-terceira"), "Rodar o roteiro.");
        window.commands = vec!["bash   um.sh ".into()];
        let seen_id = p.see(window, 140).id();
        let before = p.items.len();
        assert_eq!(p.arrive("k3", "c-terceira", first, 150), vec![Change::Same]);
        assert_eq!(p.items.len(), before, "it joins the one the window saw");
        assert_eq!(p.open(&seen_id).unwrap().arrivals.len(), 1);
    }

    #[test]
    fn a_new_request_whose_id_is_taken_gets_another() {
        // An id already in the list (one the window saw, its arrivals empty) is never reused.
        let text = "> **Para você:** Rodar o roteiro.\n";
        let taken = arrival_id("c-inventada", text, 0);
        let old = format!(
            r#"{{"items":[{{"id":"{taken}","key":"k1","conversation":null,"kind":"task",
            "title":"Outro","body":"","commands":[],"state":"removed","seen_at":1,"arrivals":[]}}],
            "turned":[]}}"#
        );
        let mut p = Pending::from_json(&old).unwrap();
        let changes = p.arrive("k1", "c-inventada", text, 100);
        let Change::New(new) = &changes[0] else {
            panic!("{changes:?}");
        };
        assert_ne!(*new, taken);
        assert_eq!(p.items.len(), 2);
        assert_eq!(p.items[1].arrivals, vec![taken]);
    }

    #[test]
    fn a_decision_answer_says_the_title_the_recommendation_and_his_words() {
        let mut p = Pending::default();
        let text = "> **Decisão sua:** Trocar agora ou depois?\n\
                    > Recomendo depois, porque o custo é igual.\n\
                    > Sem resposta em 2 h: sigo a recomendada. Desfaz: `git revert x`\n\
                    >\n\
                    > - um detalhe a mais\n\n\
                    > **Decisão sua:** Qual nome?\n\
                    >\n\
                    > - um\n\
                    > - outro\n\n\
                    > **Para você:** Rodar o roteiro.\n";
        let ids: Vec<String> = p
            .arrive("k1", "c-inventada", text, 100)
            .iter()
            .map(Change::id)
            .collect();
        let with = p.open(&ids[0]).unwrap();
        // The recommendation is the decision's first paragraph, without the line that it goes ahead
        // on it, and with the marks of markdown out.
        let head = "Sobre a decisão: Trocar agora ou depois?\n\
                    Você recomendou: Recomendo depois, porque o custo é igual.\n\
                    Minha resposta: ";
        let answer = answer_of(with).unwrap();
        assert_eq!(answer.head, head);
        assert_eq!(answer.room, ANSWER_MAX - head.encode_utf16().count());
        // No recommendation written: no line for it.
        let none = answer_of(p.open(&ids[1]).unwrap()).unwrap();
        assert_eq!(none.head, "Sobre a decisão: Qual nome?\nMinha resposta: ");
        // A task has no answer.
        assert_eq!(answer_of(p.open(&ids[2]).unwrap()), None);

        // As the window saw it (slice 1), one paragraph a line: the first line is the recommendation.
        let mut seen = seen("k2", None, "Fechar hoje?");
        seen.kind = Kind::Decision;
        seen.body = "Recomendo  hoje.\nO resto do texto.".into();
        let id = p.see(seen, 100).id();
        assert_eq!(
            answer_of(p.open(&id).unwrap()).unwrap().head,
            "Sobre a decisão: Fechar hoje?\nVocê recomendou: Recomendo hoje.\nMinha resposta: "
        );

        // The room is counted as the window counts its cap, in UTF-16 units, and a control
        // character never reaches the paste; a head with no room left has no answer.
        let mut wide = seen_decision("k3", "Qual? \u{1F600}\u{1b}[2J");
        wide.body = String::new();
        let id = p.see(wide, 100).id();
        let a = answer_of(p.open(&id).unwrap()).unwrap();
        assert_eq!(
            a.head,
            "Sobre a decisão: Qual? \u{1F600}[2J\nMinha resposta: "
        );
        assert_eq!(a.room, ANSWER_MAX - a.head.encode_utf16().count());
        // A head one short of the cap leaves a room of one; one at the cap leaves none.
        let around = "Sobre a decisão: \nMinha resposta: ".encode_utf16().count();
        let short = seen_decision("k4", &"a".repeat(ANSWER_MAX - around - 1));
        let id = p.see(short, 100).id();
        assert_eq!(answer_of(p.open(&id).unwrap()).unwrap().room, 1);
        let full = seen_decision("k5", &"a".repeat(ANSWER_MAX - around));
        let id = p.see(full, 100).id();
        assert_eq!(answer_of(p.open(&id).unwrap()), None);

        // The head is the window's, filled as the list is sent: never in the file.
        assert!(!p.to_json().contains("\"answer\""));
        let mut sent = p.open(&ids[0]).unwrap().clone();
        sent.answer = answer_of(&sent);
        let line = serde_json::to_string(&sent).unwrap();
        assert!(line.contains("\"answer\":{\"head\":"), "{line}");
        let back: Item = serde_json::from_str(&line).unwrap();
        assert_eq!(back.answer, sent.answer);
    }

    fn seen_decision(key: &str, title: &str) -> Seen {
        let mut s = seen(key, None, title);
        s.kind = Kind::Decision;
        s
    }

    #[test]
    fn pending_view_is_here_then_elsewhere_in_asked_order() {
        let mut p = Pending::default();
        let id = |p: &mut Pending, key: &str, title: &str, at: i64| {
            p.see(seen(key, None, title), at).id()
        };
        let late = id(&mut p, "k1", "Rodar o tardio.", 300);
        let other = id(&mut p, "k2", "Ler a outra.", 100);
        let foreign = id(&mut p, "k3", "De outro perfil.", 150);
        let early = id(&mut p, "k1", "Rodar o cedo.", 50);
        let gone = id(&mut p, "k2", "Tirada.", 120);
        let same_second = id(&mut p, "k2", "Mesmo segundo.", 100);
        p.remove(&gone, 400).unwrap();
        let ids = |items: &[Item]| items.iter().map(|i| i.id.clone()).collect::<Vec<_>>();

        let view = list_of(&p, "k1", &["k1", "k2"]);
        assert_eq!(ids(&view.here), vec![early.clone(), late.clone()]);
        // Asked at the same second, they keep the order they came in.
        assert_eq!(
            ids(&view.elsewhere),
            vec![other.clone(), same_second.clone()]
        );
        assert!(
            !ids(&view.elsewhere).contains(&foreign),
            "another profile's never enters"
        );
        assert!(
            !ids(&view.elsewhere).contains(&gone),
            "one he took off is no request"
        );

        // A row that is not among the profile's rows shows nothing.
        let none = list_of(&p, "k9", &["k1", "k2"]);
        assert!(none.here.is_empty() && none.elsewhere.is_empty());
    }

    fn three_open() -> (Pending, Vec<String>) {
        let mut p = Pending::default();
        let ids = [
            "Rodar o roteiro.",
            "Juntar o inventado #1.",
            "Ler a amostra.",
        ]
        .iter()
        .map(|t| p.see(seen("k1", Some("c-inventada"), t), 100).id())
        .collect();
        (p, ids)
    }

    fn list(note: &str, ids: &[&str]) -> String {
        serde_json::json!({ "note": note, "ids": ids }).to_string()
    }

    #[test]
    fn a_sweep_takes_off_only_the_ids_it_names_and_keeps_them() {
        let (mut p, ids) = three_open();
        let l = sweep_list(&list("tirado na limpeza", &[&ids[0], &ids[1]])).unwrap();
        let swept = p.sweep(&l, 200);
        assert_eq!(
            swept,
            Swept {
                before: 3,
                taken: 2,
                already: 0,
                unknown: 0,
                after: 1
            }
        );
        assert_eq!(p.items.len(), 3, "nothing is deleted");
        for id in &ids[..2] {
            let item = p.items.iter().find(|i| &i.id == id).unwrap();
            assert_eq!(item.state, State::Removed);
            assert_eq!(item.removed_at, Some(200));
            assert_eq!(item.note.as_deref(), Some("tirado na limpeza"));
        }
        assert!(p.open(&ids[2]).is_some());
        assert_eq!(p.items[2].note, None);
    }

    #[test]
    fn a_sweep_counts_what_it_cannot_take_off_and_goes_on() {
        let (mut p, ids) = three_open();
        p.remove(&ids[0], 150).unwrap();
        let l = sweep_list(&list("n", &[&ids[0], "0123456789abcdef", &ids[1], &ids[1]])).unwrap();
        let swept = p.sweep(&l, 200);
        assert_eq!(
            swept,
            Swept {
                before: 2,
                taken: 1,
                already: 1,
                unknown: 1,
                after: 1
            }
        );
        // The one he took off before keeps his time.
        assert_eq!(p.items[0].removed_at, Some(150));
    }

    #[test]
    fn the_seen_again_rule_holds_after_a_sweep() {
        let (mut p, ids) = three_open();
        p.sweep(&sweep_list(&list("n", &[&ids[0]])).unwrap(), 200);
        let again = p.see(seen("k1", Some("c-inventada"), "Rodar o roteiro."), 300);
        assert!(matches!(again, Change::Same));
    }

    #[test]
    fn a_sweep_list_that_is_not_the_form_is_refused() {
        assert_eq!(sweep_list("not json").err(), Some(SWEEP_NOT_A_LIST.into()));
        assert_eq!(
            sweep_list(r#"{"note":"n","ids":[],"more":1}"#).err(),
            Some(SWEEP_NOT_A_LIST.into())
        );
        assert_eq!(
            sweep_list(&list(" ", &[])).err(),
            Some(SWEEP_NO_NOTE.into())
        );
        assert_eq!(
            sweep_list(&list(&"x".repeat(NOTE_MAX + 1), &[])).err(),
            Some(NOTE_TOO_LONG.into())
        );
        assert_eq!(
            sweep_list(&list("n", &["ABCDEF0123456789"])).err(),
            Some(format!("{SWEEP_BAD_ID}ABCDEF0123456789"))
        );
        assert_eq!(
            sweep_list(&list("n", &["0123"])).err(),
            Some(format!("{SWEEP_BAD_ID}0123"))
        );
        assert!(sweep_list(&list("n", &[])).is_ok());
    }

    #[test]
    fn the_copy_before_a_sweep_is_named_by_the_local_day() {
        // 25/11/2026 19:40 UTC is 16:40 at -3 h; 26/11 02:10 UTC is still 25/11 there.
        assert_eq!(
            aside_name(1_795_635_600, -10_800),
            "pending.json.antes-25-11"
        );
        assert_eq!(
            aside_name(1_795_659_000, -10_800),
            "pending.json.antes-25-11"
        );
    }

    #[test]
    fn the_sweep_report_says_every_count() {
        let s = Swept {
            before: 1548,
            taken: 1523,
            already: 0,
            unknown: 0,
            after: 25,
        };
        assert_eq!(
            s.report("pending.json.antes-25-11"),
            "Pendências do Argos: 1548 abertos antes, 1523 tirados, 0 já tirados, 0 que a lista não tem; 25 abertos depois. A lista de antes ficou em pending.json.antes-25-11."
        );
    }

    fn seen(key: &str, conversation: Option<&str>, title: &str) -> Seen {
        Seen {
            key: key.into(),
            conversation: conversation.map(Into::into),
            kind: Kind::Task,
            title: title.into(),
            body: String::new(),
            commands: vec!["make -C ~/lugar/inventado restart".into()],
            profile: None,
            name: None,
        }
    }

    #[test]
    fn a_new_request_gets_an_id() {
        let mut p = Pending::default();
        let Change::New(id) = p.see(seen("k1", Some("c-inventada"), "Rodar o roteiro."), 100)
        else {
            panic!("a new one");
        };
        assert_eq!(id.len(), 16);
        let open = open_for(&p, "k1");
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].title, "Rodar o roteiro.");
        assert_eq!(open[0].state, State::Open);
        assert_eq!(open[0].seen_at, 100);
    }

    #[test]
    fn seen_again_is_no_news() {
        let mut p = Pending::default();
        let first = p.see(seen("k1", Some("c-inventada"), "Rodar o roteiro."), 100);
        assert!(matches!(first, Change::New(_)));
        let again = p.see(seen("k1", Some("c-inventada"), "Rodar o roteiro."), 105);
        assert!(matches!(again, Change::Same));
        assert_eq!(open_for(&p, "k1").len(), 1);
    }

    #[test]
    fn the_same_title_with_more_said_updates_the_open_one() {
        // Claude Code draws a callout's command in its color after the rest: the first read has
        // the command as a paragraph, the second as a command.
        let mut p = Pending::default();
        let mut first = seen("k1", None, "Reiniciar o hub.");
        first.body = "make -C ~/x restart".into();
        first.commands = vec![];
        assert!(matches!(p.see(first, 100), Change::New(_)));
        let second = seen("k1", None, "Reiniciar o hub.");
        assert!(matches!(p.see(second.clone(), 101), Change::Updated(_)));
        assert!(matches!(p.see(second, 102), Change::Same));
        let open = open_for(&p, "k1");
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].commands, ["make -C ~/lugar/inventado restart"]);
        assert_eq!(open[0].seen_at, 100);
    }

    #[test]
    fn a_taken_off_one_drawn_again_under_another_conversation_stays_off() {
        // The row followed a fork (a new conversation id) and the window redrew the old history.
        let mut p = Pending::default();
        let id = p.see(seen("k1", Some("c-a"), "Rodar o roteiro."), 100).id();
        p.remove(&id, 110).unwrap();
        assert_eq!(
            p.see(seen("k1", Some("c-b"), "Rodar o roteiro."), 120),
            Change::Same
        );
        assert!(open_for(&p, "k1").is_empty());
    }

    #[test]
    fn the_same_first_sentence_asking_something_else_after_he_took_one_off_is_new() {
        let mut p = Pending::default();
        let id = p
            .see(seen("k1", Some("c-a"), "Rodar o make install."), 100)
            .id();
        p.remove(&id, 110).unwrap();
        let mut other = seen("k1", Some("c-a"), "Rodar o make install.");
        other.commands = vec!["make -C ~/lugar/outro install".into()];
        let Change::New(new) = p.see(other, 200) else {
            panic!("a new one");
        };
        assert_ne!(new, id);
        assert_eq!(open_for(&p, "k1").len(), 1);
    }

    #[test]
    fn whitespace_alone_is_no_update() {
        let mut p = Pending::default();
        let mut first = seen("k1", None, "Rodar o roteiro.");
        first.body = "Depois confira o resultado.".into();
        p.see(first, 100);
        let mut wrapped = seen("k1", None, "Rodar o roteiro.");
        wrapped.body = "Depois confira\no resultado.".into();
        assert_eq!(p.see(wrapped, 101), Change::Same);
    }

    #[test]
    fn ids_never_repeat() {
        // An open one updated, taken off, then its first reading seen again: a new one, with an id
        // of its own.
        let mut p = Pending::default();
        let mut a = seen("k1", None, "Rodar o roteiro.");
        a.commands = vec![];
        let id = p.see(a.clone(), 100).id();
        assert!(matches!(
            p.see(seen("k1", None, "Rodar o roteiro."), 101),
            Change::Updated(_)
        ));
        p.remove(&id, 110).unwrap();
        let Change::New(again) = p.see(a, 120) else {
            panic!("a new one");
        };
        assert_ne!(again, id);
        let ids: std::collections::BTreeSet<_> = p.items.iter().map(|i| i.id.clone()).collect();
        assert_eq!(ids.len(), p.items.len());
    }

    #[test]
    fn wrapping_does_not_change_identity() {
        let a = seen("k1", Some("c-inventada"), "Rodar o roteiro de teste.");
        let b = seen("k1", Some("c-outra"), "Rodar o\nroteiro de  teste.");
        assert_eq!(identity(&a), identity(&b));
        assert_eq!(squeeze(" a b\n\tc "), "abc");
    }

    #[test]
    fn the_same_request_in_another_conversation_of_the_row_is_one() {
        // A row's conversation changes under the same screen (a fork): the request is the row's.
        let mut p = Pending::default();
        p.see(seen("k1", Some("c-a"), "Rodar o roteiro."), 100);
        assert_eq!(
            p.see(seen("k1", Some("c-b"), "Rodar o roteiro."), 100),
            Change::Same
        );
        assert_eq!(open_for(&p, "k1").len(), 1);
        assert_eq!(open_for(&p, "k1")[0].conversation.as_deref(), Some("c-a"));
        // Another row is another request.
        assert!(matches!(
            p.see(seen("k2", Some("c-a"), "Rodar o roteiro."), 100),
            Change::New(_)
        ));
    }

    #[test]
    fn another_kind_is_another_request() {
        let mut p = Pending::default();
        p.see(seen("k1", None, "Trocar agora?"), 100);
        let mut decision = seen("k1", None, "Trocar agora?");
        decision.kind = Kind::Decision;
        assert!(matches!(p.see(decision, 100), Change::New(_)));
    }

    #[test]
    fn taken_off_stays_off_when_seen_again() {
        let mut p = Pending::default();
        let id = p.see(seen("k1", None, "Rodar o roteiro."), 100).id();
        assert_eq!(p.remove(&id, 110), Ok(()));
        // The same reading again (a redraw), wrapped another way.
        let mut again = seen("k1", None, "Rodar o\nroteiro.");
        again.commands = vec!["make -C  ~/lugar/inventado restart".into()];
        assert_eq!(p.see(again, 120), Change::Same);
        assert!(open_for(&p, "k1").is_empty());
        assert_eq!(p.remove("0000000000000000", 130), Err(UNKNOWN.into()));
    }

    #[test]
    fn restore_within_ten_seconds() {
        let mut p = Pending::default();
        let id = p.see(seen("k1", None, "Rodar o roteiro."), 90).id();
        p.remove(&id, 100).unwrap();
        assert_eq!(p.restore(&id, 109), Ok(()));
        assert_eq!(open_for(&p, "k1").len(), 1);
        p.remove(&id, 200).unwrap();
        assert_eq!(p.restore(&id, 211), Err(UNKNOWN.into()));
        assert!(open_for(&p, "k1").is_empty());
        // An open one has nothing to restore.
        let other = p.see(seen("k1", None, "Outro."), 300).id();
        assert_eq!(p.restore(&other, 301), Err(UNKNOWN.into()));
    }

    fn pr_need(reference: &str) -> crate::proof::Need {
        crate::proof::Need {
            kind: crate::proof::NeedKind::Pr,
            reference: reference.into(),
            repo: None,
        }
    }

    #[test]
    fn a_confirmed_pr_takes_a_checked_task_into_the_fold() {
        let one = rail(&[("k1", "a")]);
        let at = near_in(&["k1"], "a");
        let mut p = Pending::default();
        let id = p.arrive_among("k1", "c-um", &task_text("Abrir o conserto"), 100, &at)[0].id();
        let note = "Subiu no PR #12.";
        assert_eq!(
            p.check_in(&id, note, Some("k1"), &one, 200),
            Ok(Settled::Waits)
        );
        assert_eq!(p.prove_in(&id, &[pr_need("12")], &[], &one, 300), Ok(()));
        let v = p.view_in("k1", &one);
        assert!(v.here.is_empty());
        assert_eq!(v.cleared.len(), 1);
        assert_eq!(v.cleared[0].id, id);
        assert_eq!(v.cleared[0].note.as_deref(), Some(note));
        assert_eq!(v.cleared[0].cleared_at, Some(300));
        // gone into the fold, a second proof finds it left
        assert_eq!(
            p.prove_in(&id, &[pr_need("12")], &[], &one, 310),
            Err(LEFT.into())
        );
    }

    #[test]
    fn a_pr_found_unmerged_refuses_and_it_stays_checked() {
        let one = rail(&[("k1", "a")]);
        let at = near_in(&["k1"], "a");
        let mut p = Pending::default();
        let id = p.arrive_among("k1", "c-um", &task_text("Abrir o conserto"), 100, &at)[0].id();
        p.check_in(&id, "Subiu no PR #12 e no PR #13.", None, &one, 200)
            .unwrap();
        assert_eq!(
            p.prove_in(&id, &[pr_need("12")], &[pr_need("13")], &one, 300),
            Err("A prova não confere: o PR #13 não está mesclado.".into())
        );
        let here = p.view_in("k1", &one).here;
        assert_eq!(line_ids(&here), [id]);
        assert!(here[0].note.is_some());
    }

    #[test]
    fn nothing_confirmed_refuses_unless_the_note_also_cites_a_file_or_a_time() {
        let one = rail(&[("k1", "a")]);
        let at = near_in(&["k1"], "a");
        let mut p = Pending::default();
        let bare = p.arrive_among("k1", "c-um", &task_text("Abrir o conserto"), 100, &at)[0].id();
        let filed = p.arrive_among("k1", "c-um", &task_text("Gerar o relatório"), 110, &at)[0].id();
        p.check_in(&bare, "Subiu no PR #12.", None, &one, 200)
            .unwrap();
        p.check_in(
            &filed,
            "Subiu no PR #12, gravei em /tmp/saida.txt.",
            None,
            &one,
            210,
        )
        .unwrap();
        assert_eq!(
            p.prove_in(&bare, &[], &[], &one, 300),
            Err(NOT_CONFIRMED.into())
        );
        // a confirmation of what the note never cites is none
        assert_eq!(
            p.prove_in(&bare, &[pr_need("99")], &[], &one, 300),
            Err(NOT_CONFIRMED.into())
        );
        assert_eq!(p.prove_in(&filed, &[], &[], &one, 310), Ok(()));
        let v = p.view_in("k1", &one);
        assert_eq!(line_ids(&v.here), [bare]);
        assert_eq!(line_ids(&v.cleared), [filed]);
    }

    #[test]
    fn only_a_checked_task_leaves_by_proof() {
        let one = rail(&[("k1", "a")]);
        let at = near_in(&["k1"], "a");
        let mut p = Pending::default();
        let open = p.arrive_among("k1", "c-um", &task_text("Abrir o conserto"), 100, &at)[0].id();
        let decide = p.arrive_among(
            "k1",
            "c-um",
            "> **Decisão sua:** Qual painel fica?\n",
            110,
            &at,
        )[0]
        .id();
        p.check_in(&decide, "Subiu no PR #12.", None, &one, 200)
            .unwrap();
        for id in [&open, &decide] {
            assert_eq!(
                p.prove_in(id, &[pr_need("12")], &[], &one, 300),
                Err(ONLY_CHECKED.into())
            );
        }
        assert_eq!(
            p.prove_in("ffffffffffffffff", &[], &[], &one, 300),
            Err(UNKNOWN.into())
        );
        assert_eq!(p.view_in("k1", &one).here.len(), 2);
    }

    #[test]
    fn check_keeps_it_open_with_the_note() {
        let mut p = Pending::default();
        let id = p.see(seen("k1", None, "Rodar o roteiro."), 100).id();
        assert_eq!(p.check(&id, "vi o #140"), Ok(Settled::Waits));
        let open = open_for(&p, "k1");
        assert_eq!(open[0].state, State::Open);
        assert_eq!(open[0].note.as_deref(), Some("vi o #140"));
        assert_eq!(
            p.check(&id, &"x".repeat(NOTE_MAX + 1)),
            Err(NOTE_TOO_LONG.into())
        );
        assert_eq!(p.check(&id, &"é".repeat(NOTE_MAX)), Ok(Settled::Stays));
        assert_eq!(p.check("0000000000000000", "nota"), Err(UNKNOWN.into()));
    }

    #[test]
    fn the_file_round_trips() {
        let mut p = Pending::default();
        let id = p
            .see(seen("k1", Some("c-inventada"), "Rodar o roteiro."), 100)
            .id();
        p.check(&id, "vi").unwrap();
        p.see(seen("k2", None, "Outro."), 101);
        p.remove(&open_for(&p, "k2")[0].id.clone(), 102).unwrap();
        assert_eq!(Pending::from_json(&p.to_json()), Ok(p));
        assert_eq!(Pending::from_json("{}"), Ok(Pending::default()));
        assert!(Pending::from_json("not json").is_err());
    }

    #[test]
    fn the_order_is_the_order_seen() {
        let mut p = Pending::default();
        p.see(seen("k1", None, "Primeiro."), 100);
        p.see(seen("k2", None, "De outra linha."), 101);
        p.see(seen("k1", None, "Segundo."), 102);
        let titles: Vec<_> = open_for(&p, "k1").iter().map(|i| i.title.clone()).collect();
        assert_eq!(titles, ["Primeiro.", "Segundo."]);
    }

    const TURN: &str = "Feito.\n\n> **Para você:** Rodar o roteiro inventado.\n>\n> `make -C ~/lugar/inventado restart`\n\n> **Decisão sua:** Trocar agora ou depois?\n> Recomendo depois.\n";

    fn changes_new(changes: &[Change]) -> usize {
        changes
            .iter()
            .filter(|c| matches!(c, Change::New(_)))
            .count()
    }

    #[test]
    fn a_turn_brings_its_requests() {
        let mut p = Pending::default();
        let changes = p.arrive("k1", "c-inventada", TURN, 100);
        assert_eq!(changes_new(&changes), 2);
        let open = open_for(&p, "k1");
        assert_eq!(open.len(), 2);
        assert_eq!(open[0].title, "Rodar o roteiro inventado");
        assert_eq!(open[0].commands, ["make -C ~/lugar/inventado restart"]);
        assert_eq!(open[0].conversation.as_deref(), Some("c-inventada"));
        assert_eq!(open[1].kind, Kind::Decision);
        assert_eq!(open[1].seen_at, 100);
    }

    #[test]
    fn the_same_turn_again_is_no_news() {
        let mut p = Pending::default();
        p.arrive("k1", "c-inventada", TURN, 100);
        assert!(
            p.arrive("k1", "c-inventada", TURN, 101)
                .iter()
                .all(|c| *c == Change::Same)
        );
        let id = open_for(&p, "k1")[0].id.clone();
        p.remove(&id, 102).unwrap();
        assert!(
            p.arrive("k1", "c-inventada", TURN, 103)
                .iter()
                .all(|c| *c == Change::Same)
        );
        assert!(p.open(&id).is_none());
        assert_eq!(open_for(&p, "k1").len(), 1);
    }

    #[test]
    fn a_new_turn_asking_the_same_joins_the_open_one() {
        let mut p = Pending::default();
        p.arrive("k1", "c-inventada", TURN, 100);
        let again = format!("Ainda falta.\n\n{TURN}");
        let changes = p.arrive("k1", "c-inventada", &again, 200);
        assert_eq!(changes_new(&changes), 0);
        let open = open_for(&p, "k1");
        assert_eq!(open.len(), 2);
        assert_eq!(open[0].arrivals.len(), 2);
    }

    #[test]
    fn a_new_turn_asking_what_he_took_off_is_new() {
        let mut p = Pending::default();
        p.arrive("k1", "c-inventada", TURN, 100);
        let id = open_for(&p, "k1")[0].id.clone();
        p.remove(&id, 101).unwrap();
        let again = format!("De novo.\n\n{TURN}");
        let changes = p.arrive("k1", "c-inventada", &again, 200);
        assert_eq!(changes_new(&changes), 1);
        let open = open_for(&p, "k1");
        assert_eq!(open.len(), 2);
        assert!(open.iter().all(|i| i.id != id));
    }

    #[test]
    fn a_new_turn_never_joins_a_checked_one() {
        let mut p = Pending::default();
        p.arrive("k1", "c-inventada", TURN, 100);
        let id = open_for(&p, "k1")[0].id.clone();
        p.check(&id, "vi o roteiro rodar").unwrap();
        let again = format!("Ainda falta.\n\n{TURN}");
        let changes = p.arrive("k1", "c-inventada", &again, 200);
        assert!(matches!(changes[0], Change::New(_)), "{changes:?}");
        assert_eq!(p.open(&id).unwrap().arrivals.len(), 1);
    }

    #[test]
    fn two_alike_in_one_answer_are_two() {
        let mut p = Pending::default();
        let text = "> **Para você:** Rodar o inventado.\n\nE de novo:\n\n> **Para você:** Rodar o inventado.\n";
        let changes = p.arrive("k1", "c-inventada", text, 100);
        assert_eq!(changes_new(&changes), 2);
        assert_eq!(open_for(&p, "k1").len(), 2);
    }

    #[test]
    fn after_a_turn_the_window_is_no_news() {
        let mut p = Pending::default();
        p.arrive("k1", "c-inventada", TURN, 100);
        assert_eq!(
            p.see(seen("k1", Some("c-inventada"), "Outra coisa."), 101),
            Change::Same
        );
        assert_eq!(open_for(&p, "k1").len(), 2);
        assert!(matches!(
            p.see(seen("k1", Some("c-outra"), "Outra coisa."), 102),
            Change::New(_)
        ));
    }

    #[test]
    fn a_turn_joins_what_the_window_saw() {
        let mut p = Pending::default();
        let Change::New(id) = p.see(
            seen("k1", Some("c-inventada"), "Rodar o roteiro inventado."),
            100,
        ) else {
            panic!("a new one");
        };
        p.arrive("k1", "c-inventada", TURN, 101);
        let open = open_for(&p, "k1");
        assert_eq!(open.len(), 2);
        assert_eq!(open[0].id, id);
        assert_eq!(open[0].arrivals.len(), 1);
    }

    #[test]
    fn a_turn_whose_requests_live_elsewhere_keeps_none() {
        // An account whose Pendências are the duck-os': he takes them off there, so a copy here
        // only grows.
        let mut p = Pending::default();
        assert!(p.elsewhere("c-inventada"));
        assert!(!p.elsewhere("c-inventada"));
        assert!(p.items.is_empty());
        assert_eq!(p.turned, ["c-inventada"]);
        // The window's reports of that conversation are no news either.
        assert_eq!(
            p.see(seen("k1", Some("c-inventada"), "Rodar o roteiro."), 101),
            Change::Same
        );
        assert!(open_for(&p, "k1").is_empty());
    }

    #[test]
    fn elsewhere_leaves_what_was_kept() {
        // Taking off what is there is his: the rule only stops new ones.
        let mut p = Pending::default();
        p.arrive("k1", "c-inventada", TURN, 100);
        assert!(!p.elsewhere("c-inventada"));
        assert_eq!(open_for(&p, "k1").len(), 2);
        assert!(p.elsewhere("c-outra"));
        assert_eq!(p.turned, ["c-inventada", "c-outra"]);
    }

    #[test]
    fn a_list_of_slice_1_loads() {
        let p = Pending::from_json(
            r#"{"items":[{"id":"0123456789abcdef","key":"k1","kind":"task","title":"x","state":"open","seen_at":1}]}"#,
        )
        .unwrap();
        assert!(p.items[0].arrivals.is_empty());
        assert!(p.turned.is_empty());
    }

    #[test]
    fn his_reminder_is_a_request_of_its_row_with_its_hour() {
        let mut p = Pending::default();
        let near = Near::alone("k1");
        let id = p
            .remind_his(
                "k1",
                "c1",
                "Testar o app no notebook às 22:00",
                5_000,
                100,
                &near,
            )
            .unwrap();
        let i = p.open(&id).unwrap();
        assert_eq!(
            (
                i.kind,
                i.title.as_str(),
                i.due,
                i.state,
                i.key.as_str(),
                i.seen_at
            ),
            (
                Kind::Task,
                "Testar o app no notebook às 22:00",
                Some(5_000),
                State::Open,
                "k1",
                100
            )
        );
        assert_eq!(i.conversation.as_deref(), Some("c1"));
        // Asked again, it is the same request.
        let again = p
            .remind_his(
                "k1",
                "c1",
                "Testar o app no notebook às 22:00",
                5_000,
                200,
                &near,
            )
            .unwrap();
        assert_eq!((again, p.items.len()), (id.clone(), 1));
        assert!(p.remind_his("k1", "c1", "  ", 5_000, 200, &near).is_err());
        let back = Pending::from_json(&p.to_json()).unwrap();
        assert_eq!(back.open(&id).unwrap().due, Some(5_000));
    }

    #[test]
    fn a_request_kept_before_the_reminders_reads_and_writes_as_before() {
        // A file as the list wrote it before reminders had a time: pretty, with its nulls.
        let old = r#"{
  "items": [
    {
      "id": "0123456789abcdef",
      "key": "k1",
      "conversation": "c1",
      "kind": "task",
      "title": "Regar a horta",
      "body": "",
      "commands": [],
      "state": "open",
      "seen_at": 150,
      "removed_at": null,
      "note": null,
      "arrivals": [
        "0123456789abcdef"
      ],
      "order": 0
    },
    {
      "id": "fedcba9876543210",
      "key": "k2",
      "conversation": "c2",
      "kind": "decision",
      "title": "Trocar a lona agora?",
      "body": "",
      "commands": [],
      "state": "cleared",
      "seen_at": 160,
      "removed_at": 170,
      "note": "a lona chegou",
      "checked_at": 170,
      "checked_by": "oficina",
      "arrivals": [
        "fedcba9876543210"
      ],
      "recommendation": "Agora.",
      "order": 1
    }
  ],
  "turned": [
    "c1"
  ]
}"#;
        let p = Pending::from_json(old).unwrap();
        assert!(p.items.iter().all(|i| i.due.is_none()));
        assert_eq!(p.to_json(), old);
    }
}
