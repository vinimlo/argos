//! What a window asks of a session that already exists: resume it, rename it, end it, take it
//! off the rail; and what a program asks: a slash command typed into it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use argos_core::background::{Hold, claude_homes, followed};
use argos_core::command;
use argos_core::conversation;
use argos_core::janus::{Activity, left_by};
use argos_core::launch::Launch;
use argos_core::pause;
use argos_core::registry::{Record, RegistryError};
use argos_core::terminal::RUNNING;
use argos_core::waves;

use crate::central::now_ms;
use crate::server::{Daemon, Inner, OPEN_OUTSIDE, now};
use crate::session::lock;
use crate::terminal::{hang_up, running};
use crate::transcript::written;
use crate::worker_stop::{gave_up, hold_of, short};

/// A rename while a question or a permission waits on him: what argos types would answer it.
pub const ASKING: &str = "A sessão espera uma resposta sua; responda antes de renomear.";
/// A rename before the program drew its input box.
pub const STARTING: &str = "A sessão ainda está abrindo; tente de novo em um instante.";
pub const NO_CONVERSATION: &str = "Essa sessão não chegou a ter conversa para retomar.";
/// A rename while the input box may hold his draft: `/rename` would join it.
pub const DRAFT: &str = "A sessão pode ter texto digitado; envie ou apague antes de renomear.";

pub(crate) fn missing_folder(cwd: &str) -> String {
    format!("A pasta não existe mais: {cwd}")
}

/// The reply to "retomar" of a line whose conversation runs in Claude Code's background: no
/// window of his is open on it, so the way to close it is the `claude stop` (it keeps the
/// conversation).
pub fn in_background(short: &str) -> String {
    format!(
        "Essa conversa segue no fundo do Claude Code; pare-a com `claude stop {short}` (a conversa fica) antes de retomar."
    )
}

fn message(e: RegistryError) -> String {
    e.message().to_string()
}

fn record(inner: &Inner, key: &str) -> Result<Record, String> {
    inner
        .registry
        .get(key)
        .cloned()
        .ok_or_else(|| message(RegistryError::Unknown))
}

impl Daemon {
    /// At its prompt with nothing asked: what runs behind it does not take the prompt.
    fn at_rest(inner: &Inner, key: &str) -> bool {
        matches!(
            inner.activity.get(key),
            Some((Activity::Idle | Activity::Background, _))
        )
    }

    /// A closed session opens again in its folder, with its key, number and name, resuming its
    /// conversation. One whose Claude Code of argos's last life is still alive (shutting down
    /// after a restart, or moved into Claude Code's own background process) is marked arriving
    /// instead: it opens by itself once that one is gone.
    pub(crate) fn resume(&self, key: &str) -> Result<(), String> {
        let mut inner = lock(&self.inner);
        // His click on a row in the queue opens it now, ahead of the waves.
        inner.waves.take(key);
        let r = record(&inner, key)?;
        if r.closed_at.is_none() {
            return Err(message(RegistryError::NotClosed));
        }
        let Some(id) = r.claude_session_id.as_deref() else {
            return Err(NO_CONVERSATION.into());
        };
        // Its own conversation left in Claude Code's background, with no window of his on it
        // (30/11). The central's worker argos stops, and the central opens on that conversation
        // once it is gone. Any other line's he may have sent there on purpose: a "Retomar todas"
        // never stops it, and the reply names the `claude stop` that is his.
        if let Hold::Stop(ids) = hold_of(&inner, &r) {
            let to = followed(&inner.forks, &r.cwd, id).to_string();
            if !r.central {
                return Err(in_background(&short(&to)));
            }
            self.stop_workers(&mut inner, &r, &ids);
            if let Some(short) = gave_up(&inner, &ids) {
                return Err(crate::central::central_stop_failed(&short));
            }
            let closed = r.closed_at.unwrap_or_else(now);
            inner.registry.arrive(key, &to, closed).map_err(message)?;
            eprintln!(
                "argosd: sessão {} volta quando a conversa dela sair do fundo do Claude Code ({})",
                r.number, r.name
            );
            self.changed(&mut inner);
            return Ok(());
        }
        if let Some(elsewhere) = inner.outside.get(id) {
            if r.central || !left_by(elsewhere, key) {
                return Err(OPEN_OUTSIDE.into());
            }
            let closed = r.closed_at.unwrap_or_else(now);
            inner.registry.arrive(key, id, closed).map_err(message)?;
            eprintln!(
                "argosd: sessão {} volta quando a de antes fechar ({})",
                r.number, r.name
            );
            self.changed(&mut inner);
            return Ok(());
        }
        if !Path::new(&r.cwd).is_dir() {
            return Err(missing_folder(&r.cwd));
        }
        if r.central
            && let Some(why) = self.central_blocked(&inner, &r)
        {
            // One central of a profile at a time, as `plugins/leitura/bin/central` keeps it.
            return Err(why);
        }
        inner.registry.reopen(key).map_err(message)?;
        let role = if r.central {
            self.profile_table()
                .and_then(|t| self.role_of(t.of(&r.cwd)))
        } else {
            None
        };
        let launch = if r.central {
            Launch::CentralResume {
                claude_session_id: id,
                role: role.as_deref(),
            }
        } else {
            Launch::Resume {
                claude_session_id: id,
                name: &r.name,
                auto_title: r.auto_title,
            }
        };
        if let Err(e) = self.launch(&mut inner, key, &launch, &r.cwd, r.central) {
            // A sleeping row that did not open sleeps on (review of #145): its messages wait for
            // the next wake, and nothing it held is lost.
            if let Some(back) = inner.registry.records.iter_mut().find(|x| x.key == key) {
                back.closed_at = r.closed_at;
                back.asleep = r.asleep;
                back.paused = r.paused;
            }
            return Err(e);
        }
        // A row the pause closed, opened by his "retomar": it leaves the pause.
        self.pause_left(&mut inner, key);
        eprintln!("argosd: sessão {} retomada ({})", r.number, r.name);
        self.changed(&mut inner);
        Ok(())
    }

    /// Every closed session the restart this life began with closed (`Record::back`) that has a
    /// conversation and its folder, into the queue of the waves (on 01/12, 23:04, 31 rows of
    /// older restarts came with the ones of the last). The others it leaves out it counts, and
    /// keeps as an offer whose id the reply carries: a second request that sends that id back
    /// brings them too, only while they are still those rows, of that profile, in this life
    /// (`waves::older_answers`); any other answer brings nothing and hears why. No error when
    /// there is none; a session that does not open is named in the log, and the others still
    /// open. A session whose id no account wrote down (closed before its first message: every
    /// session has an id from birth) stays closed, and its own "retomar" is still there.
    pub(crate) fn resume_all(
        &self,
        profile: Option<&str>,
        older: Option<&str>,
    ) -> Result<(usize, Option<String>), String> {
        let table = self.profile_table().unwrap_or_default();
        let accounts = self.claude_accounts();
        let written_down = |id: &String| written(&accounts, id) != Some(false);
        let (keys, left, offer) = {
            let mut guard = lock(&self.inner);
            let inner = &mut *guard;
            let rows: Vec<(String, bool)> = inner
                .registry
                .records
                .iter()
                .filter(|r| {
                    r.closed_at.is_some()
                        && !r.arriving
                        // A sleeping row stays asleep: it wakes on its own (`sleep`); a row the
                        // pause closed comes back with the resume.
                        && !r.asleep
                        && !r.paused
                        && profile.is_none_or(|p| table.of(&r.cwd) == p)
                        && r.claude_session_id.as_ref().is_some_and(|id| {
                            inner
                                .outside
                                .get(id)
                                .is_none_or(|elsewhere| !r.central && left_by(elsewhere, &r.key))
                        })
                        && r.claude_session_id.as_ref().is_some_and(written_down)
                        && Path::new(&r.cwd).is_dir()
                        && (!r.central || self.central_blocked(inner, r).is_none())
                })
                .map(|r| (r.key.clone(), r.back))
                .collect();
            let mut others: Vec<String> = rows
                .iter()
                .filter(|(_, back)| !back)
                .map(|(key, _)| key.clone())
                .collect();
            others.sort();
            let kept = inner.waves.older_offer.take();
            let answered = match older {
                None => false,
                Some(asked) if waves::older_answers(kept.as_ref(), asked, profile, &others) => true,
                Some(_) => return Err(waves::OLDER_CHANGED.to_string()),
            };
            let keys: Vec<String> = rows
                .iter()
                .filter(|(_, back)| waves::resume_all_takes(*back, answered))
                .map(|(key, _)| key.clone())
                .collect();
            let left = rows.len() - keys.len();
            let offer = (left > 0).then(|| {
                inner.waves.offers += 1;
                let id = format!("{}-{}", now_ms(), inner.waves.offers);
                inner.waves.older_offer = Some(waves::OlderOffer {
                    id: id.clone(),
                    profile: profile.map(str::to_string),
                    keys: others,
                });
                id
            });
            (keys, left, offer)
        };
        // In waves, not all at once: on 25/11 it spawned 14 Claude Codes in one second, and the
        // Mac paged for 26 minutes (`waves`).
        self.queue_resumes(keys);
        Ok((left, offer))
    }

    /// At a Janus tick: the conversation ids of closed rows that are due (`conversation::due`)
    /// are looked up in the accounts outside the lock, and the rail goes out again when one
    /// changed. Nothing to read (no `projects` folder anywhere) leaves the ids unknown.
    pub(crate) fn look_up_conversations(&self) {
        let t = now();
        let due: Vec<String> = {
            let mut inner = lock(&self.inner);
            // An id whose row left the rail is forgotten.
            let ids: HashSet<String> = inner
                .registry
                .records
                .iter()
                .filter_map(|r| r.claude_session_id.clone())
                .collect();
            inner.conversations.retain(|id, _| ids.contains(id));
            inner
                .registry
                .records
                .iter()
                .filter(|r| r.closed_at.is_some())
                .filter_map(|r| r.claude_session_id.clone())
                .filter(|id| conversation::due(inner.conversations.get(id).copied(), t))
                .collect()
        };
        if due.is_empty() {
            return;
        }
        let accounts = self.claude_accounts();
        let found: Vec<(String, bool)> = due
            .into_iter()
            .filter_map(|id| written(&accounts, &id).map(|w| (id, w)))
            .collect();
        if found.is_empty() {
            return;
        }
        let mut inner = lock(&self.inner);
        let mut changed = false;
        for (id, written) in found {
            let before = inner.conversations.get(&id).map(|k| k.written);
            changed |= before != Some(written);
            inner
                .conversations
                .insert(id, conversation::Known { written, at: t });
        }
        if changed {
            self.publish(&mut inner);
        }
    }

    /// The Claude Code accounts a conversation can be written in (`accounts`).
    pub(crate) fn claude_accounts(&self) -> Vec<PathBuf> {
        accounts(&self.paths.home, &self.paths.user_home)
    }

    /// An open session is renamed with its input box empty, at rest or mid-turn (Claude Code runs
    /// `/rename` at once), never while a question or a permission waits on him: argos types
    /// `/rename <name>` into it, and the registry takes the name at once. A closed one takes it
    /// in the registry, and its resume gives it to Claude Code (`-n`).
    pub(crate) fn rename(&self, key: &str, name: &str) -> Result<(), String> {
        let mut inner = lock(&self.inner);
        let r = record(&inner, key)?;
        if r.closed_at.is_none() && inner.is_paused(key) {
            return Err(pause::PAUSED.into());
        }
        let session = if r.closed_at.is_none() {
            let activity = inner.activity.get(key).cloned();
            let typed = match activity.unwrap_or((self.no_record(&inner, key), None)) {
                (Activity::Idle | Activity::Background | Activity::Working, _) => true,
                // a turn that failed leaves the box as it was, with nothing asked
                (Activity::Waiting, Some(why)) if why == "failed" => true,
                (Activity::Waiting, _) => return Err(ASKING.into()),
                (Activity::Starting, _) => return Err(STARTING.into()),
                // nothing says what its screen shows: the name goes to the rail, nothing is typed
                (Activity::Unknown, _) => false,
            };
            let session = inner.sessions.get(key).cloned().filter(|_| typed);
            if session.as_ref().is_some_and(|s| !s.box_empty()) {
                return Err(DRAFT.into());
            }
            session
        } else {
            None
        };
        inner.registry.rename(key, name).map_err(message)?;
        if let Some(session) = session
            && !session.type_command(&format!("/rename {name}"))
            && session.is_open()
        {
            // He typed between the check and the command: nothing went in, the name stays.
            let _ = inner.registry.rename(key, &r.name);
            return Err(DRAFT.into());
        }
        eprintln!(
            "argosd: sessão {} renomeada ({} → {name})",
            r.number, r.name
        );
        self.changed(&mut inner);
        Ok(())
    }

    /// A slash command a program types into an open session (the quota governor's `/effort
    /// high`): the rule of `argos_core::command`, then the empty box, which `type_command` checks
    /// as it writes. The state is read under the daemon's lock, held until the command is queued,
    /// so Janus cannot move it in between. The command is no event of the session: not logged.
    pub(crate) fn command(&self, key: &str, text: &str) -> Result<(), String> {
        if let Some(why) = command::text_refusal(text) {
            return Err(why.into());
        }
        let inner = lock(&self.inner);
        let r = record(&inner, key)?;
        if r.closed_at.is_none() && inner.is_paused(key) {
            return Err(pause::PAUSED.into());
        }
        let activity = r.closed_at.is_none().then(|| {
            inner
                .activity
                .get(key)
                .map_or_else(|| self.no_record(&inner, key), |(a, _)| *a)
        });
        if let Some(why) = command::state_refusal(activity) {
            return Err(why.into());
        }
        match inner.sessions.get(key) {
            Some(session) if session.type_command(text) => Ok(()),
            Some(session) if session.is_open() => Err(command::DRAFT.into()),
            _ => Err(command::CLOSED.into()),
        }
    }

    /// At rest with the input box empty, argos types `/exit`; otherwise the process is ended (an
    /// `/exit` after his draft would be one prompt). The window asked for the confirmation. A
    /// closed session is already ended.
    pub(crate) fn end(&self, key: &str, force: bool) -> Result<(), String> {
        let mut inner = lock(&self.inner);
        let r = record(&inner, key)?;
        if r.closed_at.is_some() {
            return Ok(());
        }
        // A paused row ends only with his force, and then goes on first: the hang-up of a stopped
        // process would only wait.
        if inner.is_paused(key) {
            if !force {
                return Err(pause::PAUSED.into());
            }
            self.pause_release(&mut inner, key);
        }
        let Some(session) = inner.sessions.get(key).cloned() else {
            return Ok(());
        };
        let at_rest = Self::at_rest(&inner, key);
        drop(inner);
        if force || !(at_rest && session.type_command("/exit")) {
            session.kill();
        }
        Ok(())
    }

    /// A session takes a new place on the rail.
    pub(crate) fn reorder(&self, key: &str, before: Option<&str>) -> Result<(), String> {
        let mut inner = lock(&self.inner);
        inner.registry.move_before(key, before).map_err(message)?;
        self.changed(&mut inner);
        Ok(())
    }

    /// A closed session leaves the rail, and its screen and its column terminal go with it (the
    /// shell is hung up, never dropped: `terminal::hang_up`). The central never leaves. A row
    /// whose terminal runs a command at this instant leaves only with `force`, and without it
    /// nothing changes (`RUNNING`): what the registry refuses is said first, and the terminal is
    /// asked only of a row that would leave.
    pub(crate) fn dismiss(&self, key: &str, force: bool) -> Result<(usize, Vec<String>), String> {
        // Read before the lock, for the messages that go back (`return_left`).
        let table = self.profile_table().unwrap_or_default();
        let mut inner = lock(&self.inner);
        let r = record(&inner, key)?;
        let gone = self.central_gone(&r);
        inner.registry.can_dismiss(key, gone).map_err(message)?;
        if !force && running(&inner.terminals, key) {
            return Err(RUNNING.into());
        }
        inner.registry.dismiss(key, gone).map_err(message)?;
        inner.sessions.remove(key);
        inner.activity.remove(key);
        inner.title_seen.remove(key);
        hang_up(&inner.terminals, key);
        let mail = self.return_left(&mut inner, &table, &r);
        self.sleep_forget(&mut inner, key);
        self.pages_forget(&inner, key, r.claude_session_id.as_deref());
        eprintln!("argosd: sessão {} tirada do trilho ({})", r.number, r.name);
        self.changed(&mut inner);
        Ok(mail)
    }
}

/// The Claude Code accounts a conversation can be written in: each `claude` folder of the
/// profile table, and `~/.claude`, where the shell's `claude` writes with no profile. `home` is
/// argos's, `user_home` his.
pub(crate) fn accounts(home: &Path, user_home: &Path) -> Vec<PathBuf> {
    let table = crate::profiles::read(home, user_home, now()).table;
    let mut accounts: Vec<PathBuf> = table
        .as_deref()
        .map(claude_homes)
        .unwrap_or_default()
        .into_iter()
        .map(PathBuf::from)
        .collect();
    let default = user_home.join(".claude");
    if !accounts.contains(&default) {
        accounts.push(default);
    }
    accounts
}
