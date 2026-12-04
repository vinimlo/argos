//! The Hoje lens's block "É com você", live: argosd joins a profile's open requests with each
//! row's last Estado line, the chiefs' boards and the times of his messages from the book, and
//! the rule of `argos_core::today` says what still waits on him. Only the window asks, with the
//! column terminal's lock, as for the book: the times come from his messages. Nothing here logs a
//! text.
//!
//! When he last looked at it is kept in `home/today.json`, private, replaced whole on every mark:
//! the cut of what left his screen since.

use crate::platform::PrivateMode;
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use argos_core::proto::{self, Message};
use argos_core::today::{ChiefAsk, Ctx, Looked, Row, fronts, left, mine, news};

use crate::server::{Client, Daemon, now};
use crate::session::lock;
use crate::terminal::{self, Credentials};

/// A `today` from a client that is not the window.
pub const NOT_THE_WINDOW: &str = "Só a janela do Argos lê o Hoje.";

/// His look could not be kept on disk.
pub const NOT_SAVED: &str = "A hora em que você olhou o Hoje não foi gravada; nada mudou.";

fn path(home: &Path) -> PathBuf {
    home.join("today.json")
}

/// His looks in `home`: none without the file, or with one that does not read (set aside as
/// `today.json.bad-<unix>`: a look lost only widens the cut to his last message).
pub fn load(home: &Path, now: i64) -> Looked {
    let file = path(home);
    let Ok(text) = fs::read_to_string(&file) else {
        return Looked::default();
    };
    Looked::from_json(&text).unwrap_or_else(|_| {
        let aside = home.join(format!("today.json.bad-{now}"));
        if fs::rename(&file, &aside).is_ok() {
            eprintln!("argosd: o today.json não leu; ficou em {}", aside.display());
        }
        Looked::default()
    })
}

/// Writes his looks with `0600`, on the disk before it replaces `today.json`.
pub fn save(home: &Path, looked: &Looked) -> io::Result<()> {
    let tmp = home.join("today.json.tmp");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .private_mode(0o600)
        .open(&tmp)?;
    file.write_all(looked.to_json().as_bytes())?;
    file.sync_all()?;
    drop(file);
    crate::platform::set_mode(&tmp, 0o600)?;
    fs::rename(&tmp, path(home))?;
    crate::platform::sync_dir(home)
}

impl Daemon {
    /// He looked at the Hoje of `profile` (the table's default without one), as read at `seen`
    /// (the `today` on his screen): the mark moves there, never back and never past now. What
    /// left after `seen` is still news at his next look. The log says nothing.
    pub(crate) fn today_seen(
        &self,
        client: &Client,
        asked: Credentials<'_>,
        profile: Option<&str>,
        seen: Option<i64>,
    ) -> Result<(), String> {
        terminal::the_window(client, asked).map_err(|_| NOT_THE_WINDOW.to_string())?;
        let table = self.table();
        let profile = profile.unwrap_or_else(|| table.default_id());
        // The registry's lock orders two marks of two windows.
        let _inner = lock(&self.inner);
        let at = now();
        let mut looked = load(&self.paths.home, at);
        if looked.mark(profile, seen.map_or(at, |s| s.min(at))) {
            save(&self.paths.home, &looked).map_err(|e| {
                eprintln!("argosd: o today.json não gravou ({e})");
                NOT_SAVED.to_string()
            })?;
        }
        Ok(())
    }

    /// The block "É com você" of `profile` (the table's default without one), to the window that
    /// asked.
    pub(crate) fn today(
        &self,
        client: &Client,
        asked: Credentials<'_>,
        profile: Option<&str>,
    ) -> Result<(), String> {
        terminal::the_window(client, asked).map_err(|_| NOT_THE_WINDOW.to_string())?;
        let table = self.table();
        let profile = profile.unwrap_or_else(|| table.default_id()).to_string();
        let at = now();
        // The company's file is read before the lock: its sectors name and order the boards.
        let company = self.board_company(&profile).ok().flatten();
        let inner = lock(&self.inner);
        let records: Vec<_> = inner
            .registry
            .records
            .iter()
            .filter(|r| table.of(&r.cwd) == profile)
            .collect();
        let rows: Vec<Row> = records
            .iter()
            .map(|r| Row {
                key: r.key.clone(),
                name: r.name.clone(),
                line: inner.answers.get(&r.key).and_then(|t| t.state.clone()),
                closed: r.closed_at.is_some(),
            })
            .collect();
        // A list of a row of the profile holds every row's of it (`Pending::view_in`): the
        // central's when there is one.
        let items = match records.iter().find(|r| r.central).or(records.first()) {
            Some(r) => {
                let view = inner.pending.view_in(
                    &r.key,
                    crate::pending_store::rail(&inner.registry.records, &table).rail(),
                );
                view.here.into_iter().chain(view.elsewhere).collect()
            }
            None => Vec::new(),
        };
        let chiefs: Vec<ChiefAsk> = inner
            .board
            .profiles
            .get(&profile)
            .into_iter()
            .flatten()
            .flat_map(|(sector, sheet)| {
                sheet.fronts.iter().flat_map(move |front| {
                    front.his.iter().filter_map(move |his| {
                        his.id.as_ref().map(|id| ChiefAsk {
                            id: id.clone(),
                            sector: sector.clone(),
                            front: front.title.clone(),
                            written_at: sheet.at,
                        })
                    })
                })
            })
            .collect();
        let mut his: BTreeMap<String, Vec<i64>> = BTreeMap::new();
        let mut his_last: Option<i64> = None;
        for entry in &inner.asks.book.entries {
            his.entry(entry.conversation.clone())
                .or_default()
                .push(entry.at);
            if records.iter().any(|r| r.key == entry.key) {
                his_last = his_last.max(Some(entry.at));
            }
        }
        let since = load(&self.paths.home, at).since(&profile, his_last);
        let ctx = Ctx {
            rows: &rows,
            chiefs: &chiefs,
            his: &his,
            now: at,
            offset: crate::central::utc_offset(at),
        };
        let mine = mine(&items, &ctx);
        // The boards in the company's order, each by its sector's id and label; a sector the
        // company does not name goes last, labeled by its id.
        let mut ordered: Vec<(usize, String, String, &argos_core::board::Sheet)> = inner
            .board
            .profiles
            .get(&profile)
            .into_iter()
            .flatten()
            .map(|(sector, sheet)| {
                let found = company
                    .as_ref()
                    .and_then(|c| c.sectors.iter().enumerate().find(|(_, s)| &s.id == sector));
                match found {
                    Some((i, s)) => (i, sector.clone(), s.label.clone(), sheet),
                    None => (usize::MAX, sector.clone(), sector.clone(), sheet),
                }
            })
            .collect();
        ordered.sort_by_key(|(i, ..)| *i);
        let sheets: Vec<(String, String, &argos_core::board::Sheet)> = ordered
            .into_iter()
            .map(|(_, id, label, s)| (id, label, s))
            .collect();
        let midnight = argos_core::morning::day_start(at, ctx.offset, 0);
        let fronts = fronts(&sheets, &rows, &mine, at, midnight);
        let left = since.map(|cut| left(&items, &ctx, cut)).unwrap_or_default();
        let news = match since {
            Some(cut) => {
                let entries: Vec<_> = inner
                    .asks
                    .book
                    .entries
                    .iter()
                    .filter(|e| records.iter().any(|r| r.key == e.key))
                    .collect();
                let sheets: Vec<(String, &argos_core::board::Sheet)> = inner
                    .board
                    .profiles
                    .get(&profile)
                    .into_iter()
                    .flatten()
                    .map(|(sector, sheet)| (sector.clone(), sheet))
                    .collect();
                news(&entries, &rows, &sheets, cut)
            }
            None => Vec::new(),
        };
        drop(inner);
        client.push(Arc::from(proto::encode(&Message::Today {
            profile,
            mine,
            since,
            left,
            at,
            news,
            fronts,
        })));
        Ok(())
    }
}
