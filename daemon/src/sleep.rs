//! Idle sessions sleep (`argos_core::sleep`). At each Janus tick a row that rests for three hours,
//! with nothing that keeps it awake, gets `/exit` typed at its prompt; when its process exits the
//! row is closed and asleep, keeps its front, and wakes through the waves. Which rows last said
//! `espera: ele` is kept on disk, `home/waiting.json`, keys only and never the line, so a restart
//! does not forget it.

use crate::platform::Conn;
use crate::platform::PrivateMode;
use std::collections::{BTreeSet, HashMap};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use argos_core::janus::Activity;
use argos_core::sleep::{self, Late, NOT_ASLEEP, Posts, Row};

use crate::server::{Client, Daemon, Inner, now};
use crate::session::{Session, lock};
use crate::terminal;

/// `{"v":1,"waiting":["<key>",…]}`: the keys only.
fn parse(text: &str) -> Result<BTreeSet<String>, String> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if v.get("v").and_then(serde_json::Value::as_u64) != Some(1) {
        return Err("versão".into());
    }
    v.get("waiting")
        .and_then(serde_json::Value::as_array)
        .ok_or("sem waiting")?
        .iter()
        .map(|k| {
            k.as_str()
                .map(str::to_string)
                .ok_or_else(|| "chave".to_string())
        })
        .collect()
}

#[derive(Default)]
pub(crate) struct Sleep {
    /// The rows whose last state line said `espera: ele`.
    waiting: BTreeSet<String>,
    /// Whether `waiting.json` may be written: not when it was there and could not be read.
    writable: bool,
    /// The rows told `/exit` to sleep, and when (Unix seconds).
    going: HashMap<String, i64>,
}

fn path(home: &Path) -> PathBuf {
    home.join("waiting.json")
}

impl Sleep {
    /// From `home`: empty and writable with no file; one that does not read is set aside as
    /// `waiting.json.bad-<unix>`; one that cannot be read stays and is never written over.
    pub(crate) fn load(home: &Path, now: i64) -> Sleep {
        let file = path(home);
        let text = match fs::read(&file) {
            Ok(bytes) => String::from_utf8(bytes).map_err(|e| e.to_string()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Sleep {
                    writable: true,
                    ..Sleep::default()
                };
            }
            Err(e) => {
                eprintln!("argosd: as esperas não abriram ({e}); o arquivo fica onde está");
                return Sleep::default();
            }
        };
        match text.and_then(|t| parse(&t)) {
            Ok(waiting) => Sleep {
                waiting,
                writable: true,
                ..Sleep::default()
            },
            Err(_) => {
                let aside = home.join(format!("waiting.json.bad-{now}"));
                let writable = fs::rename(&file, &aside).is_ok();
                if writable {
                    eprintln!(
                        "argosd: as esperas não leram; ficaram em {}",
                        aside.display()
                    );
                } else {
                    eprintln!("argosd: as esperas não leram e não saíram do lugar");
                }
                Sleep {
                    writable,
                    ..Sleep::default()
                }
            }
        }
    }

    fn save(&self, home: &Path) {
        if !self.writable {
            return;
        }
        let write = || -> io::Result<()> {
            let tmp = home.join("waiting.json.tmp");
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .private_mode(0o600)
                .open(&tmp)?;
            let text = serde_json::json!({"v": 1, "waiting": self.waiting}).to_string();
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            drop(file);
            crate::platform::set_mode(&tmp, 0o600)?;
            fs::rename(&tmp, path(home))?;
            crate::platform::sync_dir(home)
        };
        if let Err(e) = write() {
            eprintln!("argosd: as esperas não foram gravadas ({e})");
        }
    }

    /// Whether the row's last state line said `espera: ele`.
    pub(crate) fn waits(&self, key: &str) -> bool {
        self.waiting.contains(key)
    }

    /// The row was told `/exit` to sleep: its exit makes it asleep.
    pub(crate) fn exiting(&mut self, key: &str) -> bool {
        self.going.remove(key).is_some()
    }
}

impl Daemon {
    /// A row's accepted turn: a state line says whether it waits on him now; `igual` and a turn
    /// with no line keep what it said before.
    pub(crate) fn sleep_turn(&self, inner: &mut Inner, key: &str, text: &str) {
        let Some(line) = argos_core::company::line(text, now()) else {
            return;
        };
        let waits = line.wait.as_deref().is_some_and(|w| w.trim() == "ele");
        let changed = if waits {
            inner.sleep.waiting.insert(key.to_string())
        } else {
            inner.sleep.waiting.remove(key)
        };
        if changed {
            inner.sleep.save(&self.paths.home);
        }
    }

    /// A row left the rail: nothing of it stays (review of #143: `born` and `born_ms` too).
    pub(crate) fn sleep_forget(&self, inner: &mut Inner, key: &str) -> usize {
        inner.sleep.going.remove(key);
        inner.born.remove(key);
        inner.waves.forget(key);
        if inner.sleep.waiting.remove(key) {
            inner.sleep.save(&self.paths.home);
        }
        self.pause_forget(inner, key);
        self.mail_forget(inner, key)
    }

    /// Puts to sleep the rows the rule says, and ends one told `/exit` that did not close.
    pub(crate) fn sleep_idle(&self) {
        let Some(after) = self.paths.sleep_after_secs else {
            return;
        };
        let t = now();
        let candidates: Vec<(String, String)> = {
            let inner = lock(&self.inner);
            inner
                .registry
                .records
                .iter()
                .filter(|r| r.closed_at.is_none() && !r.central)
                .filter(|r| !inner.sleep.going.contains_key(&r.key))
                // A paused row is the pause's: it sleeps after the resume, if it rests.
                .filter(|r| !inner.is_paused(&r.key))
                // A row with a message waiting stays awake until it gets it.
                .filter(|r| {
                    !inner.mail.waits_awake(
                        &r.key,
                        crate::server::now(),
                        r.claude_session_id.as_deref(),
                    )
                })
                .filter_map(|r| {
                    let session = inner.sessions.get(&r.key)?;
                    let row = self.sleep_row(&inner, &r.key, session, false);
                    sleep::sleeps_after(&row, t, after).then(|| (r.key.clone(), r.name.clone()))
                })
                .collect()
        };
        // Read only when a row would sleep. A file that does not read keeps every row awake.
        let file = if candidates.is_empty() {
            None
        } else {
            Some(self.company_file())
        };
        for (key, name) in candidates {
            let posts = match &file {
                Some(Ok(Some(text))) => Posts::Known(text),
                Some(Ok(None)) | None => Posts::NoCompany,
                Some(Err(())) => Posts::Unreadable,
            };
            if sleep::is_post(&posts, &name) {
                continue;
            }
            let mut inner = lock(&self.inner);
            let Some(session) = inner.sessions.get(&key).cloned() else {
                continue;
            };
            // Asked again under the lock that types: nothing moved in between.
            let current = inner
                .registry
                .get(&key)
                .and_then(|r| r.claude_session_id.clone());
            if inner
                .mail
                .waits_awake(&key, crate::server::now(), current.as_deref())
                || inner.is_paused(&key)
                || !sleep::sleeps_after(
                    &self.sleep_row(&inner, &key, &session, false),
                    now(),
                    after,
                )
            {
                continue;
            }
            inner.sleep.going.insert(key.clone(), t);
            if session.type_command("/exit") {
                if let Some(r) = inner.registry.get(&key) {
                    eprintln!("argosd: sessão {} vai dormir ({})", r.number, r.name);
                }
            } else {
                inner.sleep.going.remove(&key);
            }
        }
        let late: Vec<Arc<Session>> = {
            let mut inner = lock(&self.inner);
            let mut spared = Vec::new();
            let mut late = Vec::new();
            for (key, at) in &inner.sleep.going {
                let Some(session) = inner.sessions.get(key).filter(|s| s.is_open()) else {
                    continue;
                };
                if inner.is_paused(key) {
                    continue;
                }
                // His key since the `/exit`: he is back, and it is not killed (review of #145).
                let working = matches!(inner.activity.get(key), Some((Activity::Working, _)));
                match sleep::late(*at, t, session.last_input(), working) {
                    Late::Wait => {}
                    Late::End => late.push(session.clone()),
                    Late::Spare => spared.push(key.clone()),
                }
            }
            for key in spared {
                inner.sleep.going.remove(&key);
                if let Some(r) = inner.registry.get(&key) {
                    eprintln!("argosd: sessão {} ficou acordada ({})", r.number, r.name);
                }
            }
            late
        };
        for session in late {
            session.kill();
        }
    }

    /// The perfis company file: none, its text when it reads, or `Err` when it is there and does
    /// not read (or cannot be read), and who holds a post is not known.
    fn company_file(&self) -> Result<Option<String>, ()> {
        let file = self.paths.user_home.join(".config/perfis/empresa.json");
        match fs::read_to_string(&file) {
            Ok(text) if argos_core::company::reads_well(&text) => Ok(Some(text)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            _ => Err(()),
        }
    }

    pub(crate) fn sleep_row(&self, inner: &Inner, key: &str, session: &Session, post: bool) -> Row {
        Row {
            central: false,
            post,
            activity: inner.activity.get(key).map(|(a, _)| *a),
            since: inner.since.get(key).copied(),
            last_input: session.last_input(),
            born: inner.born.get(key).copied(),
            waits_on_him: inner.sleep.waits(key),
            forked: inner.forked.contains(key),
            terminal_busy: terminal::running(&inner.terminals, key),
            box_empty: session.box_empty(),
        }
    }

    /// `argos_wake`: a sleeping row of its profile, asked by the session `by` from inside itself,
    /// goes into the queue of the waves.
    pub(crate) fn wake(
        &self,
        client: &Client,
        fd: Conn<'_>,
        key: &str,
        by: &str,
    ) -> Result<(), String> {
        self.reaching(client, fd, key, by)?;
        let asleep = {
            let inner = lock(&self.inner);
            inner
                .registry
                .get(key)
                .map(|r| r.asleep && r.closed_at.is_some())
        };
        match asleep {
            None => Err(argos_core::registry::RegistryError::Unknown
                .message()
                .into()),
            Some(false) => Err(NOT_ASLEEP.into()),
            Some(true) => {
                self.queue_calls(vec![key.to_string()]);
                Ok(())
            }
        }
    }

    /// `argos_unqueue`: a row of its profile waiting in the queue of the waves, asked by the
    /// session `by` from inside itself, leaves it and stays closed on the rail, with what was
    /// kept for it.
    pub(crate) fn unqueue(
        &self,
        client: &Client,
        fd: Conn<'_>,
        key: &str,
        by: &str,
    ) -> Result<(), String> {
        self.reaching(client, fd, key, by)?;
        let mut inner = lock(&self.inner);
        let r = inner
            .registry
            .get(key)
            .cloned()
            .ok_or(argos_core::registry::RegistryError::Unknown.message())?;
        if r.central {
            return Err(argos_core::queue::CENTRAL_STAYS.into());
        }
        if r.closed_at.is_none() || !inner.waves.take(key) {
            return Err(argos_core::queue::not_queued(&r.name));
        }
        inner
            .registry
            .unqueue(key)
            .map_err(|e| e.message().to_string())?;
        eprintln!("argosd: sessão {} saiu da fila das ondas", r.number);
        self.changed(&mut inner);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn the_waiting_rows_survive_a_restart_and_a_bad_file_goes_aside() {
        let dir = std::env::temp_dir().join(format!("argos-sleep-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut s = Sleep::load(&dir, 1);
        assert!(s.writable && !s.waits("k"));
        s.waiting.insert("k".into());
        s.save(&dir);
        let mode = fs::metadata(path(&dir)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert!(!fs::read_to_string(path(&dir)).unwrap().contains("espera"));
        assert!(Sleep::load(&dir, 2).waits("k"));
        fs::write(path(&dir), "não é json").unwrap();
        let back = Sleep::load(&dir, 3);
        assert!(back.writable && !back.waits("k"));
        assert!(dir.join("waiting.json.bad-3").exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
