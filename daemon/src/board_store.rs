//! The board of the fronts, on disk: `home/board.json`, private, replaced whole on every write, like
//! the front owners (`front_store.rs`). The rule is `argos_core::board`; the log says only the
//! sector, the row and how many fronts, never what a front says.

use crate::platform::{Conn, PrivateMode};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use argos_core::board::{self, Board, Live, Sheet};
use argos_core::company;
use argos_core::proto::{self, Message};
use serde_json::Value;

use crate::server::{Client, Daemon, now};
use crate::session::lock;

fn path(home: &Path) -> PathBuf {
    home.join("board.json")
}

/// The board in `home`, and whether the file may be written back: empty and writable with no
/// file; a file that does not read is set aside as `board.json.bad-<unix>`; one that cannot be
/// opened stays where it is and is never written over.
pub fn load(home: &Path, now: i64) -> (Board, bool) {
    let file = path(home);
    let text = match fs::read(&file) {
        Ok(bytes) => String::from_utf8(bytes).map_err(|e| e.to_string()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (Board::default(), true),
        Err(e) => {
            eprintln!("argosd: o quadro não abriu ({e}); o arquivo fica onde está");
            return (Board::default(), false);
        }
    };
    match text.and_then(|t| Board::from_json(&t)) {
        Ok(board) => (board, true),
        Err(_) => {
            let aside = home.join(format!("board.json.bad-{now}"));
            match fs::rename(&file, &aside) {
                Ok(()) => {
                    eprintln!("argosd: o quadro não leu; ficou em {}", aside.display());
                    (Board::default(), true)
                }
                Err(e) => {
                    eprintln!("argosd: o quadro não leu e não saiu do lugar ({e})");
                    (Board::default(), false)
                }
            }
        }
    }
}

/// Writes the board with `0600`, on the disk before it replaces `board.json`.
pub fn save(home: &Path, board: &Board) -> io::Result<()> {
    let tmp = home.join("board.json.tmp");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .private_mode(0o600)
        .open(&tmp)?;
    file.write_all(board.to_json().as_bytes())?;
    file.sync_all()?;
    drop(file);
    crate::platform::set_mode(&tmp, 0o600)?;
    fs::rename(&tmp, path(home))?;
    crate::platform::sync_dir(home)
}

/// The board could not be kept on disk: nothing changed.
pub const NOT_SAVED: &str = "O quadro não foi gravado no disco; nada mudou.";

impl Daemon {
    /// The company of `profile` as the perfis file reads now.
    pub(crate) fn board_company(&self, profile: &str) -> Result<Option<company::Company>, String> {
        match fs::read_to_string(self.paths.user_home.join(".config/perfis/empresa.json")) {
            Ok(text) => company::from_json(&text, profile),
            Err(_) => Ok(None),
        }
    }

    /// Writes `sector`'s board, asked by the session `by` from inside itself: its profile's
    /// central, or that sector's chief. Replies with how many fronts it holds now.
    pub(crate) fn board_set(
        &self,
        client: &Client,
        fd: Conn<'_>,
        by: &str,
        sector: &str,
        fronts: &Value,
    ) -> Result<String, String> {
        let asker = self.inside(client, fd, by).map_err(|key| {
            eprintln!("argosd: quadro recusado {}", key.as_deref().unwrap_or("-"));
            crate::company_store::NOT_FROM_INSIDE.to_string()
        })?;
        let found = self.board_company(&asker.profile)?;
        let who = company::Asker {
            central: asker.central,
            name: &asker.name,
        };
        if let Err(why) = board::may_write(found.as_ref(), &who, sector) {
            eprintln!("argosd: quadro recusado {}", asker.key);
            return Err(why);
        }
        let fronts = board::parse(fronts).inspect_err(|_| {
            eprintln!("argosd: quadro recusado {}", asker.key);
        })?;
        let count = fronts.len();
        let mut inner = lock(&self.inner);
        if !inner.board_writable {
            return Err(NOT_SAVED.into());
        }
        let mut next = inner.board.clone();
        let at = now();
        let before = next
            .profiles
            .get(&asker.profile)
            .and_then(|sheets| sheets.get(sector));
        let moved_at = board::moved_at(before, &fronts, at);
        next.set(
            &asker.profile,
            sector,
            Sheet {
                at,
                by: asker.name.clone(),
                fronts,
                moved_at,
            },
        );
        if let Err(e) = save(&self.paths.home, &next) {
            eprintln!("argosd: o quadro não foi gravado ({e})");
            return Err(NOT_SAVED.into());
        }
        inner.board = next;
        eprintln!(
            "argosd: quadro {sector} gravado por {}, {count} frentes",
            asker.key
        );
        let fronts = if count == 1 { "frente" } else { "frentes" };
        Ok(format!(
            "Quadro do setor {sector} gravado: {count} {fronts}."
        ))
    }

    /// A `Message::Board` with `profile`'s board joined with the live rail: each named session's
    /// last Estado line, and whether each of his requests is still among `open`.
    pub(crate) fn board(
        &self,
        client: &Client,
        profile: &str,
        open: Option<&[String]>,
    ) -> Result<(), String> {
        let found = self.board_company(profile)?;
        let table = self.table();
        let view = {
            let inner = lock(&self.inner);
            match &found {
                None => board::BoardView::default(),
                Some(company) => {
                    let rows: Vec<Live<'_>> = inner
                        .registry
                        .records
                        .iter()
                        .filter(|r| table.of(&r.cwd) == profile)
                        .map(|r| Live {
                            name: &r.name,
                            open: r.closed_at.is_none(),
                            line: inner
                                .answers
                                .get(&r.key)
                                .and_then(|turns| turns.state.as_ref()),
                        })
                        .collect();
                    board::view(
                        company,
                        inner.board.profiles.get(profile),
                        &rows,
                        open,
                        now(),
                    )
                }
            }
        };
        client.push(
            proto::encode(&Message::Board {
                profile: profile.to_string(),
                board: view,
            })
            .into(),
        );
        Ok(())
    }
}
