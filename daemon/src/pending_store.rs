//! Argos's own requests on disk: `home/pending.json`, private, replaced whole on every change,
//! like the registry (`store.rs`).

use crate::platform::Conn;
use crate::platform::PrivateMode;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use std::sync::Arc;

use argos_core::pages::Who;
use argos_core::pending::{
    self, AskedIn, Change, Pending, Rail, Seen, Settled, SweepList, aside_name,
};
use argos_core::profile::ProfileTable;
use argos_core::proto::{self, Answer, Message};
use argos_core::registry::Record;
use argos_core::registry::RegistryError;

use crate::procs;
use crate::server::{Client, Daemon, Inner, now};
use crate::session::lock;
use crate::terminal::{self, Credentials};

/// A program that is not the window asked to report, take off or put back a request.
pub const NOT_THE_WINDOW: &str = "Só a janela do Argos mexe nas Pendências do Argos.";

/// A turn from a process that is not inside the row's open session.
pub const NOT_THE_SESSION: &str = "Só a própria sessão manda o turno dela ao Argos.";

/// The longest turn taken, in bytes: an answer is far shorter, and the line stays well under the
/// socket's.
pub const TURN_MAX: usize = 262_144;
pub const TURN_TOO_LONG: &str = "O turno passa de 256 KiB.";

/// How many answers of a row `argosd` keeps, and how long each may be (bytes), for `argos_read`.
pub const ANSWERS_KEPT: usize = 10;
pub const ANSWER_MAX: usize = 32 * 1024;

/// Ephemeral data for one rail row. Its effective state does not expire with its answer history.
#[derive(Default)]
pub(crate) struct RowTurns {
    recent: std::collections::VecDeque<Answer>,
    pub(crate) state: Option<argos_core::company::Line>,
    /// When its last final answer came (the watcher's `last_turn_at`).
    pub(crate) last_at: Option<i64>,
    /// Final answers in a row without a state line (an `igual` is one), read on the whole text:
    /// the kept answers are cut at their start and lose the line of a long one.
    pub(crate) without_line: u32,
}

/// `text` cut to at most `max` bytes, on a character's boundary.
fn cut(text: &str, max: usize) -> String {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

fn path(home: &Path) -> PathBuf {
    home.join("pending.json")
}

/// The list in `home`, and whether it may be written back. Empty and writable with no file. A
/// file that is not a list (not JSON, not even text) is kept aside as `pending.json.bad-<unix>`,
/// and the list starts empty and writable. A file that cannot be read (permission, disk), or that
/// could not be set aside, stays where it is, and the list starts empty and never written, so
/// what it holds is not lost.
pub fn load(home: &Path, now: i64) -> (Pending, bool) {
    let file = path(home);
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (Pending::default(), true),
        Err(e) => {
            eprintln!("argosd: os pedidos não abriram ({e}); o arquivo fica onde está");
            return (Pending::default(), false);
        }
    };
    // A file that is not text is not a list either.
    let read = String::from_utf8(bytes)
        .map_err(|e| e.to_string())
        .and_then(|text| Pending::from_json(&text));
    match read {
        Ok(pending) => (pending, true),
        Err(_) => {
            let aside = home.join(format!("pending.json.bad-{now}"));
            match fs::rename(&file, &aside) {
                Ok(()) => {
                    eprintln!(
                        "argosd: os pedidos não leram; ficaram em {}",
                        aside.display()
                    );
                    (Pending::default(), true)
                }
                // Still there: never written over, so what it holds is not lost.
                Err(e) => {
                    eprintln!("argosd: os pedidos não leram e não saíram do lugar ({e})");
                    (Pending::default(), false)
                }
            }
        }
    }
}

/// Writes the list with `0600`, on the disk before it replaces `pending.json`, and the folder
/// after.
pub fn save(home: &Path, pending: &Pending) -> io::Result<()> {
    let tmp = home.join("pending.json.tmp");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .private_mode(0o600)
        .open(&tmp)?;
    file.write_all(pending.to_json().as_bytes())?;
    file.sync_all()?;
    drop(file);
    crate::platform::set_mode(&tmp, 0o600)?;
    fs::rename(&tmp, path(home))?;
    crate::platform::sync_dir(home)
}

/// `argosd pending sweep` with the background process up: it owns the list in memory and would
/// write over the sweep at its next change.
pub const SWEEP_ALIVE: &str =
    "O argosd está de pé: a limpeza só roda com ele parado (make restart-daemon SWEEP=<arquivo>).";
pub const SWEEP_NO_LIST: &str = "Não há pending.json para limpar.";
pub const SWEEP_NOT_A_LIST: &str = "O pending.json não é uma lista de pedidos; nada mudou.";

/// Takes off the requests `list` names, with the background process stopped: refused while the
/// socket answers. The file as it was goes first to `pending.json.antes-dd-mm` (`0600`, never
/// written over), then the list is written as `save` writes it. A file that is not a list is left
/// as it is: `load` sets it aside when the background process starts. The line to print, counts only.
pub fn sweep(home: &Path, list: &SweepList, now: i64, offset: i64) -> Result<String, String> {
    if crate::transport::answers(&crate::socket_path(home)) {
        return Err(SWEEP_ALIVE.into());
    }
    let file = path(home);
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(SWEEP_NO_LIST.into()),
        Err(e) => return Err(format!("Não li {}: {e}", file.display())),
    };
    let mut pending = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|text| Pending::from_json(text).ok())
        .ok_or_else(|| SWEEP_NOT_A_LIST.to_string())?;
    let aside = home.join(aside_name(now, offset));
    let kept = OpenOptions::new()
        .write(true)
        .create_new(true)
        .private_mode(0o600)
        .open(&aside)
        .and_then(|mut f| {
            f.write_all(&bytes)?;
            f.sync_all()
        });
    match kept {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            return Err(format!(
                "Já existe {}: a limpeza não escreve por cima da lista de antes; nada mudou.",
                aside.display()
            ));
        }
        Err(e) => {
            return Err(format!(
                "A cópia de antes não foi gravada ({e}); nada mudou."
            ));
        }
    }
    let swept = pending.sweep(list, now);
    save(home, &pending).map_err(|e| {
        format!(
            "A lista limpa não foi gravada ({e}); a de antes segue em {}.",
            file.display()
        )
    })?;
    Ok(swept.report(&aside.display().to_string()))
}

/// The log line of a change to a request: its id and what happened, never its text.
pub fn event(id: &str, what: &str) -> String {
    format!("argosd: pedido {id} {what}")
}

/// The word a check's reply carries for what it did (`Settled`), and the one the CLI reads back.
pub fn settled_word(settled: Settled) -> &'static str {
    match settled {
        Settled::Left => "left",
        Settled::Waits => "waits",
        Settled::Stays => "stays",
    }
}

/// `settled_word` read back; an argosd before the fold says nothing, and the request stayed.
pub fn settled_of(word: Option<&str>) -> Settled {
    match word {
        Some("left") => Settled::Left,
        Some("waits") => Settled::Waits,
        _ => Settled::Stays,
    }
}

impl Daemon {
    /// The window drew a Para você or a Decisão sua in the terminal of a row on the rail.
    pub(crate) fn pending_seen(
        &self,
        client: &Client,
        asked: Credentials<'_>,
        seen: Seen,
    ) -> Result<(), String> {
        terminal::the_window(client, asked).map_err(|_| NOT_THE_WINDOW.to_string())?;
        // Read before the lock, as the turn reads it.
        let table = self.profile_table().unwrap_or_default();
        let mut inner = lock(&self.inner);
        if inner.registry.get(&seen.key).is_none() {
            return Err(RegistryError::Unknown.message().into());
        }
        let key = seen.key.clone();
        // The profile its row is of now and its name, kept on it: the window sends neither.
        let row = inner.registry.get(&key);
        let profile = row.map(|r| AskedIn::of(&table, &r.cwd));
        let name = row.map(|r| r.name.clone());
        let seen = Seen {
            profile,
            name,
            ..seen
        };
        match inner.pending.see(seen, now()) {
            Change::New(id) => {
                eprintln!("{}", event(&id, "visto"));
                self.pending_changed(&mut inner, &key);
            }
            Change::Updated(_) | Change::Joined(_) => self.pending_changed(&mut inner, &key),
            Change::Same => {}
        }
        Ok(())
    }

    /// He took one off.
    pub(crate) fn pending_remove(
        &self,
        client: &Client,
        asked: Credentials<'_>,
        id: &str,
    ) -> Result<(), String> {
        terminal::the_window(client, asked).map_err(|_| NOT_THE_WINDOW.to_string())?;
        let mut inner = lock(&self.inner);
        // Every row whose list holds it: its own, its repeats', or, for a repeat, its first's.
        let rows = inner.pending.rows_of(id);
        inner.pending.remove(id, now())?;
        eprintln!("{}", event(id, "tirado"));
        for key in rows {
            self.pending_changed(&mut inner, &key);
        }
        Ok(())
    }

    /// He parted a repeat: the list of the first's row and of its own.
    pub(crate) fn pending_separate(
        &self,
        client: &Client,
        asked: Credentials<'_>,
        id: &str,
    ) -> Result<(), String> {
        terminal::the_window(client, asked).map_err(|_| NOT_THE_WINDOW.to_string())?;
        let mut inner = lock(&self.inner);
        let (first, own) = inner.pending.separate(id)?;
        eprintln!("{}", event(id, "separado"));
        self.pending_changed(&mut inner, &first);
        if own != first {
            self.pending_changed(&mut inner, &own);
        }
        Ok(())
    }

    /// He put one back.
    pub(crate) fn pending_restore(
        &self,
        client: &Client,
        asked: Credentials<'_>,
        id: &str,
    ) -> Result<(), String> {
        terminal::the_window(client, asked).map_err(|_| NOT_THE_WINDOW.to_string())?;
        let mut inner = lock(&self.inner);
        inner.pending.restore(id, now())?;
        eprintln!("{}", event(id, "devolvido"));
        for key in inner.pending.rows_of(id) {
            self.pending_changed(&mut inner, &key);
        }
        Ok(())
    }

    /// His undo of an exit on the Hoje (`Pending::keep`): the request stays his until it is asked
    /// again. Only the window, as for the rest of his marks.
    pub(crate) fn today_keep(
        &self,
        client: &Client,
        asked: Credentials<'_>,
        id: &str,
    ) -> Result<(), String> {
        terminal::the_window(client, asked).map_err(|_| NOT_THE_WINDOW.to_string())?;
        let mut inner = lock(&self.inner);
        inner.pending.keep(id, now())?;
        eprintln!("{}", event(id, "trazido de volta"));
        for key in inner.pending.rows_of(id) {
            self.pending_changed(&mut inner, &key);
        }
        Ok(())
    }

    /// Whether the other end of `client` is a process inside the open session of row `key`: the
    /// session's process among the sender's ancestors, the sender still the process read when it
    /// connected. Not a wall (every process of his runs as him), but the easy way to speak for a
    /// session with a command is closed.
    pub(crate) fn speaks_for(&self, client: &Client, fd: Conn<'_>, key: &str) -> bool {
        let session = lock(&self.inner).sessions.get(key).and_then(|s| s.pid());
        match (session, client.origin.as_ref()) {
            (Some(session), Some(origin)) if origin.same(&fd) => {
                let sender = origin.pid();
                sender == session || procs::ancestors_of(sender).contains(&session)
            }
            _ => false,
        }
    }

    /// A finished turn of a row's conversation (spec §4.1, item 3): its requests enter the list,
    /// by the slice 2 identity (`Pending::arrive`). Only from a process inside the row's open
    /// session: the session's process among the sender's ancestors, the sender still the process
    /// read when it connected. Not a wall (every process of his runs as him), but the easy way to
    /// plant a request with a command is closed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn pending_turn(
        &self,
        client: &Client,
        fd: Conn<'_>,
        key: &str,
        conversation: &str,
        text: &str,
        elsewhere: bool,
        part: bool,
    ) -> Result<(), String> {
        if text.len() > TURN_MAX {
            return Err(TURN_TOO_LONG.into());
        }
        if lock(&self.inner).registry.get(key).is_none() {
            return Err(RegistryError::Unknown.message().into());
        }
        if !self.speaks_for(client, fd, key) {
            eprintln!("argosd: turno {key} recusado");
            return Err(NOT_THE_SESSION.into());
        }
        // A request may repeat one of another row of its profile and client, and a row that ends
        // its work tells the one that opened it, of its profile: the table is read before the rail
        // is taken.
        let read = self.profile_table();
        let table = read.clone().unwrap_or_default();
        let mut inner = lock(&self.inner);
        // The row's last answers, for argos_read; rows that left the rail lose theirs here.
        let on_rail: Vec<String> = inner.answers.keys().cloned().collect();
        for gone in on_rail {
            if inner.registry.get(&gone).is_none() {
                inner.answers.remove(&gone);
            }
        }
        let at = now();
        // A part brings its requests and nothing else: the state line and the answers kept are
        // the final answer's.
        let mut ended = false;
        if !part {
            inner.watch.soon();
            let turns = inner.answers.entry(key.to_string()).or_default();
            let before = turns.state.clone();
            argos_core::company::update_line(&mut turns.state, text, at, conversation);
            ended = argos_core::ended::news(before.as_ref(), turns.state.as_ref());
            turns.last_at = Some(at);
            turns.without_line = if argos_core::front::last_state(text).is_some() {
                0
            } else {
                turns.without_line.saturating_add(1)
            };
            let kept = &mut turns.recent;
            kept.push_back(Answer {
                conversation: conversation.to_string(),
                text: cut(text, ANSWER_MAX),
                at,
            });
            while kept.len() > ANSWERS_KEPT {
                kept.pop_front();
            }
        }
        // An account whose Pendências are the duck-os' keeps none here (25/11: a copy he never
        // took off grew to ~1500 open, against ~70 in the duck-os).
        if elsewhere {
            if inner.pending.elsewhere(conversation) {
                self.pending_changed(&mut inner, key);
            }
        } else {
            let near = {
                let rows: Vec<(&str, &str)> = inner
                    .registry
                    .records
                    .iter()
                    .map(|r| (r.key.as_str(), r.cwd.as_str()))
                    .collect();
                let name = inner.registry.get(key).map(|r| r.name.clone());
                argos_core::pending::Near {
                    name,
                    ..argos_core::pending::near_of(
                        &rows,
                        key,
                        |folder| AskedIn::of(&table, folder),
                        Some(table.default_id()),
                    )
                }
            };
            let changes = inner
                .pending
                .arrive_among(key, conversation, text, now(), &near);
            // The rows whose list changed: this one, and the one of each request a repeat joined.
            let mut rows = vec![key.to_string()];
            for change in &changes {
                match change {
                    Change::New(id) => eprintln!("{}", event(id, "visto")),
                    Change::Joined(first) => {
                        eprintln!("{}", event(first, "repetido"));
                        if let Some(row) = inner.pending.open(first).map(|i| i.key.clone())
                            && !rows.contains(&row)
                        {
                            rows.push(row);
                        }
                    }
                    Change::Updated(_) | Change::Same => {}
                }
            }
            if changes.iter().any(|c| *c != Change::Same) {
                for row in rows {
                    self.pending_changed(&mut inner, &row);
                }
            }
        }
        if !part {
            self.front_turn(&mut inner, client, key, text);
            self.sleep_turn(&mut inner, key, text);
            if ended {
                self.tell_opener(&mut inner, read.as_ref(), key, text);
            }
        }
        // The answer also goes to its conversation's old pages, on disk, for both kinds of
        // account: the store's turn is taken before the rail is let go, so the turns land in
        // their order, and the file's IO holds only the store.
        let mut pages = lock(&self.pages);
        drop(inner);
        let who = if part { Who::Part } else { Who::Answer };
        self.pages_append(&mut pages, key, conversation, who, text, at);
        Ok(())
    }

    /// An agent saw one done. `by`, the row whose session checked it, is kept only when it is on
    /// the rail.
    pub(crate) fn pending_check(
        &self,
        id: &str,
        note: &str,
        by: Option<&str>,
    ) -> Result<Settled, String> {
        let table = self.profile_table().unwrap_or_default();
        let mut inner = lock(&self.inner);
        // Read before: a crossed line checked leaves its group, and a proof takes it or its group
        // into the fold (`Pending::check_in`); the group's rows list it until then.
        let rows = inner.pending.rows_of(id);
        let state = &mut *inner;
        let by = by.filter(|k| state.registry.get(k).is_some());
        let rail = rail(&state.registry.records, &table);
        let settled = state.pending.check_in(id, note, by, rail.rail(), now())?;
        let what = match settled {
            Settled::Left => "conferido, saiu por prova",
            Settled::Waits => "conferido, espera a confirmação",
            Settled::Stays => "conferido",
        };
        eprintln!("{}", event(id, what));
        for key in rows {
            self.pending_changed(&mut inner, &key);
        }
        Ok(settled)
    }

    /// What `gh` said of a checked task's PRs and commits, from a session's `argosd mcp`: weighed
    /// by `Pending::prove_in`, it leaves into the fold or the sentence says why not, and every row
    /// whose list had it hears it. Any client, as a check: the gates guard against carelessness.
    pub(crate) fn pending_prove(
        &self,
        id: &str,
        confirmed: &[argos_core::proof::Need],
        contradicted: &[argos_core::proof::Need],
    ) -> Result<(), String> {
        let table = self.profile_table().unwrap_or_default();
        let mut inner = lock(&self.inner);
        let rows = inner.pending.rows_of(id);
        let state = &mut *inner;
        let rail = rail(&state.registry.records, &table);
        state
            .pending
            .prove_in(id, confirmed, contradicted, rail.rail(), now())?;
        eprintln!("{}", event(id, "saiu pela prova do gh"));
        for key in rows {
            self.pending_changed(&mut inner, &key);
        }
        Ok(())
    }

    /// His "Limpar" on the fold: every row of the ones it takes off hears it.
    pub(crate) fn pending_clear(
        &self,
        client: &Client,
        asked: Credentials<'_>,
        ids: &[String],
    ) -> Result<(), String> {
        terminal::the_window(client, asked).map_err(|_| NOT_THE_WINDOW.to_string())?;
        let mut inner = lock(&self.inner);
        let rows = fold_rows(&inner.pending, ids);
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let taken = inner.pending.clear(&ids, now());
        eprintln!("argosd: {taken} pedidos limpos da dobra");
        for key in rows {
            self.pending_changed(&mut inner, &key);
        }
        Ok(())
    }

    /// Once a local day, from the Janus tick: what sat in the fold longer than
    /// `pending::FOLD_DAYS` is taken off (the duck-os's `prune`). The log says the count and the
    /// ids, never a text.
    pub(crate) fn pending_prune(&self) {
        let now = now();
        let today = (now + crate::central::utc_offset(now)).div_euclid(86_400);
        let mut inner = lock(&self.inner);
        if inner.fold_pruned == Some(today) {
            return;
        }
        inner.fold_pruned = Some(today);
        let gone = inner.pending.prune(now);
        if gone.is_empty() {
            return;
        }
        eprintln!(
            "argosd: {} pedidos saíram da dobra depois de {} dias: {}",
            gone.len(),
            pending::FOLD_DAYS,
            gone.join(" ")
        );
        for key in fold_rows(&inner.pending, &gone) {
            self.pending_changed(&mut inner, &key);
        }
    }

    /// The last answers of a row, to the client that asked: none for a row not on the rail.
    pub(crate) fn answers(&self, client: &Client, key: &str) {
        let inner = lock(&self.inner);
        let answers = if inner.registry.get(key).is_some() {
            inner
                .answers
                .get(key)
                .map(|a| a.recent.iter().cloned().collect())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        client.push(
            proto::encode(&Message::Turns {
                key: key.to_string(),
                answers,
            })
            .into(),
        );
    }

    /// The open requests of a row, to the client that asked: none for a row not on the rail.
    pub(crate) fn pending_list(&self, client: &Client, key: &str) {
        let inner = lock(&self.inner);
        client.push(self.pending_line(&inner, key));
    }

    /// The open requests of a row and, apart, every other row's of its profile on the rail
    /// (`Pending::view_in`): none for a row not on the rail. With no table of profiles, every row
    /// is the default's, as on the rail.
    fn pending_line(&self, inner: &Inner, key: &str) -> Arc<str> {
        let table = self.profile_table().unwrap_or_default();
        let view = inner
            .pending
            .view_in(key, rail(&inner.registry.records, &table).rail());
        // How the window words his answer, filled only in the message (`answer_of`).
        let worded = |items: Vec<argos_core::pending::Item>| {
            items
                .into_iter()
                .map(|i| argos_core::pending::Item {
                    answer: argos_core::pending::answer_of(&i),
                    ..i
                })
                .collect()
        };
        proto::encode(&Message::Pending {
            key: key.to_string(),
            items: worded(view.here),
            elsewhere: worded(view.elsewhere),
            cleared: view.cleared,
        })
        .into()
    }

    /// After a change to a row's requests: the file (when it may be written), every window's list
    /// of that row, then every rail, for the count.
    pub(crate) fn pending_changed(&self, inner: &mut Inner, key: &str) {
        if inner.pending_writable
            && let Err(e) = save(&self.paths.home, &inner.pending)
        {
            eprintln!("argosd: os pedidos não foram gravados ({e})");
        }
        let line = self.pending_line(inner, key);
        for c in inner.clients.iter().filter(|c| c.window.is_some()) {
            c.push(Arc::clone(&line));
        }
        self.publish(inner);
    }
}

/// The rows of the rail, each with the profile its folder is of now, the default as the default
/// whatever its id (`AskedIn`): what a list and a count of the Pendências read the profile of a
/// request kept before it kept its own by (`Pending::view_in`).
pub(crate) fn rail<'a>(records: &'a [Record], table: &ProfileTable) -> RailNow<'a> {
    RailNow {
        rows: records
            .iter()
            .map(|r| (r.key.as_str(), AskedIn::of(table, &r.cwd)))
            .collect(),
        default: table.default_id().to_string(),
    }
}

/// The rail's rows with the profile each is of now, and the id the table gives the default now
/// (`pending::Rail`).
pub(crate) struct RailNow<'a> {
    rows: Vec<(&'a str, AskedIn)>,
    default: String,
}

impl RailNow<'_> {
    pub(crate) fn rail(&self) -> Rail<'_> {
        Rail {
            rows: &self.rows,
            default: Some(&self.default),
        }
    }
}

/// The rows of the requests `ids` names, whatever their state, and of their repeats: the rows
/// whose lists the fold's change reaches.
fn fold_rows(list: &Pending, ids: &[String]) -> Vec<String> {
    let mut rows: Vec<String> = Vec::new();
    for item in list.items.iter().filter(|i| ids.contains(&i.id)) {
        for key in std::iter::once(&item.key).chain(item.repeats.iter().map(|r| &r.key)) {
            if !rows.contains(key) {
                rows.push(key.clone());
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_list_that_is_not_text_is_set_aside() {
        let home = tempfile::tempdir().unwrap();
        fs::write(home.path().join("pending.json"), [0xff, 0xfe, 0x00]).unwrap();
        let (list, writable) = load(home.path(), 100);
        assert_eq!(list, Pending::default());
        assert!(writable);
        assert!(home.path().join("pending.json.bad-100").exists());
        assert!(!home.path().join("pending.json").exists());
    }

    #[test]
    fn a_corrupt_list_that_cannot_be_set_aside_is_never_written() {
        let home = tempfile::tempdir().unwrap();
        fs::write(home.path().join("pending.json"), "not json").unwrap();
        // Where it would go is a folder with something in it: the rename fails, as root too.
        let aside = home.path().join("pending.json.bad-100");
        fs::create_dir(&aside).unwrap();
        fs::write(aside.join("x"), "x").unwrap();
        let (_, writable) = load(home.path(), 100);
        assert!(!writable);
        assert_eq!(
            fs::read_to_string(home.path().join("pending.json")).unwrap(),
            "not json"
        );
    }

    fn a_list(home: &Path) -> (Vec<String>, Vec<u8>) {
        let mut p = Pending::default();
        let ids = ["Rodar o roteiro.", "Ler a amostra."]
            .iter()
            .map(|t| {
                p.see(
                    Seen {
                        key: "k1".into(),
                        conversation: Some("c-inventada".into()),
                        kind: argos_core::pending::Kind::Task,
                        title: (*t).into(),
                        body: String::new(),
                        commands: vec![],
                        profile: None,
                        name: None,
                    },
                    100,
                )
                .id()
            })
            .collect();
        save(home, &p).unwrap();
        (ids, fs::read(home.join("pending.json")).unwrap())
    }

    fn named(ids: &[&str]) -> SweepList {
        SweepList {
            note: "tirado na limpeza".into(),
            ids: ids.iter().map(|s| s.to_string()).collect(),
        }
    }

    // 25/11/2026 19:40 UTC, at -3 h.
    const NOW: i64 = 1_795_635_600;
    const OFFSET: i64 = -10_800;

    #[test]
    fn a_sweep_keeps_the_list_of_before_and_takes_off_only_what_it_names() {
        let home = tempfile::tempdir().unwrap();
        let (ids, before) = a_list(home.path());
        let line = sweep(
            home.path(),
            &named(&[&ids[0], "0123456789abcdef"]),
            NOW,
            OFFSET,
        )
        .unwrap();
        let aside = home.path().join("pending.json.antes-25-11");
        assert_eq!(
            line,
            format!(
                "Pendências do Argos: 2 abertos antes, 1 tirados, 0 já tirados, 1 que a lista não tem; 1 abertos depois. A lista de antes ficou em {}.",
                aside.display()
            )
        );
        assert_eq!(fs::read(&aside).unwrap(), before);
        assert_eq!(
            fs::metadata(&aside).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let (after, _) = load(home.path(), NOW);
        assert_eq!(after.items.len(), 2);
        assert!(after.open(&ids[0]).is_none());
        assert!(after.open(&ids[1]).is_some());
        assert_eq!(after.items[0].note.as_deref(), Some("tirado na limpeza"));
    }

    #[test]
    fn a_sweep_is_refused_while_the_socket_answers() {
        let home = tempfile::tempdir().unwrap();
        let (ids, before) = a_list(home.path());
        let _up = std::os::unix::net::UnixListener::bind(home.path().join("argosd.sock")).unwrap();
        assert_eq!(
            sweep(home.path(), &named(&[&ids[0]]), NOW, OFFSET),
            Err(SWEEP_ALIVE.into())
        );
        assert_eq!(fs::read(home.path().join("pending.json")).unwrap(), before);
        assert!(!home.path().join("pending.json.antes-25-11").exists());
    }

    #[test]
    fn a_socket_file_nobody_listens_on_does_not_stop_a_sweep() {
        let home = tempfile::tempdir().unwrap();
        let (ids, _) = a_list(home.path());
        drop(std::os::unix::net::UnixListener::bind(home.path().join("argosd.sock")).unwrap());
        assert!(sweep(home.path(), &named(&[&ids[0]]), NOW, OFFSET).is_ok());
    }

    #[test]
    fn a_sweep_never_writes_over_a_copy_of_before() {
        let home = tempfile::tempdir().unwrap();
        let (ids, before) = a_list(home.path());
        fs::write(
            home.path().join("pending.json.antes-25-11"),
            "the first copy",
        )
        .unwrap();
        let refused = sweep(home.path(), &named(&[&ids[0]]), NOW, OFFSET).unwrap_err();
        assert!(refused.starts_with("Já existe "), "{refused}");
        assert_eq!(fs::read(home.path().join("pending.json")).unwrap(), before);
        assert_eq!(
            fs::read_to_string(home.path().join("pending.json.antes-25-11")).unwrap(),
            "the first copy"
        );
    }

    #[test]
    fn a_sweep_leaves_a_file_that_is_not_a_list_and_says_when_there_is_none() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(
            sweep(home.path(), &named(&[]), NOW, OFFSET),
            Err(SWEEP_NO_LIST.into())
        );
        fs::write(home.path().join("pending.json"), "not json").unwrap();
        assert_eq!(
            sweep(home.path(), &named(&[]), NOW, OFFSET),
            Err(SWEEP_NOT_A_LIST.into())
        );
        assert_eq!(
            fs::read_to_string(home.path().join("pending.json")).unwrap(),
            "not json"
        );
        assert!(!home.path().join("pending.json.antes-25-11").exists());
    }

    #[test]
    fn the_log_line_has_the_id_and_nothing_of_the_text() {
        assert_eq!(
            event("0123456789abcdef", "visto"),
            "argosd: pedido 0123456789abcdef visto"
        );
    }
}
