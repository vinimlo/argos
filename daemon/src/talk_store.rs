//! The talks between profiles on disk: `home/talks.json`, private, replaced whole on every change,
//! like the messages. The rule is `argos_core::talk`. A call comes from a session of the Argos
//! speaking from inside itself (`inside`); its profile's `fala_com` is read from the perfis policy
//! (`~/.config/perfis/politica.json`), never from the Argos's own table, and the private list from
//! `home/privado.txt` (every profile's) and `home/privado/<id>.txt` (the writer's profile's own,
//! which its central writes and keeps). At a Janus tick, each delivery is typed into its row as the watcher's notice
//! is: at rest, with an empty box, one text a turn shared with the messages. The log says the call
//! and the row, never a text.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use argos_core::janus::Activity;
use argos_core::mail;
use argos_core::profile::{ProfileTable, labels};
use argos_core::proto::TalkCall;
use argos_core::registry::Record;
use argos_core::registry::RegistryError;
use argos_core::talk::{self, Book, Delivery, Door, Passee, Route, Wait, Who, World};

use crate::mail_store::real_or_nearest;
use crate::platform::{Conn, PrivateMode};
use crate::server::{Client, Daemon, Inner, now};
use crate::session::lock;

/// A call from anything but a session of the Argos speaking from inside itself.
pub(crate) use argos_core::talk::NOT_INSIDE;

#[derive(Default)]
pub(crate) struct Talks {
    pub(crate) book: Book,
    /// What held each delivery at the last tick, by its id, for its writer to read: never kept
    /// on disk, the next tick says it again.
    pub(crate) waits: BTreeMap<u64, Wait>,
    /// Whether `talks.json` may be written: not when it was there and could not be read.
    writable: bool,
}

fn path(home: &Path) -> PathBuf {
    home.join("talks.json")
}

/// The private list of every profile, one term per line (`talk::stems`); absent, no term of it is
/// checked by the machine, and each central's door stays the same.
pub(crate) fn private_path(home: &Path) -> PathBuf {
    home.join("privado.txt")
}

/// A private list's terms: None when its file is absent. A file that does not read refuses what
/// would send, rather than check nothing in silence; reading one's own talks still answers.
fn read_list(
    file: &Path,
    call: &TalkCall,
    unreadable: impl FnOnce() -> String,
) -> Result<Option<Vec<String>>, String> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(Some(talk::stems(&text))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) if matches!(call, TalkCall::Mine {}) => Ok(None),
        Err(e) => {
            eprintln!("argosd: uma lista privada não leu ({e}); conversa recusada");
            Err(unreadable())
        }
    }
}

/// The perfis policy, where each profile's `fala_com` is.
fn perfis_policy(user_home: &Path) -> Option<String> {
    fs::read_to_string(user_home.join(".config/perfis/politica.json")).ok()
}

impl Talks {
    /// From `home`: empty and writable with no file; one that does not read is set aside as
    /// `talks.json.bad-<unix>`; one that cannot be read stays and is never written over.
    pub(crate) fn load(home: &Path, now: i64) -> Talks {
        let file = path(home);
        let text = match fs::read(&file) {
            Ok(bytes) => String::from_utf8(bytes).map_err(|e| e.to_string()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Talks {
                    writable: true,
                    ..Talks::default()
                };
            }
            Err(e) => {
                eprintln!("argosd: as conversas não abriram ({e}); o arquivo fica onde está");
                return Talks::default();
            }
        };
        match text.and_then(|t| Book::from_json(&t)) {
            Ok(book) => Talks {
                book,
                writable: true,
                ..Talks::default()
            },
            Err(_) => {
                let aside = home.join(format!("talks.json.bad-{now}"));
                let writable = fs::rename(&file, &aside).is_ok();
                if writable {
                    eprintln!(
                        "argosd: as conversas não leram; ficaram em {}",
                        aside.display()
                    );
                } else {
                    eprintln!("argosd: as conversas não leram e não saíram do lugar");
                }
                // The ids go on past the time: one the old book gave, still in a frame some
                // central read, never names a new conversation.
                Talks {
                    book: Book::starting_at(u64::try_from(now).unwrap_or(0)),
                    writable,
                    ..Talks::default()
                }
            }
        }
    }

    pub(crate) fn save(&self, home: &Path) {
        if !self.writable {
            return;
        }
        let write = || -> io::Result<()> {
            // The pid in the name: two writers never share a temporary (#244's note).
            let tmp = home.join(format!("talks.json.tmp-{}", std::process::id()));
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .private_mode(0o600)
                .open(&tmp)?;
            file.write_all(self.book.to_json().as_bytes())?;
            file.sync_all()?;
            drop(file);
            crate::platform::set_mode(&tmp, 0o600)?;
            fs::rename(&tmp, path(home))?;
            crate::platform::sync_dir(home)
        };
        if let Err(e) = write() {
            eprintln!("argosd: as conversas não foram gravadas ({e})");
        }
    }
}

/// Whether a row is a client's: its folder or one of its extra folders, by the real path.
fn of_client(cwd: &str, folders: &[String]) -> bool {
    talk::of_client(cwd, folders, real_or_nearest)
}

fn call_word(call: &TalkCall) -> &'static str {
    match call {
        TalkCall::Open { .. } => "abrir",
        TalkCall::Reply { .. } => "responder",
        TalkCall::Review { .. } => "conferir",
        TalkCall::Decide { .. } => "decidir",
        TalkCall::Mine {} => "ler",
    }
}

impl Daemon {
    /// A call of the talks between profiles from the session `by`, which speaks from inside
    /// itself; the line it reads, or why not.
    pub(crate) fn talk(
        &self,
        client: &Client,
        fd: Conn<'_>,
        by: &str,
        call: TalkCall,
    ) -> Result<String, String> {
        let me = self.inside(client, fd, by).map_err(|key| {
            eprintln!(
                "argosd: conversa recusada {}",
                key.as_deref().unwrap_or("-")
            );
            NOT_INSIDE.to_string()
        })?;
        let t = now();
        let offset = crate::platform::utc_offset(t);
        let table = self.table();
        let labels = labels(self.policy().as_deref());
        let talks_to = talk::talks_to(perfis_policy(&self.paths.user_home).as_deref(), &me.profile);
        // Every profile's list and the writer's profile's own; a text is checked against both, and
        // only the own one lets a client folder's central speak.
        let shared = read_list(&private_path(&self.paths.home), &call, || {
            talk::PRIVATE_UNREADABLE.to_string()
        })?
        .unwrap_or_default();
        // A profile id that names no plain file has no list of its own.
        let own_name = talk::own_private_file(&me.profile);
        let own_file = self
            .paths
            .home
            .join(own_name.as_deref().unwrap_or("privado"));
        let own_path = own_file.display().to_string();
        let own = match own_name {
            Some(_) => read_list(&own_file, &call, || talk::own_private_unreadable(&own_path))?,
            None => None,
        };
        let private: Vec<String> = shared
            .into_iter()
            .chain(own.iter().flatten().cloned())
            .collect();
        // The rows read first, their real paths outside the lock.
        let (row, passee_row) = {
            let inner = lock(&self.inner);
            let row = inner
                .registry
                .get(&me.key)
                .cloned()
                .ok_or_else(|| RegistryError::Unknown.message().to_string())?;
            let passee = match &call {
                TalkCall::Decide {
                    session: Some(name),
                    ..
                } => inner
                    .registry
                    .records
                    .iter()
                    .filter(|r| table.of(&r.cwd) == me.profile)
                    .find(|r| r.key == *name)
                    .or_else(|| {
                        // By name, or by the number the rail shows.
                        inner
                            .registry
                            .records
                            .iter()
                            .filter(|r| table.of(&r.cwd) == me.profile)
                            .find(|r| r.name == *name || r.number.to_string() == *name)
                    })
                    .cloned(),
                _ => None,
            };
            (row, passee)
        };
        let passee = passee_row.map(|r| Passee {
            key: r.key.clone(),
            profile: table.of(&r.cwd).to_string(),
            live: r.closed_at.is_none() || r.asleep,
            central: self.is_central(&table, &r),
            of_client: of_client(&r.cwd, &r.folders),
        });
        let who = Who {
            profile: &me.profile,
            key: &me.key,
            central: me.central,
            of_client: of_client(&row.cwd, &row.folders),
        };
        let world = World {
            talks_to: &talks_to,
            private: &private,
            own_private: own.as_deref(),
            own_private_path: &own_path,
            labels: &labels,
            now: t,
            offset,
        };
        let word = call_word(&call);
        let mut inner = lock(&self.inner);
        let before = inner.talks.book.clone();
        let sends = matches!(call, TalkCall::Open { .. } | TalkCall::Reply { .. });
        let waits = inner.talks.waits.clone();
        let book = &mut inner.talks.book;
        let out = match call {
            TalkCall::Open {
                to,
                kind,
                subject,
                text,
            } => book.open(&who, &world, &to, &kind, &subject, &text),
            TalkCall::Reply { conversation, text } => {
                book.reply(&who, &world, &conversation, &text)
            }
            TalkCall::Review {
                message,
                action,
                reason,
            } => book.review(&who, &world, &message, &action, reason.as_deref()),
            TalkCall::Decide {
                conversation,
                action,
                session,
                reason,
            } => {
                if action.trim() == "passar" && session.is_none() {
                    Err(talk::PASS_NEEDS.to_string())
                } else {
                    book.decide(
                        &who,
                        &world,
                        &conversation,
                        &action,
                        passee.as_ref(),
                        reason.as_deref(),
                    )
                }
            }
            TalkCall::Mine {} => Ok(book.mine(&who, &labels, &waits, offset)),
        };
        book.prune(t);
        if inner.talks.book != before {
            inner.talks.save(&self.paths.home);
        }
        // What the row it goes to holds it on now, for the writer to know it waits, and why.
        let out = match out {
            Ok(said) if sends => {
                let held = inner
                    .talks
                    .book
                    .deliveries
                    .iter()
                    .filter(|d| d.door != Door::Notice && !before.deliveries.contains(d))
                    .find_map(|d| self.talk_wait(&inner, &table, &labels, d, &HashSet::new(), t));
                Ok(match held {
                    Some(w) => format!(
                        "{said} Por agora ela espera: {}.",
                        talk::wait_words(&w, offset)
                    ),
                    None => said,
                })
            }
            out => out,
        };
        eprintln!(
            "argosd: conversa, {word} de {}: {}",
            row.number,
            if out.is_ok() { "feito" } else { "recusado" }
        );
        out
    }

    /// The row a delivery goes to now: its session's, or the open central of its profile.
    fn talk_record(&self, inner: &Inner, table: &ProfileTable, d: &Delivery) -> Option<Record> {
        let key = match &d.session {
            Some(k) => Some(k.clone()),
            None => inner
                .registry
                .records
                .iter()
                .filter(|r| r.closed_at.is_none() && table.of(&r.cwd) == d.profile)
                .find(|r| self.is_central(table, r))
                .map(|r| r.key.clone()),
        };
        key.as_deref().and_then(|k| inner.registry.get(k)).cloned()
    }

    /// What argosd knows of a delivery's row now (`talk::Row`); `typed`, the rows typed into
    /// at this tick.
    fn talk_row(inner: &Inner, r: &Record, typed: &HashSet<String>) -> talk::Row {
        talk::Row {
            open: r.closed_at.is_none(),
            asleep: r.asleep,
            queued: inner.waves.queued(&r.key),
            paused: r.paused || inner.is_paused(&r.key),
            live: inner.sessions.get(&r.key).is_some_and(|s| s.is_open()),
            activity: inner.activity.get(&r.key).map(|(a, _)| *a),
            since: inner.since.get(&r.key).copied(),
            last: inner.mail.last.get(&r.key).copied(),
            typed_now: typed.contains(&r.key),
            waits_on_him: inner.sleep.waits(&r.key),
        }
    }

    /// What holds a delivery now, if anything does.
    fn talk_wait(
        &self,
        inner: &Inner,
        table: &ProfileTable,
        labels: &BTreeMap<String, String>,
        d: &Delivery,
        typed: &HashSet<String>,
        t: i64,
    ) -> Option<Wait> {
        let record = self.talk_record(inner, table, d);
        let row = record.as_ref().map(|r| Self::talk_row(inner, r, typed));
        let hold = talk::hold(row.as_ref(), d.session.is_some(), t)?;
        Some(Wait {
            hold,
            whom: talk::whom(labels, d),
        })
    }

    /// At a Janus tick: each delivery of the talks goes its way (`Book::route`), its row found
    /// now. A central's is typed into the open central of its profile; a session's into its row,
    /// which sleeping wakes through the waves and gone hands its side back to its central. What
    /// holds each one that stays is kept for its writer (`Talks::waits`).
    pub(crate) fn deliver_talks(&self) {
        if lock(&self.inner).talks.book.deliveries.is_empty() {
            lock(&self.inner).talks.waits.clear();
            return;
        }
        let t = now();
        let table = self.table();
        let labels = labels(self.policy().as_deref());
        let again = self.paths.mail_wake_again_secs;
        let mut wake: Vec<String> = Vec::new();
        {
            let mut inner = lock(&self.inner);
            let inner = &mut *inner;
            let mut changed = false;
            let mut typed: HashSet<String> = HashSet::new();
            let mut waits: BTreeMap<u64, Wait> = BTreeMap::new();
            for d in inner.talks.book.deliveries.clone() {
                let record = self.talk_record(inner, &table, &d);
                let row = record.as_ref().map(|r| Self::talk_row(inner, r, &typed));
                let for_session = d.session.is_some();
                let seat = talk::seat(row.as_ref(), for_session, t);
                let whom = talk::whom(&labels, &d);
                let mut held = |hold: Option<talk::Hold>| {
                    if let Some(hold) = hold {
                        waits.insert(
                            d.id,
                            Wait {
                                hold,
                                whom: whom.clone(),
                            },
                        );
                    }
                };
                match inner.talks.book.route(&d, seat) {
                    Route::Type => {
                        let Some(r) = record else { continue };
                        let Some(session) = inner.sessions.get(&r.key).cloned() else {
                            continue;
                        };
                        // Not typed (his draft in the box): it stays, for the next tick.
                        if session.type_command(&talk::typed(&d)) {
                            inner.talks.book.delivered(d.id);
                            inner.mail.last.insert(r.key.clone(), t);
                            typed.insert(r.key.clone());
                            changed = true;
                            eprintln!("argosd: conversa entregue a {}", r.number);
                        } else {
                            let behind = matches!(
                                inner.activity.get(&r.key),
                                Some((Activity::Background, _))
                            );
                            held(Some(talk::Hold::Draft {
                                background: behind
                                    .then(|| inner.since.get(&r.key).copied())
                                    .flatten(),
                            }));
                        }
                    }
                    Route::Wait => held(talk::hold(row.as_ref(), for_session, t)),
                    Route::Wake => {
                        held(Some(talk::Hold::Waking));
                        let Some(r) = record else { continue };
                        let tried = inner.mail.tried.get(&r.key).copied();
                        if !inner.opens_wait()
                            && !wake.contains(&r.key)
                            && mail::wakes(r.asleep, inner.waves.queued(&r.key), tried, t, again)
                        {
                            inner.mail.tried.insert(r.key.clone(), t);
                            eprintln!("argosd: conversa para {} acorda a linha", r.number);
                            wake.push(r.key.clone());
                        }
                    }
                    Route::ToCentral => {
                        inner.talks.book.to_central(d.id, &labels, t);
                        changed = true;
                        eprintln!("argosd: conversa de uma linha fechada volta à central");
                    }
                    Route::Drop => {
                        changed |= inner.talks.book.drop_delivery(d.id);
                    }
                }
            }
            inner.talks.waits = waits;
            if changed {
                inner.talks.save(&self.paths.home);
            }
        }
        if !wake.is_empty() {
            self.queue_calls(wake);
        }
    }
}
