//! "Retomar todas" in waves. On 25/11 it spawned every closed row at once, 14 Claude Codes in one
//! second, and his Mac paged for 26 minutes. The rows now wait in a queue, and the next one starts
//! only when few are starting and memory has room. The rule lives here, with no IO: argosd reads
//! two sysctls and the clock.
//! Every time here is in milliseconds: in whole seconds a session born at X.99 s counted as
//! settled 10 ms later (review of #143).

/// At most this many sessions start at once.
pub const MAX_STARTING: usize = 3;
/// The next one waits while less than this share of memory is available (`kern.memorystatus_level`).
/// The pressure level is no gate: with the swap nearly full it says "warn" all day, with room.
pub const MIN_LEVEL: u8 = 15;
/// The next one waits while the compressor grew this much or more in the last `GROWTH_WINDOW_MS`.
/// At 11:36 on 25/11 it took 3 GB in one minute.
pub const MAX_GROWTH: u64 = 1 << 30;
/// The window the compressor's growth is read over (10 s).
pub const GROWTH_WINDOW_MS: i64 = 10_000;
/// A gate shut this long (60 s) lets one through when nothing is starting: the queue drains.
pub const SHUT_MAX_MS: i64 = 60_000;
/// A session counts as starting until its first Janus record, or this long (30 s).
pub const SETTLE_MAX_MS: i64 = 30_000;
/// The next one waits while this many pages (512 MiB of 16 KiB pages) went to the swap in the
/// last `GROWTH_WINDOW_MS`. At 22:51:3x on 29/11 the compressor shrank while the swap took 105
/// thousand pages a second: the compressor alone opened the gate.
pub const MAX_SWAPOUT: u64 = 32_768;
/// A session whose only record is the one of its start counts as starting this long (15 s): the
/// mnemo opening runs in the start hook, up to its 15 s, and is what weighs (1 to 1.7 GB each).
pub const MIN_SETTLE_MS: i64 = 15_000;

/// What the Janus says of a session born in this life, for when it stops counting as starting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Record {
    /// No record of its own yet.
    None,
    /// Only the record its start wrote (`opened`): the start hooks may still run.
    Start,
    /// A record after its start: its start hooks are done.
    Past,
}

/// What argosd reads of memory. None of it is read when the sysctls are not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    /// The share of memory available, in percent (`kern.memorystatus_level`).
    pub level: u8,
    /// How much the compressor grew in the last `GROWTH_WINDOW_MS`, in bytes.
    pub compressor_growth: u64,
    /// The pages sent to the swap in the last `GROWTH_WINDOW_MS` (`vm_statistics64.swapouts`);
    /// none where it cannot be read (Linux, in the node's tests).
    pub swapouts: Option<u64>,
}

/// Whether the next queued row starts now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Open,
    /// `MAX_STARTING` are starting.
    Full,
    /// Memory is short.
    Short,
}

/// The gate, with `starting` sessions starting, what memory says, and how long (milliseconds)
/// the gate has been shut for memory. Memory that cannot be read leaves the count alone.
pub fn admit(starting: usize, memory: Option<Memory>, shut_for: i64) -> Gate {
    admit_in(starting, MAX_STARTING, memory, shut_for)
}

/// `admit` for a class of the work queue with `slots` slots (`queue`), `held` of them held.
pub fn admit_in(held: usize, slots: usize, memory: Option<Memory>, shut_for: i64) -> Gate {
    if held >= slots {
        return Gate::Full;
    }
    let short = memory.is_some_and(|m| {
        m.level < MIN_LEVEL
            || m.compressor_growth >= MAX_GROWTH
            || m.swapouts.is_some_and(|pages| pages >= MAX_SWAPOUT)
    });
    if !short || (held == 0 && shut_for >= SHUT_MAX_MS) {
        Gate::Open
    } else {
        Gate::Short
    }
}

/// Whether a session spawned at `spawned` no longer counts as starting at `now` (milliseconds):
/// a record past its start, or `MIN_SETTLE_MS` with the start's record alone, or `max` (the
/// daemon's `SETTLE_MAX_MS`) with nothing.
pub fn settled_by(spawned: i64, now: i64, record: Record, max: i64) -> bool {
    let age = now - spawned;
    match record {
        Record::Past => true,
        Record::Start => age >= MIN_SETTLE_MS.min(max),
        Record::None => age >= max,
    }
}

/// Whether a session spawned at `spawned` no longer counts as starting at `now` (milliseconds).
pub fn settled(spawned: i64, now: i64, has_record: bool) -> bool {
    settled_within(spawned, now, has_record, SETTLE_MAX_MS)
}

/// `settled`, with the wait for a session with no record of its own given.
pub fn settled_within(spawned: i64, now: i64, has_record: bool, max: i64) -> bool {
    has_record || now - spawned >= max
}

/// What a row is, for the order of the `sessao` class (`queue`): the central first, then a
/// sector's chief the start opens, then the posts (chiefs and occupants of the rail), then the
/// rows that hold a front, then the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Central,
    Chief,
    Post,
    Front,
    Rest,
}

/// Whether a closed row that may come back goes into a "Retomar todas": `back`, closed by the
/// restart this life began with (`Registry::after_restart`), and `older`, the request asking for
/// the rows closed before it too.
pub fn resume_all_takes(back: bool, older: bool) -> bool {
    back || older
}

/// What a refused answer to a Retomar todas's note hears: the note is of another life of argosd,
/// of another profile, or its rows changed since (one closed, one opened, one left the rail).
pub const OLDER_CHANGED: &str = "As sessões de fora mudaram desde a nota: nada entrou na fila. \
     Retomar todas de novo mostra a conta de agora.";

/// The closed rows a plain Retomar todas left out and counted, as argosd keeps them until the
/// next one: `id` goes in the reply (`older_offer`), and only a request that sends it back brings
/// them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OlderOffer {
    pub id: String,
    /// The profile of a `ResumeProfile`; none for a `ResumeAll`.
    pub profile: Option<String>,
    /// Their keys, sorted.
    pub keys: Vec<String>,
}

/// Whether a request sending `asked` for `profile` answers the offer argosd kept, with the rows a
/// Retomar todas would leave out `now` (their keys, sorted): the same offer, the same profile and
/// the same rows. On 01/12 the note of 23:04 outlived the 05:29 restart on the rail (review of
/// #282), and a count of 3 could bring 11.
pub fn older_answers(
    offer: Option<&OlderOffer>,
    asked: &str,
    profile: Option<&str>,
    now: &[String],
) -> bool {
    offer.is_some_and(|o| o.id == asked && o.profile.as_deref() == profile && o.keys == now)
}
