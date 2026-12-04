//! The work queue's job classes (`argos_core::queue`): `argosd vaga` asks a slot on the socket, and
//! the reply comes when the slot is granted. The tickets and the loans live in the same queue as
//! the `sessao` class (`waves`); this file holds who asked each one and serves the job classes
//! (`fundo`, `local`, `leve`). The queue is not on disk: an argosd that starts again starts with
//! no queue, and a `vaga` whose connection dropped while it waited asks again. Only the count of
//! the commands that ran with no argosd is (`cli::BARE_FILE`), as one time per line.

use std::collections::HashMap;
use std::sync::Arc;

use argos_core::proto::{self, Message};
use argos_core::queue::{self, Ask, Asked, Bare, Class, Tag};
use argos_core::waves::Memory;

use crate::server::{Client, Daemon, Inner, now};
use crate::session::lock;

/// The reply's key when the same class and key already wait.
pub const JOINED: &str = "junta";

/// Who waits on each ticket, and who holds each loan with no process yet.
#[derive(Default)]
pub(crate) struct Jobs {
    waiters: HashMap<u64, Waiter>,
    /// The client a granted slot belongs to, until it says its job's pid or leaves.
    owners: HashMap<u64, u64>,
    /// The commands that ran with no argosd before this one started, read and cleared at start.
    bare_before: Option<Bare>,
    /// What memory says, in this file's tests: the gate's reading without the Mac's sysctls.
    #[cfg(test)]
    memory: Option<Option<Memory>>,
}

struct Waiter {
    client: Arc<Client>,
    /// The id of the `vaga` request, which the grant answers.
    request: u64,
    /// The place last said to it.
    said: Option<usize>,
}

impl Daemon {
    /// `vaga`: a ticket for `client`, answered when granted (or at once, joined or refused).
    pub(crate) fn vaga(
        &self,
        client: &Arc<Client>,
        request: u64,
        class: &str,
        key: Option<String>,
        his: bool,
        label: Option<String>,
    ) {
        let class = match Class::for_vaga(class) {
            Ok(class) => class,
            Err(why) => return client.reply(request, Err(why)),
        };
        // The ancestors say the central and the session that asked: each step up is a read of
        // the kernel's record (`platform::parent_of`).
        let centrals = self.central_pids();
        let ancestors = match &client.origin {
            Some(o) => {
                let mut chain = vec![o.pid()];
                chain.extend(crate::procs::ancestors_of(o.pid()));
                chain
            }
            None => Vec::new(),
        };
        let urgency = queue::urgency(&ancestors, &centrals, his);
        let ask = Ask::job(class, key.as_deref(), urgency);
        let mut tag = self.asked_by(&ancestors);
        tag.label = label.as_deref().and_then(Tag::word);
        {
            let mut inner = lock(&self.inner);
            match inner.waves.queue.ask(ask, now_ms()) {
                Asked::Joined(_) => return client.reply(request, Ok(Some(JOINED.into()))),
                Asked::Waiting(id) => {
                    inner.waves.queue.tag(id, tag);
                    inner.jobs.waiters.insert(
                        id,
                        Waiter {
                            client: Arc::clone(client),
                            request,
                            said: None,
                        },
                    );
                }
            }
        }
        self.serve_jobs();
    }

    /// `vaga_started`: the granted slot's job runs under `pid`. Only its owner says so.
    pub(crate) fn vaga_started(
        &self,
        client: &Client,
        ticket: u64,
        pid: u32,
    ) -> Result<(), String> {
        // The pid must be the asker's (`queue::pid_is_theirs`); the processes are read outside
        // the lock.
        if let Some(o) = &client.origin {
            let granted = lock(&self.inner).waves.queue.granted_at(ticket);
            if let Some(granted_ms) = granted {
                let me = o.pid();
                let ancestors = crate::procs::ancestors_of(me);
                let started = crate::procs::started(pid);
                if !queue::pid_is_theirs(pid, me, &ancestors, started, granted_ms) {
                    return Err(NOT_THEIRS.into());
                }
            }
        }
        let mut inner = lock(&self.inner);
        if inner.jobs.owners.get(&ticket) != Some(&client.id) {
            return Err(NOT_YOURS.into());
        }
        inner.waves.queue.started(ticket, pid, now());
        Ok(())
    }

    /// `vaga_done`: the slot is back. Only its owner gives it back; a slot whose owner left with
    /// its job running comes back by the reap, once the job's pid is gone.
    pub(crate) fn vaga_done(&self, client: &Client, ticket: u64) -> Result<(), String> {
        {
            let mut inner = lock(&self.inner);
            if inner.jobs.owners.get(&ticket) != Some(&client.id) {
                return Err(NOT_YOURS.into());
            }
            inner.jobs.owners.remove(&ticket);
            inner.waves.queue.release(ticket);
        }
        self.serve_jobs();
        Ok(())
    }

    /// The session of the first of `ancestors` that is an open session's process, with its
    /// profile: whose job it is, on the list.
    fn asked_by(&self, ancestors: &[u32]) -> Tag {
        let found = {
            let inner = lock(&self.inner);
            inner
                .registry
                .records
                .iter()
                .filter(|r| r.closed_at.is_none())
                .filter_map(|r| {
                    let pid = inner.sessions.get(&r.key)?.pid()?;
                    let at = ancestors.iter().position(|p| *p == pid)?;
                    Some((at, r.name.clone(), r.cwd.clone()))
                })
                .min_by_key(|(at, _, _)| *at)
        };
        let Some((_, name, cwd)) = found else {
            return Tag::default();
        };
        let profile = self.profile_table().map(|t| t.of(&cwd).to_string());
        Tag {
            label: None,
            who: Tag::word(&name),
            profile: profile.as_deref().and_then(Tag::word),
        }
    }

    /// `queue`: the list, to `client`, with the commands that ran with no argosd: the ones before
    /// this argosd started and the ones since, read now.
    pub(crate) fn queue_list(&self, client: &Client) {
        let live = std::fs::read_to_string(self.paths.home.join(crate::cli::BARE_FILE))
            .ok()
            .and_then(|text| Bare::from_lines(&text));
        let (classes, before) = {
            let inner = lock(&self.inner);
            (inner.waves.queue.view(now_ms()), inner.jobs.bare_before)
        };
        let bare = Bare::add(before, live);
        client.push(proto::encode(&Message::Queue { classes, bare }).into());
    }

    /// At start: the commands that ran with no argosd until now are read, kept for the list, and
    /// their file cleared, so the next count starts with this argosd.
    pub(crate) fn take_bare(&self) {
        let file = self.paths.home.join(crate::cli::BARE_FILE);
        let Ok(text) = std::fs::read_to_string(&file) else {
            return;
        };
        let _ = std::fs::remove_file(&file);
        lock(&self.inner).jobs.bare_before = Bare::from_lines(&text);
    }

    /// A client left: its tickets leave the queue, and a slot it got with no job yet comes back. A
    /// slot whose job runs stays the job's, until its pid is gone (the reap).
    pub(crate) fn jobs_forget(&self, client: &Client) {
        let changed = {
            let mut inner = lock(&self.inner);
            let Inner { jobs, waves, .. } = &mut *inner;
            let waiting: Vec<u64> = jobs
                .waiters
                .iter()
                .filter(|(_, w)| w.client.id == client.id)
                .map(|(id, _)| *id)
                .collect();
            let held: Vec<u64> = jobs
                .owners
                .iter()
                .filter(|(_, c)| **c == client.id)
                .map(|(id, _)| *id)
                .collect();
            for id in &waiting {
                jobs.waiters.remove(id);
                waves.queue.cancel(*id);
            }
            for id in &held {
                jobs.owners.remove(id);
                if waves.queue.pid_of(*id).is_none() {
                    waves.queue.release(*id);
                }
            }
            !waiting.is_empty() || !held.is_empty()
        };
        if changed {
            self.serve_jobs();
        }
    }

    /// Each tick (`REAP_EVERY_MS`): the slots whose job is gone come back, and the queue is served
    /// whenever someone waits, also with no slot back. A ticket the memory gate held, with its
    /// slot empty, has nothing else to move it: it passes once memory recovers, or once the gate
    /// has been shut `SHUT_MAX_MS` with nothing running.
    pub(crate) fn reap_jobs(&self) {
        self.reap_gone();
        self.serve_jobs();
    }

    /// The slots whose job's pid is gone or was reused come back.
    fn reap_gone(&self) {
        let loans = lock(&self.inner).waves.queue.loan_pids();
        if loans.is_empty() {
            return;
        }
        // The processes are looked at outside the lock, since a start may come from `ps`, and the
        // start is read only of a live pid.
        let gone: Vec<u32> = loans
            .iter()
            .filter(|(_, pid, told)| {
                let alive = alive(*pid);
                let started = if alive {
                    crate::procs::started(*pid)
                } else {
                    None
                };
                queue::loan_gone(alive, started, *told)
            })
            .map(|(_, pid, _)| *pid)
            .collect();
        if gone.is_empty() {
            return;
        }
        let (reaped, light) = {
            let mut inner = lock(&self.inner);
            let light = inner.waves.queue.held_ids(Class::Leve);
            (inner.waves.queue.reap(|pid, _| gone.contains(&pid)), light)
        };
        // A light command is not a log line: thousands of them a day.
        for id in reaped.iter().filter(|id| !light.contains(id)) {
            eprintln!("argosd: vaga {id} devolvida (o processo saiu)");
        }
    }

    /// Grants the job tickets the gate lets through, class by class, and says each new place to
    /// who waits.
    pub(crate) fn serve_jobs(&self) {
        // Memory is read only with something waiting in a class with a gate: the reading feeds
        // the same 10 s windows the waves' gate reads (`waves::Waves::memory`). A light command
        // has no gate.
        let gated = {
            let inner = lock(&self.inner);
            if inner.jobs.waiters.is_empty() {
                return;
            }
            [Class::Fundo, Class::Local]
                .iter()
                .any(|c| inner.waves.queue.waiting(*c) > 0)
        };
        let memory = if gated { self.memory_now() } else { None };
        let mut inner = lock(&self.inner);
        let Inner { jobs, waves, .. } = &mut *inner;
        if jobs.waiters.is_empty() {
            return;
        }
        for class in [Class::Fundo, Class::Local, Class::Leve] {
            for id in waves.queue.grant(class, now_ms(), memory) {
                let Some(w) = jobs.waiters.remove(&id) else {
                    // Nobody waits on it any more: the slot comes back at once.
                    waves.queue.release(id);
                    continue;
                };
                jobs.owners.insert(id, w.client.id);
                if class != Class::Leve {
                    eprintln!("argosd: vaga {id} concedida");
                }
                w.client.reply(w.request, Ok(Some(id.to_string())));
            }
        }
        for (id, w) in jobs.waiters.iter_mut() {
            let ahead = waves.queue.ahead(*id);
            if ahead.is_some() && ahead != w.said {
                w.said = ahead;
                let line = Message::VagaAhead {
                    ticket: *id,
                    ahead: ahead.unwrap_or(0),
                };
                w.client.push(proto::encode(&line).into());
            }
        }
    }

    /// The processes of the open central sessions, of every profile.
    fn central_pids(&self) -> Vec<u32> {
        let inner = lock(&self.inner);
        inner
            .registry
            .records
            .iter()
            .filter(|r| r.central && r.closed_at.is_none())
            .filter_map(|r| inner.sessions.get(&r.key).and_then(|s| s.pid()))
            .collect()
    }

    /// What memory says now, for the gate of the job classes.
    fn memory_now(&self) -> Option<Memory> {
        #[cfg(test)]
        if let Some(memory) = lock(&self.inner).jobs.memory {
            return memory;
        }
        if !self.paths.waves_memory {
            return None;
        }
        let read = crate::waves::read_memory()?;
        let mut inner = lock(&self.inner);
        Some(inner.waves.memory(now_ms(), read))
    }
}

/// The refusal when a client speaks of a slot that was granted to another.
pub const NOT_YOURS: &str = "Essa vaga não é sua.";
/// The refusal when a slot's pid is not the asker's, nor above or below it.
pub const NOT_THEIRS: &str =
    "O pid não é de quem pediu, nem de um processo acima dele ou nascido depois da vaga.";

/// Whether a process is alive: `kill(pid, 0)` answers, or says it is someone else's.
fn alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        let Ok(pid) = libc::pid_t::try_from(pid) else {
            return false;
        };
        // SAFETY: signal 0 only checks the pid.
        let rc = unsafe { libc::kill(pid, 0) };
        rc == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(windows)]
    {
        crate::platform::started(pid).is_some()
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use argos_core::registry::Registry;
    use argos_core::waves::{MIN_LEVEL, Memory};
    use tokio::sync::mpsc;

    use crate::server::{CLIENT_QUEUE, Client};
    use crate::session::lock;

    fn memory(level: u8) -> Option<Option<Memory>> {
        Some(Some(Memory {
            level,
            compressor_growth: 0,
            swapouts: None,
        }))
    }

    /// Whether `rx` holds the reply to the request `id`, the grant of a slot.
    fn granted(rx: &mut mpsc::Receiver<Arc<str>>, id: u64) -> bool {
        let reply = format!("\"id\":{id},");
        let mut seen = false;
        while let Ok(line) = rx.try_recv() {
            seen |= line.contains("\"reply\"") && line.contains(&reply);
        }
        seen
    }

    /// A lone `fundo` ticket the memory gate held, with its slot empty, is granted by a later
    /// tick once memory lets it through: no slot comes back to move the queue, so only the tick
    /// looks at it again. Without it, a `vaga` with no `--desiste` would wait forever.
    #[test]
    fn a_ticket_held_for_memory_with_the_slot_empty_is_served_by_the_tick() {
        let root = tempfile::tempdir().unwrap();
        let d = crate::server::tests::daemon(root.path(), Registry::default());
        lock(&d.inner).jobs.memory = memory(MIN_LEVEL - 1);
        let (tx, mut rx) = mpsc::channel(CLIENT_QUEUE);
        let client = Arc::new(Client::new(tx));
        d.vaga(&client, 7, "fundo", None, false, None);
        assert!(!granted(&mut rx, 7), "memory is short: the ticket waits");
        d.reap_jobs();
        assert!(!granted(&mut rx, 7), "memory is still short");

        lock(&d.inner).jobs.memory = memory(MIN_LEVEL + 50);
        d.reap_jobs();
        assert!(
            granted(&mut rx, 7),
            "the tick grants it once memory is back"
        );
    }
}
