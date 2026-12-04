//! The groups of the rail, on disk: `home/groups.json`, private, replaced whole on every change,
//! like the owners of the fronts (`front_store.rs`). The rule is `argos_core::groups`; the log
//! says only that a group was made, renamed or taken away, by its id.

use crate::platform::PrivateMode;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use argos_core::groups::{GONE, Groups, check_label};
use argos_core::launch::{FOLDERS_TOO_MANY, extra_folders, foreign_folder, real_folders};
use argos_core::terminal::NOT_THE_WINDOW;

use crate::server::{Client, Daemon, Inner, real_dir};
use crate::session::lock;
use crate::terminal::Credentials;

/// The ninth folder beyond a group's own, in the words of the session's refusal.
pub(crate) const GROUP_FOLDERS_TOO_MANY: &str = "Um grupo leva até 8 pastas a mais.";

fn path(home: &Path) -> PathBuf {
    home.join("groups.json")
}

/// The groups in `home`, and whether the file may be written back: none and writable with no
/// file; a file that does not read is set aside as `groups.json.bad-<unix>`; one that cannot be
/// read stays where it is and is never written over.
pub fn load(home: &Path, now: i64) -> (Groups, bool) {
    let file = path(home);
    let text = match fs::read(&file) {
        Ok(bytes) => String::from_utf8(bytes).map_err(|e| e.to_string()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (Groups::default(), true),
        Err(e) => {
            eprintln!("argosd: os grupos não abriram ({e}); o arquivo fica onde está");
            return (Groups::default(), false);
        }
    };
    match text.and_then(|t| Groups::from_json(&t)) {
        Ok(groups) => (groups, true),
        Err(_) => {
            let aside = home.join(format!("groups.json.bad-{now}"));
            match fs::rename(&file, &aside) {
                Ok(()) => {
                    eprintln!(
                        "argosd: os grupos não leram; ficaram em {}",
                        aside.display()
                    );
                    (Groups::default(), true)
                }
                Err(e) => {
                    eprintln!("argosd: os grupos não leram e não saíram do lugar ({e})");
                    (Groups::default(), false)
                }
            }
        }
    }
}

/// Writes the groups with `0600`, on the disk before they replace `groups.json`.
pub fn save(home: &Path, groups: &Groups) -> io::Result<()> {
    let tmp = home.join("groups.json.tmp");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .private_mode(0o600)
        .open(&tmp)?;
    file.write_all(groups.to_json().as_bytes())?;
    file.sync_all()?;
    drop(file);
    crate::platform::set_mode(&tmp, 0o600)?;
    fs::rename(&tmp, path(home))?;
    crate::platform::sync_dir(home)
}

/// A folder by its real path, when it is a folder.
fn real(folder: &str) -> Option<String> {
    fs::canonicalize(folder)
        .ok()
        .filter(|p| p.is_dir())
        .map(|p| p.display().to_string())
}

impl Daemon {
    /// Writes the groups and sends every window its rail; a file that could not be read is never
    /// written over, and the change then lives until the argosd restarts.
    fn groups_changed(&self, inner: &mut Inner) {
        if inner.groups_writable
            && let Err(e) = save(&self.paths.home, &inner.groups)
        {
            eprintln!("argosd: os grupos não foram gravados ({e})");
        }
        self.publish(inner);
    }

    /// The folders beyond a group's own, as a session's (`extra_folders`, `real_folders`,
    /// `foreign_folder`): whole paths, by their real paths, up to `FOLDERS_MAX`, none of another
    /// profile, the group's own and a repeated one left out.
    fn group_folders(&self, folder: &str, asked: &[String]) -> Result<Vec<String>, String> {
        let extra = extra_folders(folder, asked).map_err(|e| {
            if e == FOLDERS_TOO_MANY {
                GROUP_FOLDERS_TOO_MANY.to_string()
            } else {
                e
            }
        })?;
        let extra = real_folders(folder, &extra, real_dir)?;
        let table = self.profile_table().map(|t| t.resolved(real_dir));
        match foreign_folder(table.as_ref(), folder, &extra) {
            Some(refusal) => Err(refusal),
            None => Ok(extra),
        }
    }

    /// "Novo grupo": `folder` by its real path, in the profile the rail shows, which must be the
    /// folder's own (a group of one profile never holds the sessions of another), and the
    /// folders its sessions also work in.
    pub(crate) fn group_create(
        &self,
        client: &Client,
        asked: Credentials<'_>,
        profile: &str,
        label: &str,
        folder: &str,
        folders: &[String],
    ) -> Result<(), String> {
        crate::terminal::the_window(client, asked).map_err(|_| NOT_THE_WINDOW.to_string())?;
        let folder = real(folder).ok_or_else(|| format!("A pasta não existe: {folder}"))?;
        // The folder is by its real path, so the table's roots are read by theirs too, as a
        // session's folder is: a root reached through a link is still that profile's.
        let written = self.profile_table().unwrap_or_default();
        let theirs = written.resolved(real_dir).of(&folder).to_string();
        if theirs != profile {
            return Err(format!(
                "A pasta {folder} é do perfil {theirs}; o grupo fica no perfil {profile}."
            ));
        }
        check_label(label)?;
        let folders = self.group_folders(&folder, folders)?;
        // Kept under the root as the table writes it: the rail reads a row's profile and group from
        // its folder as written, and a session of the group's "+" is born in this one.
        let folder = written.as_written(real_dir, &folder);
        let id = uuid::Uuid::new_v4().to_string();
        let mut inner = lock(&self.inner);
        inner.groups.add(&id, profile, label, &folder, &folders)?;
        eprintln!("argosd: grupo {id} criado");
        self.groups_changed(&mut inner);
        Ok(())
    }

    /// "Editar grupo": its label and the folders beyond its own, checked as at its making.
    pub(crate) fn group_edit(
        &self,
        client: &Client,
        asked: Credentials<'_>,
        id: &str,
        label: &str,
        folders: &[String],
    ) -> Result<(), String> {
        crate::terminal::the_window(client, asked).map_err(|_| NOT_THE_WINDOW.to_string())?;
        let folder = lock(&self.inner)
            .groups
            .get(id)
            .map(|g| g.folder.clone())
            .ok_or_else(|| GONE.to_string())?;
        check_label(label)?;
        // Its folder may be kept under a root as the table writes it; the others go by real paths.
        let own = real_dir(&folder).unwrap_or(folder);
        let folders = self.group_folders(&own, folders)?;
        let mut inner = lock(&self.inner);
        inner.groups.edit(id, label, &folders)?;
        eprintln!("argosd: grupo {id} mudado");
        self.groups_changed(&mut inner);
        Ok(())
    }

    pub(crate) fn group_remove(
        &self,
        client: &Client,
        asked: Credentials<'_>,
        id: &str,
    ) -> Result<(), String> {
        crate::terminal::the_window(client, asked).map_err(|_| NOT_THE_WINDOW.to_string())?;
        let mut inner = lock(&self.inner);
        inner.groups.remove(id)?;
        eprintln!("argosd: grupo {id} tirado");
        self.groups_changed(&mut inner);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_file_is_no_group_and_a_broken_one_goes_aside() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(load(home.path(), 7), (Groups::default(), true));
        fs::write(path(home.path()), "{not json").unwrap();
        assert_eq!(load(home.path(), 7), (Groups::default(), true));
        assert!(home.path().join("groups.json.bad-7").exists());
    }

    #[test]
    fn the_groups_read_back_from_the_file() {
        let home = tempfile::tempdir().unwrap();
        let mut groups = Groups::default();
        groups
            .add("g1", "obra", "Vitrine", "/w/g", &["/w/h".into()])
            .unwrap();
        save(home.path(), &groups).unwrap();
        assert_eq!(load(home.path(), 7), (groups, true));
    }
}
