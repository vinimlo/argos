//! Every `janus_poll_ms`: what each session is doing, from the state files the Janus emitter
//! writes (`~/.janus/sessions/claude-code-<session_id>.json`), and the name its title shows.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use argos_core::background::{Fork, ROSTER, claude_homes, followed, resumed_from};
use argos_core::company;
use argos_core::input_box;
#[cfg(unix)]
use argos_core::janus::parse_ps;
use argos_core::janus::{Activity, JanusRecord, Owner, activity_of, answered, owner, parse_janus};
use argos_core::pid::reused;
use argos_core::title::label_from_title;
#[cfg(unix)]
use argos_core::title::name_from_title;
#[cfg(windows)]
use argos_core::windows::name_from_title;
use tokio::time::MissedTickBehavior;

use crate::server::Daemon;
use crate::session::lock;

/// The shortest poll, whatever `ARGOS_JANUS_POLL_MS` says.
const MIN_POLL: Duration = Duration::from_millis(10);

/// Polls until the task is aborted, from what `watch` already learned. Each tick runs off the
/// async threads: it reads files and may run `ps`.
pub async fn run(daemon: Arc<Daemon>, mut watch: Watch) {
    let every = Duration::from_millis(daemon.paths.janus_poll_ms).max(MIN_POLL);
    let mut ticks = tokio::time::interval(every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        let d = Arc::clone(&daemon);
        watch = tokio::task::spawn_blocking(move || {
            watch.tick(&d);
            watch
        })
        .await
        .unwrap_or_default();
    }
}

/// A Janus record whose process lives, with when it was written.
struct Live {
    pid: u32,
    record: JanusRecord,
    written: (String, SystemTime),
}

/// Which session each Janus pid belongs to, learned once per pid.
#[derive(Default)]
pub struct Watch {
    /// Pids traced to a session, and to which.
    linked: HashMap<u32, String>,
    /// Pids traced to no session (sessions in iTerm, say): never traced again while they live.
    strangers: HashSet<u32>,
    /// Pids of a Claude Code started inside a session, not its own: neither linked nor outside.
    insiders: HashSet<u32>,
    /// Processes outside argos, by pid and the conversation their record says: the conversation
    /// Claude Code's background roster says that worker resumed, or none yet.
    resumed: HashMap<(u32, String), Option<String>>,
    /// Each roster and when it was last written, as last seen: a change asks every "none" again,
    /// since the roster may name a worker after its record is already on disk.
    rosters_seen: Vec<(PathBuf, Option<SystemTime>)>,
}

impl Watch {
    pub fn tick(&mut self, daemon: &Daemon) {
        // A profile added to the perfis table gets its central without a restart (spec perfis §11).
        daemon.open_missing_centrals();
        // A central born before this morning gives way to a new one once it rests.
        daemon.renew_centrals();
        // A chief told to close gets `/exit` once it rests after writing the desk.
        daemon.close_chiefs();
        self.look(daemon);
        // Every sleeping row with a message on its way to the waves, before they are served.
        daemon.wake_for_mail();
        // A reminder due for a row closed or gone opens a new session in its folder.
        daemon.open_for_reminders();
        // The next wave of a "Retomar todas", once the last one has its records.
        daemon.serve_waves();
        // Which closed rows have no conversation to resume, for the count of "Retomar todas".
        daemon.look_up_conversations();
        // Where each account takes his Pendências from, when its settings changed.
        daemon.read_pending_sources();
        // Once a local day, the book of his asks leaves its old files (livro).
        daemon.asks_prune();
        // Once a local day, what sat in the fold "Saiu porque foi feito" 14 days is taken off.
        daemon.pending_prune();
        // A row at rest for three hours, with nothing that keeps it awake, sleeps.
        daemon.sleep_idle();
        // A row the pause told `/exit` that did not close is hung up, or freezes if he is back.
        daemon.pause_tick();
        // The Argos's watcher: each profile's rules, and its notice kept for the central.
        daemon.watch_round();
        // A woken row that rests gets the oldest message kept for it.
        daemon.deliver_mail();
        daemon.deliver_talks();
        daemon.arrivals();
        // A central that waited for one of argos alive outside it opens once that one is gone.
        daemon.open_waiting_centrals();
    }

    /// What the Janus files say now: each session's state and conversation, and the
    /// conversations alive outside argos. At start it runs once before any central opens, so a
    /// central argos started in an earlier life and still alive is seen first.
    pub fn look(&mut self, daemon: &Daemon) {
        // The session's own record (`argosd state`, the `argos-claude` plugin's hooks) first; a
        // Janus record of the same session is not read.
        let mut live = live_records(&daemon.paths.state_dir);
        let own: HashSet<String> = live.iter().map(|l| l.record.session_id.clone()).collect();
        live.extend(
            live_records(&daemon.paths.janus_dir)
                .into_iter()
                .filter(|l| !own.contains(&l.record.session_id)),
        );
        let pids: HashSet<u32> = live.iter().map(|l| l.pid).collect();
        self.linked.retain(|pid, _| pids.contains(pid));
        self.strangers.retain(|pid| pids.contains(pid));
        self.insiders.retain(|pid| pids.contains(pid));
        self.resumed.retain(|(pid, _), _| pids.contains(pid));
        let unknown: Vec<u32> = pids
            .iter()
            .copied()
            .filter(|pid| {
                !self.linked.contains_key(pid)
                    && !self.strangers.contains(pid)
                    && !self.insiders.contains(pid)
            })
            .collect();
        // `ps` only when a pid is new, and before the children are read: a session whose process
        // `ps` saw is already among them.
        if !unknown.is_empty()
            && let Some(parents) = parents()
        {
            let children = daemon.children();
            for pid in unknown {
                match owner(pid, &parents, &children, &pids) {
                    Owner::Own(key) => {
                        self.linked.insert(pid, key);
                    }
                    Owner::Inside(_) => {
                        self.insiders.insert(pid);
                    }
                    Owner::Outside => {
                        self.strangers.insert(pid);
                    }
                }
            }
        }
        let mut newest: HashMap<String, Live> = HashMap::new();
        let mut elsewhere: HashMap<String, Live> = HashMap::new();
        let mut inside: Vec<Live> = Vec::new();
        for l in live {
            let (map, id) = if let Some(key) = self.linked.get(&l.pid) {
                (&mut newest, key.clone())
            } else if self.strangers.contains(&l.pid) {
                (&mut elsewhere, l.record.session_id.clone())
            } else {
                if self.insiders.contains(&l.pid) {
                    inside.push(l);
                }
                continue;
            };
            if map.get(&id).is_none_or(|n| l.written > n.written) {
                map.insert(id, l);
            }
        }
        let forks = self.forks(daemon, elsewhere.values().chain(&inside));
        // Claude Code 2.1.327 starts its background daemon as a child of the session that sent a
        // conversation there (defect of 18/11), so the worker runs inside that session's tree. A
        // Claude Code inside a session is no line's, unless the roster ties it as a fork: then it
        // is a worker like one the daemon runs outside argos, and its record says what the line
        // that followed it is doing.
        for l in inside {
            let id = l.record.session_id.clone();
            if forks.iter().any(|f| f.to == id)
                && elsewhere.get(&id).is_none_or(|n| l.written > n.written)
            {
                elsewhere.insert(id, l);
            }
        }
        let records = newest.into_iter().map(|(k, l)| (k, l.record)).collect();
        let outside = elsewhere.into_iter().map(|(k, l)| (k, l.record)).collect();
        let open = daemon.open_sessions();
        let titles = open
            .iter()
            .filter_map(|(key, s)| Some((key.clone(), name_from_title(&s.title()?)?)))
            .collect();
        // The rows born with no name that still wait for theirs, and the title Claude Code wrote.
        let waiting: HashSet<String> = lock(&daemon.inner)
            .registry
            .records
            .iter()
            .filter(|r| r.auto_title)
            .map(|r| r.key.clone())
            .collect();
        let labels: Vec<(String, String)> = open
            .iter()
            .filter(|(key, _)| waiting.contains(key))
            .filter_map(|(key, s)| Some((key.clone(), label_from_title(&s.title()?)?)))
            .collect();
        // Read before the rail's lock, and only when a title came: a post's name is never taken.
        let posts = if labels.is_empty() {
            None
        } else {
            daemon.posts_text()
        };
        daemon.observe(
            records,
            titles,
            outside,
            &forks,
            daemon.paths.janus_dir.is_dir() || daemon.paths.state_dir.is_dir(),
        );
        daemon.adopt_titles(labels, posts.as_deref());
    }

    /// The conversations sent into Claude Code's own background process, among the records of
    /// `live`: only the roster ties a worker to the conversation it resumed. The rosters are read
    /// for a process not asked about before, and again for a "none" once a roster changed.
    fn forks<'a>(&mut self, daemon: &Daemon, live: impl Iterator<Item = &'a Live>) -> Vec<Fork> {
        let paths = daemon.roster_paths();
        let seen: Vec<(PathBuf, Option<SystemTime>)> = paths
            .iter()
            .map(|p| (p.clone(), fs::metadata(p).and_then(|m| m.modified()).ok()))
            .collect();
        if seen != self.rosters_seen {
            self.resumed.retain(|_, from| from.is_some());
            self.rosters_seen = seen;
        }
        let mut rosters: Option<Vec<String>> = None;
        let mut found = Vec::new();
        for l in live {
            let Some(cwd) = l.record.cwd.as_deref() else {
                continue;
            };
            let id = &l.record.session_id;
            let from = self.resumed.entry((l.pid, id.clone())).or_insert_with(|| {
                rosters
                    .get_or_insert_with(|| {
                        paths
                            .iter()
                            .filter_map(|p| fs::read_to_string(p).ok())
                            .collect()
                    })
                    .iter()
                    .find_map(|text| resumed_from(text, l.pid, id))
            });
            if let Some(from) = from {
                found.push(Fork {
                    from: from.clone(),
                    to: id.clone(),
                    cwd: cwd.to_string(),
                });
            }
        }
        found
    }
}

/// The Claude Code records in `dir` whose process is alive.
fn live_records(dir: &Path) -> Vec<Live> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(|e| e.ok())
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with("claude-code-") && name.ends_with(".json")
        })
        .filter_map(|e| {
            let text = fs::read_to_string(e.path()).ok()?;
            let record = parse_janus(&text)?;
            let modified = e.metadata().and_then(|m| m.modified()).ok();
            let pid = record.pid.filter(|pid| alive(*pid))?;
            // A pid macOS gave to a process that started after the record's last write is not
            // the one that wrote it (26/11: a system service "brought back" a dead session).
            let [updated, since] = record.written_secs();
            if reused(
                crate::procs::started(pid),
                &[updated, since, modified.and_then(unix)],
            ) {
                return None;
            }
            let mtime = modified.unwrap_or(SystemTime::UNIX_EPOCH);
            let written = (record.updated_at.clone().unwrap_or_default(), mtime);
            Some(Live {
                pid,
                record,
                written,
            })
        })
        .collect()
}

/// A file time in Unix seconds.
pub(crate) fn unix(at: SystemTime) -> Option<i64> {
    i64::try_from(at.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs()).ok()
}

/// `kill(pid, 0)`: the process exists (ours or not).
fn alive(pid: u32) -> bool {
    crate::platform::alive(pid)
}

/// pid → parent of every process, from `ps -axo pid=,ppid=`.
#[cfg(windows)]
fn parents() -> Option<HashMap<u32, u32>> {
    Some(
        crate::platform::win::processes()?
            .into_iter()
            .map(|(pid, (ppid, _))| (pid, ppid))
            .collect(),
    )
}

/// pid → parent of every process, from `ps -axo pid=,ppid=`.
#[cfg(unix)]
fn parents() -> Option<HashMap<u32, u32>> {
    let out = Command::new("/bin/ps")
        .args(["-axo", "pid=,ppid="])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| parse_ps(&String::from_utf8_lossy(&out.stdout)))
}

impl Daemon {
    /// Where each Claude Code config folder of the profile table keeps its background roster;
    /// none without the table.
    pub(crate) fn roster_paths(&self) -> Vec<PathBuf> {
        let read = crate::profiles::read(
            &self.paths.home,
            &self.paths.user_home,
            crate::server::now(),
        );
        let Some(table) = read.table else {
            return Vec::new();
        };
        claude_homes(&table)
            .into_iter()
            .map(|home| Path::new(&home).join(ROSTER))
            .collect()
    }

    /// The newest live record of each session, and the name each open session's title shows:
    /// links, activities and renames made inside a session, then the rail.
    pub(crate) fn observe(
        &self,
        records: HashMap<String, JanusRecord>,
        titles: Vec<(String, String)>,
        outside: HashMap<String, JanusRecord>,
        forks: &[Fork],
        janus: bool,
    ) {
        let mut inner = lock(&self.inner);
        let before = self.outside_views(&inner);
        inner.outside = outside;
        inner.forks = forks.to_vec();
        let (mut saved, mut shown) = (false, self.outside_views(&inner) != before);
        if inner.janus != janus {
            inner.janus = janus;
            shown = true;
        }
        for (key, record) in records {
            let Some(r) = inner.registry.get(&key) else {
                continue;
            };
            if r.closed_at.is_some() {
                continue;
            }
            // The window may be on a conversation its process sent into the background (defect of
            // 13/11): the line runs that one, not the one its own process last said.
            let id = followed(forks, &r.cwd, &record.session_id).to_string();
            if r.claude_session_id.as_deref() != Some(id.as_str()) {
                inner.registry.link(&key, &id);
                saved |= inner
                    .registry
                    .get(&key)
                    .is_some_and(|r| r.claude_session_id.as_deref() == Some(id.as_str()));
            }
            // On a fork, the window only attaches to the worker: an `/exit` there detaches it, and
            // the conversation keeps running (`end` says so before).
            shown |= if id == record.session_id {
                inner.forked.remove(&key)
            } else {
                inner.forked.insert(key.clone())
            };
            let background = (id != record.session_id)
                .then(|| inner.registry.get(&key).map(|r| r.name.clone()))
                .flatten();
            if let Some(s) = inner.sessions.get(&key) {
                s.set_background(background);
            }
            // Its own record stops where the fork left it ("working", for as long as the window
            // lives): the worker's, newer, says what the line is doing.
            let worker = (id != record.session_id)
                .then(|| inner.outside.get(&id))
                .flatten()
                .filter(|w| w.updated_at > record.updated_at)
                .cloned();
            let record = worker.unwrap_or(record);
            // Read on every look, not only when the activity changes: a whole turn between two
            // looks leaves the same activity and a later time.
            match record.since_secs() {
                Some(at) => inner.since.insert(key.clone(), at),
                None => inner.since.remove(&key),
            };
            inner.opened.insert(key.clone(), record.opened.is_some());
            let session = inner.sessions.get(&key);
            let activity = answered(activity_of(Some(&record)), || {
                session.is_some_and(|s| input_box::working(&s.rows()))
            });
            if inner.activity.get(&key) != Some(&activity) {
                inner.activity.insert(key, activity);
                shown = true;
            }
        }
        // A session with no record of its own stops opening once its first `janus_opening_secs`
        // pass, with no event to say so: it is said here, once, as of unknown state, until a
        // record of its own comes or it starts again (`launch` forgets it). With no Janus folder
        // it was never opening.
        if inner.janus {
            let over: Vec<String> = inner
                .sessions
                .keys()
                .filter(|key| !inner.activity.contains_key(*key))
                .filter(|key| {
                    inner
                        .registry
                        .get(key)
                        .is_some_and(|r| r.closed_at.is_none())
                })
                .filter(|key| self.no_record(&inner, key) == Activity::Unknown)
                .cloned()
                .collect();
            for key in over {
                inner.activity.insert(key, (Activity::Unknown, None));
                shown = true;
            }
        }
        for (key, name) in titles {
            if inner.title_seen.get(&key) == Some(&name) {
                continue;
            }
            inner.title_seen.insert(key.clone(), name.clone());
            let Some(r) = inner.registry.get(&key) else {
                continue;
            };
            if r.closed_at.is_some() || r.name == name {
                continue;
            }
            let (number, old) = (r.number, r.name.clone());
            // A name another session has (or `central`) is refused: the registry's stays.
            if inner.registry.rename(&key, &name).is_ok() {
                eprintln!("argosd: sessão {number} renomeada ({old} → {name})");
                saved = true;
            }
        }
        if saved {
            self.changed(&mut inner);
        } else if shown {
            self.publish(&mut inner);
        }
    }

    /// The rows born with no name take the title Claude Code gave their conversation
    /// (`Registry::adopt_title`), and the name it gives, never a post's of `posts`. The log says
    /// only the row's number: the title and the name it gives come from his first prompt.
    pub(crate) fn adopt_titles(&self, labels: Vec<(String, String)>, posts: Option<&str>) {
        if labels.is_empty() {
            return;
        }
        let is_post = |n: &str| posts.is_some_and(|text| company::is_post_anywhere(text, n));
        let mut inner = lock(&self.inner);
        let mut saved = false;
        for (key, label) in labels {
            let Some(number) = inner.registry.get(&key).map(|r| r.number) else {
                continue;
            };
            if inner.registry.adopt_title(&key, &label, is_post).is_some() {
                eprintln!("argosd: sessão {number} ganhou título");
                saved = true;
            }
        }
        if saved {
            self.changed(&mut inner);
        }
    }
}

impl Daemon {
    /// Every conversation on its way whose outside session is gone (ended, or its process dead)
    /// opens here, as a resume does.
    pub(crate) fn arrivals(&self) {
        let keys: Vec<(String, u8, String)> = {
            let inner = lock(&self.inner);
            inner
                .registry
                .records
                .iter()
                .filter(|r| {
                    r.arriving
                        && r.closed_at.is_some()
                        && r.claude_session_id
                            .as_ref()
                            .is_some_and(|id| !inner.outside.contains_key(id))
                })
                .map(|r| (r.key.clone(), r.number, r.name.clone()))
                .collect()
        };
        for (key, number, name) in keys {
            // A central that waited for its own conversation to leave Claude Code's background:
            // the beats until now were that worker's, the line's own.
            {
                let mut inner = lock(&self.inner);
                if inner.registry.get(&key).is_some_and(|r| r.central) {
                    inner
                        .left_until
                        .insert(key.clone(), crate::central::now_ms());
                }
            }
            if self.resume(&key).is_ok() {
                eprintln!("argosd: sessão {number} chegou ({name})");
            }
        }
    }
}
