//! The `sessao` class of the work queue (`argos_core::queue`, `argos_core::waves`): the rows of a
//! "Retomar todas", the ones `argos_wake` and a message wake, and the chiefs the start opens wait
//! in it, served at every Janus tick and right after they ask, and so does a new session one
//! session asks for (`argos_open`), never one he opens. The next one starts only when fewer
//! than three are starting (whatever opened them: his click, the centrals, a wave), fewer than 20
//! are awake (only for a row of a "Retomar todas" and a chief: not for a row the restart closed,
//! `Record::back`, nor for one a wake, a message, a reminder or a talk called, `queue_calls`), and
//! memory has room: the level, the compressor and the swap. The central never waits.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use argos_core::company;
use argos_core::launch::{PROMPT_MAX, PROMPT_TOO_LONG};
use argos_core::queue::{self, Ask, Asked, Class, Urgency};
use argos_core::registry::RegistryError;
use argos_core::waves::{self, GROWTH_WINDOW_MS, Kind, Memory, Record};

use crate::server::{Client, Daemon, Inner};
use crate::session::lock;

/// What a granted ticket of the `sessao` class starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Start {
    /// A closed row, resumed in its conversation.
    Resume(String),
    /// A sector's chief, at the start of argosd or out of a pause.
    Chief { profile: String, sector: String },
    /// A new session one session asked for (`argos_open`), whole: nothing is on the rail until
    /// its turn, so a fall of argosd leaves no row with a conversation that never began.
    Born(Birth),
}

/// What a new session asked from inside another needs to be born.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Birth {
    pub(crate) name: String,
    pub(crate) cwd: String,
    pub(crate) folders: Vec<String>,
    pub(crate) prompt: Option<String>,
    /// The row that asked, for the book of asks and the company (its task, when it is a post's).
    pub(crate) asker: String,
}

#[derive(Default)]
pub(crate) struct Waves {
    /// The work queue: the `sessao` class served here, the job classes in `jobs`.
    pub(crate) queue: queue::Queue,
    /// What each waiting ticket starts, by its id.
    starts: HashMap<u64, Start>,
    /// Since when (Unix milliseconds) each session was spawned in this life: the clock of the
    /// waves is in milliseconds, and `Inner::born` in seconds.
    born_ms: HashMap<String, i64>,
    /// The compressor's size at each serve of the last `GROWTH_WINDOW_MS`.
    compressor: VecDeque<(i64, u64)>,
    /// The pages sent to the swap so far, at each serve of the last `GROWTH_WINDOW_MS`.
    swapouts: VecDeque<(i64, u64)>,
    /// One serve at a time, from its grant until the sessions it let through are born: two at
    /// once could each count the same few starting (review of #143), and one that gave the turn
    /// back before its births let the next count without them (review of #238).
    serving: bool,
    /// The waves so far in this life, for the log.
    wave: u32,
    /// The older rows the last plain Retomar todas left out and counted, until the next one: a
    /// second request brings them only by this offer (`waves::older_answers`). None in a new life.
    pub(crate) older_offer: Option<waves::OlderOffer>,
    /// The offers so far in this life, for their ids.
    pub(crate) offers: u64,
    /// Chiefs wait while empresa.json does not read: said once, until it reads again.
    power_unread: bool,
    /// What each granted `Start::Born` ticket became, by ticket id, the last `BIRTHS_KEPT`: the
    /// row it was born as, or why it was not. The asker hears that row, never one found by its
    /// name.
    births: VecDeque<(u64, Result<String, String>)>,
}

/// How many births `Waves::births` keeps for the askers to read.
const BIRTHS_KEPT: usize = 64;

impl Waves {
    /// Whether this serve runs: not when nothing waits, nor while another serve runs.
    fn begin(&mut self) -> bool {
        if self.queue.waiting(Class::Sessao) == 0 || self.serving {
            return false;
        }
        self.serving = true;
        true
    }

    /// The serve that `begin` let run is done, its sessions born; a wave when it started any.
    fn finish(&mut self, started: bool) {
        self.serving = false;
        if started {
            self.wave += 1;
        }
    }

    /// Whether the row `key` waits in the queue to be resumed.
    pub(crate) fn queued(&self, key: &str) -> bool {
        self.queue.waiting_key(Class::Sessao, key).is_some()
    }

    /// Takes `key` out of the queue (his click opens it now); false when it was not waiting.
    pub(crate) fn take(&mut self, key: &str) -> bool {
        let Some(id) = self.queue.waiting_key(Class::Sessao, key) else {
            return false;
        };
        self.queue.cancel(id);
        self.starts.remove(&id);
        true
    }

    /// A session spawned now, by any path (a wave, his click, the start's centrals and chiefs).
    pub(crate) fn born(&mut self, key: &str) {
        self.born_ms.insert(key.to_string(), now_ms());
    }

    /// A row that left the rail: out of the queue, and its birth forgotten.
    pub(crate) fn forget(&mut self, key: &str) {
        self.take(key);
        self.born_ms.remove(key);
    }

    /// What memory says at `now`, the growths over the last `GROWTH_WINDOW_MS` from `read`.
    pub(crate) fn memory(&mut self, now: i64, read: Read) -> Memory {
        Memory {
            level: read.level,
            compressor_growth: growth(&mut self.compressor, now, read.compressor),
            swapouts: read
                .swapouts
                .map(|pages| growth(&mut self.swapouts, now, pages)),
        }
    }

    /// A row already waiting that a message, a due reminder or a talk calls: its ticket goes
    /// past the 20 awake (`Ask::called`). False when it does not wait: a call starts nothing here.
    pub(crate) fn call(&mut self, key: &str) -> bool {
        if !self.queued(key) {
            return false;
        }
        let mut ask = Ask::job(Class::Sessao, Some(key), Urgency::His);
        ask.called = true;
        self.queue.ask(ask, now_ms());
        true
    }

    /// What the ticket `id` became: its row, or why it was not born.
    fn was_born(&mut self, id: u64, born: Result<String, String>) {
        self.births.push_back((id, born));
        while self.births.len() > BIRTHS_KEPT {
            self.births.pop_front();
        }
    }

    /// What the ticket `id` became, once its birth is done.
    fn born_as(&self, id: u64) -> Option<&Result<String, String>> {
        self.births.iter().find(|(i, _)| *i == id).map(|(_, b)| b)
    }

    /// Asks for a start; a repeat of one already waiting (the same key) adds nothing but a call
    /// (`Queue::ask`).
    fn push(&mut self, ask: Ask, start: Start, now: i64) {
        if let Asked::Waiting(id) = self.queue.ask(ask, now) {
            self.starts.insert(id, start);
        }
    }
}

/// How much a reading grew over the last `GROWTH_WINDOW_MS`, with `value` read at `now`.
fn growth(window: &mut VecDeque<(i64, u64)>, now: i64, value: u64) -> u64 {
    window.push_back((now, value));
    while window
        .front()
        .is_some_and(|(at, _)| now - at > GROWTH_WINDOW_MS)
    {
        window.pop_front();
    }
    let oldest = window.front().map_or(value, |(_, v)| *v);
    value.saturating_sub(oldest)
}

/// The key a chief waits under: never a row's key, which is a uuid.
fn chief_key(profile: &str, sector: &str) -> String {
    format!("chefe:{profile}:{sector}")
}

impl Daemon {
    /// The rows of a "Retomar todas" (and of a pause he resumed), in the queue by their order,
    /// and what the gate lets through now. They wait for the 20 awake.
    pub(crate) fn queue_resumes(&self, keys: Vec<String>) {
        self.queue_rows(keys, false);
    }

    /// Single rows something called: `argos_wake`, a message, a due reminder or a talk for a row
    /// asleep. They go past the 20 awake, held only by the three starting and the memory (his
    /// decision of 03/12: the posts and centrals, which never sleep, held the 20 for good).
    pub(crate) fn queue_calls(&self, keys: Vec<String>) {
        self.queue_rows(keys, true);
    }

    /// Rows in the queue by their order, and what the gate lets through now. He asked: every
    /// row is his.
    fn queue_rows(&self, keys: Vec<String>, called: bool) {
        // Read before the lock: it takes it.
        let posts = self.posts_text();
        {
            let mut inner = lock(&self.inner);
            let t = now_ms();
            let asks: Vec<(Ask, String)> = keys
                .into_iter()
                .filter_map(|key| {
                    let (kind, last) = rank(&inner, posts.as_deref(), &key)?;
                    // A row the restart closed comes back past the 20 awake.
                    let back = inner.registry.get(&key).is_some_and(|r| r.back);
                    let ask = Ask {
                        class: Class::Sessao,
                        key: Some(key.clone()),
                        urgency: if kind == Kind::Central {
                            Urgency::Central
                        } else {
                            Urgency::His
                        },
                        kind,
                        last,
                        back,
                        called,
                    };
                    Some((ask, key))
                })
                .collect();
            for (ask, key) in asks {
                inner.waves.push(ask, Start::Resume(key), t);
            }
            self.changed(&mut inner);
        }
        self.serve_waves();
    }

    /// The chiefs of the sectors left on, in the queue after the central: the start opened them
    /// all at once on 29/11, while the last life's sessions were still dying.
    pub(crate) fn queue_chiefs(&self, chiefs: Vec<(String, String)>) {
        {
            let mut inner = lock(&self.inner);
            let t = now_ms();
            for (profile, sector) in chiefs {
                let ask = Ask {
                    class: Class::Sessao,
                    key: Some(chief_key(&profile, &sector)),
                    urgency: Urgency::His,
                    kind: Kind::Chief,
                    last: None,
                    back: false,
                    called: false,
                };
                inner.waves.push(ask, Start::Chief { profile, sector }, t);
            }
        }
        self.serve_waves();
    }

    /// A new session asked by `client`: when it asks from inside a session that is not a central
    /// (`queue::opens_in_queue`), it goes into the `sessao` class and the reply says its place
    /// (`queue::QUEUED`), or the key when the gate let it through at once. None when it opens
    /// now, as every other one: his window, his terminal, a program outside the Argos.
    pub(crate) fn open_queued(
        &self,
        client: &Client,
        name: &str,
        cwd: &str,
        folders: &[String],
        prompt: Option<&str>,
    ) -> Option<Result<Option<String>, String>> {
        let origin = client.origin.as_ref()?;
        let (sessions, centrals) = {
            let inner = lock(&self.inner);
            let mut sessions: Vec<(u32, String)> = Vec::new();
            let mut centrals = Vec::new();
            for r in inner
                .registry
                .records
                .iter()
                .filter(|r| r.closed_at.is_none())
            {
                if let Some(pid) = inner.sessions.get(&r.key).and_then(|s| s.pid()) {
                    sessions.push((pid, r.key.clone()));
                    if r.central {
                        centrals.push(pid);
                    }
                }
            }
            (sessions, centrals)
        };
        if sessions.is_empty() {
            return None;
        }
        let ancestors = crate::procs::ancestors_of(origin.pid());
        let pids: Vec<u32> = sessions.iter().map(|(p, _)| *p).collect();
        if !queue::opens_in_queue(&ancestors, &pids, &centrals) {
            return None;
        }
        let asker = sessions
            .iter()
            .find(|(p, _)| ancestors.contains(p))
            .map(|(_, k)| k.clone())?;
        // What would refuse it at its turn refuses it now: the name (on a copy of the rail, and
        // among the new sessions that wait), the prompt, the folder and the extra folders.
        if prompt.is_some_and(|p| p.chars().count() > PROMPT_MAX) {
            return Some(Err(PROMPT_TOO_LONG.into()));
        }
        let folder = Path::new(cwd);
        if !(folder.is_absolute() && folder.is_dir()) {
            return Some(Err(format!("A pasta não existe: {cwd}")));
        }
        if let Err(why) = self.checked_folders(cwd, folders) {
            return Some(Err(why));
        }
        let t = now_ms();
        let id = {
            let mut inner = lock(&self.inner);
            // The same name waiting for another asker is taken: joining its ticket would lose
            // this one's prompt, folders and asker. The same asker asking again joins its own.
            let theirs = inner
                .waves
                .starts
                .values()
                .any(|s| matches!(s, Start::Born(b) if b.name == name && b.asker != asker));
            if theirs {
                return Some(Err(RegistryError::Taken.message().to_string()));
            }
            let mut probe = inner.registry.clone();
            if let Err(e) = probe.add("probe".into(), name, cwd, t / 1000) {
                return Some(Err(e.message().to_string()));
            }
            // A single row one session calls, like a wake: past the 20 awake, never past the
            // three starting and the memory (`Ask::called`).
            let mut ask = Ask::job(Class::Sessao, Some(&queue::open_key(name)), Urgency::Normal);
            ask.called = true;
            match inner.waves.queue.ask(ask, t) {
                Asked::Joined(id) => id,
                Asked::Waiting(id) => {
                    let birth = Birth {
                        name: name.to_string(),
                        cwd: cwd.to_string(),
                        folders: folders.to_vec(),
                        prompt: prompt.map(str::to_string),
                        asker,
                    };
                    inner.waves.starts.insert(id, Start::Born(birth));
                    self.changed(&mut inner);
                    id
                }
            }
        };
        self.serve_waves();
        let inner = lock(&self.inner);
        if let Some(ahead) = inner.waves.queue.ahead(id) {
            return Some(Ok(Some(format!("{}{ahead}", queue::QUEUED))));
        }
        // The row this ticket became, never one found by its name: another may have taken the
        // name between the ask and the turn. Granted by another serve and still being born, it
        // is the next.
        Some(match inner.waves.born_as(id) {
            Some(Ok(key)) => Ok(Some(key.clone())),
            Some(Err(why)) => Err(why.clone()),
            None => Ok(Some(format!("{}0", queue::QUEUED))),
        })
    }

    /// A new session whose turn came: born as `create` makes one, then marked as asked by the row
    /// that asked, as `argos_open` does with one that opens at once.
    fn born_now(&self, birth: &Birth) -> Result<String, String> {
        let key = self
            .create(
                &birth.name,
                &birth.cwd,
                None,
                birth.prompt.as_deref(),
                &birth.folders,
                false,
            )
            .inspect_err(|e| {
                eprintln!("argosd: a sessão {} da fila não abriu ({e})", birth.name)
            })?;
        if let Some(prompt) = &birth.prompt {
            self.asks_opened(&key, prompt);
        }
        self.asks_opened_by(&key, &birth.asker);
        let _ = self.company_hang(&key, &birth.asker);
        Ok(key)
    }

    /// Starts the queued tickets the gate lets through.
    pub(crate) fn serve_waves(&self) {
        // With a pause on, the queue waits for his resume; with a drain, for the start after
        // the bootout.
        {
            let mut inner = lock(&self.inner);
            if inner.opens_wait() || !inner.waves.begin() {
                return;
            }
        }
        // Read outside the lock: a sector turned off while its chief waited does not open it. A
        // file that does not read keeps every chief waiting, and says so.
        let power = crate::chiefs::try_read_power(&self.paths.home);
        let memory = if self.paths.waves_memory {
            read_memory()
        } else {
            None
        };
        let (granted, level) = {
            let mut inner = lock(&self.inner);
            let t = now_ms();
            let starting = self.starting(&inner, t);
            let awake = inner.sessions.values().filter(|s| s.is_open()).count();
            let Inner {
                registry, waves, ..
            } = &mut *inner;
            // A row that left the rail, opened by another way, or now waits for one alive
            // outside argos, waits no more; nor a chief whose sector was turned off.
            let starts = &waves.starts;
            let gone = waves.queue.retain_waiting(Class::Sessao, |key| {
                let start = starts.values().find(|s| match s {
                    Start::Resume(k) => k == key,
                    Start::Chief { profile, sector } => chief_key(profile, sector) == key,
                    Start::Born(b) => queue::open_key(&b.name) == key,
                });
                match start {
                    Some(Start::Resume(k)) => registry
                        .get(k)
                        .is_some_and(|r| r.closed_at.is_some() && !r.arriving),
                    Some(Start::Chief { profile, sector }) => power
                        .as_ref()
                        .is_none_or(|p| p.get(profile).is_some_and(|on| on.contains(sector))),
                    // Its name taken in the meantime is refused at its turn, in the log.
                    Some(Start::Born(_)) => true,
                    None => false,
                }
            });
            for id in gone {
                waves.starts.remove(&id);
            }
            let chiefs_wait = waves
                .starts
                .values()
                .any(|s| matches!(s, Start::Chief { .. }));
            if power.is_none() && chiefs_wait && !waves.power_unread {
                eprintln!("argosd: o empresa.json não foi lido; os chefes seguem na fila");
            }
            waves.power_unread = power.is_none() && chiefs_wait;
            let memory = memory.map(|m| waves.memory(t, m));
            let ids =
                waves
                    .queue
                    .grant_starts(t, memory, starting, awake, self.paths.waves_awake_max);
            let granted: Vec<(u64, Start)> = ids
                .into_iter()
                .filter_map(|id| waves.starts.remove(&id).map(|s| (id, s)))
                .collect();
            (granted, memory)
        };
        let mut started = 0;
        for (id, start) in granted {
            let opened = match &start {
                Start::Resume(key) => self.resume(key).map_err(|_| key.clone()),
                Start::Chief { profile, sector } => self
                    .open_chief_of(profile, sector)
                    .map_err(|_| chief_key(profile, sector)),
                Start::Born(birth) => {
                    let born = self.born_now(birth);
                    let opened = born
                        .as_ref()
                        .map(|_| ())
                        .map_err(|_| queue::open_key(&birth.name));
                    lock(&self.inner).waves.was_born(id, born);
                    opened
                }
            };
            match opened {
                Ok(()) => started += 1,
                // Its own refusal is said where it is asked again; the log names the row.
                Err(key) => eprintln!("argosd: retomar {key} ficou fora da onda"),
            }
        }
        // The turn goes back only now: the sessions this serve let through count as starting.
        let wave = {
            let mut inner = lock(&self.inner);
            inner.waves.finish(started > 0);
            inner.waves.wave
        };
        if started > 0 {
            let free = level.map_or_else(|| "?".to_string(), |m| m.level.to_string());
            let swap = level
                .and_then(|m| m.swapouts)
                .map(|pages| format!(", {pages} páginas ao swap em 10 s"))
                .unwrap_or_default();
            eprintln!("argosd: onda {wave}, {started} sessões, {free}% livre{swap}");
        }
    }

    /// The open sessions still starting: spawned in this life and not settled, for at most
    /// `waves_settle_ms`. The centrals and chiefs the start opened count too, and his clicks.
    fn starting(&self, inner: &Inner, t: i64) -> usize {
        inner
            .registry
            .records
            .iter()
            .filter(|r| r.closed_at.is_none())
            .filter(|r| {
                inner.waves.born_ms.get(&r.key).is_some_and(|born| {
                    let record = match inner.opened.get(&r.key) {
                        None => Record::None,
                        Some(true) => Record::Start,
                        Some(false) => Record::Past,
                    };
                    !waves::settled_by(*born, t, record, self.paths.waves_settle_ms)
                })
            })
            .count()
    }
}

/// A row as the queue orders it: the central, a post (a chief or an occupant, by its name),
/// a row that holds a front, or the rest; and the last it was known to work, the front's time or
/// its last Janus state in this life.
pub(crate) fn rank(inner: &Inner, posts: Option<&str>, key: &str) -> Option<(Kind, Option<i64>)> {
    let r = inner.registry.get(key)?;
    let front = inner
        .fronts
        .owners
        .iter()
        .filter(|o| o.session == key)
        .map(|o| o.since)
        .max();
    let kind = if r.central {
        Kind::Central
    } else if posts.is_some_and(|text| company::is_post_anywhere(text, &r.name)) {
        Kind::Post
    } else if front.is_some() {
        Kind::Front
    } else {
        Kind::Rest
    };
    let last = inner.since.get(key).copied().max(front);
    Some((kind, last))
}

/// Now, in Unix milliseconds.
fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// What argosd reads of memory at a serve.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Read {
    level: u8,
    compressor: u64,
    swapouts: Option<u64>,
}

/// The share of memory available, the compressor's size and the pages sent to the swap so far;
/// none where they are not (Linux, in the node's tests). The swap alone may fail to read.
#[cfg(target_os = "macos")]
pub(crate) fn read_memory() -> Option<Read> {
    let level: u32 = sysctl("kern.memorystatus_level")?;
    let compressor: u64 = sysctl("vm.compressor_bytes_used")?;
    Some(Read {
        level: level.min(100) as u8,
        compressor,
        swapouts: read_swapouts(),
    })
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn read_memory() -> Option<Read> {
    None
}

/// `vm_statistics64.swapouts`, the pages sent to the swap since boot.
#[cfg(target_os = "macos")]
#[allow(deprecated)]
fn read_swapouts() -> Option<u64> {
    use std::sync::OnceLock;
    // One send right for the life of the process: each `mach_host_self` adds a reference.
    static HOST: OnceLock<libc::mach_port_t> = OnceLock::new();
    let host = *HOST.get_or_init(|| unsafe { libc::mach_host_self() });
    // SAFETY: a zeroed `vm_statistics64` is a valid value of plain integers, and `count` says
    // its size in `integer_t`s; the kernel writes at most that.
    let mut stats: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let mut count = libc::HOST_VM_INFO64_COUNT;
    let rc = unsafe {
        libc::host_statistics64(
            host,
            libc::HOST_VM_INFO64,
            (&mut stats as *mut libc::vm_statistics64).cast(),
            &mut count,
        )
    };
    (rc == 0).then_some(stats.swapouts)
}

#[cfg(target_os = "macos")]
fn sysctl<T: Copy + Default>(name: &str) -> Option<T> {
    let name = std::ffi::CString::new(name).ok()?;
    let mut value = T::default();
    let mut len = std::mem::size_of::<T>();
    // SAFETY: the buffer is a `T` and `len` says its size; the kernel writes at most `len`.
    let rc = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&mut value as *mut T).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    (rc == 0 && len == std::mem::size_of::<T>()).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_growth_is_over_the_last_ten_seconds() {
        let mut w = VecDeque::new();
        assert_eq!(growth(&mut w, 100_000, 5_000), 0);
        assert_eq!(growth(&mut w, 105_000, 6_000), 1_000);
        assert_eq!(growth(&mut w, 110_000, 9_000), 4_000);
        // 100 s is now more than ten seconds back: 105 s is the oldest
        assert_eq!(growth(&mut w, 111_000, 9_000), 3_000);
        // a reading that shrank grew by nothing
        assert_eq!(growth(&mut w, 112_000, 1_000), 0);
    }

    #[test]
    fn a_serve_runs_only_with_something_waiting_and_one_at_a_time() {
        let mut w = Waves::default();
        assert!(!w.begin(), "nothing waits");
        let ask = Ask {
            class: Class::Sessao,
            key: Some("a".into()),
            urgency: Urgency::His,
            kind: Kind::Rest,
            last: None,
            back: false,
            called: false,
        };
        w.push(ask.clone(), Start::Resume("a".into()), 0);
        w.push(ask, Start::Resume("a".into()), 1);
        assert_eq!(w.starts.len(), 1, "a repeat adds nothing");
        assert!(w.queued("a"));
        assert!(w.begin());
        assert!(!w.begin(), "one serve at a time");
        w.serving = false;
        assert!(w.take("a"));
        assert!(!w.queued("a"));
        assert!(w.starts.is_empty());
        assert!(!w.begin());
    }

    #[test]
    fn a_serve_holds_its_turn_until_the_sessions_it_let_through_are_born() {
        // Review of #238: the turn was given back right after the grant, before the sessions it
        // let through were born, and a second serve counted the starting without them.
        let mut w = Waves::default();
        let ask = |key: &str| Ask {
            class: Class::Sessao,
            key: Some(key.into()),
            urgency: Urgency::His,
            kind: Kind::Rest,
            last: None,
            back: false,
            called: false,
        };
        for key in ["a", "b", "c", "d"] {
            w.push(ask(key), Start::Resume(key.into()), 0);
        }
        assert!(w.begin());
        let granted = w.queue.grant_starts(0, None, 0, 0, queue::AWAKE_MAX);
        assert_eq!(granted.len(), 3);
        assert!(
            !w.begin(),
            "the births of this serve are still on their way"
        );
        w.finish(true);
        assert!(w.begin(), "born: the next serve counts them as starting");
        w.finish(false);
        assert_eq!(w.wave, 1, "a serve that started nothing is no wave");
    }

    #[test]
    fn a_call_marks_only_a_row_already_waiting() {
        // A message or a due reminder for a row a "Retomar todas" queued takes its ticket past
        // the 20 awake; a row not waiting gets no ticket from it, with nothing to start.
        let mut w = Waves::default();
        let plain = Ask {
            class: Class::Sessao,
            key: Some("a".into()),
            urgency: Urgency::His,
            kind: Kind::Rest,
            last: None,
            back: false,
            called: false,
        };
        w.push(plain, Start::Resume("a".into()), 0);
        let full = queue::AWAKE_MAX;
        assert!(w.queue.grant_starts(0, None, 0, full, full).is_empty());
        assert!(!w.call("b"));
        assert!(!w.queued("b"));
        assert!(w.call("a"));
        assert_eq!(w.queue.grant_starts(1, None, 0, full, full).len(), 1);
        assert!(!w.call("a"), "gone from the queue");
    }

    #[test]
    fn a_chief_waits_under_a_key_no_row_has() {
        assert_eq!(chief_key("perfil", "loja"), "chefe:perfil:loja");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_mac_says_the_three_numbers() {
        let read = read_memory().expect("the sysctls exist on macOS");
        assert!(read.level <= 100);
        assert!(read.swapouts.is_some());
    }
}
