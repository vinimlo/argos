//! Groups of the rail: a folder with a label, in a profile. A session is in the group whose
//! folder holds its `cwd`, the longest one when groups nest, as a folder is in a profile
//! (`profile::ProfileTable::of`): nothing about the group is written in the session's record, so
//! taking a group away closes nothing and moves nothing.

use serde::{Deserialize, Serialize};

use crate::profile::within;

/// The version of `groups.json`; a file of another version is not read.
pub const FILE_VERSION: u32 = 1;

/// The longest label, in characters.
pub const LABEL_MAX: usize = 40;

pub const BAD_LABEL: &str = "O nome do grupo vai de 1 a 40 caracteres, numa linha só.";
pub const GONE: &str = "Esse grupo não existe mais.";

/// A group as `groups.json` keeps it and the window gets it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    /// The perfis id of its folder, when it was made.
    pub profile: String,
    pub label: String,
    /// Its folder, by its real path: where a session of its "+" is born, and what says which
    /// sessions are in it.
    pub folder: String,
    /// The folders its sessions also work in (`--add-dir`), by their real paths, as a session's
    /// own (`launch::extra_folders`, up to `FOLDERS_MAX`). Written only when there is one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct File {
    v: u32,
    groups: Vec<Group>,
}

/// Every group, in the order they were made.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Groups {
    pub groups: Vec<Group>,
}

/// The label as kept: without the spaces at the ends, from 1 to `LABEL_MAX` characters, with no
/// control character (a new line would break the rail's row).
pub fn check_label(label: &str) -> Result<String, String> {
    let label = label.trim();
    let count = label.chars().count();
    if count == 0 || count > LABEL_MAX || label.chars().any(char::is_control) {
        return Err(BAD_LABEL.to_string());
    }
    Ok(label.to_string())
}

/// The label a new group proposes: its folder's last name, cut to `LABEL_MAX`.
pub fn default_label(folder: &str) -> String {
    let last = folder
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    last.chars().take(LABEL_MAX).collect()
}

impl Groups {
    pub fn from_json(text: &str) -> Result<Groups, String> {
        let file: File = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if file.v != FILE_VERSION {
            return Err(format!("versão {} de groups.json", file.v));
        }
        Ok(Groups {
            groups: file.groups,
        })
    }

    pub fn to_json(&self) -> String {
        let file = File {
            v: FILE_VERSION,
            groups: self.groups.clone(),
        };
        serde_json::to_string_pretty(&file).expect("groups serialize")
    }

    /// The group of a session of `profile` working in `cwd`: the one of that profile whose folder
    /// holds it, the longest when they nest; none outside every group.
    pub fn of(&self, cwd: &str, profile: &str) -> Option<&Group> {
        let cwd = cwd.trim_end_matches('/');
        self.groups
            .iter()
            .filter(|g| g.profile == profile && within(cwd, g.folder.trim_end_matches('/')))
            .max_by_key(|g| g.folder.len())
    }

    /// A new group. `folder` is already by its real path and of `profile`: the caller checked it.
    /// The same folder twice in a profile is refused, with the group that has it.
    pub fn add(
        &mut self,
        id: &str,
        profile: &str,
        label: &str,
        folder: &str,
        folders: &[String],
    ) -> Result<(), String> {
        let label = check_label(label)?;
        let folder = folder.trim_end_matches('/');
        if let Some(had) = self
            .groups
            .iter()
            .find(|g| g.profile == profile && g.folder.trim_end_matches('/') == folder)
        {
            return Err(format!("A pasta {folder} já é do grupo {}.", had.label));
        }
        self.groups.push(Group {
            id: id.to_string(),
            profile: profile.to_string(),
            label,
            folder: folder.to_string(),
            folders: folders.to_vec(),
        });
        Ok(())
    }

    /// "Editar grupo": its label and the folders beyond its own (already checked and by their
    /// real paths, as in `add`). Its folder stays: it says which sessions are in it.
    pub fn edit(&mut self, id: &str, label: &str, folders: &[String]) -> Result<(), String> {
        let label = check_label(label)?;
        let group = self
            .groups
            .iter_mut()
            .find(|g| g.id == id)
            .ok_or_else(|| GONE.to_string())?;
        group.label = label;
        group.folders = folders.to_vec();
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    /// Takes the group away; its sessions stay as they are, out of every group or in a wider one.
    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        let before = self.groups.len();
        self.groups.retain(|g| g.id != id);
        if self.groups.len() == before {
            return Err(GONE.to_string());
        }
        Ok(())
    }

    /// The groups of one profile, as the rail shows them.
    pub fn of_profile<'a>(&'a self, profile: &'a str) -> impl Iterator<Item = &'a Group> + 'a {
        self.groups.iter().filter(move |g| g.profile == profile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two() -> Groups {
        let mut g = Groups::default();
        g.add("a", "obra", "Obra", "/w/obra", &[]).unwrap();
        g.add("b", "obra", "vitrine-core", "/w/obra/vitrine-core/", &[])
            .unwrap();
        g
    }

    #[test]
    fn a_session_is_in_the_longest_group_that_holds_its_folder() {
        let g = two();
        assert_eq!(g.of("/w/obra/vitrine-core/src", "obra").unwrap().id, "b");
        assert_eq!(g.of("/w/obra/vitrine-core", "obra").unwrap().id, "b");
        assert_eq!(g.of("/w/obra/argos", "obra").unwrap().id, "a");
        assert_eq!(g.of("/w/obra", "obra").unwrap().id, "a");
    }

    #[test]
    fn a_folder_is_held_by_path_component_and_only_in_its_profile() {
        let g = two();
        assert!(g.of("/w/obra-old", "obra").is_none());
        assert!(g.of("/w", "obra").is_none());
        assert!(g.of("/w/obra/argos", "pessoal").is_none());
    }

    #[test]
    fn the_same_folder_twice_in_a_profile_is_refused() {
        let mut g = two();
        assert_eq!(
            g.add("c", "obra", "outro", "/w/obra/", &[]),
            Err("A pasta /w/obra já é do grupo Obra.".into())
        );
        // In another profile the folder is free.
        assert_eq!(g.add("c", "pessoal", "outro", "/w/obra", &[]), Ok(()));
    }

    #[test]
    fn a_label_has_one_to_forty_characters_on_one_line() {
        assert_eq!(check_label("  Vitrine IA  "), Ok("Vitrine IA".into()));
        assert_eq!(check_label("   "), Err(BAD_LABEL.into()));
        assert_eq!(check_label("a\nb"), Err(BAD_LABEL.into()));
        assert!(check_label(&"é".repeat(40)).is_ok());
        assert_eq!(check_label(&"é".repeat(41)), Err(BAD_LABEL.into()));
    }

    #[test]
    fn a_new_group_proposes_its_folder_name() {
        assert_eq!(default_label("/w/obra/vitrine-core/"), "vitrine-core");
        assert_eq!(default_label("/"), "");
    }

    #[test]
    fn edit_and_remove_find_the_group_by_id() {
        let mut g = two();
        g.edit("b", "Vitrine", &["/w/obra/argos".into()]).unwrap();
        assert_eq!(g.groups[1].label, "Vitrine");
        assert_eq!(g.groups[1].folders, ["/w/obra/argos"]);
        // Its own folder stays: the sessions in it are the same.
        assert_eq!(g.of("/w/obra/vitrine-core", "obra").unwrap().id, "b");
        // A folder beyond it says nothing about which group a session is in.
        assert_eq!(g.of("/w/obra/argos", "obra").unwrap().id, "a");
        assert_eq!(g.edit("x", "y", &[]), Err(GONE.into()));
        g.remove("b").unwrap();
        // Its session falls to the wider group.
        assert_eq!(g.of("/w/obra/vitrine-core", "obra").unwrap().id, "a");
        assert_eq!(g.remove("b"), Err(GONE.into()));
    }

    #[test]
    fn the_file_reads_back_and_another_version_is_refused() {
        let mut g = two();
        assert!(!g.to_json().contains("\"folders\""));
        g.edit("a", "Obra", &["/w/outra".into()]).unwrap();
        assert!(g.to_json().contains("\"folders\""));
        assert_eq!(Groups::from_json(&g.to_json()), Ok(g));
        assert!(Groups::from_json(r#"{"v":2,"groups":[]}"#).is_err());
        assert!(Groups::from_json("{").is_err());
    }
}
