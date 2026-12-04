//! The registry of the sessions the rail shows: who they are, their number, their folder, the
//! Claude Code conversation they are linked to and when they closed.

use serde::{Deserialize, Serialize};

use crate::launch::is_session_id;
pub use crate::name::NameError;
use crate::name::validate_name;

/// A closed session stays on the rail this long (7 days), unless the person takes it off.
pub const RETENTION_SECS: i64 = 604_800;
/// The central's number; every other session takes the smallest free one from 2.
pub const CENTRAL_NUMBER: u8 = 1;
pub const MAX_NUMBER: u8 = 99;

/// The version of `sessions.json` this registry reads and writes.
const FILE_VERSION: u32 = 1;
/// A row closed this long (2 min) before argosd started was closed by the restart: the drain's
/// ceiling (`drain::DRAIN_MAX_MS`, 60 s), then the bootout and the bootstrap. The drain of an
/// earlier argosd leaves no mark of its own, so the closing time is what tells.
pub const RESTART_BACK_SECS: i64 = 120;
const CENTRAL_NAME: &str = "central";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Record {
    pub key: String,
    pub number: u8,
    pub name: String,
    pub cwd: String,
    pub central: bool,
    pub claude_session_id: Option<String>,
    pub created_at: i64,
    pub closed_at: Option<i64>,
    /// A conversation still open outside argos: the record waits, closed, and the background
    /// process opens it once the outside one is gone.
    #[serde(default)]
    pub arriving: bool,
    /// The folders it works in beyond `cwd` (`launch::extra_folders`): they go to Claude Code at
    /// every birth, a resume included. Written only when there is one, so a file without them
    /// reads and writes as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
    /// The company post whose task this session is (`company`): set when a post's occupant or one
    /// of its tasks opened it, or by him from the window. Written only when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post: Option<String>,
    /// Closed because it slept (`sleep`): it wakes on his click or `argos_wake`, and "Retomar
    /// todas" leaves it. Written only when it sleeps.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asleep: bool,
    /// The key of the session that opened this row with a prompt (livro de pedidos): its first
    /// message is that session's, not his. Written only when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened_by: Option<String>,
    /// Closed at rest by a pause that holds (`pause`): the resume brings it back through the
    /// waves, and "Retomar todas" and `argos_wake` leave it. Written only while it is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    /// Closed by the restart this life began with (`after_restart`): its way back does not wait
    /// for the awake (`queue::AWAKE_MAX`). Never written: each life reads it from the closing
    /// times; it ends when the row opens again.
    #[serde(skip)]
    pub back: bool,
    /// The words the rail shows for it, from the title Claude Code gave its conversation
    /// (`title::label_from_title`); none for a row he named. Written only when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Born with no name, so Claude Code titles its conversation from the first prompt: it is
    /// born and resumed without `-n` until `adopt_title` takes the title. Written only while it waits.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_title: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistryError {
    Name(NameError),
    Taken,
    Unknown,
    NotClosed,
    Central,
    CentralFirst,
    Full,
    OnRail,
    BadConversation,
}

impl RegistryError {
    pub fn message(&self) -> &'static str {
        match self {
            RegistryError::Name(e) => e.message(),
            RegistryError::Taken => "Já existe uma sessão com esse nome.",
            RegistryError::Unknown => "Essa sessão não existe mais.",
            RegistryError::NotClosed => "A sessão está aberta.",
            RegistryError::Central => "A central não sai do trilho.",
            RegistryError::CentralFirst => "A central fica no primeiro lugar.",
            RegistryError::Full => "O trilho está cheio: tire uma sessão fechada.",
            RegistryError::OnRail => "Essa conversa já está no trilho.",
            RegistryError::BadConversation => "Esse id de conversa não é válido.",
        }
    }
}

#[derive(Serialize)]
struct FileOut<'a> {
    v: u32,
    sessions: &'a [Record],
}

#[derive(Deserialize)]
struct FileIn {
    v: u32,
    sessions: Vec<Record>,
}

/// The sessions on the rail. A name is unique among all of them, open or closed, so a resume
/// never duplicates one; to reuse a name, the closed session leaves the rail first.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Registry {
    pub records: Vec<Record>,
}

impl Registry {
    fn position(&self, key: &str) -> Option<usize> {
        self.records.iter().position(|r| r.key == key)
    }

    fn name_taken(&self, name: &str, except_key: Option<&str>) -> bool {
        self.records
            .iter()
            .any(|r| r.name == name && Some(r.key.as_str()) != except_key)
    }

    /// A new open session, with the smallest free number from 2 to 99.
    pub fn add(
        &mut self,
        key: String,
        name: &str,
        cwd: &str,
        now: i64,
    ) -> Result<&Record, RegistryError> {
        validate_name(name).map_err(RegistryError::Name)?;
        if self.name_taken(name, None) {
            return Err(RegistryError::Taken);
        }
        let number = (CENTRAL_NUMBER + 1..=MAX_NUMBER)
            .find(|n| self.records.iter().all(|r| r.number != *n))
            .ok_or(RegistryError::Full)?;
        self.records.push(Record {
            key,
            number,
            name: name.to_string(),
            cwd: cwd.to_string(),
            central: false,
            claude_session_id: None,
            created_at: now,
            closed_at: None,
            arriving: false,
            folders: Vec::new(),
            post: None,
            asleep: false,
            opened_by: None,
            paused: false,
            back: false,
            title: None,
            auto_title: false,
        });
        Ok(self.records.last().expect("just pushed"))
    }

    /// A profile's central (number 1, named `central`): the record `mine` says is that profile's,
    /// created open when there is none. Every profile has one (spec perfis §11), so the number and
    /// the name repeat across profiles; `mine` keeps them apart, from the table, with no field.
    pub fn ensure_central(
        &mut self,
        key: String,
        cwd: &str,
        now: i64,
        mine: impl Fn(&Record) -> bool,
    ) -> &Record {
        let i = match self.records.iter().position(|r| r.central && mine(r)) {
            Some(i) => i,
            None => {
                self.records.push(Record {
                    key,
                    number: CENTRAL_NUMBER,
                    name: CENTRAL_NAME.to_string(),
                    cwd: cwd.to_string(),
                    central: true,
                    claude_session_id: None,
                    created_at: now,
                    closed_at: None,
                    arriving: false,
                    folders: Vec::new(),
                    post: None,
                    asleep: false,
                    opened_by: None,
                    paused: false,
                    back: false,
                    title: None,
                    auto_title: false,
                });
                self.records.len() - 1
            }
        };
        &self.records[i]
    }

    pub fn get(&self, key: &str) -> Option<&Record> {
        self.records.iter().find(|r| r.key == key)
    }

    /// The session's process is gone. A session already closed keeps the time it closed at.
    pub fn close(&mut self, key: &str, now: i64) {
        if let Some(i) = self.position(key) {
            self.records[i].closed_at.get_or_insert(now);
        }
    }

    /// A session that slept: closed, and asleep.
    pub fn sleep(&mut self, key: &str, now: i64) {
        if let Some(i) = self.position(key) {
            self.records[i].closed_at.get_or_insert(now);
            self.records[i].asleep = true;
        }
    }

    /// A closed row taken out of the queue of the waves (`argos_unqueue`): it stays closed on the
    /// rail for him to resume, no longer asleep (a message would put it back in the queue) and no
    /// longer back from a restart.
    pub fn unqueue(&mut self, key: &str) -> Result<(), RegistryError> {
        let i = self.position(key).ok_or(RegistryError::Unknown)?;
        if self.records[i].closed_at.is_none() {
            return Err(RegistryError::NotClosed);
        }
        self.records[i].asleep = false;
        self.records[i].back = false;
        Ok(())
    }

    /// A session the pause closed at rest: closed, and paused.
    pub fn pause_close(&mut self, key: &str, now: i64) {
        if let Some(i) = self.position(key) {
            self.records[i].closed_at.get_or_insert(now);
            self.records[i].paused = true;
        }
    }

    /// A closed session opens again, with the same key, number and name; one asleep wakes.
    pub fn reopen(&mut self, key: &str) -> Result<(), RegistryError> {
        let i = self.position(key).ok_or(RegistryError::Unknown)?;
        if self.records[i].closed_at.is_none() {
            return Err(RegistryError::NotClosed);
        }
        self.records[i].closed_at = None;
        self.records[i].arriving = false;
        self.records[i].asleep = false;
        self.records[i].paused = false;
        self.records[i].back = false;
        Ok(())
    }

    /// A new name, under the same rule as a new session. The central keeps its name.
    /// Hangs the session on a company post, or takes it off one; false for a key not on the rail.
    pub fn set_post(&mut self, key: &str, post: Option<String>) -> bool {
        match self.records.iter_mut().find(|r| r.key == key) {
            Some(r) => {
                r.post = post;
                true
            }
            None => false,
        }
    }

    pub fn rename(&mut self, key: &str, name: &str) -> Result<(), RegistryError> {
        validate_name(name).map_err(RegistryError::Name)?;
        let i = self.position(key).ok_or(RegistryError::Unknown)?;
        if self.records[i].central {
            return Err(RegistryError::Central);
        }
        if self.name_taken(name, Some(key)) {
            return Err(RegistryError::Taken);
        }
        self.records[i].name = name.to_string();
        // A name of his own (the window's Renomear, a `/rename` in the session) wins over the title.
        self.records[i].title = None;
        self.records[i].auto_title = false;
        Ok(())
    }

    /// A row born with no name waits for its title (`auto_title`).
    pub fn wait_for_title(&mut self, key: &str) {
        if let Some(i) = self.position(key) {
            self.records[i].auto_title = true;
        }
    }

    /// The title Claude Code gave the conversation of a row that waits for one: the rail shows
    /// `label`, and the row takes the name it gives (`name::name_from_label`), the first free one
    /// that is not a post's (`is_post`), or keeps its own when none is. Once: the row waits no more.
    /// The old name and the new one when it changed; None for a row that does not wait.
    pub fn adopt_title(
        &mut self,
        key: &str,
        label: &str,
        is_post: impl Fn(&str) -> bool,
    ) -> Option<(String, String)> {
        let i = self.position(key)?;
        let r = &self.records[i];
        if !r.auto_title || r.central || r.closed_at.is_some() {
            return None;
        }
        let old = r.name.clone();
        let name = crate::name::name_from_label(label)
            .and_then(|base| {
                crate::name::free_name(&base, |n| is_post(n) || self.name_taken(n, Some(key)))
            })
            .unwrap_or_else(|| old.clone());
        let r = &mut self.records[i];
        r.title = Some(label.to_string());
        r.auto_title = false;
        r.name = name.clone();
        Some((old, name))
    }

    /// Whether `dismiss` would take the session off the rail, without taking it: what the
    /// registry refuses comes before what the daemon asks of the row's terminal.
    pub fn can_dismiss(&self, key: &str, central_gone: bool) -> Result<(), RegistryError> {
        let i = self.position(key).ok_or(RegistryError::Unknown)?;
        if self.records[i].central && !central_gone {
            return Err(RegistryError::Central);
        }
        if self.records[i].closed_at.is_none() {
            return Err(RegistryError::NotClosed);
        }
        Ok(())
    }

    /// Takes a closed session off the rail. A central never leaves, unless its profile left the
    /// perfis table (`central_gone`, which the daemon knows).
    pub fn dismiss(&mut self, key: &str, central_gone: bool) -> Result<(), RegistryError> {
        self.can_dismiss(key, central_gone)?;
        let i = self.position(key).ok_or(RegistryError::Unknown)?;
        self.records.remove(i);
        Ok(())
    }

    /// Puts a session right before another, or at the end: the rail shows this order, and the
    /// window filters it by profile, so the end of the list is the end of a profile too. The
    /// central keeps the first place.
    pub fn move_before(&mut self, key: &str, before: Option<&str>) -> Result<(), RegistryError> {
        let from = self.position(key).ok_or(RegistryError::Unknown)?;
        let target = match before {
            Some(b) => Some(self.position(b).ok_or(RegistryError::Unknown)?),
            None => None,
        };
        if self.records[from].central || target.is_some_and(|t| self.records[t].central) {
            return Err(RegistryError::CentralFirst);
        }
        if target == Some(from) {
            return Ok(());
        }
        let record = self.records.remove(from);
        let at = before
            .and_then(|b| self.position(b))
            .unwrap_or(self.records.len());
        self.records.insert(at, record);
        Ok(())
    }

    /// The Claude Code conversation the session runs (it changes after a `/clear`). Anything that
    /// is not a session id is ignored: the id goes into a command line and into a URL.
    pub fn link(&mut self, key: &str, claude_session_id: &str) {
        if !is_session_id(claude_session_id) {
            return;
        }
        if let Some(i) = self.position(key) {
            self.records[i].claude_session_id = Some(claude_session_id.to_string());
        }
    }

    /// The session on the rail that runs (or ran) this conversation.
    pub fn holder_of(&self, claude_session_id: &str) -> Option<&Record> {
        self.records
            .iter()
            .find(|r| r.claude_session_id.as_deref() == Some(claude_session_id))
    }

    /// The conversation a new session is born with: a session id that no other session on the
    /// rail has (a conversation lives in one place).
    pub fn link_new(&mut self, key: &str, claude_session_id: &str) -> Result<(), RegistryError> {
        if !is_session_id(claude_session_id) {
            return Err(RegistryError::BadConversation);
        }
        let i = self.position(key).ok_or(RegistryError::Unknown)?;
        if self
            .holder_of(claude_session_id)
            .is_some_and(|r| r.key != key)
        {
            return Err(RegistryError::OnRail);
        }
        self.records[i].claude_session_id = Some(claude_session_id.to_string());
        Ok(())
    }

    /// A conversation still open outside argos: linked as `link_new` does, closed at `now` and
    /// marked arriving, so it opens once the outside one is gone (and survives a restart).
    pub fn arrive(
        &mut self,
        key: &str,
        claude_session_id: &str,
        now: i64,
    ) -> Result<(), RegistryError> {
        self.link_new(key, claude_session_id)?;
        let i = self.position(key).ok_or(RegistryError::Unknown)?;
        self.records[i].closed_at = Some(now);
        self.records[i].arriving = true;
        Ok(())
    }

    /// Takes off the rail every closed session past the retention, except the ones `keep` says to
    /// keep; returns how many left. `keep` is asked, with the row's key, only of a row that would
    /// leave otherwise: never of the central, an open row or one inside the retention.
    pub fn expire(&mut self, now: i64, keep: impl Fn(&str) -> bool) -> usize {
        let before = self.records.len();
        self.records.retain(|r| {
            r.central
                || r.closed_at
                    .is_none_or(|closed| now - closed < RETENTION_SECS)
                || keep(&r.key)
        });
        before - self.records.len()
    }

    /// The background process started again: no session it had is alive any more. The rows it
    /// closes, and the ones closed in the `RESTART_BACK_SECS` before (by the drain), are marked
    /// `back`, but not one asleep, paused or waiting for a conversation alive outside argos,
    /// which come back their own way; how many.
    pub fn after_restart(&mut self, now: i64) -> usize {
        let mut back = 0;
        for r in &mut self.records {
            let closed = *r.closed_at.get_or_insert(now);
            r.back = now - closed <= RESTART_BACK_SECS && !r.asleep && !r.paused && !r.arriving;
            back += usize::from(r.back);
        }
        back
    }

    /// `{"v":1,"sessions":[...]}`
    pub fn to_json(&self) -> String {
        serde_json::to_string(&FileOut {
            v: FILE_VERSION,
            sessions: &self.records,
        })
        .expect("a registry always serializes")
    }

    pub fn from_json(text: &str) -> Result<Registry, String> {
        let file: FileIn = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if file.v != FILE_VERSION {
            return Err(format!(
                "o registro é da versão {}; este argos lê a {FILE_VERSION}",
                file.v
            ));
        }
        Ok(Registry {
            records: file.sessions,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The central and `a`, `b`, `c`, born in that order.
    fn ordered() -> Registry {
        let mut r = Registry::default();
        r.ensure_central("central".into(), "/w", 1, |x| x.central);
        for name in ["a", "b", "c"] {
            r.add(name.into(), name, "/w", 1).unwrap();
        }
        r
    }

    fn order(r: &Registry) -> Vec<&str> {
        r.records.iter().map(|x| x.key.as_str()).collect()
    }

    #[test]
    fn a_session_moves_before_another() {
        let mut r = ordered();
        r.move_before("c", Some("a")).unwrap();
        assert_eq!(order(&r), ["central", "c", "a", "b"]);
    }

    #[test]
    fn with_nothing_after_it_a_session_goes_to_the_end() {
        let mut r = ordered();
        r.move_before("a", None).unwrap();
        assert_eq!(order(&r), ["central", "b", "c", "a"]);
    }

    #[test]
    fn a_session_moved_before_itself_stays() {
        let mut r = ordered();
        r.move_before("b", Some("b")).unwrap();
        assert_eq!(order(&r), ["central", "a", "b", "c"]);
    }

    #[test]
    fn the_central_does_not_move_and_nothing_goes_before_it() {
        let mut r = ordered();
        assert_eq!(
            r.move_before("central", Some("b")),
            Err(RegistryError::CentralFirst)
        );
        assert_eq!(
            r.move_before("central", None),
            Err(RegistryError::CentralFirst)
        );
        assert_eq!(
            r.move_before("a", Some("central")),
            Err(RegistryError::CentralFirst)
        );
        assert_eq!(order(&r), ["central", "a", "b", "c"]);
    }

    #[test]
    fn a_move_around_a_session_gone_changes_nothing() {
        let mut r = ordered();
        assert_eq!(r.move_before("x", Some("a")), Err(RegistryError::Unknown));
        assert_eq!(r.move_before("a", Some("x")), Err(RegistryError::Unknown));
        assert_eq!(order(&r), ["central", "a", "b", "c"]);
    }

    #[test]
    fn the_order_survives_the_file() {
        let mut r = ordered();
        r.move_before("c", Some("a")).unwrap();
        assert_eq!(
            order(&Registry::from_json(&r.to_json()).unwrap()),
            ["central", "c", "a", "b"]
        );
    }

    #[test]
    fn numbers_start_at_two_and_reuse_the_smallest_free() {
        let mut r = Registry::default();
        assert_eq!(r.add("a".into(), "um", "/w", 0).unwrap().number, 2);
        assert_eq!(r.add("b".into(), "dois", "/w", 0).unwrap().number, 3);
        r.close("a", 10);
        r.dismiss("a", false).unwrap();
        assert_eq!(r.add("c".into(), "tres", "/w", 20).unwrap().number, 2);
    }

    #[test]
    fn each_profile_has_its_own_central() {
        // Spec perfis §11: one central per profile, all named `central`, number 1 repeating.
        let mut r = Registry::default();
        let in_w = |x: &Record| x.central && x.cwd == "/w";
        let in_o = |x: &Record| x.central && x.cwd == "/o";
        r.ensure_central("w".into(), "/w", 0, in_w);
        r.ensure_central("o".into(), "/o", 0, in_o);
        assert_eq!(r.ensure_central("again".into(), "/o", 1, in_o).key, "o");
        let centrals: Vec<_> = r
            .records
            .iter()
            .map(|x| (x.key.as_str(), x.number, x.name.as_str()))
            .collect();
        assert_eq!(centrals, [("w", 1, "central"), ("o", 1, "central")]);
        // A central whose profile left the table may go; one still in it may not.
        r.close("o", 5);
        r.close("w", 5);
        assert_eq!(r.dismiss("w", false), Err(RegistryError::Central));
        assert_eq!(r.dismiss("o", true), Ok(()));
        assert!(r.get("o").is_none());
    }

    #[test]
    fn the_central_is_number_one_and_never_leaves() {
        let mut r = Registry::default();
        let c = r
            .ensure_central("k".into(), "/Users/v/workspace", 0, |x| x.central)
            .clone();
        assert_eq!((c.number, c.name.as_str(), c.central), (1, "central", true));
        assert_eq!(
            r.ensure_central("other".into(), "/x", 5, |x| x.central).key,
            "k"
        );
        r.close("k", 10);
        assert_eq!(r.dismiss("k", false), Err(RegistryError::Central));
        assert_eq!(r.expire(10 + RETENTION_SECS * 2, |_| false), 0);
    }

    #[test]
    fn names_are_unique_open_or_closed() {
        let mut r = Registry::default();
        r.add("a".into(), "forja", "/w", 0).unwrap();
        r.close("a", 1);
        assert_eq!(
            r.add("b".into(), "forja", "/w", 2).err(),
            Some(RegistryError::Taken)
        );
        assert_eq!(
            RegistryError::Taken.message(),
            "Já existe uma sessão com esse nome."
        );
        assert_eq!(
            r.add("b".into(), "Forja", "/w", 2).err(),
            Some(RegistryError::Name(NameError::Rule))
        );
    }

    #[test]
    fn closed_sessions_expire_after_seven_days() {
        let mut r = Registry::default();
        r.add("a".into(), "velha", "/w", 0).unwrap();
        r.close("a", 100);
        r.add("b".into(), "nova", "/w", 0).unwrap();
        r.close("b", 100 + RETENTION_SECS);
        assert_eq!(r.expire(100 + RETENTION_SECS, |_| false), 1);
        assert!(r.get("a").is_none() && r.get("b").is_some());
    }

    #[test]
    fn a_closed_row_with_a_running_terminal_stays_until_it_is_not_kept() {
        let mut r = Registry::default();
        r.add("a".into(), "velha", "/w", 0).unwrap();
        r.close("a", 100);
        let now = 100 + RETENTION_SECS * 2;
        let asked = std::cell::RefCell::new(Vec::new());
        let removed = r.expire(now, |key| {
            asked.borrow_mut().push(key.to_string());
            true
        });
        assert_eq!(removed, 0);
        assert!(r.get("a").is_some());
        assert_eq!(*asked.borrow(), vec!["a".to_string()]);
        assert_eq!(r.expire(now, |_| false), 1);
        assert!(r.get("a").is_none());
    }

    #[test]
    fn keep_is_asked_only_of_a_row_that_would_leave() {
        // Each question costs a look at a terminal: never for the central, an open row or one
        // still inside the retention.
        let mut r = Registry::default();
        r.ensure_central("central".into(), "/w", 0, |x| x.central);
        r.close("central", 100);
        r.add("aberta".into(), "aberta", "/w", 0).unwrap();
        r.add("recente".into(), "recente", "/w", 0).unwrap();
        r.close("recente", 100 + RETENTION_SECS);
        r.add("velha".into(), "velha", "/w", 0).unwrap();
        r.close("velha", 100);
        let asked = std::cell::RefCell::new(Vec::new());
        let removed = r.expire(100 + RETENTION_SECS, |key| {
            asked.borrow_mut().push(key.to_string());
            false
        });
        assert_eq!(removed, 1);
        assert_eq!(*asked.borrow(), ["velha"]);
        assert_eq!(order(&r), ["central", "aberta", "recente"]);
    }

    #[test]
    fn whether_a_row_may_leave_is_asked_without_taking_it() {
        let mut r = Registry::default();
        r.ensure_central("central".into(), "/w", 0, |x| x.central);
        r.close("central", 5);
        r.add("aberta".into(), "aberta", "/w", 0).unwrap();
        r.add("fechada".into(), "fechada", "/w", 0).unwrap();
        r.close("fechada", 5);
        assert_eq!(r.can_dismiss("central", false), Err(RegistryError::Central));
        assert_eq!(r.can_dismiss("central", true), Ok(()));
        assert_eq!(
            r.can_dismiss("aberta", false),
            Err(RegistryError::NotClosed)
        );
        assert_eq!(r.can_dismiss("nenhuma", false), Err(RegistryError::Unknown));
        assert_eq!(r.can_dismiss("fechada", false), Ok(()));
        assert_eq!(order(&r), ["central", "aberta", "fechada"]);
    }

    #[test]
    fn dismiss_takes_only_a_closed_session() {
        let mut r = Registry::default();
        r.add("a".into(), "aberta", "/w", 0).unwrap();
        assert_eq!(r.dismiss("a", false), Err(RegistryError::NotClosed));
        assert_eq!(r.dismiss("zzz", false), Err(RegistryError::Unknown));
    }

    #[test]
    fn after_a_restart_every_open_session_is_closed() {
        let mut r = Registry::default();
        r.add("a".into(), "um", "/w", 0).unwrap();
        r.add("b".into(), "dois", "/w", 0).unwrap();
        r.close("b", 5);
        r.after_restart(50);
        assert_eq!(r.get("a").unwrap().closed_at, Some(50));
        assert_eq!(r.get("b").unwrap().closed_at, Some(5));
    }

    #[test]
    fn the_rows_a_restart_closed_are_marked_until_they_open() {
        let mut r = Registry::default();
        for (key, name) in [("a", "um"), ("b", "dois"), ("c", "tres"), ("d", "quatro")] {
            r.add(key.into(), name, "/w", 0).unwrap();
        }
        r.add("e".into(), "cinco", "/w", 0).unwrap();
        // b: closed by the drain just before the bootout; c: closed by him long before.
        r.close("b", 1_000 - RESTART_BACK_SECS);
        r.close("c", 1_000 - RESTART_BACK_SECS - 1);
        // d slept just before; e waits for a pause.
        r.close("d", 990);
        r.records[3].asleep = true;
        r.close("e", 990);
        r.records[4].paused = true;
        assert_eq!(r.after_restart(1_000), 2);
        let back = |r: &Registry, key: &str| r.get(key).unwrap().back;
        assert!(back(&r, "a"), "open when argosd died");
        assert!(back(&r, "b"), "closed by the drain");
        assert!(!back(&r, "c"));
        assert!(!back(&r, "d"), "a sleeping row wakes as always");
        assert!(!back(&r, "e"), "the pause brings its rows back");
        // Not written: a later life reads it again from the closing times.
        assert!(!r.to_json().contains("back"));
        r.reopen("a").unwrap();
        assert!(!back(&r, "a"), "open again, it is an ordinary row");
    }

    #[test]
    fn a_row_taken_out_of_the_queue_stays_closed_on_the_rail_neither_asleep_nor_back() {
        let mut r = Registry::default();
        r.add("a".into(), "um", "/w", 0).unwrap();
        r.add("b".into(), "dois", "/w", 0).unwrap();
        assert_eq!(r.unqueue("a"), Err(RegistryError::NotClosed));
        assert_eq!(r.unqueue("x"), Err(RegistryError::Unknown));
        r.sleep("a", 10);
        r.records[0].back = true;
        r.unqueue("a").unwrap();
        let a = r.get("a").unwrap();
        assert_eq!(a.closed_at, Some(10), "it keeps the time it closed at");
        assert!(!a.asleep, "a message no longer wakes it: he resumes it");
        assert!(!a.back);
        assert_eq!(r.records.len(), 2, "it stays on the rail");
    }

    #[test]
    fn reopen_keeps_key_number_and_name() {
        let mut r = Registry::default();
        r.add("a".into(), "um", "/w", 0).unwrap();
        r.link("a", "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17");
        r.close("a", 5);
        r.reopen("a").unwrap();
        let a = r.get("a").unwrap();
        assert_eq!((a.number, a.name.as_str(), a.closed_at), (2, "um", None));
        assert_eq!(r.reopen("a"), Err(RegistryError::NotClosed));
    }

    #[test]
    fn rename_follows_the_name_rules() {
        let mut r = Registry::default();
        r.add("a".into(), "um", "/w", 0).unwrap();
        r.add("b".into(), "dois", "/w", 0).unwrap();
        assert_eq!(r.rename("a", "dois"), Err(RegistryError::Taken));
        assert_eq!(
            r.rename("a", "central"),
            Err(RegistryError::Name(NameError::Reserved))
        );
        r.rename("a", "novo").unwrap();
        assert_eq!(r.get("a").unwrap().name, "novo");
    }

    #[test]
    fn a_row_born_with_no_name_takes_its_title_once() {
        let mut r = Registry::default();
        r.add("a".into(), "loja", "/w", 0).unwrap();
        r.add("b".into(), "revisar-pr-70", "/w", 0).unwrap();
        // A row that does not wait never takes a title.
        assert_eq!(r.adopt_title("a", "Revisar PR 70", |_| false), None);
        r.wait_for_title("a");
        assert_eq!(
            r.adopt_title("a", "Revisar PR 70", |_| false),
            Some(("loja".into(), "revisar-pr-70-2".into()))
        );
        let a = r.get("a").unwrap();
        assert_eq!(a.title.as_deref(), Some("Revisar PR 70"));
        assert!(!a.auto_title);
        // Once.
        assert_eq!(r.adopt_title("a", "Outra coisa", |_| false), None);
    }

    #[test]
    fn a_title_never_gives_a_post_s_name_and_one_with_no_letters_keeps_the_name() {
        let mut r = Registry::default();
        r.add("a".into(), "loja", "/w", 0).unwrap();
        r.wait_for_title("a");
        assert_eq!(
            r.adopt_title("a", "Chefe", |n| n == "chefe"),
            Some(("loja".into(), "chefe-2".into()))
        );
        r.add("b".into(), "caixa", "/w", 0).unwrap();
        r.wait_for_title("b");
        assert_eq!(
            r.adopt_title("b", "🚀", |_| false),
            Some(("caixa".into(), "caixa".into()))
        );
        assert_eq!(r.get("b").unwrap().title.as_deref(), Some("🚀"));
    }

    #[test]
    fn a_name_of_his_own_takes_the_title_away() {
        let mut r = Registry::default();
        r.add("a".into(), "loja", "/w", 0).unwrap();
        r.wait_for_title("a");
        r.adopt_title("a", "Revisar PR 70", |_| false);
        r.rename("a", "meu-nome").unwrap();
        let a = r.get("a").unwrap();
        assert_eq!((a.title.as_deref(), a.auto_title), (None, false));
        // A row still waiting stops waiting too.
        r.add("b".into(), "caixa", "/w", 0).unwrap();
        r.wait_for_title("b");
        r.rename("b", "outro").unwrap();
        assert!(!r.get("b").unwrap().auto_title);
    }

    #[test]
    fn the_title_is_written_only_when_there_is_one() {
        let mut r = Registry::default();
        r.add("a".into(), "loja", "/w", 0).unwrap();
        assert!(!r.to_json().contains("title"));
        r.wait_for_title("a");
        assert!(r.to_json().contains("\"auto_title\":true"));
        r.adopt_title("a", "Revisar PR 70", |_| false);
        let json = r.to_json();
        assert!(json.contains("\"title\":\"Revisar PR 70\""), "{json}");
        assert!(!json.contains("auto_title"), "{json}");
        assert_eq!(Registry::from_json(&json).unwrap(), r);
    }

    #[test]
    fn the_file_round_trips_and_names_its_version() {
        let mut r = Registry::default();
        r.add("a".into(), "um", "/w", 7).unwrap();
        let text = r.to_json();
        assert!(text.starts_with("{\"v\":1,"));
        assert_eq!(Registry::from_json(&text).unwrap(), r);
        assert!(Registry::from_json("{\"v\":2,\"sessions\":[]}").is_err());
    }

    #[test]
    fn the_central_keeps_its_name() {
        let mut r = Registry::default();
        r.ensure_central("k".into(), "/w", 0, |x| x.central);
        assert_eq!(r.rename("k", "outra"), Err(RegistryError::Central));
        assert_eq!(r.get("k").unwrap().name, "central");
    }

    #[test]
    fn link_takes_only_a_session_id() {
        let mut r = Registry::default();
        r.add("a".into(), "um", "/w", 0).unwrap();
        r.link("a", "'; rm -rf ~");
        assert_eq!(r.get("a").unwrap().claude_session_id, None);
        r.link("a", "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17");
        assert_eq!(
            r.get("a").unwrap().claude_session_id.as_deref(),
            Some("f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17")
        );
    }

    const ID: &str = "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17";

    #[test]
    fn a_conversation_lives_once_on_the_rail() {
        let mut r = Registry::default();
        r.add("a".into(), "um", "/w", 0).unwrap();
        r.add("b".into(), "dois", "/w", 0).unwrap();
        r.link("a", ID);
        assert_eq!(r.holder_of(ID).unwrap().key, "a");
        assert_eq!(r.arrive("b", ID, 5), Err(RegistryError::OnRail));
        assert_eq!(r.link_new("b", ID), Err(RegistryError::OnRail));
        assert_eq!(
            r.arrive("b", "../x", 5),
            Err(RegistryError::BadConversation)
        );
        assert_eq!(r.link_new("b", "../x"), Err(RegistryError::BadConversation));
        assert_eq!(r.get("b").unwrap().claude_session_id, None);
        assert_eq!(
            RegistryError::OnRail.message(),
            "Essa conversa já está no trilho."
        );
        assert_eq!(
            RegistryError::BadConversation.message(),
            "Esse id de conversa não é válido."
        );
    }

    #[test]
    fn an_arriving_conversation_is_closed_until_it_comes() {
        let mut r = Registry::default();
        r.add("b".into(), "dois", "/w", 0).unwrap();
        r.arrive("b", ID, 100).unwrap();
        let b = r.get("b").unwrap();
        assert_eq!(b.closed_at, Some(100));
        assert!(b.arriving);
        assert_eq!(b.claude_session_id.as_deref(), Some(ID));
        r.reopen("b").unwrap();
        let b = r.get("b").unwrap();
        assert_eq!(b.closed_at, None);
        assert!(!b.arriving);
    }

    #[test]
    fn link_new_links_a_session_born_resuming() {
        let mut r = Registry::default();
        r.add("b".into(), "dois", "/w", 0).unwrap();
        r.link_new("b", ID).unwrap();
        let b = r.get("b").unwrap();
        assert_eq!(
            (b.claude_session_id.as_deref(), b.closed_at, b.arriving),
            (Some(ID), None, false)
        );
    }

    #[test]
    fn arriving_survives_a_restart_and_the_file() {
        let mut r = Registry::default();
        r.add("b".into(), "dois", "/w", 0).unwrap();
        r.arrive("b", ID, 100).unwrap();
        let back = Registry::from_json(&r.to_json()).unwrap();
        assert!(back.get("b").unwrap().arriving);
        let mut back = back;
        back.after_restart(200);
        assert!(back.get("b").unwrap().arriving);
        assert_eq!(back.get("b").unwrap().closed_at, Some(100));
        let v0 = r#"{"v":1,"sessions":[{"key":"a","number":2,"name":"um","cwd":"/w","central":false,"claude_session_id":null,"created_at":0,"closed_at":null}]}"#;
        assert!(!Registry::from_json(v0).unwrap().get("a").unwrap().arriving);
    }

    #[test]
    fn a_post_is_kept_written_only_when_there_is_one_and_read_back() {
        let mut r = Registry::default();
        let key = r
            .add("k-um".into(), "tarefa-inventada", "/w", 1)
            .unwrap()
            .key
            .clone();
        assert!(
            !r.to_json().contains("\"post\""),
            "no post, no field: the file reads as before"
        );
        assert!(r.set_post(&key, Some("loja-codigo".into())));
        let back = Registry::from_json(&r.to_json()).unwrap();
        assert_eq!(back.get(&key).unwrap().post.as_deref(), Some("loja-codigo"));
        assert!(r.set_post(&key, None));
        assert_eq!(r.get(&key).unwrap().post, None);
        assert!(!r.set_post("fora-do-trilho", Some("x".into())));
    }

    #[test]
    fn opened_by_is_read_back_and_never_written_when_none() {
        let mut r = Registry::default();
        let key = r.add("k-um".into(), "filha", "/w", 1).unwrap().key.clone();
        assert_eq!(r.get(&key).unwrap().opened_by, None);
        assert!(!r.to_json().contains("opened_by"), "None is not written");
        let old = r#"{"v":1,"sessions":[{"key":"a","number":2,"name":"um","cwd":"/w","central":false,"claude_session_id":null,"created_at":0,"closed_at":null}]}"#;
        assert_eq!(
            Registry::from_json(old)
                .unwrap()
                .get("a")
                .unwrap()
                .opened_by,
            None
        );
        let with = r#"{"v":1,"sessions":[{"key":"a","number":2,"name":"um","cwd":"/w","central":false,"claude_session_id":null,"created_at":0,"closed_at":null,"opened_by":"mae"}]}"#;
        let read = Registry::from_json(with).unwrap();
        assert_eq!(read.get("a").unwrap().opened_by.as_deref(), Some("mae"));
        assert!(read.to_json().contains("\"opened_by\":\"mae\""));
    }
}
