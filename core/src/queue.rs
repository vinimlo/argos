//! The work queue: every job a session or a routine sets off on the Mac, that is not its own
//! turn, waits here for a slot of its class. On 28/11 four `mnemo derivar` ran at once and the Mac
//! froze; on 29/11 thirteen engine processes of 0.8 to 1.7 GB opened in the same ten seconds. The
//! slots are fixed per class, and memory is only one more brake (the gate of `waves`).
//!
//! The rule lives here, with no IO: argosd keeps a `Queue`, asks it who goes now, and tells it
//! when a job's process started or ended. Every time here is in milliseconds, as in `waves`.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::waves::{self, Gate, Kind, Memory};

/// The jobs of the background class (`mnemo derivar`, the brain's job, the panel's collector, the
/// backups) run one at a time.
pub const FUNDO_SLOTS: usize = 1;
/// What runs on the Mac and weighs (a touched-file test, `docker compose up`, `make install`, a
/// merge) runs two at a time.
pub const LOCAL_SLOTS: usize = 2;
/// At most this many sessions awake at once; the next one sleeps in the queue (the `sessao` class).
pub const AWAKE_MAX: usize = 20;
/// A ticket waiting this long (30 min) is late: the list says so, with why it waits.
pub const LATE_AFTER_MS: i64 = 30 * 60_000;
/// How often argosd looks at the loans' processes: a dead one gives its slot back within 5 s.
pub const REAP_EVERY_MS: i64 = 2_000;

/// A class of work, with its own slots.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    /// A session that opens or wakes: three starting at once.
    Sessao,
    /// A background job: one at a time.
    Fundo,
    /// A job on the Mac that weighs: two at a time.
    Local,
    /// A light command: never waits, only counted and shown.
    Leve,
    /// A class of a newer argosd, as an older reader sees it: never asked for, never served, left
    /// out of the list it draws. Without it one unknown class would lose the whole list.
    #[serde(other)]
    Other,
}

impl Class {
    pub const ALL: [Class; 4] = [Class::Sessao, Class::Fundo, Class::Local, Class::Leve];

    /// Its name, as `vaga` takes it and the list says it.
    pub fn name(self) -> &'static str {
        match self {
            Class::Sessao => "sessao",
            Class::Fundo => "fundo",
            Class::Local => "local",
            Class::Leve => "leve",
            Class::Other => "outra",
        }
    }

    /// How many of its jobs hold a slot at once; 0 is no cap.
    pub fn slots(self) -> usize {
        match self {
            Class::Sessao => waves::MAX_STARTING,
            Class::Fundo => FUNDO_SLOTS,
            Class::Local => LOCAL_SLOTS,
            Class::Leve | Class::Other => 0,
        }
    }

    /// The class `argosd vaga` asks for: a job class. A session's slot is taken by argosd when
    /// it opens the session, never by a command.
    pub fn for_vaga(text: &str) -> Result<Class, String> {
        match text {
            "fundo" => Ok(Class::Fundo),
            "local" => Ok(Class::Local),
            "leve" => Ok(Class::Leve),
            "sessao" => Err("A classe sessao é das sessões que o Argos abre; \
                 o vaga leva a classe fundo, local ou leve."
                .into()),
            other => Err(format!(
                "Classe desconhecida: {other}. O vaga leva a classe fundo, local ou leve."
            )),
        }
    }
}

/// The commands that ran with no argosd to queue them (`argosd vaga` with no socket): how many,
/// and the first and the last (Unix seconds). Each run is one line of its time, never the command.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bare {
    pub count: u64,
    pub first: i64,
    pub last: i64,
}

impl Bare {
    /// From the lines of the file, one time each; a line that is not a time is skipped.
    pub fn from_lines(text: &str) -> Option<Bare> {
        text.lines()
            .filter_map(|l| l.trim().parse::<i64>().ok())
            .fold(None, |acc, t| {
                Bare::add(
                    acc,
                    Some(Bare {
                        count: 1,
                        first: t,
                        last: t,
                    }),
                )
            })
    }

    /// Both counts together.
    pub fn add(a: Option<Bare>, b: Option<Bare>) -> Option<Bare> {
        match (a, b) {
            (Some(a), Some(b)) => Some(Bare {
                count: a.count + b.count,
                first: a.first.min(b.first),
                last: a.last.max(b.last),
            }),
            (a, b) => a.or(b),
        }
    }
}

/// The line the list ends with when commands ran with no argosd.
pub fn render_bare(bare: &Bare) -> String {
    if bare.count == 1 {
        "sem fila: 1 comando rodou sem o argosd\n".into()
    } else {
        format!("sem fila: {} comandos rodaram sem o argosd\n", bare.count)
    }
}

/// Who waits for the job: the central never waits, what he waits to see goes first, then the rest.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Urgency {
    Central,
    His,
    Normal,
}

/// A job asking for a slot. `key` names repeats of the same job; `kind` and `last` order the
/// sessions of a "Retomar todas" as the waves always did (a background job is `Kind::Rest`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub class: Class,
    pub key: Option<String>,
    pub urgency: Urgency,
    pub kind: Kind,
    pub last: Option<i64>,
    /// A row a restart closed, coming back (`Record::back`): it does not wait for the awake
    /// (`AWAKE_MAX`), only for the three starting and the memory.
    pub back: bool,
    /// A single row something called: `argos_wake`, a message, a due reminder or a talk for it.
    /// It does not wait for the awake either, only for the three starting and the memory (his
    /// decision of 03/12: the posts and centrals, which never sleep, held the 20 for good, and
    /// every wake waited behind them). A row of a "Retomar todas" and a chief keep the cap.
    pub called: bool,
}

impl Ask {
    /// A background job, by its key.
    pub fn fundo(key: Option<&str>, urgency: Urgency) -> Ask {
        Ask::job(Class::Fundo, key, urgency)
    }

    /// A job of a class a command asks for, by its key.
    pub fn job(class: Class, key: Option<&str>, urgency: Urgency) -> Ask {
        Ask {
            class,
            key: key.map(str::to_string),
            urgency,
            kind: Kind::Rest,
            last: None,
            back: false,
            called: false,
        }
    }
}

/// How long a word of a tag may be, in characters: the list stays one line per job.
pub const TAG_WORD_MAX: usize = 40;

/// What the list says of a job besides its key: the program's word and the session that asked,
/// with its profile. Never the command: it may carry a secret.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Tag {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub who: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
}

impl Tag {
    /// A word as the list may show it: no control character (a line break would split the
    /// list), trimmed, at most `TAG_WORD_MAX` characters; None when nothing is left.
    pub fn word(text: &str) -> Option<String> {
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        let word: String = clean.trim().chars().take(TAG_WORD_MAX).collect();
        (!word.is_empty()).then_some(word)
    }
}

/// What an ask got: a ticket in the queue, or the ticket of the same job already waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    Waiting(u64),
    Joined(u64),
}

/// Why the head of a class waits.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// Every slot is held.
    Full,
    /// Memory is short (the gate of `waves`).
    Short,
    /// `AWAKE_MAX` sessions are awake.
    Awake,
    /// A reason of a newer argosd, as an older reader sees it.
    #[serde(other)]
    Other,
}

impl Why {
    pub fn text(self) -> &'static str {
        match self {
            Why::Full => "vagas cheias",
            Why::Short => "memória",
            Why::Awake => "20 acordadas",
            Why::Other => "outro motivo",
        }
    }
}

/// A job holding a slot, as the list shows it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HeldView {
    pub id: u64,
    pub key: Option<String>,
    pub pid: Option<u32>,
    /// Seconds since it got its slot.
    pub secs: i64,
    #[serde(default, flatten)]
    pub tag: Tag,
}

/// A job waiting, as the list shows it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WaitView {
    pub id: u64,
    pub key: Option<String>,
    pub urgency: Urgency,
    /// Seconds since it asked.
    pub secs: i64,
    /// Waiting `LATE_AFTER_MS` or more.
    pub late: bool,
    #[serde(default, flatten)]
    pub tag: Tag,
}

/// One class of the queue, as the list shows it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClassView {
    pub class: Class,
    /// 0 is no cap.
    pub slots: usize,
    pub held: Vec<HeldView>,
    pub waiting: Vec<WaitView>,
    /// Why its head waits, when something waits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Why>,
}

#[derive(Debug, Clone)]
struct Ticket {
    id: u64,
    ask: Ask,
    tag: Tag,
    since_ms: i64,
}

#[derive(Debug, Clone)]
struct Loan {
    id: u64,
    class: Class,
    key: Option<String>,
    tag: Tag,
    pid: Option<u32>,
    /// When argosd learned the pid (Unix seconds): a process under that pid that started later
    /// is not the job's (`pid::reused`).
    told_s: Option<i64>,
    since_ms: i64,
}

/// The tickets waiting and the loans held, of every class.
#[derive(Debug, Clone, Default)]
pub struct Queue {
    waiting: Vec<Ticket>,
    loans: Vec<Loan>,
    last_id: u64,
    /// Since when each class's gate has been shut for memory.
    shut_since: Vec<(Class, i64)>,
    /// Why each class's head waited at its last grant.
    why: Vec<(Class, Why)>,
}

impl Queue {
    /// A job asks for a slot. The same class and key already waiting (not one already running,
    /// which may have started before what this one brings) takes it in, and a call joining it
    /// takes its ticket past the awake (`Ask::called`).
    pub fn ask(&mut self, ask: Ask, now: i64) -> Asked {
        if let Some(key) = &ask.key
            && let Some(t) = self
                .waiting
                .iter_mut()
                .find(|t| t.ask.class == ask.class && t.ask.key.as_ref() == Some(key))
        {
            t.ask.called |= ask.called;
            return Asked::Joined(t.id);
        }
        self.last_id += 1;
        let id = self.last_id;
        self.waiting.push(Ticket {
            id,
            ask,
            tag: Tag::default(),
            since_ms: now,
        });
        self.waiting.sort_by(before);
        Asked::Waiting(id)
    }

    /// The tickets of `class` that go now, out of the queue and into loans, in order: the central's
    /// whatever the slots and memory say, the rest while the gate of `waves` is open with this
    /// class's slots.
    pub fn grant(&mut self, class: Class, now: i64, memory: Option<Memory>) -> Vec<u64> {
        let mut granted = Vec::new();
        loop {
            let Some(at) = self.waiting.iter().position(|t| t.ask.class == class) else {
                self.set_shut(class, None);
                self.set_why(class, None);
                return granted;
            };
            // A light command has no slots and no gate: it only goes on the list.
            let central = self.waiting[at].ask.urgency == Urgency::Central || class == Class::Leve;
            let shut_for = self.shut_since(class).map_or(0, |since| now - since);
            let gate = waves::admit_in(self.held(class), class.slots(), memory, shut_for);
            match gate {
                _ if central => {}
                Gate::Open => self.set_shut(class, None),
                Gate::Full => {
                    self.set_why(class, Some(Why::Full));
                    return granted;
                }
                Gate::Short => {
                    if self.shut_since(class).is_none() {
                        self.set_shut(class, Some(now));
                    }
                    self.set_why(class, Some(Why::Short));
                    return granted;
                }
            }
            let t = self.waiting.remove(at);
            self.loans.push(Loan {
                id: t.id,
                class,
                key: t.ask.key,
                tag: t.tag,
                pid: None,
                told_s: None,
                since_ms: now,
            });
            granted.push(t.id);
        }
    }

    fn shut_since(&self, class: Class) -> Option<i64> {
        self.shut_since
            .iter()
            .find(|(c, _)| *c == class)
            .map(|(_, t)| *t)
    }

    fn set_shut(&mut self, class: Class, since: Option<i64>) {
        self.shut_since.retain(|(c, _)| *c != class);
        if let Some(t) = since {
            self.shut_since.push((class, t));
        }
    }

    fn why(&self, class: Class) -> Option<Why> {
        self.why.iter().find(|(c, _)| *c == class).map(|(_, w)| *w)
    }

    fn set_why(&mut self, class: Class, why: Option<Why>) {
        self.why.retain(|(c, _)| *c != class);
        if let Some(w) = why {
            self.why.push((class, w));
        }
    }

    /// The `sessao` class's grant, in order: argosd counts the sessions `starting` (born in this
    /// life and not settled, whatever opened them) and `awake` (open), and a session's slot is its
    /// start, so no loan is made. The central's ticket goes whatever the count, the memory and the
    /// awake say; the rest while the gate of `waves` is open and fewer than `awake_max` (the
    /// design's `AWAKE_MAX`) are awake, except a row a restart closed (`Ask::back`) or a single
    /// row something called (`Ask::called`), which wait only for the gate: with the awake full,
    /// the first of those goes past a row of a "Retomar todas" or a chief ahead of it (his
    /// decisions of 01/12, after 31 rows waited 141 min behind the 20 awake, and of 03/12, after
    /// the posts and centrals, which never sleep, held the 20 and every wake waited).
    pub fn grant_starts(
        &mut self,
        now: i64,
        memory: Option<Memory>,
        starting: usize,
        awake: usize,
        awake_max: usize,
    ) -> Vec<u64> {
        let class = Class::Sessao;
        let (mut starting, mut awake) = (starting, awake);
        let mut granted = Vec::new();
        loop {
            if !self.waiting.iter().any(|t| t.ask.class == class) {
                self.set_shut(class, None);
                self.set_why(class, None);
                return granted;
            }
            let full = awake >= awake_max;
            let Some(at) = self.waiting.iter().position(|t| {
                t.ask.class == class
                    && (!full || t.ask.urgency == Urgency::Central || t.ask.back || t.ask.called)
            }) else {
                self.set_why(class, Some(Why::Awake));
                return granted;
            };
            if self.waiting[at].ask.urgency != Urgency::Central {
                let shut_for = self.shut_since(class).map_or(0, |since| now - since);
                match waves::admit_in(starting, class.slots(), memory, shut_for) {
                    Gate::Open => self.set_shut(class, None),
                    Gate::Full => {
                        self.set_why(class, Some(Why::Full));
                        return granted;
                    }
                    Gate::Short => {
                        if self.shut_since(class).is_none() {
                            self.set_shut(class, Some(now));
                        }
                        self.set_why(class, Some(Why::Short));
                        return granted;
                    }
                }
            }
            let t = self.waiting.remove(at);
            granted.push(t.id);
            starting += 1;
            awake += 1;
            // The next one waits on the awake too, once this one is up.
            if awake >= awake_max {
                self.set_why(class, Some(Why::Awake));
            }
        }
    }

    /// The ticket of `class` waiting under `key`.
    pub fn waiting_key(&self, class: Class, key: &str) -> Option<u64> {
        self.waiting
            .iter()
            .find(|t| t.ask.class == class && t.ask.key.as_deref() == Some(key))
            .map(|t| t.id)
    }

    /// How many tickets of `class` wait.
    pub fn waiting(&self, class: Class) -> usize {
        self.waiting.iter().filter(|t| t.ask.class == class).count()
    }

    /// Keeps the tickets of `class` whose key `keep` says still wait; the ids that left.
    pub fn retain_waiting(&mut self, class: Class, mut keep: impl FnMut(&str) -> bool) -> Vec<u64> {
        let mut gone = Vec::new();
        self.waiting.retain(|t| {
            let stays = t.ask.class != class || t.ask.key.as_deref().is_some_and(&mut keep);
            if !stays {
                gone.push(t.id);
            }
            stays
        });
        gone
    }

    /// What the list says of ticket or loan `id` besides its key. False when there is no such one.
    pub fn tag(&mut self, id: u64, tag: Tag) -> bool {
        if let Some(t) = self.waiting.iter_mut().find(|t| t.id == id) {
            t.tag = tag;
            return true;
        }
        if let Some(l) = self.loans.iter_mut().find(|l| l.id == id) {
            l.tag = tag;
            return true;
        }
        false
    }

    /// The job of loan `id` runs under `pid`, as told at `told_s` (Unix seconds).
    pub fn started(&mut self, id: u64, pid: u32, told_s: i64) -> bool {
        let Some(loan) = self.loans.iter_mut().find(|l| l.id == id) else {
            return false;
        };
        loan.pid = Some(pid);
        loan.told_s = Some(told_s);
        true
    }

    /// The job of loan `id` ended: its slot is back. False when there was no such loan.
    pub fn release(&mut self, id: u64) -> bool {
        let before = self.loans.len();
        self.loans.retain(|l| l.id != id);
        self.loans.len() != before
    }

    /// A waiting ticket that will not run (its asker left). False when it was not waiting.
    pub fn cancel(&mut self, id: u64) -> bool {
        let before = self.waiting.len();
        self.waiting.retain(|t| t.id != id);
        self.waiting.len() != before
    }

    /// Gives back the slots whose process is gone: `gone(pid, told_s)` says so. The loans without
    /// a pid yet are not looked at. The ids given back, in loan order.
    pub fn reap(&mut self, gone: impl Fn(u32, i64) -> bool) -> Vec<u64> {
        let mut reaped = Vec::new();
        self.loans.retain(|l| match (l.pid, l.told_s) {
            (Some(pid), Some(told)) if gone(pid, told) => {
                reaped.push(l.id);
                false
            }
            _ => true,
        });
        reaped
    }

    /// How many tickets of its class go before `id`; None when it is not waiting.
    pub fn ahead(&self, id: u64) -> Option<usize> {
        let class = self.waiting.iter().find(|t| t.id == id)?.ask.class;
        Some(
            self.waiting
                .iter()
                .filter(|t| t.ask.class == class)
                .take_while(|t| t.id != id)
                .count(),
        )
    }

    /// How many slots of `class` are held.
    pub fn held(&self, class: Class) -> usize {
        self.loans.iter().filter(|l| l.class == class).count()
    }

    /// The loans of `class`, in order.
    pub fn held_ids(&self, class: Class) -> Vec<u64> {
        self.loans
            .iter()
            .filter(|l| l.class == class)
            .map(|l| l.id)
            .collect()
    }

    /// Whether `id` holds a slot.
    pub fn holds(&self, id: u64) -> bool {
        self.loans.iter().any(|l| l.id == id)
    }

    /// Every loan whose job said its pid: its id, the pid and when argosd was told (Unix seconds),
    /// for argosd to look at the processes outside its lock.
    pub fn loan_pids(&self) -> Vec<(u64, u32, i64)> {
        self.loans
            .iter()
            .filter_map(|l| Some((l.id, l.pid?, l.told_s?)))
            .collect()
    }

    /// When loan `id` got its slot (ms).
    pub fn granted_at(&self, id: u64) -> Option<i64> {
        Some(self.loans.iter().find(|l| l.id == id)?.since_ms)
    }

    /// The pid of loan `id`'s job, when it said one.
    pub fn pid_of(&self, id: u64) -> Option<u32> {
        self.loans.iter().find(|l| l.id == id)?.pid
    }

    /// Nothing waits and nothing is held.
    pub fn is_idle(&self) -> bool {
        self.waiting.is_empty() && self.loans.is_empty()
    }

    /// Every class, with what holds its slots and what waits, in order.
    pub fn view(&self, now: i64) -> Vec<ClassView> {
        Class::ALL
            .iter()
            .map(|&class| {
                let held = self
                    .loans
                    .iter()
                    .filter(|l| l.class == class)
                    .map(|l| HeldView {
                        id: l.id,
                        key: l.key.clone(),
                        pid: l.pid,
                        secs: (now - l.since_ms).max(0) / 1_000,
                        tag: l.tag.clone(),
                    })
                    .collect();
                let waiting: Vec<WaitView> = self
                    .waiting
                    .iter()
                    .filter(|t| t.ask.class == class)
                    .map(|t| WaitView {
                        id: t.id,
                        key: t.ask.key.clone(),
                        urgency: t.ask.urgency,
                        secs: (now - t.since_ms).max(0) / 1_000,
                        late: now - t.since_ms >= LATE_AFTER_MS,
                        tag: t.tag.clone(),
                    })
                    .collect();
                let why = if waiting.is_empty() {
                    None
                } else {
                    self.why(class)
                };
                ClassView {
                    class,
                    slots: class.slots(),
                    held,
                    waiting,
                    why,
                }
            })
            .collect()
    }
}

/// Who waits for a job asked from the process whose ancestors are `ancestors`: the central when
/// one of them is an open central session's process (`centrals`), never a field of the request;
/// his when the line says so (`--ele`); else the rest.
pub fn urgency(ancestors: &[u32], centrals: &[u32], his: bool) -> Urgency {
    if ancestors.iter().any(|p| centrals.contains(p)) {
        Urgency::Central
    } else if his {
        Urgency::His
    } else {
        Urgency::Normal
    }
}

/// Whether a new session asked from the process whose ancestors are `ancestors` waits its turn in
/// the `sessao` class: only when one of them is an open session's process (`sessions`), a session
/// opening another, and none is a central's (`centrals`), which never waits. His window, his
/// terminal and a program outside the Argos open at once.
pub fn opens_in_queue(ancestors: &[u32], sessions: &[u32], centrals: &[u32]) -> bool {
    ancestors.iter().any(|p| sessions.contains(p))
        && !ancestors.iter().any(|p| centrals.contains(p))
}

const OPENING: &str = "abrir:";

/// The key a new session waits under: never a row's key, which is a uuid.
pub fn open_key(name: &str) -> String {
    format!("{OPENING}{name}")
}

/// The name a new session waits for, from its key (`open_key`); None for any other key.
pub fn opening(key: &str) -> Option<&str> {
    key.strip_prefix(OPENING)
}

/// The reply key of a new session that went into the queue, `ahead` before it; a client reads it
/// with `queued_ahead`.
pub const QUEUED: &str = "na-fila:";

/// How many wait ahead of a new session that went into the queue, from its reply key.
pub fn queued_ahead(key: &str) -> Option<usize> {
    key.strip_prefix(QUEUED)?.parse().ok()
}

/// What the asker hears when its new session waits.
pub fn queued_text(name: &str, ahead: usize) -> String {
    let place = match ahead {
        0 => "a próxima".to_string(),
        n => format!("{n} na frente"),
    };
    format!("Na fila: {name}, {place}. Ela abre quando houver vaga; veja com argos_queue.")
}

/// The list with each key that is a row's key shown as that row's name (`names`, key to name): a
/// session waits under its row's key.
pub fn named(
    view: Vec<ClassView>,
    names: &std::collections::BTreeMap<String, String>,
) -> Vec<ClassView> {
    let mut view = view;
    let show = |key: &mut Option<String>| {
        if let Some(name) = key.as_ref().and_then(|k| names.get(k)) {
            *key = Some(name.clone());
        }
    };
    for class in &mut view {
        class.held.iter_mut().for_each(|h| show(&mut h.key));
        class.waiting.iter_mut().for_each(|w| show(&mut w.key));
    }
    view
}

/// Whether `pid` may hold a slot granted at `granted_ms` to `asker` (whose ancestors are
/// `ancestors`): the asker itself, a process above it (the shell of a held slot, `vaga --segura`),
/// or one born at or after the grant (its command; `started` in Unix seconds, of one second's
/// grain), which holds even after the asker is gone and the command was adopted by init. Any
/// other would hold the slot for a process nobody answers for (launchd), until argosd starts again.
pub fn pid_is_theirs(
    pid: u32,
    asker: u32,
    ancestors: &[u32],
    started: Option<i64>,
    granted_ms: i64,
) -> bool {
    pid > 1
        && (pid == asker
            || ancestors.contains(&pid)
            || started.is_some_and(|s| s >= granted_ms / 1_000 - 1))
}

/// Whether a loan's process is gone: not alive, or alive under a pid another process took after
/// argosd was told it (`pid::reused`, macOS reuses pids).
pub fn loan_gone(alive: bool, started: Option<i64>, told_s: i64) -> bool {
    !alive || crate::pid::reused(started, &[Some(told_s)])
}

/// Who still waits for the `AWAKE_MAX` awake, said after it in the list: a wake, a message, a
/// reminder, a talk and the way back of a restart go past it (`Ask::called`, `Ask::back`).
pub const AWAKE_HOLDS: &str = "só o Retomar todas e os chefes esperam por elas";

/// The list as text, for `argosd fila` and `argos_queue`: one block per class, late ones marked.
pub fn render(view: &[ClassView]) -> String {
    let mut out = String::new();
    for c in view {
        let noun = if c.slots == 1 { "vaga" } else { "vagas" };
        let why = c
            .why
            .map(|w| match w {
                Why::Awake => format!(", a fila espera: {}; {AWAKE_HOLDS}", w.text()),
                _ => format!(", a fila espera: {}", w.text()),
            })
            .unwrap_or_default();
        if c.slots == 0 {
            out.push_str(&format!(
                "{}: {} rodando, sem teto\n",
                c.class.name(),
                c.held.len()
            ));
        } else {
            out.push_str(&format!(
                "{}: {} de {} {noun}{why}\n",
                c.class.name(),
                c.held.len(),
                c.slots
            ));
        }
        for h in &c.held {
            let pid = h.pid.map(|p| format!(", pid {p}")).unwrap_or_default();
            out.push_str(&format!(
                "  {}{pid}, há {}\n",
                job_text(&h.key, &h.tag),
                age(h.secs)
            ));
        }
        for w in &c.waiting {
            let his = if w.urgency == Urgency::His {
                " (dele)"
            } else {
                ""
            };
            let tail = match (w.late, c.why) {
                (true, Some(why)) => format!(", atrasado ({})", why.text()),
                (true, None) => ", atrasado".to_string(),
                (false, _) => String::new(),
            };
            out.push_str(&format!(
                "  na fila: {}{his}, há {}{tail}\n",
                job_text(&w.key, &w.tag),
                age(w.secs)
            ));
        }
    }
    out
}

fn key_text(key: &Option<String>) -> &str {
    key.as_deref().unwrap_or("sem chave")
}

/// A job as the list says it: the program and the session (with its profile) when the tag has
/// them, else its key.
fn job_text(key: &Option<String>, tag: &Tag) -> String {
    if tag.label.is_none() && tag.who.is_none() {
        return key_text(key).to_string();
    }
    let who = tag.who.as_deref().map(|who| match &tag.profile {
        Some(profile) => format!("{who} ({profile})"),
        None => who.to_string(),
    });
    [tag.label.clone(), who]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

fn age(secs: i64) -> String {
    if secs < 60 {
        format!("{secs} s")
    } else {
        format!("{} min", secs / 60)
    }
}

/// Urgency, then the waves' order (kind, the most recent life first, one with no known life
/// last), then arrival.
fn before(a: &Ticket, b: &Ticket) -> Ordering {
    a.ask
        .urgency
        .cmp(&b.ask.urgency)
        .then(a.ask.kind.cmp(&b.ask.kind))
        .then(match (a.ask.last, b.ask.last) {
            (Some(x), Some(y)) => y.cmp(&x),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        })
        .then(a.id.cmp(&b.id))
}

/// A row asked out of the queue of the waves that is not waiting in it.
pub fn not_queued(name: &str) -> String {
    format!("{name} não está na fila das ondas.")
}

/// What `argos_unqueue` hears for the central: it never waits in the queue (its ticket passes the
/// count, the memory and the awake), as `argos_end` never ends it.
pub const CENTRAL_STAYS: &str = "A central não sai da fila: ela nunca espera nela.";

/// A row taken out of the queue of the waves (`argos_unqueue`): where it stays, the messages that
/// wait for it (they go when he resumes it), and what its reminders do. Closed and not asleep, it
/// is no row a reminder wakes: one already due (most often what put it in the queue) opens a new
/// session in its folder right after, one a tick (`open_for_reminders`), and each later one at
/// its time (`argos_remind`). A due reminder is no message waiting for its return.
pub fn unqueued(name: &str, mail: crate::mail::RowMail) -> String {
    let stays = format!("{name} saiu da fila e fica fechada no trilho, com Retomar.");
    let waits = match mail.messages {
        0 => stays,
        1 => format!("{stays} 1 recado espera a volta dela."),
        n => format!("{stays} {n} recados esperam a volta dela."),
    };
    let due = match mail.due {
        0 => waits,
        1 => format!(
            "{waits} O lembrete dela, que já venceu, abre em seguida uma sessão nova na pasta dela."
        ),
        n => format!(
            "{waits} Os {n} lembretes dela que já venceram abrem em seguida uma sessão nova cada \
             na pasta dela, um depois do outro."
        ),
    };
    match (mail.later, mail.due > 0) {
        (0, _) => due,
        (1, false) => {
            format!("{due} O lembrete dela, na hora, abre uma sessão nova na pasta dela.")
        }
        (1, true) => {
            format!("{due} O outro lembrete dela, na hora, abre uma sessão nova na pasta dela.")
        }
        (n, false) => format!(
            "{due} Os {n} lembretes dela, cada um na hora, abrem uma sessão nova na pasta dela."
        ),
        (n, true) => format!(
            "{due} Os outros {n} lembretes dela, cada um na hora, abrem uma sessão nova na pasta \
             dela."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mail::RowMail;

    #[test]
    fn taking_a_row_out_of_the_queue_says_where_it_stays_and_what_waits_for_it() {
        assert_eq!(not_queued("horta"), "horta não está na fila das ondas.");
        assert_eq!(
            unqueued(
                "horta",
                RowMail {
                    messages: 0,
                    due: 0,
                    later: 0
                }
            ),
            "horta saiu da fila e fica fechada no trilho, com Retomar."
        );
        assert_eq!(
            unqueued(
                "horta",
                RowMail {
                    messages: 1,
                    due: 0,
                    later: 0
                }
            ),
            "horta saiu da fila e fica fechada no trilho, com Retomar. 1 recado espera a volta dela."
        );
        assert_eq!(
            unqueued(
                "horta",
                RowMail {
                    messages: 3,
                    due: 0,
                    later: 0
                }
            ),
            "horta saiu da fila e fica fechada no trilho, com Retomar. 3 recados esperam a volta dela."
        );
    }

    #[test]
    fn a_row_out_of_the_queue_with_a_reminder_says_the_reminder_opens_a_new_session() {
        // Review of #281: closed and not asleep, the row is no row a reminder wakes; at its time
        // it opens a new session in the row's folder (`argos_remind`).
        assert_eq!(
            unqueued(
                "horta",
                RowMail {
                    messages: 1,
                    due: 0,
                    later: 1
                }
            ),
            "horta saiu da fila e fica fechada no trilho, com Retomar. 1 recado espera a volta dela. \
             O lembrete dela, na hora, abre uma sessão nova na pasta dela."
        );
        assert_eq!(
            unqueued(
                "horta",
                RowMail {
                    messages: 0,
                    due: 0,
                    later: 2
                }
            ),
            "horta saiu da fila e fica fechada no trilho, com Retomar. Os 2 lembretes dela, cada um \
             na hora, abrem uma sessão nova na pasta dela."
        );
    }

    #[test]
    fn a_row_out_of_the_queue_with_a_reminder_already_due_says_it_opens_a_new_session_now() {
        // Review of #287: a due reminder is what most often puts a sleeping row in the queue, and
        // it was told twice, as a message waiting for its return and as a reminder at its time.
        // Out of the queue, closed and not asleep, the row has it open a new session in its
        // folder right after (`open_for_reminders`, one a tick).
        let stays = "horta saiu da fila e fica fechada no trilho, com Retomar.";
        let mail = |messages, due, later| RowMail {
            messages,
            due,
            later,
        };
        assert_eq!(
            unqueued("horta", mail(0, 1, 0)),
            format!(
                "{stays} O lembrete dela, que já venceu, abre em seguida uma sessão nova na pasta \
                 dela."
            )
        );
        assert_eq!(
            unqueued("horta", mail(0, 2, 0)),
            format!(
                "{stays} Os 2 lembretes dela que já venceram abrem em seguida uma sessão nova cada \
                 na pasta dela, um depois do outro."
            )
        );
        assert_eq!(
            unqueued("horta", mail(1, 1, 1)),
            format!(
                "{stays} 1 recado espera a volta dela. O lembrete dela, que já venceu, abre em \
                 seguida uma sessão nova na pasta dela. O outro lembrete dela, na hora, abre uma \
                 sessão nova na pasta dela."
            )
        );
        assert_eq!(
            unqueued("horta", mail(0, 1, 2)),
            format!(
                "{stays} O lembrete dela, que já venceu, abre em seguida uma sessão nova na pasta \
                 dela. Os outros 2 lembretes dela, cada um na hora, abrem uma sessão nova na pasta \
                 dela."
            )
        );
    }

    #[test]
    fn the_central_never_leaves_the_queue() {
        // Review of #281: as argos_end never ends it; its ticket never waits.
        assert_eq!(
            CENTRAL_STAYS,
            "A central não sai da fila: ela nunca espera nela."
        );
    }

    const ROOM: Option<Memory> = Some(Memory {
        level: 60,
        compressor_growth: 0,
        swapouts: None,
    });
    const SHORT: Option<Memory> = Some(Memory {
        level: 5,
        compressor_growth: 0,
        swapouts: None,
    });

    fn fundo(q: &mut Queue, key: &str, now: i64) -> u64 {
        match q.ask(Ask::fundo(Some(key), Urgency::Normal), now) {
            Asked::Waiting(id) => id,
            Asked::Joined(id) => panic!("{key} joined {id}"),
        }
    }

    fn session(key: &str, urgency: Urgency, kind: Kind, last: Option<i64>) -> Ask {
        Ask {
            class: Class::Sessao,
            key: Some(key.into()),
            urgency,
            kind,
            last,
            back: false,
            called: false,
        }
    }

    /// A single row called by a wake, a message or a due reminder.
    fn called(q: &mut Queue, key: &str) -> u64 {
        let mut ask = session(key, Urgency::His, Kind::Rest, None);
        ask.called = true;
        match q.ask(ask, 0) {
            Asked::Waiting(id) => id,
            Asked::Joined(id) => panic!("{key} joined {id}"),
        }
    }

    /// A row a restart closed, coming back.
    fn back(q: &mut Queue, key: &str) -> u64 {
        let mut ask = session(key, Urgency::His, Kind::Rest, None);
        ask.back = true;
        match q.ask(ask, 0) {
            Asked::Waiting(id) => id,
            Asked::Joined(id) => panic!("{key} joined {id}"),
        }
    }

    #[test]
    fn the_classes_have_the_design_slots() {
        assert_eq!(Class::Sessao.slots(), 3);
        assert_eq!(Class::Sessao.slots(), waves::MAX_STARTING);
        assert_eq!(Class::Fundo.slots(), 1);
        assert_eq!(Class::Sessao.name(), "sessao");
        assert_eq!(Class::Fundo.name(), "fundo");
        assert_eq!(AWAKE_MAX, 20);
        assert_eq!(LATE_AFTER_MS, 1_800_000);
    }

    #[test]
    fn vaga_takes_the_job_classes() {
        assert_eq!(Class::for_vaga("fundo"), Ok(Class::Fundo));
        assert_eq!(Class::for_vaga("local"), Ok(Class::Local));
        assert_eq!(Class::for_vaga("leve"), Ok(Class::Leve));
        assert_eq!(
            Class::for_vaga("sessao"),
            Err(
                "A classe sessao é das sessões que o Argos abre; o vaga leva a classe fundo, local ou leve."
                    .into()
            )
        );
        assert_eq!(
            Class::for_vaga("pesada"),
            Err("Classe desconhecida: pesada. O vaga leva a classe fundo, local ou leve.".into())
        );
        assert!(Class::for_vaga("").is_err());
        assert!(Class::for_vaga("Fundo").is_err());
    }

    #[test]
    fn the_bare_runs_read_from_their_lines() {
        assert_eq!(Bare::from_lines(""), None);
        assert_eq!(
            Bare::from_lines("1764600000\nlixo\n1764600060\n1764599990\n"),
            Some(Bare {
                count: 3,
                first: 1764599990,
                last: 1764600060
            })
        );
        let both = Bare::add(
            Some(Bare {
                count: 2,
                first: 10,
                last: 20,
            }),
            Some(Bare {
                count: 1,
                first: 30,
                last: 30,
            }),
        );
        assert_eq!(
            both,
            Some(Bare {
                count: 3,
                first: 10,
                last: 30
            })
        );
        assert_eq!(Bare::add(None, None), None);
        assert_eq!(
            render_bare(&Bare {
                count: 1,
                first: 0,
                last: 0
            }),
            "sem fila: 1 comando rodou sem o argosd\n"
        );
        assert_eq!(
            render_bare(&Bare {
                count: 2,
                first: 0,
                last: 60
            }),
            "sem fila: 2 comandos rodaram sem o argosd\n"
        );
    }

    #[test]
    fn one_background_job_at_a_time() {
        let mut q = Queue::default();
        let a = fundo(&mut q, "a", 0);
        let b = fundo(&mut q, "b", 10);
        assert_eq!(q.grant(Class::Fundo, 20, ROOM), vec![a]);
        assert!(q.holds(a));
        assert_eq!(q.held(Class::Fundo), 1);
        assert_eq!(q.grant(Class::Fundo, 30, ROOM), Vec::<u64>::new());
        assert_eq!(q.ahead(b), Some(0));
        assert!(q.release(a));
        assert!(!q.release(a), "a slot comes back once");
        assert_eq!(q.grant(Class::Fundo, 40, ROOM), vec![b]);
        assert!(q.release(b));
        assert!(q.is_idle());
    }

    #[test]
    fn three_sessions_start_at_once() {
        let mut q = Queue::default();
        let ids: Vec<u64> = (0..5)
            .map(|i| {
                match q.ask(
                    session(&format!("s{i}"), Urgency::Normal, Kind::Rest, None),
                    i,
                ) {
                    Asked::Waiting(id) => id,
                    Asked::Joined(_) => panic!(),
                }
            })
            .collect();
        assert_eq!(q.grant(Class::Sessao, 10, ROOM), ids[..3].to_vec());
        assert_eq!(q.grant(Class::Sessao, 11, ROOM), Vec::<u64>::new());
        assert_eq!(q.ahead(ids[4]), Some(1));
        // The classes do not share slots.
        let f = fundo(&mut q, "f", 12);
        assert_eq!(q.grant(Class::Fundo, 13, ROOM), vec![f]);
    }

    #[test]
    fn the_central_never_waits() {
        let mut q = Queue::default();
        let a = fundo(&mut q, "a", 0);
        assert_eq!(q.grant(Class::Fundo, 1, ROOM), vec![a]);
        let normal = fundo(&mut q, "b", 2);
        let Asked::Waiting(central) = q.ask(Ask::fundo(Some("c"), Urgency::Central), 3) else {
            panic!()
        };
        // Full and short of memory: the central's goes anyway, and only it.
        assert_eq!(q.grant(Class::Fundo, 4, SHORT), vec![central]);
        assert_eq!(q.held(Class::Fundo), 2);
        assert_eq!(q.ahead(normal), Some(0));
    }

    #[test]
    fn what_he_waits_for_goes_before_what_came_first() {
        let mut q = Queue::default();
        let first = fundo(&mut q, "first", 0);
        let Asked::Waiting(his) = q.ask(Ask::fundo(Some("his"), Urgency::His), 5) else {
            panic!()
        };
        assert_eq!(q.ahead(his), Some(0));
        assert_eq!(q.ahead(first), Some(1));
        assert_eq!(q.grant(Class::Fundo, 6, ROOM), vec![his]);
    }

    #[test]
    fn within_one_urgency_the_order_of_the_waves_holds() {
        // A "Retomar todas": all his, ordered as the waves always did.
        let mut q = Queue::default();
        let asks = [
            session("rest-old", Urgency::His, Kind::Rest, Some(100)),
            session("front", Urgency::His, Kind::Front, Some(50)),
            session("rest-new", Urgency::His, Kind::Rest, Some(200)),
            session("post", Urgency::His, Kind::Post, None),
            session("rest-none", Urgency::His, Kind::Rest, None),
            session("central", Urgency::His, Kind::Central, None),
        ];
        let mut by_key = std::collections::HashMap::new();
        for (i, a) in asks.into_iter().enumerate() {
            let key = a.key.clone().unwrap();
            let Asked::Waiting(id) = q.ask(a, i as i64) else {
                panic!()
            };
            by_key.insert(id, key);
        }
        let view = q.view(10);
        let sessao = view.iter().find(|c| c.class == Class::Sessao).unwrap();
        let order: Vec<&str> = sessao
            .waiting
            .iter()
            .map(|w| w.key.as_deref().unwrap())
            .collect();
        assert_eq!(
            order,
            [
                "central",
                "post",
                "front",
                "rest-new",
                "rest-old",
                "rest-none"
            ]
        );
        // And arrival breaks a tie.
        let mut q = Queue::default();
        let a = fundo(&mut q, "a", 0);
        let b = fundo(&mut q, "b", 0);
        assert_eq!(q.ahead(a), Some(0));
        assert_eq!(q.ahead(b), Some(1));
    }

    #[test]
    fn a_repeat_joins_the_same_job_waiting_not_the_one_running() {
        let mut q = Queue::default();
        let running = fundo(&mut q, "derivar.w", 0);
        assert_eq!(q.grant(Class::Fundo, 1, ROOM), vec![running]);
        // The one running may have started before what this one brings: it waits.
        let waiting = fundo(&mut q, "derivar.w", 2);
        assert_ne!(waiting, running);
        // A third with the same key joins the one waiting.
        assert_eq!(
            q.ask(Ask::fundo(Some("derivar.w"), Urgency::Normal), 3),
            Asked::Joined(waiting)
        );
        // Another key, or no key, never joins.
        assert!(matches!(
            q.ask(Ask::fundo(Some("derivar.x"), Urgency::Normal), 4),
            Asked::Waiting(_)
        ));
        let none1 = q.ask(Ask::fundo(None, Urgency::Normal), 5);
        let none2 = q.ask(Ask::fundo(None, Urgency::Normal), 6);
        assert!(matches!(none1, Asked::Waiting(_)));
        assert!(matches!(none2, Asked::Waiting(_)));
        assert_ne!(none1, none2);
        // The same key in another class is another job.
        assert!(matches!(
            q.ask(session("derivar.w", Urgency::Normal, Kind::Rest, None), 7),
            Asked::Waiting(_)
        ));
    }

    #[test]
    fn a_cancelled_ticket_leaves_and_a_repeat_then_waits_anew() {
        let mut q = Queue::default();
        let a = fundo(&mut q, "a", 0);
        assert!(q.cancel(a));
        assert!(!q.cancel(a));
        assert_eq!(q.ahead(a), None);
        let again = fundo(&mut q, "a", 1);
        assert_ne!(again, a);
        // A loan is not cancelled: only released.
        assert_eq!(q.grant(Class::Fundo, 2, ROOM), vec![again]);
        assert!(!q.cancel(again));
        assert!(q.holds(again));
    }

    #[test]
    fn a_gone_process_gives_its_slot_back() {
        let mut q = Queue::default();
        let a = fundo(&mut q, "a", 0);
        let b = fundo(&mut q, "b", 0);
        assert_eq!(q.grant(Class::Fundo, 1, ROOM), vec![a]);
        // No pid yet: reaping never looks at it.
        assert_eq!(q.reap(|_, _| true), Vec::<u64>::new());
        assert!(q.started(a, 4242, 1_000));
        assert!(
            !q.started(b, 4343, 1_000),
            "a ticket still waiting has no process"
        );
        assert_eq!(
            q.reap(|pid, told| pid != 4242 || told != 1_000),
            Vec::<u64>::new()
        );
        assert!(q.holds(a));
        assert_eq!(q.reap(|pid, _| pid == 4242), vec![a]);
        assert!(!q.holds(a));
        assert_eq!(q.grant(Class::Fundo, 2, ROOM), vec![b]);
    }

    #[test]
    fn the_central_is_the_asker_under_a_central_session() {
        // Its process is under the central's: whatever the line says.
        assert_eq!(urgency(&[300, 200, 1], &[200], false), Urgency::Central);
        assert_eq!(urgency(&[300, 200, 1], &[9, 200], true), Urgency::Central);
        // Not under it: his when the line says so, else the rest.
        assert_eq!(urgency(&[300, 1], &[200], true), Urgency::His);
        assert_eq!(urgency(&[300, 1], &[200], false), Urgency::Normal);
        // No central open, or no ancestors read.
        assert_eq!(urgency(&[300, 200], &[], false), Urgency::Normal);
        assert_eq!(urgency(&[], &[200], true), Urgency::His);
    }

    #[test]
    fn the_loans_with_a_pid_are_listed_for_a_look_outside_the_lock() {
        let mut q = Queue::default();
        let a = fundo(&mut q, "a", 0);
        assert_eq!(q.grant(Class::Fundo, 0, ROOM), vec![a]);
        assert_eq!(q.loan_pids(), Vec::<(u64, u32, i64)>::new());
        assert_eq!(q.pid_of(a), None);
        q.started(a, 4242, 77);
        assert_eq!(q.loan_pids(), vec![(a, 4242, 77)]);
        assert_eq!(q.pid_of(a), Some(4242));
        assert_eq!(q.pid_of(a + 100), None);
    }

    #[test]
    fn a_row_key_in_the_list_shows_its_name() {
        let mut q = Queue::default();
        let row = "5f0c1d2e-0000-4000-8000-000000000001";
        q.ask(session(row, Urgency::His, Kind::Rest, None), 0);
        let f = fundo(&mut q, "derivar.w", 0);
        q.grant(Class::Fundo, 0, ROOM);
        assert!(q.holds(f));
        let names =
            std::collections::BTreeMap::from([(row.to_string(), "feira-planilha".to_string())]);
        let view = named(q.view(0), &names);
        assert_eq!(view[0].waiting[0].key.as_deref(), Some("feira-planilha"));
        // A key that is no row's stays as it is.
        assert_eq!(view[1].held[0].key.as_deref(), Some("derivar.w"));
    }

    #[test]
    fn a_reused_pid_is_a_gone_process() {
        // Alive and started before argosd was told: the job's own.
        assert!(!loan_gone(true, Some(990), 1_000));
        assert!(!loan_gone(true, Some(1_002), 1_000), "within the slack");
        // Alive, but started after: another process took the pid.
        assert!(loan_gone(true, Some(1_003), 1_000));
        // Dead.
        assert!(loan_gone(false, Some(990), 1_000));
        assert!(loan_gone(false, None, 1_000));
        // Alive with no start read: nothing says it was reused.
        assert!(!loan_gone(true, None, 1_000));
    }

    #[test]
    fn short_memory_holds_the_background_as_it_holds_the_waves() {
        let mut q = Queue::default();
        let a = fundo(&mut q, "a", 0);
        assert_eq!(q.grant(Class::Fundo, 0, SHORT), Vec::<u64>::new());
        assert_eq!(q.view(1)[1].why, Some(Why::Short));
        // A compressor growing fast shuts it too.
        let growing = Some(Memory {
            level: 60,
            compressor_growth: waves::MAX_GROWTH,
            swapouts: None,
        });
        assert_eq!(q.grant(Class::Fundo, 1_000, growing), Vec::<u64>::new());
        // Shut for a minute with nothing running: one goes anyway, so the queue moves.
        assert_eq!(
            q.grant(Class::Fundo, waves::SHUT_MAX_MS - 1, SHORT),
            Vec::<u64>::new()
        );
        assert_eq!(q.grant(Class::Fundo, waves::SHUT_MAX_MS, SHORT), vec![a]);
        // Memory that cannot be read leaves the count alone.
        let b = fundo(&mut q, "b", 0);
        assert!(q.release(a));
        assert_eq!(q.grant(Class::Fundo, waves::SHUT_MAX_MS + 1, None), vec![b]);
    }

    #[test]
    fn an_open_gate_starts_the_minute_over() {
        let mut q = Queue::default();
        let a = fundo(&mut q, "a", 0);
        assert!(q.grant(Class::Fundo, 0, SHORT).is_empty());
        assert_eq!(q.grant(Class::Fundo, 10, ROOM), vec![a]);
        assert!(q.release(a));
        let b = fundo(&mut q, "b", 20);
        // Shut again: the minute counts from now, not from the first shut.
        assert!(q.grant(Class::Fundo, 30, SHORT).is_empty());
        assert!(
            q.grant(Class::Fundo, waves::SHUT_MAX_MS + 10, SHORT)
                .is_empty()
        );
        assert_eq!(
            q.grant(Class::Fundo, waves::SHUT_MAX_MS + 30, SHORT),
            vec![b]
        );
    }

    #[test]
    fn a_ticket_waiting_half_an_hour_is_late_with_its_reason() {
        let mut q = Queue::default();
        let a = fundo(&mut q, "a", 0);
        let b = fundo(&mut q, "b", 1_000);
        assert_eq!(q.grant(Class::Fundo, 1_000, ROOM), vec![a]);
        assert!(q.started(a, 7, 1));
        let view = q.view(1_000 + LATE_AFTER_MS - 1);
        let fundo_view = &view[1];
        assert_eq!(fundo_view.class, Class::Fundo);
        assert_eq!(fundo_view.slots, 1);
        assert_eq!(
            fundo_view.held,
            vec![HeldView {
                id: a,
                key: Some("a".into()),
                pid: Some(7),
                secs: (LATE_AFTER_MS - 1) / 1_000,
                tag: Tag::default(),
            }]
        );
        assert_eq!(fundo_view.waiting.len(), 1);
        assert_eq!(fundo_view.waiting[0].id, b);
        assert!(!fundo_view.waiting[0].late);
        assert_eq!(fundo_view.why, Some(Why::Full));
        let view = q.view(1_000 + LATE_AFTER_MS);
        assert!(view[1].waiting[0].late);
        assert_eq!(view[1].waiting[0].secs, 1_800);
        // Nothing waits, no reason.
        let mut q = Queue::default();
        let c = fundo(&mut q, "c", 0);
        q.grant(Class::Fundo, 0, ROOM);
        assert_eq!(q.view(1)[1].why, None);
        assert!(q.holds(c));
        // The view lists every class, sessao first.
        assert_eq!(
            q.view(1).iter().map(|c| c.class).collect::<Vec<_>>(),
            Class::ALL.to_vec()
        );
    }

    fn start(q: &mut Queue, key: &str, urgency: Urgency) -> u64 {
        match q.ask(session(key, urgency, Kind::Rest, None), 0) {
            Asked::Waiting(id) => id,
            Asked::Joined(id) => panic!("{key} joined {id}"),
        }
    }

    #[test]
    fn sessions_starting_by_any_path_fill_the_three() {
        let mut q = Queue::default();
        let a = start(&mut q, "a", Urgency::His);
        let b = start(&mut q, "b", Urgency::His);
        // Two already starting (a central at start, his click): one more goes.
        assert_eq!(q.grant_starts(0, ROOM, 2, 2, AWAKE_MAX), vec![a]);
        assert_eq!(q.grant_starts(1, ROOM, 3, 3, AWAKE_MAX), Vec::<u64>::new());
        assert_eq!(q.view(1)[0].why, Some(Why::Full));
        assert_eq!(q.waiting(Class::Sessao), 1);
        // A session's slot is its start: no loan.
        assert_eq!(q.held(Class::Sessao), 0);
        assert!(!q.holds(a));
        assert_eq!(q.grant_starts(2, ROOM, 0, 3, AWAKE_MAX), vec![b]);
        assert_eq!(q.waiting(Class::Sessao), 0);
        // Only the sessao class.
        let f = fundo(&mut q, "f", 3);
        assert_eq!(q.grant_starts(4, ROOM, 0, 0, AWAKE_MAX), Vec::<u64>::new());
        assert_eq!(q.ahead(f), Some(0));
    }

    #[test]
    fn the_twenty_first_sleeps_in_the_queue() {
        let mut q = Queue::default();
        let a = start(&mut q, "a", Urgency::His);
        let b = start(&mut q, "b", Urgency::His);
        assert_eq!(
            q.grant_starts(0, ROOM, 0, AWAKE_MAX - 1, AWAKE_MAX),
            vec![a]
        );
        assert_eq!(q.view(0)[0].why, Some(Why::Awake));
        assert_eq!(
            q.grant_starts(1, ROOM, 0, AWAKE_MAX, AWAKE_MAX),
            Vec::<u64>::new()
        );
        assert_eq!(
            q.grant_starts(1, None, 0, AWAKE_MAX + 5, AWAKE_MAX),
            Vec::<u64>::new()
        );
        // The central never waits, not even for the awake.
        let c = start(&mut q, "central", Urgency::Central);
        assert_eq!(
            q.grant_starts(2, SHORT, 3, AWAKE_MAX + 5, AWAKE_MAX),
            vec![c]
        );
        assert_eq!(q.ahead(b), Some(0));
        // One sleeps or closes: the next goes.
        assert_eq!(
            q.grant_starts(3, ROOM, 0, AWAKE_MAX - 1, AWAKE_MAX),
            vec![b]
        );
        assert_eq!(Why::Awake.text(), "20 acordadas");
    }

    #[test]
    fn the_rows_a_restart_closed_come_back_past_the_twenty_awake() {
        // 01/12, 18:2x: after the 15:53 restart, 31 of his rows waited 141 min behind the 20
        // awake. His decision: the way back of a restart passes the awake; the memory and the
        // three starting still hold it.
        let mut q = Queue::default();
        // A row of a "Retomar todas" asked first, so it heads the queue.
        let woken = start(&mut q, "retomada", Urgency::His);
        let backs: Vec<u64> = (0..31)
            .map(|i| back(&mut q, &format!("volta-{i}")))
            .collect();
        let mut awake = AWAKE_MAX;
        let mut granted = Vec::new();
        let mut t = 0;
        while granted.len() < backs.len() {
            // Memory short: nothing goes, the restart's rows included.
            assert!(q.grant_starts(t, SHORT, 0, awake, AWAKE_MAX).is_empty());
            assert_eq!(q.view(t)[0].why, Some(Why::Short));
            // Three still starting: nothing goes.
            assert!(q.grant_starts(t, ROOM, 3, awake, AWAKE_MAX).is_empty());
            assert_eq!(q.view(t)[0].why, Some(Why::Full));
            let wave = q.grant_starts(t, ROOM, 0, awake, AWAKE_MAX);
            assert_eq!(wave.len(), 3.min(backs.len() - granted.len()), "{wave:?}");
            assert!(!wave.contains(&woken), "the Retomar todas row waits");
            awake += wave.len();
            granted.extend(wave);
            t += 1;
        }
        assert_eq!(granted, backs, "in their order");
        assert_eq!(awake, AWAKE_MAX + 31);
        // The Retomar todas row still waits for the awake.
        assert!(q.grant_starts(t, ROOM, 0, awake, AWAKE_MAX).is_empty());
        assert_eq!(q.view(t)[0].why, Some(Why::Awake));
        assert_eq!(q.ahead(woken), Some(0));
        // One closes or sleeps under the cap: it goes.
        assert_eq!(
            q.grant_starts(t + 1, ROOM, 0, AWAKE_MAX - 1, AWAKE_MAX),
            vec![woken]
        );
    }

    #[test]
    fn a_row_called_by_a_wake_a_message_or_a_reminder_passes_the_twenty_awake() {
        // 02/12, from ~23:2x: the posts and centrals, which never sleep, held the 20 awake for
        // good, and every argos_wake, message and reminder waited behind them. His decision of
        // 03/12: a single row called goes past the awake; the three starting and the memory
        // still hold it; a "Retomar todas" keeps the cap of 20.
        let mut q = Queue::default();
        // A row of a "Retomar todas" asked first, so it heads the queue.
        let retomada = start(&mut q, "retomada", Urgency::His);
        let calls: Vec<u64> = (0..5)
            .map(|i| called(&mut q, &format!("chamada-{i}")))
            .collect();
        let mut awake = AWAKE_MAX + 10;
        // Memory short: nothing goes, the called rows included.
        assert!(q.grant_starts(0, SHORT, 0, awake, AWAKE_MAX).is_empty());
        assert_eq!(q.view(0)[0].why, Some(Why::Short));
        // Three still starting: nothing goes.
        assert!(q.grant_starts(0, ROOM, 3, awake, AWAKE_MAX).is_empty());
        assert_eq!(q.view(0)[0].why, Some(Why::Full));
        // Room: three of the called go, in their order, and then the three starting hold.
        let wave = q.grant_starts(1, ROOM, 0, awake, AWAKE_MAX);
        assert_eq!(wave, calls[..3].to_vec());
        assert_eq!(q.view(1)[0].why, Some(Why::Full));
        awake += 3;
        let wave = q.grant_starts(2, ROOM, 0, awake, AWAKE_MAX);
        assert_eq!(wave, calls[3..].to_vec());
        awake += 2;
        // The Retomar todas row keeps waiting for the awake.
        assert!(q.grant_starts(3, ROOM, 0, awake, AWAKE_MAX).is_empty());
        assert_eq!(q.view(3)[0].why, Some(Why::Awake));
        assert_eq!(q.ahead(retomada), Some(0));
        // The central's ticket is as it was: it passes all of it.
        let c = start(&mut q, "central", Urgency::Central);
        assert_eq!(q.grant_starts(4, SHORT, 3, awake, AWAKE_MAX), vec![c]);
        // Under the cap, the Retomar todas row goes.
        assert_eq!(
            q.grant_starts(5, ROOM, 0, AWAKE_MAX - 1, AWAKE_MAX),
            vec![retomada]
        );
    }

    #[test]
    fn a_call_for_a_row_already_waiting_takes_its_ticket_past_the_awake() {
        // A row a "Retomar todas" queued that then gets a message or a due reminder: the call
        // joins its ticket, and the ticket stops waiting for the awake.
        let mut q = Queue::default();
        let other = start(&mut q, "outra", Urgency::His);
        let row = start(&mut q, "linha", Urgency::His);
        assert!(q.grant_starts(0, ROOM, 0, AWAKE_MAX, AWAKE_MAX).is_empty());
        let mut ask = session("linha", Urgency::His, Kind::Rest, None);
        ask.called = true;
        assert_eq!(q.ask(ask, 1), Asked::Joined(row));
        assert_eq!(q.grant_starts(2, ROOM, 0, AWAKE_MAX, AWAKE_MAX), vec![row]);
        // A plain ask joining a called ticket does not take the call away.
        let c = called(&mut q, "chamada");
        assert_eq!(
            q.ask(session("chamada", Urgency::His, Kind::Rest, None), 3),
            Asked::Joined(c)
        );
        assert_eq!(q.grant_starts(4, ROOM, 0, AWAKE_MAX, AWAKE_MAX), vec![c]);
        assert_eq!(q.ahead(other), Some(0));
        assert_eq!(q.view(4)[0].why, Some(Why::Awake));
    }

    #[test]
    fn short_memory_holds_the_starts_and_the_minute_lets_one_through() {
        let mut q = Queue::default();
        let a = start(&mut q, "a", Urgency::His);
        assert!(q.grant_starts(0, SHORT, 0, 0, AWAKE_MAX).is_empty());
        assert_eq!(q.view(0)[0].why, Some(Why::Short));
        // One still starting: the minute does not open it.
        assert!(
            q.grant_starts(waves::SHUT_MAX_MS, SHORT, 1, 1, AWAKE_MAX)
                .is_empty()
        );
        assert_eq!(
            q.grant_starts(waves::SHUT_MAX_MS, SHORT, 0, 1, AWAKE_MAX),
            vec![a]
        );
    }

    #[test]
    fn a_row_is_found_and_taken_by_its_key() {
        let mut q = Queue::default();
        let a = start(&mut q, "a", Urgency::His);
        let b = start(&mut q, "b", Urgency::His);
        let f = fundo(&mut q, "a", 0);
        assert_eq!(q.waiting_key(Class::Sessao, "a"), Some(a));
        assert_eq!(q.waiting_key(Class::Fundo, "a"), Some(f));
        assert_eq!(q.waiting_key(Class::Sessao, "zz"), None);
        // A row that left the rail leaves the queue; the other class is not looked at.
        assert_eq!(q.retain_waiting(Class::Sessao, |k| k != "a"), vec![a]);
        assert_eq!(q.waiting_key(Class::Sessao, "a"), None);
        assert_eq!(q.waiting_key(Class::Fundo, "a"), Some(f));
        assert_eq!(q.waiting(Class::Sessao), 1);
        assert!(q.cancel(b));
        assert_eq!(q.waiting(Class::Sessao), 0);
    }

    #[test]
    fn the_list_reads_as_text() {
        let mut q = Queue::default();
        let a = fundo(&mut q, "derivar.workspace", 0);
        let _b = fundo(&mut q, "brain", 0);
        q.grant(Class::Fundo, 0, ROOM);
        q.started(a, 4242, 0);
        let text = render(&q.view(LATE_AFTER_MS + 61_000));
        assert_eq!(
            text,
            "sessao: 0 de 3 vagas\n\
             fundo: 1 de 1 vaga, a fila espera: vagas cheias\n  \
             derivar.workspace, pid 4242, há 31 min\n  \
             na fila: brain, há 31 min, atrasado (vagas cheias)\n\
             local: 0 de 2 vagas\n\
             leve: 0 rodando, sem teto\n"
        );
        let empty = render(&Queue::default().view(0));
        assert_eq!(
            empty,
            "sessao: 0 de 3 vagas\nfundo: 0 de 1 vaga\nlocal: 0 de 2 vagas\nleve: 0 rodando, sem teto\n"
        );
        assert_eq!(Why::Full.text(), "vagas cheias");
        assert_eq!(Why::Short.text(), "memória");
    }

    #[test]
    fn the_list_says_who_waits_for_the_twenty_awake() {
        // Since 03/12 a wake, a message and a reminder go past the awake: the line says who
        // still waits for them, so the list does not read as if every call waited.
        let mut q = Queue::default();
        start(&mut q, "retomada", Urgency::Normal);
        assert!(q.grant_starts(0, ROOM, 0, AWAKE_MAX, AWAKE_MAX).is_empty());
        let text = render(&q.view(1_000));
        assert_eq!(
            text.lines().next(),
            Some(
                "sessao: 0 de 3 vagas, a fila espera: 20 acordadas; \
                 só o Retomar todas e os chefes esperam por elas"
            )
        );
        assert!(text.contains("na fila: retomada, há 1 s\n"), "{text}");
    }

    #[test]
    fn the_list_says_seconds_under_a_minute_and_a_job_with_no_key() {
        let mut q = Queue::default();
        q.ask(Ask::fundo(None, Urgency::Normal), 0);
        q.ask(Ask::fundo(None, Urgency::His), 0);
        q.grant(Class::Fundo, 0, SHORT);
        let text = render(&q.view(42_000));
        assert_eq!(
            text,
            "sessao: 0 de 3 vagas\n\
             fundo: 0 de 1 vaga, a fila espera: memória\n  \
             na fila: sem chave (dele), há 42 s\n  \
             na fila: sem chave, há 42 s\n\
             local: 0 de 2 vagas\n\
             leve: 0 rodando, sem teto\n"
        );
    }

    #[test]
    fn the_gate_of_the_waves_is_the_class_gate_with_three() {
        for starting in 0..5 {
            for memory in [None, ROOM, SHORT] {
                for shut_for in [0, waves::SHUT_MAX_MS] {
                    assert_eq!(
                        waves::admit(starting, memory, shut_for),
                        waves::admit_in(starting, waves::MAX_STARTING, memory, shut_for)
                    );
                }
            }
        }
        assert_eq!(waves::admit_in(1, 1, None, 0), Gate::Full);
        assert_eq!(waves::admit_in(0, 1, None, 0), Gate::Open);
    }

    fn job(q: &mut Queue, class: Class, now: i64) -> u64 {
        match q.ask(Ask::job(class, None, Urgency::Normal), now) {
            Asked::Waiting(id) => id,
            Asked::Joined(id) => panic!("joined {id}"),
        }
    }

    fn of(view: Vec<ClassView>, class: Class) -> ClassView {
        view.into_iter().find(|c| c.class == class).unwrap()
    }

    #[test]
    fn the_job_classes_are_local_with_two_and_leve_with_no_cap() {
        assert_eq!(
            Class::ALL,
            [Class::Sessao, Class::Fundo, Class::Local, Class::Leve]
        );
        assert_eq!(Class::Local.name(), "local");
        assert_eq!(Class::Local.slots(), LOCAL_SLOTS);
        assert_eq!(LOCAL_SLOTS, 2);
        assert_eq!(Class::Leve.name(), "leve");
        // 0 is no cap: a light command never waits.
        assert_eq!(Class::Leve.slots(), 0);
        assert_eq!(
            Ask::fundo(Some("k"), Urgency::His),
            Ask::job(Class::Fundo, Some("k"), Urgency::His)
        );
    }

    #[test]
    fn a_light_command_goes_at_once_whatever_the_count_and_memory() {
        let mut q = Queue::default();
        for _ in 0..500 {
            job(&mut q, Class::Leve, 0);
        }
        assert_eq!(q.grant(Class::Leve, 0, SHORT).len(), 500);
        assert_eq!(q.held(Class::Leve), 500);
        assert_eq!(q.waiting(Class::Leve), 0);
        let leve = of(q.view(1), Class::Leve);
        assert_eq!((leve.held.len(), leve.why), (500, None));
        // It takes nothing from the classes with slots.
        let a = job(&mut q, Class::Local, 0);
        assert_eq!(q.grant(Class::Local, 0, ROOM), vec![a]);
    }

    #[test]
    fn a_local_job_waits_for_the_third_slot_and_on_short_memory() {
        let mut q = Queue::default();
        let (a, b, c) = (
            job(&mut q, Class::Local, 0),
            job(&mut q, Class::Local, 0),
            job(&mut q, Class::Local, 0),
        );
        assert_eq!(q.grant(Class::Local, 0, ROOM), vec![a, b]);
        assert_eq!(of(q.view(1), Class::Local).why, Some(Why::Full));
        assert!(q.release(a));
        assert_eq!(q.grant(Class::Local, 0, SHORT), Vec::<u64>::new());
        assert_eq!(of(q.view(1), Class::Local).why, Some(Why::Short));
        assert_eq!(q.grant(Class::Local, 0, ROOM), vec![c]);
        // A background job is not held up by the local slots.
        let f = job(&mut q, Class::Fundo, 0);
        assert_eq!(q.grant(Class::Fundo, 0, ROOM), vec![f]);
    }

    #[test]
    fn a_tag_says_the_program_and_the_session_waiting_and_holding() {
        let mut q = Queue::default();
        let first = job(&mut q, Class::Local, 0);
        let _second = job(&mut q, Class::Local, 0);
        let third = job(&mut q, Class::Local, 0);
        let tag = Tag {
            label: Some("pytest".into()),
            who: Some("estufa-prateleiras".into()),
            profile: Some("oficina".into()),
        };
        assert!(q.tag(third, tag.clone()));
        assert!(!q.tag(999, tag.clone()));
        q.grant(Class::Local, 0, ROOM);
        assert_eq!(of(q.view(65_000), Class::Local).waiting[0].tag, tag);
        assert_eq!(of(q.view(65_000), Class::Local).held[0].tag, Tag::default());
        q.release(first);
        q.grant(Class::Local, 0, ROOM);
        assert_eq!(of(q.view(65_000), Class::Local).held[1].tag, tag);
        q.started(third, 4242, 0);
        let text = render(&q.view(65_000));
        assert!(
            text.contains(
                "local: 2 de 2 vagas\n  sem chave, há 1 min\n  \
                 pytest · estufa-prateleiras (oficina), pid 4242, há 1 min\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn the_list_says_leve_has_no_cap() {
        let mut q = Queue::default();
        job(&mut q, Class::Leve, 0);
        let id = job(&mut q, Class::Leve, 0);
        q.tag(
            id,
            Tag {
                label: Some("ls".into()),
                ..Tag::default()
            },
        );
        q.grant(Class::Leve, 0, ROOM);
        let text = render(&q.view(3_000));
        assert!(
            text.ends_with("leve: 2 rodando, sem teto\n  sem chave, há 3 s\n  ls, há 3 s\n"),
            "{text}"
        );
        assert!(
            render(&Queue::default().view(0))
                .ends_with("local: 0 de 2 vagas\nleve: 0 rodando, sem teto\n")
        );
    }

    #[test]
    fn a_slots_pid_is_the_askers_one_above_it_or_one_born_after_the_grant() {
        let granted_ms = 1_000_000;
        // The asker itself, and a process above it (the shell of a held slot).
        assert!(pid_is_theirs(50, 50, &[40, 1], None, granted_ms));
        assert!(pid_is_theirs(40, 50, &[40, 1], Some(10), granted_ms));
        // Its command, born after the grant, even with the asker gone (adopted by init).
        assert!(pid_is_theirs(60, 50, &[], Some(1_000), granted_ms));
        assert!(pid_is_theirs(60, 50, &[], Some(999), granted_ms));
        // launchd, or any process older than the grant that is not above the asker.
        assert!(!pid_is_theirs(1, 50, &[40, 1], Some(0), granted_ms));
        assert!(!pid_is_theirs(70, 50, &[40], Some(500), granted_ms));
        // A pid with no process: nothing to hold.
        assert!(!pid_is_theirs(70, 50, &[40], None, granted_ms));
        assert_eq!(
            {
                let mut q = Queue::default();
                let id = job(&mut q, Class::Local, 5);
                q.grant(Class::Local, 7_000, ROOM);
                q.granted_at(id)
            },
            Some(7_000)
        );
    }

    #[test]
    fn a_tag_word_loses_control_characters_and_its_tail() {
        assert_eq!(Tag::word("py\ntest\u{1b}[31m"), Some("pytest[31m".into()));
        assert_eq!(Tag::word("  ls  "), Some("ls".into()));
        assert_eq!(Tag::word("\n\t"), None);
        let long = "a".repeat(100);
        assert_eq!(
            Tag::word(&long).map(|w| w.chars().count()),
            Some(TAG_WORD_MAX)
        );
        assert_eq!(
            Tag::word("ç".repeat(50).as_str()).map(|w| w.chars().count()),
            Some(TAG_WORD_MAX)
        );
    }

    #[test]
    fn a_list_with_a_class_or_a_why_of_a_newer_argosd_still_reads() {
        // The window reads each line as a `Message` and drops one that does not read: a class or a
        // reason it does not know yet must not lose the whole list.
        let line = r#"{"kind":"queue","classes":[
            {"class":"lemnos","slots":4,"held":[],"waiting":[],"why":"remota"},
            {"class":"fundo","slots":1,"held":[],"waiting":[]}]}"#;
        let message: crate::proto::Message = serde_json::from_str(line).unwrap();
        let crate::proto::Message::Queue { classes, .. } = message else {
            panic!("not the queue");
        };
        assert_eq!(classes[0].class, Class::Other);
        assert_eq!(classes[0].why, Some(Why::Other));
        assert_eq!(classes[1].class, Class::Fundo);
        assert!(!Class::ALL.contains(&Class::Other));
        assert!(Class::for_vaga("other").is_err());
    }

    #[test]
    fn a_tag_travels_and_an_old_list_without_it_reads() {
        let held: HeldView =
            serde_json::from_str(r#"{"id":1,"key":null,"pid":null,"secs":3}"#).unwrap();
        assert_eq!(held.tag, Tag::default());
        let json = serde_json::to_string(&held).unwrap();
        assert!(!json.contains("label"), "{json}");
    }

    #[test]
    fn only_a_session_that_is_not_the_central_waits_to_open_another() {
        // Asked from inside the session 200: it waits.
        assert!(opens_in_queue(&[300, 200, 1], &[200, 400], &[400]));
        // From inside the central 400: never.
        assert!(!opens_in_queue(&[300, 400, 1], &[200, 400], &[400]));
        // From his terminal, the window or a program outside the Argos: at once.
        assert!(!opens_in_queue(&[300, 1], &[200, 400], &[400]));
        assert!(!opens_in_queue(&[], &[200], &[]));
    }

    #[test]
    fn a_queued_opens_key_gives_back_its_name() {
        // `argos_open` with free_name counts the names that wait as taken.
        assert_eq!(opening(&open_key("quarta")), Some("quarta"));
        assert_eq!(opening("0b1f6a2e-row-key"), None);
        assert_eq!(opening("chefe:perfil:setor"), None);
    }

    #[test]
    fn a_queued_open_says_its_place() {
        assert_eq!(open_key("quarta"), "abrir:quarta");
        let key = format!("{QUEUED}2");
        assert_eq!(queued_ahead(&key), Some(2));
        assert_eq!(queued_ahead("0b1f6a2e-row-key"), None);
        assert_eq!(
            queued_text("quarta", 2),
            "Na fila: quarta, 2 na frente. Ela abre quando houver vaga; veja com argos_queue."
        );
        assert_eq!(
            queued_text("quarta", 0),
            "Na fila: quarta, a próxima. Ela abre quando houver vaga; veja com argos_queue."
        );
    }
}
