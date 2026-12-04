//! The Argos's watcher at the Janus round (`argos_core::watch`): for each profile whose `vigia` is
//! not `off` in `home/vigia.json` (`watch::watchers`), the facts of its rows and of his open requests go to the rules,
//! the book keeps what holds, and, with `vigia = argos`, the notice goes to the profile's central as
//! a message kept for her (`mail_store`), typed when she rests with an empty box. In the shadow
//! (`sombra`) the book is kept and nothing is told: `argosd watch report` counts by rule what would
//! have been, to set beside the duck-os's Mesa.
//!
//! On disk: `home/watch.json`, private, replaced whole when it changes; one that does not read is
//! set aside as `watch.json.bad-<unix>`. It keeps the books and what each row's last line waited
//! on, never a line's text. The log says the profile and how many, never the notice.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use argos_core::watch::{self, Memory as State, Watcher};

use crate::platform::PrivateMode;
use crate::server::{Daemon, now};
use crate::session::lock;

/// The sender the central reads on the watcher's notice.
pub(crate) const FROM: &str = "vigia do Argos";
/// The rules run at most once in this many seconds, whatever the Janus poll is, and at the next
/// tick after a turn (`soon`).
pub(crate) const ROUND_EVERY: i64 = 30;
/// A notice waiting for the central this long holds the round with a line in the log.
pub(crate) const HOLD_LOG: i64 = 30 * 60;

/// The watcher's own file: each profile's mode (`watch::watchers`). Only this argosd reads it, so
/// an older argosd or window never sees it; absent, every profile is off.
pub(crate) fn modes_path(home: &Path) -> PathBuf {
    home.join("vigia.json")
}

#[derive(Default)]
pub(crate) struct Watch {
    pub(crate) state: State,
    /// Whether `watch.json` may be written: not when it was there and could not be read.
    writable: bool,
    /// When the rules last ran.
    last_round: Option<i64>,
    /// The profiles whose long hold was said in the log, until it ends.
    held_said: BTreeSet<String>,
    /// What last kept `vigia.json` from reading, said once.
    bad_said: Option<String>,
}

pub(crate) fn path(home: &Path) -> PathBuf {
    home.join("watch.json")
}

impl Watch {
    /// A turn came: the rules run at the next Janus tick, not `ROUND_EVERY` later, so a new line
    /// is read at once.
    pub(crate) fn soon(&mut self) {
        self.last_round = None;
    }

    /// A notice of `profile` has waited `waited` seconds for the central: the log's line once it
    /// passes `HOLD_LOG`, and only once until she reads it (`released`).
    fn held(&mut self, profile: &str, waited: i64) -> Option<String> {
        (waited >= HOLD_LOG && self.held_said.insert(profile.to_string())).then(|| {
            format!(
                "argosd: vigia de {profile} espera a central ler o aviso há {} min",
                waited / 60
            )
        })
    }

    /// The central read the notice of `profile`: the next long hold is said again.
    fn released(&mut self, profile: &str) {
        self.held_said.remove(profile);
    }

    /// Whether the round of `profile` holds: it does while a notice of its waits for the central
    /// (`since`, when it was left), with the log's line of a long hold said once; with none
    /// waiting it goes on, and the next long hold is said again.
    fn holds(&mut self, profile: &str, since: Option<i64>, now: i64) -> bool {
        let Some(at) = since else {
            self.released(profile);
            return false;
        };
        if let Some(line) = self.held(profile, now - at) {
            eprintln!("{line}");
        }
        true
    }

    /// From `home`: empty and writable with no file; one that does not read is set aside as
    /// `watch.json.bad-<unix>`; one that cannot be read stays and is never written over.
    pub(crate) fn load(home: &Path, now: i64) -> Watch {
        let file = path(home);
        let text = match fs::read(&file) {
            Ok(bytes) => String::from_utf8(bytes).map_err(|e| e.to_string()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Watch {
                    writable: true,
                    ..Watch::default()
                };
            }
            Err(e) => {
                eprintln!("argosd: o vigia não abriu o seu arquivo ({e}); ele fica onde está");
                return Watch::default();
            }
        };
        match text.and_then(|t| serde_json::from_str::<State>(&t).map_err(|e| e.to_string())) {
            Ok(state) => Watch {
                state,
                writable: true,
                ..Watch::default()
            },
            Err(_) => {
                let aside = home.join(format!("watch.json.bad-{now}"));
                let writable = fs::rename(&file, &aside).is_ok();
                if writable {
                    eprintln!(
                        "argosd: o arquivo do vigia não leu; ficou em {}",
                        aside.display()
                    );
                } else {
                    eprintln!("argosd: o arquivo do vigia não leu e não saiu do lugar");
                }
                Watch {
                    writable,
                    ..Watch::default()
                }
            }
        }
    }

    pub(crate) fn save(&self, home: &Path) {
        if !self.writable {
            return;
        }
        let write = || -> io::Result<()> {
            let tmp = home.join(format!("watch.json.{}.tmp", std::process::id()));
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .private_mode(0o600)
                .open(&tmp)?;
            let text = serde_json::to_string(&self.state).map_err(io::Error::other)?;
            let written = file
                .write_all(text.as_bytes())
                .and_then(|()| file.sync_all());
            drop(file);
            if let Err(e) = written
                .and_then(|()| crate::platform::set_mode(&tmp, 0o600))
                .and_then(|()| fs::rename(&tmp, path(home)))
            {
                let _ = fs::remove_file(&tmp);
                return Err(e);
            }
            crate::platform::sync_dir(home)
        };
        if let Err(e) = write() {
            eprintln!("argosd: o arquivo do vigia não foi gravado ({e})");
        }
    }
}

impl Daemon {
    /// At a Janus tick, at most every `ROUND_EVERY` seconds: the rules of each profile whose
    /// watcher is on.
    pub(crate) fn watch_round(&self) {
        let t = now();
        {
            let mut inner = lock(&self.inner);
            if inner
                .watch
                .last_round
                .is_some_and(|last| t - last < ROUND_EVERY)
            {
                return;
            }
            inner.watch.last_round = Some(t);
        }
        // The watcher's own file, read before the rail is taken: absent (every profile off) or
        // unreadable, the round touches nothing, not even the lines.
        let Some(modes) = self.watch_modes() else {
            return;
        };
        let on: BTreeMap<String, Watcher> = modes
            .into_iter()
            .filter(|(_, mode)| *mode != Watcher::Off)
            .collect();
        if on.is_empty() {
            return;
        }
        let table = self.table();
        let offset = crate::platform::utc_offset(t);
        let mut inner = lock(&self.inner);
        let inner = &mut *inner;
        let before = inner.watch.state.clone();

        // What each row's last line waited on, by its class, kept round to round, only for the rows
        // of a profile whose watcher is on; a row gone takes its own.
        let watched: BTreeSet<String> = inner
            .registry
            .records
            .iter()
            .filter(|r| on.contains_key(table.of(&r.cwd)))
            .map(|r| r.key.clone())
            .collect();
        inner
            .watch
            .state
            .lines
            .retain(|key, _| watched.contains(key));
        for r in &inner.registry.records {
            if !watched.contains(&r.key) {
                continue;
            }
            if let Some(line) = inner.answers.get(&r.key).and_then(|a| a.state.as_ref()) {
                let next = watch::seen_next(inner.watch.state.lines.get(&r.key), line);
                inner.watch.state.lines.insert(r.key.clone(), next);
            }
        }

        for (profile, mode) in &on {
            let profile = profile.as_str();
            let mode = *mode;
            let rows: Vec<&argos_core::registry::Record> = inner
                .registry
                .records
                .iter()
                .filter(|r| table.of(&r.cwd) == profile)
                .collect();
            if rows.is_empty() {
                continue;
            }
            let central = rows
                .iter()
                .find(|r| r.central && r.closed_at.is_none())
                .map(|r| r.key.clone());
            if mode == Watcher::Argos {
                // With no central open, nothing is told: what holds waits for her.
                let Some(c) = central.as_deref() else {
                    continue;
                };
                // A notice still waiting for her holds the round, so a busy central gets one.
                let since = inner.mail.mailbox.waiting_since(c, FROM);
                if inner.watch.holds(profile, since, t) {
                    continue;
                }
            }
            let sessions: Vec<watch::Session> = rows
                .iter()
                .map(|r| {
                    let open = r.closed_at.is_none();
                    let turns = inner.answers.get(&r.key);
                    let seen = inner.watch.state.lines.get(&r.key);
                    let last_input = inner.sessions.get(&r.key).and_then(|s| s.last_input());
                    let line = turns.and_then(|a| a.state.clone());
                    watch::Session {
                        key: r.key.clone(),
                        name: r.name.clone(),
                        central: r.central,
                        alive: open || r.asleep,
                        activity: open.then(|| {
                            inner
                                .activity
                                .get(&r.key)
                                .map(|(a, _)| *a)
                                .unwrap_or_else(|| self.no_record(&*inner, &r.key))
                        }),
                        since: inner.since.get(&r.key).copied(),
                        last_turn_at: turns.and_then(|a| a.last_at),
                        // A process born in this life of the argosd, after a line of an earlier
                        // one: a resume, never a new session (which turns at once).
                        resumed_at: inner
                            .born
                            .get(&r.key)
                            .copied()
                            .filter(|b| line.as_ref().is_some_and(|l| l.at < *b)),
                        last_alive_at: if open { Some(t) } else { r.closed_at },
                        previous_wait: seen.and_then(|s| s.previous_wait.clone()),
                        typed_by_him: seen.is_some_and(|s| watch::typed_by_him(s, last_input)),
                        turns_without_line: turns.map_or(0, |a| a.without_line),
                        background: (open && inner.forked.contains(&r.key))
                            .then(|| r.claude_session_id.clone())
                            .flatten(),
                        line,
                    }
                })
                .collect();
            let asks = rows
                .iter()
                .find(|r| r.central)
                .or(rows.first())
                .map(|r| r.key.as_str())
                .map(|key| self.watch_asks(inner, &table, key))
                .unwrap_or_default();
            let facts = watch::Facts {
                sessions,
                asks,
                now: t,
                offset,
            };
            let book = inner
                .watch
                .state
                .books
                .get(profile)
                .cloned()
                .unwrap_or_default();
            let (book, told) = watch::step(&book, profile, watch::evaluate(&facts), t);
            inner.watch.state.books.insert(profile.to_string(), book);
            if told.is_empty() {
                continue;
            }
            match (mode, central.as_deref()) {
                (Watcher::Argos, Some(key)) => {
                    let notice = watch::notice_text(&told, t, offset);
                    if inner.mail.mailbox.push(key, FROM, &notice, t).is_ok() {
                        inner.mail.save(&self.paths.home);
                        eprintln!(
                            "argosd: vigia de {profile}: {} exceção(ões) para a central",
                            told.len()
                        );
                    }
                }
                (Watcher::Shadow, _) => eprintln!(
                    "argosd: vigia de {profile} (sombra): {} exceção(ões)",
                    told.len()
                ),
                _ => {}
            }
        }
        if inner.watch.state != before {
            inner.watch.save(&self.paths.home);
        }
    }

    /// Each profile's watcher from `home/vigia.json`; None when the file is absent (every profile
    /// off) or does not read, said once in the log for each text that does not read.
    fn watch_modes(&self) -> Option<BTreeMap<String, Watcher>> {
        let text = match fs::read_to_string(modes_path(&self.paths.home)) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
            Err(e) => {
                let said = format!("{e}");
                let mut inner = lock(&self.inner);
                if inner.watch.bad_said.as_deref() != Some(said.as_str()) {
                    eprintln!("argosd: o vigia.json não abriu ({said}); o vigia fica desligado");
                    inner.watch.bad_said = Some(said);
                }
                return None;
            }
        };
        match watch::watchers(&text) {
            Ok(modes) => {
                lock(&self.inner).watch.bad_said = None;
                Some(modes)
            }
            Err(why) => {
                let said = why.clone();
                let mut inner = lock(&self.inner);
                if inner.watch.bad_said.as_deref() != Some(said.as_str()) {
                    eprintln!("argosd: o vigia.json não leu ({why}); o vigia fica desligado");
                    inner.watch.bad_said = Some(said);
                }
                None
            }
        }
    }

    /// His open requests of the profile of `key`'s row: the row's own and the profile's others,
    /// as the Pendências list shows them, the rows that left the rail included.
    fn watch_asks(
        &self,
        inner: &crate::server::Inner,
        table: &argos_core::profile::ProfileTable,
        key: &str,
    ) -> Vec<watch::Ask> {
        let rail = crate::pending_store::rail(&inner.registry.records, table);
        let view = inner.pending.view_in(key, rail.rail());
        view.here
            .iter()
            .chain(view.elsewhere.iter())
            .filter(|i| i.state == argos_core::pending::State::Open)
            .map(|i| watch::Ask {
                id: i.id.clone(),
                key: i.key.clone(),
                asked_at: i.seen_at,
                noted: i.note.is_some(),
                repeats: i.repeats.len(),
            })
            .collect()
    }
}

/// `argosd watch report`: for each profile with a book, what was told (or, in the shadow, would
/// have been) by rule, today since midnight and in the last 24 hours. Read from the file, with no
/// socket: it works with the argosd down.
pub fn report(home: &Path, now: i64) -> String {
    let state: State = fs::read_to_string(path(home))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    if state.books.is_empty() {
        return "O vigia do Argos não tem livro: nenhum perfil com o vigia ligado ainda.".into();
    }
    let offset = crate::platform::utc_offset(now);
    let midnight = argos_core::morning::day_start(now, offset, 0);
    let modes = fs::read_to_string(modes_path(home))
        .ok()
        .and_then(|t| watch::watchers(&t).ok())
        .unwrap_or_default();
    let mut out = Vec::new();
    for (profile, book) in &state.books {
        let mode = match modes.get(profile).copied().unwrap_or_default() {
            Watcher::Off => "desligado",
            Watcher::Shadow => "sombra",
            Watcher::Argos => "argos",
        };
        out.push(format!("Vigia de {profile} ({mode})"));
        for (label, from) in [("hoje", midnight), ("24 h", now - 86_400)] {
            let count = watch::report(book, from);
            let words: Vec<String> = count.iter().map(|(r, n)| format!("{r} {n}")).collect();
            out.push(format!(
                "  {label}: {}",
                if words.is_empty() {
                    "nada".to_string()
                } else {
                    words.join(", ")
                }
            ));
        }
    }
    out.join("\n")
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use argos_core::watch::{Book, LineSeen};
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn the_file_is_private_replaced_whole_and_read_back() {
        let home = tempfile::tempdir().unwrap();
        let mut w = Watch::load(home.path(), 1);
        w.state.lines.insert(
            "k1".into(),
            LineSeen {
                at: 5,
                wait: Some("ele".into()),
                ..LineSeen::default()
            },
        );
        w.save(home.path());
        let file = path(home.path());
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(Watch::load(home.path(), 2).state, w.state);
        let left: Vec<String> = fs::read_dir(home.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn a_long_hold_is_said_once_until_the_central_reads_and_holds_again() {
        let mut w = Watch::default();
        assert_eq!(w.held("casa", HOLD_LOG - 1), None);
        let line = "argosd: vigia de casa espera a central ler o aviso há 30 min";
        assert_eq!(w.held("casa", HOLD_LOG).as_deref(), Some(line));
        // Said once, however long it goes on; another profile is its own.
        assert_eq!(w.held("casa", HOLD_LOG + 600), None);
        assert!(w.held("obra", HOLD_LOG).is_some());
        // She read it: the next long hold is said again.
        w.released("casa");
        assert_eq!(w.held("casa", HOLD_LOG).as_deref(), Some(line));
    }

    #[test]
    fn the_round_holds_while_a_notice_waits_and_a_read_one_lets_the_next_hold_be_said() {
        let now = 1_800_000_000;
        let mut w = Watch::default();
        assert!(w.holds("casa", Some(now - HOLD_LOG), now));
        assert!(w.held("casa", HOLD_LOG).is_none(), "said by the hold");
        // She read it: the round goes on, and a later long hold is said again.
        assert!(!w.holds("casa", None, now));
        assert!(w.held("casa", HOLD_LOG).is_some());
    }

    #[test]
    fn a_file_that_does_not_read_is_set_aside_and_the_watcher_starts_empty() {
        let home = tempfile::tempdir().unwrap();
        fs::write(path(home.path()), "{nao e json").unwrap();
        let w = Watch::load(home.path(), 42);
        assert_eq!(w.state, State::default());
        assert!(home.path().join("watch.json.bad-42").exists());
        assert!(w.writable);
    }

    #[test]
    fn the_report_counts_by_rule_and_says_when_there_is_no_book() {
        let home = tempfile::tempdir().unwrap();
        let now = 1_800_000_000;
        assert_eq!(
            report(home.path(), now),
            "O vigia do Argos não tem livro: nenhum perfil com o vigia ligado ainda."
        );
        let mut w = Watch::load(home.path(), now);
        let book = Book {
            log: vec![
                watch::Logged {
                    at: now - 60,
                    rule: "parada".into(),
                },
                watch::Logged {
                    at: now - 50,
                    rule: "parada".into(),
                },
                watch::Logged {
                    at: now - 30 * 3600,
                    rule: "presa".into(),
                },
            ],
            ..Book::default()
        };
        w.state.books.insert("oficina".into(), book);
        w.save(home.path());
        let text = report(home.path(), now);
        assert!(text.starts_with("Vigia de oficina (desligado)"), "{text}");
        assert!(text.contains("  24 h: parada 2"), "{text}");
    }
}
