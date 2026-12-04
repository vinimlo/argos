//! The messages for a sleeping session, on disk: `home/mail.json`, private, replaced whole on
//! every change, like the fronts. The rule is `argos_core::mail`. A message is kept, the row is
//! woken through the waves, and at a Janus tick the message is typed once the row rests with an
//! empty box; it leaves the file only once typed. The log says the row and what happened, never
//! the text.

use crate::platform::Conn;
use crate::platform::PrivateMode;
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use argos_core::ended;
use argos_core::mail::{self, Mailbox};
use argos_core::profile::ProfileTable;
use argos_core::registry::{Record, RegistryError};

use crate::company_store::Caller;
use crate::server::{Client, Daemon, Inner, now};
use crate::session::lock;

#[derive(Default)]
pub(crate) struct Mail {
    pub(crate) mailbox: Mailbox,
    /// Whether `mail.json` may be written: not when it was there and could not be read.
    writable: bool,
    /// When a message was last typed into each row (Unix seconds); the talks between profiles
    /// share it, so a row gets one text per turn from either.
    pub(crate) last: HashMap<String, i64>,
    /// When each sleeping row with a message was last put in the queue of the waves for it.
    pub(crate) tried: HashMap<String, i64>,
    /// The letters held because the window left the background conversation they were kept
    /// for, each said once in the log.
    pub(crate) held: HashSet<u64>,
    /// The letters waiting for the central (`mail::Back::Later`), each said once in the log: a
    /// set of their own, so a letter held before still says it.
    later: HashSet<u64>,
}

/// Who signs a letter that goes back to its sender.
const RETURNED_FROM: &str = "Argos";

fn path(home: &Path) -> PathBuf {
    home.join("mail.json")
}

impl Inner {
    /// Says once in the log that the letter `id` for the row `key` is held, and why.
    fn held_said(&mut self, key: &str, id: u64, why: &str) {
        if self.mail.held.insert(id)
            && let Some(r) = self.registry.get(key)
        {
            eprintln!("argosd: recado para {} retido: {why}", r.number);
        }
    }
}

impl Mail {
    /// From `home`: empty and writable with no file; one that does not read is set aside as
    /// `mail.json.bad-<unix>`; one that cannot be read stays and is never written over.
    pub(crate) fn load(home: &Path, now: i64) -> Mail {
        let file = path(home);
        let text = match fs::read(&file) {
            Ok(bytes) => String::from_utf8(bytes).map_err(|e| e.to_string()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Mail {
                    writable: true,
                    ..Mail::default()
                };
            }
            Err(e) => {
                eprintln!("argosd: os recados não abriram ({e}); o arquivo fica onde está");
                return Mail::default();
            }
        };
        match text.and_then(|t| Mailbox::from_json(&t)) {
            Ok(mailbox) => Mail {
                mailbox,
                writable: true,
                ..Mail::default()
            },
            Err(_) => {
                let aside = home.join(format!("mail.json.bad-{now}"));
                let writable = fs::rename(&file, &aside).is_ok();
                if writable {
                    eprintln!(
                        "argosd: os recados não leram; ficaram em {}",
                        aside.display()
                    );
                } else {
                    eprintln!("argosd: os recados não leram e não saíram do lugar");
                }
                Mail {
                    writable,
                    ..Mail::default()
                }
            }
        }
    }

    pub(crate) fn save(&self, home: &Path) {
        if !self.writable {
            return;
        }
        let write = || -> io::Result<()> {
            let tmp = home.join("mail.json.tmp");
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .private_mode(0o600)
                .open(&tmp)?;
            file.write_all(self.mailbox.to_json().as_bytes())?;
            file.sync_all()?;
            drop(file);
            crate::platform::set_mode(&tmp, 0o600)?;
            fs::rename(&tmp, path(home))?;
            crate::platform::sync_dir(home)
        };
        if let Err(e) = write() {
            eprintln!("argosd: os recados não foram gravados ({e})");
        }
    }

    /// At start: the messages of a row no longer on the rail (its record went while argosd was
    /// not there to forget them) leave, and the log says how many.
    pub(crate) fn keep_rows_of(&mut self, home: &Path, registry: &argos_core::registry::Registry) {
        let mut gone = 0;
        // Every row with anything kept, a reminder not due yet too: `forget` keeps reminders.
        for key in self.mailbox.rows(i64::MAX) {
            if registry.get(&key).is_none() {
                gone += self.mailbox.forget(&key);
            }
        }
        if gone > 0 {
            eprintln!("argosd: {gone} recado(s) de linhas fora do trilho saíram ao subir");
            self.save(home);
        }
    }

    /// Whether a message waits for the row at `now`: a row with one does not sleep. A reminder
    /// counts from its time, so one set for tomorrow keeps no row awake.
    pub(crate) fn waits_for(&self, key: &str, now: i64) -> bool {
        self.mailbox.first_for(key, now).is_some()
    }

    /// Whether a message the row can get waits for it at `now`, with its conversation `current`:
    /// one kept for a background conversation it left is not its to read, and goes back once
    /// the central is there (`mail::Back::Later`). Such a letter neither keeps the row awake nor
    /// wakes it, so a central closed for hours costs no awake slot.
    pub(crate) fn waits_awake(&self, key: &str, now: i64, current: Option<&str>) -> bool {
        self.mailbox.next_for(key, now, current).is_some()
    }

    /// The log line of the letter `id` for the row numbered `number`, waiting for the central
    /// (`mail::Back::Later`): once, then None.
    fn later_line(&mut self, id: u64, number: u8) -> Option<String> {
        self.later.insert(id).then(|| {
            format!(
                "argosd: recado para {number} espera a central: a conversa de fundo dela acabou"
            )
        })
    }

    /// The letter `id`, typed into the row `key` at `at`: it leaves the queue, and the row's
    /// next letter waits for a rest begun after it (`mail::ready`).
    fn typed_into(&mut self, key: &str, id: u64, at: i64) {
        self.leaves(id);
        self.last.insert(key.to_string(), at);
    }

    /// The letter `id` leaves the queue (it was typed, a reminder opened a session, it went back,
    /// or nobody takes it): out of the mailbox, and its marks of the log with it.
    fn leaves(&mut self, id: u64) {
        self.mailbox.delivered(id);
        self.held.remove(&id);
        self.later.remove(&id);
    }
}

impl Daemon {
    /// The session `by`, speaking from inside itself, and the row `to` of its own profile it
    /// reaches (review of #145): the sender is read from the rail, never from the request.
    pub(crate) fn reaching(
        &self,
        client: &Client,
        fd: Conn<'_>,
        to: &str,
        by: &str,
    ) -> Result<Caller, String> {
        let sender = self.inside(client, fd, by).map_err(|key| {
            eprintln!("argosd: recado recusado {}", key.as_deref().unwrap_or("-"));
            mail::NOT_INSIDE.to_string()
        })?;
        let cwd = lock(&self.inner)
            .registry
            .get(to)
            .map(|r| r.cwd.clone())
            .ok_or_else(|| RegistryError::Unknown.message().to_string())?;
        mail::may_reach(&sender.profile, self.table().of(&cwd))?;
        Ok(sender)
    }

    /// A message for a sleeping row of its profile, from the session `by`, which signs it: kept,
    /// and the row woken. A row awake, or closed and not asleep, is refused, so two paths never
    /// both deliver; one awake whose window is attached to a conversation in Claude Code's
    /// background is kept, since a SendMessage to its name is held where no turn reads it.
    pub(crate) fn send(
        &self,
        client: &Client,
        fd: Conn<'_>,
        to: &str,
        by: &str,
        text: &str,
    ) -> Result<(), String> {
        let sender = self.reaching(client, fd, to, by)?;
        let from = sender.name.as_str();
        let wake = {
            let mut inner = lock(&self.inner);
            let r = inner
                .registry
                .get(to)
                .cloned()
                .ok_or_else(|| RegistryError::Unknown.message().to_string())?;
            // A paused row takes its messages too: the resume brings it back, and they wait.
            let paused = inner.is_paused(to);
            let open = r.closed_at.is_none();
            let current = r.claude_session_id.clone();
            let forked = open && inner.forked.contains(to);
            if !paused {
                mail::accepts(
                    open,
                    r.asleep,
                    inner.waves.queued(to),
                    inner
                        .mail
                        .mailbox
                        .count_ready(to, now(), current.as_deref()),
                    forked,
                )?;
            }
            // Kept for its window's conversation in the background: typed only into that
            // conversation, attached or resumed, and back to the sender once the row left it.
            let id = match current.filter(|_| forked) {
                Some(fork) => inner
                    .mail
                    .mailbox
                    .push_for_fork(to, from, text, now(), &fork)?,
                None => inner.mail.mailbox.push(to, from, text, now())?,
            };
            // Its sender's own row: a letter that goes back reaches it, never a namesake.
            inner.mail.mailbox.sign(id, &sender.key);
            inner.mail.save(&self.paths.home);
            eprintln!("argosd: recado para {} guardado", r.number);
            // Woken only when asleep and not on its way already; a pause wakes nobody, nor a
            // drain: the message waits, and the wake for mail takes it after the restart.
            !paused && !inner.drain_holds() && r.asleep && !inner.waves.queued(to)
        };
        if wake {
            self.queue_calls(vec![to.to_string()]);
        }
        Ok(())
    }

    /// At a Janus tick: every sleeping row with a message waiting goes into the queue of the waves
    /// (`mail::wakes`), whatever took it out of it: a restart, which empties the queue, a resume that
    /// failed. A row that did not open waits `mail_wake_again_secs` for the next try. Each goes as
    /// a call, past the 20 awake, and so does a row with a message already waiting in the queue.
    pub(crate) fn wake_for_mail(&self) {
        let t = now();
        let again = self.paths.mail_wake_again_secs;
        let wake: Vec<String> = {
            let mut inner = lock(&self.inner);
            if inner.mail.mailbox.is_empty() || inner.opens_wait() {
                return;
            }
            let waiting: Vec<String> = inner
                .mail
                .mailbox
                .rows(t)
                .into_iter()
                .filter(|key| {
                    let current = inner
                        .registry
                        .get(key)
                        .and_then(|r| r.claude_session_id.as_deref());
                    inner.mail.waits_awake(key, t, current)
                })
                .collect();
            // A row already in the queue (a "Retomar todas" put it there) is called by its
            // message too: it stops waiting for the 20 awake.
            for key in &waiting {
                inner.waves.call(key);
            }
            let rows: Vec<String> = waiting
                .into_iter()
                .filter(|key| {
                    let asleep = inner.registry.get(key).is_some_and(|r| r.asleep);
                    let queued = inner.waves.queued(key);
                    let tried = inner.mail.tried.get(key).copied();
                    mail::wakes(asleep, queued, tried, t, again)
                })
                .collect();
            for key in &rows {
                inner.mail.tried.insert(key.clone(), t);
                if let Some(r) = inner.registry.get(key) {
                    eprintln!("argosd: recado para {} acorda a linha", r.number);
                }
            }
            rows
        };
        if !wake.is_empty() {
            self.queue_calls(wake);
        }
    }

    /// At a Janus tick: the oldest message of each awake row that rests with an empty box is typed,
    /// one per row and per turn.
    pub(crate) fn deliver_mail(&self) {
        // The profiles' table is read from the disk only when a letter waits, and with the lock
        // let go: most looks at Janus find the queue empty.
        if lock(&self.inner).mail.mailbox.is_empty() {
            return;
        }
        let table = self.table();
        let mut inner = lock(&self.inner);
        if inner.mail.mailbox.is_empty() {
            return;
        }
        let t = now();
        for key in inner.mail.mailbox.rows(t) {
            self.return_stranded(&mut inner, &table, &key, t);
            let Some(session) = inner.sessions.get(&key).cloned() else {
                continue;
            };
            // Nothing is typed into a stopped process.
            if inner.is_paused(&key) {
                continue;
            }
            let open = inner
                .registry
                .get(&key)
                .is_some_and(|r| r.closed_at.is_none());
            let idle = mail::at_rest(inner.activity.get(&key).map(|(a, _)| *a));
            let since = inner.since.get(&key).copied();
            let last = inner.mail.last.get(&key).copied();
            if !open || !session.is_open() || !mail::ready(idle, since, last, t) {
                continue;
            }
            let current = inner
                .registry
                .get(&key)
                .and_then(|r| r.claude_session_id.clone());
            let Some(letter) = inner
                .mail
                .mailbox
                .next_for(&key, t, current.as_deref())
                .cloned()
            else {
                continue;
            };
            // Attached to its conversation in the background, the window may show the agent view
            // or another session's box: nothing is typed (`type_command` refuses too), and the
            // log says so once.
            if session.off_its_conversation() {
                inner.held_said(
                    &key,
                    letter.id,
                    "a tela da linha não é a da conversa de fundo",
                );
                continue;
            }
            // Not typed (his draft in the box): it stays first, for the next tick.
            if session.type_command(&mail::typed(&letter)) {
                inner.mail.typed_into(&key, letter.id, t);
                inner.mail.save(&self.paths.home);
                if let Some(r) = inner.registry.get(&key) {
                    eprintln!("argosd: recado para {} entregue", r.number);
                }
            }
        }
    }

    /// The letters for `key` kept for a conversation it no longer runs leave the queue: each goes
    /// back, as a message from Argos with its text, to its sender's row of the same profile, or
    /// to the profile's central when the sender left the rail. The sender was told not to send
    /// it again, so it is never dropped in silence; while the central is only closed for now, the
    /// letter stays in the queue for it.
    fn return_stranded(&self, inner: &mut Inner, table: &ProfileTable, key: &str, t: i64) {
        let Some(r) = inner.registry.get(key).cloned() else {
            return;
        };
        let stranded: Vec<mail::Letter> = inner
            .mail
            .mailbox
            .stranded(key, r.claude_session_id.as_deref())
            .into_iter()
            .cloned()
            .collect();
        if stranded.is_empty() {
            return;
        }
        let profile = table.of(&r.cwd).to_string();
        let centrals: Vec<(String, bool)> = inner
            .registry
            .records
            .iter()
            .filter(|x| x.central && table.of(&x.cwd) == profile)
            .map(|x| (x.key.clone(), x.closed_at.is_none()))
            .collect();
        let central = centrals
            .iter()
            .find(|(_, open)| *open)
            .map(|(k, _)| k.clone());
        let central_now = match (&central, centrals.is_empty()) {
            (Some(_), _) => mail::Central::Open,
            (None, false) => mail::Central::Closed,
            (None, true) => mail::Central::Absent,
        };
        let mut changed = false;
        for letter in stranded {
            // Its sender by the key it was kept with, on the rail and of this profile; a letter
            // with no key (argos's own, or from before the key) has none.
            let sender = letter
                .from_key
                .as_deref()
                .and_then(|k| inner.registry.get(k))
                .filter(|x| table.of(&x.cwd) == profile)
                .map(|x| (x.key.clone(), x.closed_at.is_none(), x.asleep));
            let way = mail::way_back(
                sender.as_ref().map(|(_, open, asleep)| mail::Sender {
                    open: *open,
                    asleep: *asleep,
                }),
                central_now,
            );
            let back = match way {
                mail::Back::Sender => sender.map(|(k, _, _)| k),
                mail::Back::Central => central.clone(),
                mail::Back::Later => {
                    // Said once; the letter is looked at again at each tick.
                    if let Some(line) = inner.mail.later_line(letter.id, r.number) {
                        eprintln!("{line}");
                    }
                    continue;
                }
                mail::Back::Nowhere => None,
            };
            changed = true;
            let text = mail::returned(&letter.from, &r.name, &letter.text);
            let sent = back
                .as_deref()
                .is_some_and(|b| inner.mail.mailbox.push(b, RETURNED_FROM, &text, t).is_ok());
            inner.mail.leaves(letter.id);
            if sent {
                eprintln!(
                    "argosd: recado para {} devolvido: a conversa de fundo dela acabou",
                    r.number
                );
            } else {
                eprintln!(
                    "argosd: recado para {} saiu sem volta: a conversa de fundo dela acabou e ninguém o recebe",
                    r.number
                );
            }
        }
        if changed {
            inner.mail.save(&self.paths.home);
        }
    }

    /// A reminder for a row of its profile, from the session `by`, which signs it, due at `due`:
    /// kept with the row's folder, for an awake row too (unlike a message), within the time
    /// `mail::due_ok` takes and the client rule of `mail::remind_pair`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn remind(
        &self,
        client: &Client,
        fd: Conn<'_>,
        to: &str,
        by: &str,
        text: &str,
        due: i64,
        his: bool,
    ) -> Result<(), String> {
        let sender = self.reaching(client, fd, to, by)?;
        let t = now();
        mail::due_ok(due, t)?;
        mail::fits(&sender.name, text)?;
        let (by_cwd, to_cwd) = {
            let inner = lock(&self.inner);
            let cwd = |key: &str| {
                inner
                    .registry
                    .get(key)
                    .map(|r| r.cwd.clone())
                    .ok_or_else(|| RegistryError::Unknown.message().to_string())
            };
            (cwd(&sender.key)?, cwd(to)?)
        };
        // By their real paths, read from the disk with the lock let go: a row opened through a
        // link into a client's folder is that client's, and a `..` is read away.
        let (by_real, to_real) = (real_or_nearest(&by_cwd), real_or_nearest(&to_cwd));
        mail::remind_pair(&by_real, &to_real)?;
        let mut inner = lock(&self.inner);
        // The row may have left the rail meanwhile: one that is not there takes nothing.
        let r = inner
            .registry
            .get(to)
            .cloned()
            .ok_or_else(|| RegistryError::Unknown.message().to_string())?;
        inner
            .mail
            .mailbox
            .remind(to, &sender.name, text, t, due, &to_real)?;
        inner.mail.save(&self.paths.home);
        eprintln!("argosd: lembrete para {} guardado", r.number);
        if his {
            // His too: a request of his in the sender's Pendências, in its conversation, with the
            // time; the rule of done takes it off.
            let conversation = inner
                .registry
                .get(&sender.key)
                .and_then(|r| r.claude_session_id.clone())
                .unwrap_or_else(|| sender.key.clone());
            let near = argos_core::pending::Near {
                name: Some(sender.name.clone()),
                ..argos_core::pending::Near::alone(&sender.key)
            };
            let id = inner
                .pending
                .remind_his(&sender.key, &conversation, text, due, t, &near)?;
            eprintln!("argosd: lembrete dele {id} guardado");
            self.pending_changed(&mut inner, &sender.key);
        }
        Ok(())
    }

    /// At a Janus tick: each reminder due for a row that is closed and not asleep, or gone from
    /// the rail (`mail::way`), opens a new session in its folder, the nearest one still there in
    /// his home, named after its row (or the folder) with a free number, the reminder its first
    /// prompt. One that cannot open leaves, with why in the log, so no tick tries it again.
    pub(crate) fn open_for_reminders(&self) {
        let t = now();
        let home = self.paths.user_home.display().to_string();
        let real_home = crate::server::real_dir(&home);
        // One a tick: reminders that came due together (the Mac was off) open one after the
        // other, never all in the same instant.
        let (due, mut names) = {
            let inner = lock(&self.inner);
            if inner.mail.mailbox.is_empty() || inner.opens_wait() {
                return;
            }
            let due: Vec<(mail::Letter, Option<String>)> = inner
                .mail
                .mailbox
                .reminders_due(t)
                .into_iter()
                .filter_map(|l| {
                    let row = inner.registry.get(&l.to);
                    let way = mail::way(
                        row.is_some(),
                        row.is_some_and(|r| r.closed_at.is_none()),
                        row.is_some_and(|r| r.asleep),
                        inner.waves.queued(&l.to),
                    );
                    (way == mail::Way::Open).then(|| (l.clone(), row.map(|r| r.name.clone())))
                })
                .take(1)
                .collect();
            let names: Vec<String> = inner
                .registry
                .records
                .iter()
                .map(|r| r.name.clone())
                .collect();
            (due, names)
        };
        for (letter, row_name) in due {
            // A folder there whose real path is of its own client: a link out of it is not.
            let is_dir = |p: &str| {
                crate::server::real_dir(p).is_some_and(|real| mail::same_client(&real, p))
            };
            let folder = letter.folder.as_deref().unwrap_or("");
            let home = mail::home_of(folder, &home, real_home.as_deref());
            let opened = mail::open_folder(folder, home, &is_dir)
                .ok_or_else(|| "a pasta não existe mais".to_string())
                .and_then(|folder| {
                    // The folder's suggestion is for him to finish: its last hyphen goes; the
                    // home itself suggests nothing, and the session is a `lembrete`.
                    let base = row_name.clone().unwrap_or_else(|| {
                        let s = argos_core::name::suggest_name(&folder, home);
                        match s.trim_end_matches('-') {
                            "" => "lembrete".to_string(),
                            base => base.to_string(),
                        }
                    });
                    let name = argos_core::name::free_name(&base, |n| names.iter().any(|t| t == n))
                        .ok_or_else(|| "o trilho está cheio".to_string())?;
                    self.create(
                        &name,
                        &folder,
                        None,
                        Some(&mail::opening(&letter)),
                        &[],
                        false,
                    )
                    .map(|key| (name, key))
                });
            let mut inner = lock(&self.inner);
            inner.mail.leaves(letter.id);
            inner.mail.save(&self.paths.home);
            match opened {
                Ok((name, key)) => {
                    names.push(name);
                    let number = inner.registry.get(&key).map_or(0, |r| r.number);
                    eprintln!("argosd: lembrete {} abriu a sessão {number}", letter.id);
                }
                Err(why) => eprintln!("argosd: lembrete {} não abriu ({why}) e saiu", letter.id),
            }
        }
    }

    /// The row `r` left the rail with messages kept for it: each goes back, as a message from
    /// Argos with its text, to its sender's row of the same profile (by the key it was kept with),
    /// open or asleep, else to the profile's central (`mail::way_back`); one nobody takes leaves,
    /// with a line in the log. Its senders were told not to send them again. How many went back,
    /// and who sent each one that nobody took.
    pub(crate) fn return_left(
        &self,
        inner: &mut Inner,
        table: &ProfileTable,
        r: &Record,
    ) -> (usize, Vec<String>) {
        let letters = inner.mail.mailbox.messages_for(&r.key);
        if letters.is_empty() {
            return (0, Vec::new());
        }
        let t = now();
        let profile = table.of(&r.cwd).to_string();
        // The profile's central, open or closed for now: one closed (its morning renewal, a wait
        // for the hub) comes back in its own line, so a message for it waits in its queue, as a
        // stranded letter waits for it (`mail::Back::Later`).
        let centrals: Vec<(String, bool)> = inner
            .registry
            .records
            .iter()
            .filter(|x| x.central && table.of(&x.cwd) == profile)
            .map(|x| (x.key.clone(), x.closed_at.is_none()))
            .collect();
        let open_central = centrals.iter().find(|(_, open)| *open).map(|(k, _)| k);
        let central_now = match (open_central, centrals.first()) {
            (Some(_), _) => mail::Central::Open,
            (None, Some(_)) => mail::Central::Closed,
            (None, None) => mail::Central::Absent,
        };
        let mut back_count = 0;
        let mut lost = Vec::new();
        for letter in letters {
            let sender = letter
                .from_key
                .as_deref()
                .filter(|k| *k != r.key)
                .and_then(|k| inner.registry.get(k))
                .filter(|x| table.of(&x.cwd) == profile)
                .map(|x| (x.key.clone(), x.closed_at.is_none(), x.asleep));
            let way = mail::way_back(
                sender.as_ref().map(|(_, open, asleep)| mail::Sender {
                    open: *open,
                    asleep: *asleep,
                }),
                central_now,
            );
            let back = match way {
                mail::Back::Sender => sender.map(|(k, _, _)| k),
                mail::Back::Central => open_central.cloned(),
                mail::Back::Later => centrals.first().map(|(k, _)| k.clone()),
                mail::Back::Nowhere => None,
            };
            let text = mail::returned_off_rail(&letter.from, &r.name, &letter.text);
            let sent = back
                .as_deref()
                .is_some_and(|b| inner.mail.mailbox.push(b, RETURNED_FROM, &text, t).is_ok());
            inner.mail.leaves(letter.id);
            if sent {
                back_count += 1;
                eprintln!(
                    "argosd: recado para {} devolvido: a linha saiu do trilho",
                    r.number
                );
            } else {
                lost.push(letter.from.clone());
                eprintln!(
                    "argosd: recado para {} saiu sem volta: a linha saiu do trilho e ninguém o recebe",
                    r.number
                );
            }
        }
        inner.mail.save(&self.paths.home);
        (back_count, lost)
    }

    /// The row `key` ended its work in a turn whose answer is `text` (`ended::news`): the row
    /// that opened it, of the same profile, open or asleep, gets one message from the Argos with
    /// the row's name and how it ended; else the profile's central, open or closed for now
    /// (`ended::to_whom`). A row he opened, and the central, tell no one. The message waits and
    /// is typed like any other, and wakes a sleeping opener. With no profile table to read,
    /// nobody is told: every row would look like one profile's. The log says the two numbers,
    /// never the line.
    pub(crate) fn tell_opener(
        &self,
        inner: &mut Inner,
        table: Option<&ProfileTable>,
        key: &str,
        text: &str,
    ) {
        let Some(table) = table else {
            return;
        };
        let Some(r) = inner.registry.get(key).cloned() else {
            return;
        };
        let Some(line) = argos_core::company::line(text, 0) else {
            return;
        };
        let profile = table.of(&r.cwd).to_string();
        let centrals: Vec<(String, bool)> = inner
            .registry
            .records
            .iter()
            .filter(|x| x.central && table.of(&x.cwd) == profile)
            .map(|x| (x.key.clone(), x.closed_at.is_none()))
            .collect();
        let open_central = centrals.iter().find(|(_, open)| *open).map(|(k, _)| k);
        let central_now = match (open_central, centrals.first()) {
            (Some(_), _) => mail::Central::Open,
            (None, Some(_)) => mail::Central::Closed,
            (None, None) => mail::Central::Absent,
        };
        let opened = ended::Opener::of(r.opened_by.as_deref());
        // The opener by its key, on the rail and of this row's profile: one of another profile is,
        // from here, one that is not on the rail.
        let opener = match opened {
            ended::Opener::Row(k) => inner
                .registry
                .get(k)
                .filter(|x| x.key != r.key && table.of(&x.cwd) == profile)
                .map(|x| (x.key.clone(), x.closed_at.is_none(), x.asleep)),
            _ => None,
        };
        let Some(way) = ended::to_whom(
            &r.key,
            r.central,
            opened,
            opener.as_ref().map(|(_, open, asleep)| mail::Sender {
                open: *open,
                asleep: *asleep,
            }),
            central_now,
        ) else {
            return;
        };
        let to = match way {
            mail::Back::Sender => opener.map(|(k, _, _)| k),
            mail::Back::Central => open_central.cloned(),
            mail::Back::Later => centrals.first().map(|(k, _)| k.clone()),
            mail::Back::Nowhere => None,
        };
        let body = ended::text(&r.name, &line);
        let sent = to.as_deref().is_some_and(|to| {
            inner
                .mail
                .mailbox
                .push(to, ended::FROM, &body, now())
                .is_ok()
        });
        let told = to
            .as_deref()
            .and_then(|k| inner.registry.get(k))
            .map(|x| x.number);
        match (sent, told) {
            (true, Some(n)) => {
                inner.mail.save(&self.paths.home);
                eprintln!("argosd: sessão {} terminou; aviso para {n}", r.number);
            }
            _ => eprintln!(
                "argosd: sessão {} terminou e ninguém no trilho recebe o aviso",
                r.number
            ),
        }
    }

    /// A row left the rail: its messages go with it, and the log says how many.
    pub(crate) fn mail_forget(&self, inner: &mut Inner, key: &str) -> usize {
        inner.mail.last.remove(key);
        inner.mail.tried.remove(key);
        let gone = inner.mail.mailbox.forget(key);
        if gone > 0 {
            eprintln!("argosd: {gone} recado(s) de {key} saíram com a linha");
            inner.mail.save(&self.paths.home);
        }
        gone
    }
}

/// A folder's real path (`real_dir`), or, when it is gone, its nearest folder above that is
/// there, real, with the rest of the path after it; `.` and `..` read away first.
pub(crate) fn real_or_nearest(folder: &str) -> String {
    let folder = mail::lexical(folder);
    let path = Path::new(&folder);
    for above in path.ancestors() {
        if let Some(real) = crate::server::real_dir(&above.display().to_string()) {
            let rest = path.strip_prefix(above).unwrap_or(Path::new(""));
            if rest.as_os_str().is_empty() {
                return real;
            }
            return Path::new(&real).join(rest).display().to_string();
        }
    }
    folder
}

#[cfg(test)]
mod tests {
    use super::Mail;

    /// Later than every letter of these tests: what came is due.
    const NOW: i64 = 1_000;

    #[test]
    fn a_letter_for_the_conversation_the_row_runs_keeps_it_awake() {
        // The row resumed the background conversation in its own window: the letter kept for it
        // is the row's to read, so it keeps the row awake until it is typed. One kept for a
        // conversation the row left does not, though it keeps the row on the rail.
        let mut m = Mail::default();
        m.mailbox
            .push_for_fork("linha", "remetente", "para o fundo", 10, "conversa-f")
            .unwrap();
        assert!(m.waits_awake("linha", NOW, Some("conversa-f")));
        assert!(!m.waits_awake("linha", NOW, Some("outra-conversa")));
        assert!(!m.waits_awake("linha", NOW, None));
        assert!(m.waits_for("linha", NOW));
        // A letter for no conversation in particular keeps any row awake.
        m.mailbox.push("outra", "remetente", "oi", 10).unwrap();
        assert!(m.waits_awake("outra", NOW, Some("qualquer")));
        assert!(m.waits_awake("outra", NOW, None));
    }

    #[test]
    fn a_letter_held_before_still_says_once_that_it_waits_for_the_central() {
        // Held first (the row's screen was not its background conversation's), then left for
        // the central: each is its own line in the log, said once.
        let mut m = Mail::default();
        assert!(m.held.insert(7));
        assert_eq!(
            m.later_line(7, 3).as_deref(),
            Some("argosd: recado para 3 espera a central: a conversa de fundo dela acabou")
        );
        assert_eq!(m.later_line(7, 3), None);
    }

    #[test]
    fn a_letter_that_leaves_takes_its_marks_of_the_log_with_it() {
        // Review of #286: a row taken off the rail sent back the letter waiting for the central,
        // and its id stayed in `later` until argosd restarted.
        let mut m = Mail::default();
        let id = m.mailbox.push("linha", "remetente", "oi", 10).unwrap();
        assert!(m.held.insert(id));
        assert!(m.later_line(id, 1).is_some());
        m.leaves(id);
        assert_eq!(m.mailbox.count_for("linha", i64::MAX), 0);
        assert!(!m.held.contains(&id));
        assert!(!m.later.contains(&id));
    }

    #[test]
    fn a_letter_held_once_and_typed_later_leaves_held() {
        // Review of #286: held while the window showed another screen, then typed at a tick, the
        // letter kept its id in `held` until argosd restarted.
        let mut m = Mail::default();
        let id = m.mailbox.push("linha", "remetente", "oi", 10).unwrap();
        assert!(m.held.insert(id));
        m.typed_into("linha", id, 20);
        assert_eq!(m.mailbox.count_for("linha", i64::MAX), 0);
        assert_eq!(m.last.get("linha"), Some(&20));
        assert!(!m.held.contains(&id));
    }

    #[test]
    fn a_reminder_that_opens_a_session_leaves_held() {
        // Review of #286: a reminder held while its row was open, due once the row closed, opens a
        // new session in its folder (or says why not) and leaves the queue, and its id stayed in
        // `held`. Its folder is gone here, so no session is born: it leaves the same way.
        use crate::session::lock;
        let root = tempfile::tempdir().unwrap();
        let d =
            crate::server::tests::daemon(root.path(), argos_core::registry::Registry::default());
        let folder = root.path().join("sumiu").display().to_string();
        let id = {
            let mut inner = lock(&d.inner);
            let id = inner
                .mail
                .mailbox
                .remind("fora", "remetente", "rodar a suíte", 10, 20, &folder)
                .unwrap();
            assert!(inner.mail.held.insert(id));
            id
        };
        d.open_for_reminders();
        let inner = lock(&d.inner);
        assert!(inner.mail.mailbox.is_empty());
        assert!(!inner.mail.held.contains(&id));
    }
}
