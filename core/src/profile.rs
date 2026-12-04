//! A folder's profile, as `infra/perfis` says it: the id of `[perfis.*]` in `perfis.toml`, read from
//! the table `bin/perfis raizes` generates (`~/.config/perfis/raizes.tsv`). The shell, the profile
//! guard and `claude-background` read that same file, so no program keeps the rule. Each profile's
//! word on screen is its `rotulo` in the perfis policy (`politica.json`, `perfis.<id>.rotulo`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// A folder is itself or under it, by path component: never `root-old`.
pub(crate) fn within(path: &str, root: &str) -> bool {
    path == root
        || path
            .strip_prefix(root)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Each profile's word on screen, from the perfis policy; a broken or absent policy gives none.
pub fn labels(policy_json: Option<&str>) -> BTreeMap<String, String> {
    let policy = policy_json.and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok());
    let Some(profiles) = policy
        .as_ref()
        .and_then(|v| v.get("perfis"))
        .and_then(serde_json::Value::as_object)
    else {
        return BTreeMap::new();
    };
    profiles
        .iter()
        .filter_map(|(id, p)| {
            let label = p.get("rotulo")?.as_str()?.trim();
            (!label.is_empty()).then(|| (id.clone(), label.to_string()))
        })
        .collect()
}

/// The default profile when there is no table, as the shell opens with none.
const WORKSPACE: &str = "workspace";
/// First fields of the table's lines that are no profile.
const NOT_A_PROFILE: [&str; 3] = ["padrao", "claude", "codex"];

/// A profile for the window: its id, the folder a session of it is born in, and its word on screen.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProfileView {
    pub id: String,
    pub root: Option<String>,
    /// None from a daemon before the labels, or with no `rotulo`: the window shows the id.
    #[serde(default)]
    pub label: Option<String>,
    /// A profile perfis has prepared and no folder opens in yet (`prepared`): it has no root and no
    /// central, and nothing goes to it. Written only when true, so every other profile reads as before.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prepared: bool,
    /// The Claude Code account its sessions use (`claude` of the table), as written, for the
    /// window to say when a new profile shares one ("Novo perfil", slice 3 part D). Written only
    /// when the table names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// Where its account takes his Pendências from (`pending_source`), as the argosd read it.
    /// Written only when known: absent, from an argosd before it or an account with no plugin,
    /// the window keeps the duck-os's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<PendingSource>,
}

/// The profiles perfis has prepared, each with its word on screen: `preparados` in the policy, kept
/// apart from `perfis.<id>` and from the table, so nothing that picks a profile by folder sees them.
/// A blank or missing word is the id; a policy without the key, broken or absent, gives none.
pub fn prepared(policy_json: Option<&str>) -> BTreeMap<String, String> {
    let policy = policy_json.and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok());
    let Some(found) = policy
        .as_ref()
        .and_then(|v| v.get("preparados"))
        .and_then(serde_json::Value::as_object)
    else {
        return BTreeMap::new();
    };
    found
        .iter()
        .map(|(id, p)| {
            let word = p
                .get("rotulo")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|w| !w.is_empty());
            (id.clone(), word.unwrap_or(id).to_string())
        })
        .collect()
}

/// `raizes.tsv`: `profile<TAB>root`, `claude|codex<TAB>profile<TAB>folder` and `padrao<TAB>profile`.
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileTable {
    roots: Vec<(String, String)>,
    /// Each profile's Claude Code account, from the `claude` lines.
    accounts: Vec<(String, String)>,
    default: String,
}

impl Default for ProfileTable {
    fn default() -> Self {
        ProfileTable {
            roots: Vec::new(),
            accounts: Vec::new(),
            default: WORKSPACE.to_string(),
        }
    }
}

impl ProfileTable {
    /// None without the `padrao` line, which is how a broken file looks to the shell too.
    pub fn parse(text: &str) -> Option<ProfileTable> {
        let mut roots = Vec::new();
        let mut accounts = Vec::new();
        let mut default = None;
        for line in text.lines() {
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["padrao", id] => default = Some(id.to_string()),
                ["claude", id, folder] => accounts.push((id.to_string(), folder.to_string())),
                [id, root] if !NOT_A_PROFILE.contains(&id) => {
                    roots.push((id.to_string(), root.trim_end_matches('/').to_string()));
                }
                _ => {}
            }
        }
        Some(ProfileTable {
            roots,
            accounts,
            default: default?,
        })
    }

    /// The profile of the longest root holding `cwd`, by path component; none, the default.
    pub fn of(&self, cwd: &str) -> &str {
        let cwd = cwd.trim_end_matches('/');
        self.roots
            .iter()
            .filter(|(_, root)| within(cwd, root))
            .max_by_key(|(_, root)| root.len())
            .map_or(&self.default, |(id, _)| id)
    }

    /// The same table with each root by its real path, as `real` resolves it, for reading a folder
    /// that is itself by its real path (`launch::real_folders`); a root that does not resolve stays.
    pub fn resolved(&self, real: impl Fn(&str) -> Option<String>) -> ProfileTable {
        ProfileTable {
            roots: self
                .roots
                .iter()
                .map(|(id, root)| (id.clone(), real(root).unwrap_or_else(|| root.clone())))
                .collect(),
            accounts: self.accounts.clone(),
            default: self.default.clone(),
        }
    }

    /// A folder given by its real path, said under the root that holds it as the table writes
    /// that root (`real` resolves a root, as in `resolved`): the longest root whose real path
    /// holds it. What the rail reads with `of` is then the profile the real path is in. A folder
    /// under no root, or under a root with no link, stays as it is.
    pub fn as_written(&self, real: impl Fn(&str) -> Option<String>, folder: &str) -> String {
        let folder = folder.trim_end_matches('/');
        self.roots
            .iter()
            .filter_map(|(_, root)| {
                let resolved = real(root).unwrap_or_else(|| root.clone());
                let resolved = resolved.trim_end_matches('/').to_string();
                within(folder, &resolved).then_some((root, resolved))
            })
            .max_by_key(|(_, resolved)| resolved.len())
            .map_or_else(
                || folder.to_string(),
                |(root, resolved)| {
                    format!(
                        "{}{}",
                        root.trim_end_matches('/'),
                        &folder[resolved.len()..]
                    )
                },
            )
    }

    /// The roots of a profile, in the table's order; none for an id the table does not have.
    pub fn roots_of(&self, id: &str) -> Vec<String> {
        self.roots
            .iter()
            .filter(|(owner, _)| owner == id)
            .map(|(_, root)| root.clone())
            .collect()
    }

    /// The roots of every other profile that lie inside one of `folders` (the folders a session
    /// may read in, by their real paths, as the roots are): what is under them is that profile's,
    /// not this one's, though the path is inside one of the folders. Taken from the folders and
    /// not from this profile's roots alone, because a session born outside every root is the
    /// default's, and its folder may hold the roots of the others (review of #195).
    ///
    /// It compares paths by their text: the caller passes a table read by real paths
    /// (`ProfileTable::resolved`) and real folders, or a link in either misses the fence. Two cases
    /// fail closed, on purpose: a root two profiles share is fenced from each, and a root of this
    /// profile inside another's that lies inside this one's (A inside B inside A) is fenced with
    /// B's. A note there goes where it went before, never to the wrong profile.
    pub fn fenced_from(&self, id: &str, folders: &[String]) -> Vec<String> {
        self.roots
            .iter()
            .filter(|(owner, root)| {
                owner != id
                    && folders
                        .iter()
                        .any(|folder| within(root, folder.trim_end_matches('/')))
            })
            .map(|(_, root)| root.clone())
            .collect()
    }

    /// The default profile's id.
    pub fn default_id(&self) -> &str {
        &self.default
    }

    /// Every profile, the default first; a profile with several roots is born in the first.
    pub fn views(&self, labels: &BTreeMap<String, String>) -> Vec<ProfileView> {
        let root_of = |id: &str| {
            self.roots
                .iter()
                .find(|(owner, _)| owner == id)
                .map(|(_, root)| root.clone())
        };
        let mut ids = vec![self.default.as_str()];
        for (id, _) in &self.roots {
            if !ids.contains(&id.as_str()) {
                ids.push(id);
            }
        }
        ids.into_iter()
            .map(|id| ProfileView {
                id: id.to_string(),
                root: root_of(id),
                label: labels.get(id).cloned(),
                prepared: false,
                account: self
                    .accounts
                    .iter()
                    .find(|(owner, _)| owner == id)
                    .map(|(_, folder)| folder.clone()),
                pending: None,
            })
            .collect()
    }

    /// The prepared profiles this table does not have, in id order, after its own. An id the table
    /// has is a profile like the others, whatever the policy says. Never in `views`: the centrals are
    /// opened from those, and a prepared profile has none.
    pub fn prepared_views(&self, prepared: &BTreeMap<String, String>) -> Vec<ProfileView> {
        prepared
            .iter()
            .filter(|(id, _)| {
                **id != self.default && !self.roots.iter().any(|(owner, _)| owner == *id)
            })
            .map(|(id, word)| ProfileView {
                id: id.clone(),
                root: None,
                label: Some(word.clone()),
                prepared: true,
                account: None,
                pending: None,
            })
            .collect()
    }
}

/// Where an account's sessions take his Pendências from: the `pendencias` option of the plugin
/// `argos-session`, as the account's `settings.json` holds it (`pluginConfigs`), which every
/// session loads when it starts. The window shows the Argos's list for a profile whose account
/// says `argos`, and the duck-os's for any other, as before.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PendingSource {
    Argos,
    DuckOs,
}

/// The plugin whose option says it, as the settings name it.
pub const ARGOS_SESSION: &str = "argos-session@argos-session-plugin";

/// The source an account's `settings.json` gives: none with the plugin off or absent, or a file
/// that does not read; with it on, `duck-os` as written, and anything else the plugin's default,
/// `argos` (the engine reads a value outside the field's options as unset).
pub fn pending_source(settings: &str) -> Option<PendingSource> {
    let v: serde_json::Value = serde_json::from_str(settings).ok()?;
    let on = v
        .get("enabledPlugins")
        .and_then(|e| e.get(ARGOS_SESSION))
        .and_then(serde_json::Value::as_bool)
        == Some(true);
    if !on {
        return None;
    }
    let written = v
        .get("pluginConfigs")
        .and_then(|c| c.get(ARGOS_SESSION))
        .and_then(|c| c.get("options"))
        .and_then(|o| o.get("pendencias"))
        .and_then(serde_json::Value::as_str);
    Some(if written == Some("duck-os") {
        PendingSource::DuckOs
    } else {
        PendingSource::Argos
    })
}

/// Where `profiles.json` lives in the Argos's home (`ARGOS_HOME`, `~/.argos`).
pub const ARGOS_TABLE: &str = "profiles.json";

/// Who wrote a profile into the Argos's table: `infra/perfis`, or the window ("Novo perfil").
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Owner {
    Perfis,
    Argos,
}

/// One profile of `profiles.json`.
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct ArgosProfile {
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rotulo: Option<String>,
    /// Its roots, the first where its central opens; none only for a prepared profile.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pastas: Vec<String>,
    /// Its Claude Code config folder.
    claude: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    codex: Option<String>,
    /// The file of its central's role; part C reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    papel_central: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    preparado: bool,
    dono: Owner,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct ArgosTable {
    padrao: String,
    perfis: Vec<ArgosProfile>,
}

/// The two perfis files a `profiles.json` stands for, in their own formats: `raizes.tsv` and
/// `politica.json`. Every reader of those (the table, the account folders, the words on screen,
/// the prepared profiles) then reads the Argos's table unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerfisFiles {
    pub table: String,
    pub policy: String,
}

/// A whole path as the path it names, by its text: `.` and empty parts out, `..` takes the part
/// before it (review of #112: `/h/x/../obra` and `/h//obra` are the root `/h/obra`). A link is the
/// daemon's to read, by the real path.
fn normal_path(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    format!("/{}", parts.join("/"))
}

const NOT_JSON: &str = "A tabela de perfis do Argos não é JSON válido";

/// The Argos's own profile table as the perfis files, or why it breaks the rule: a profile id is
/// `^[a-z0-9-]{1,40}$` and appears once; every folder is a whole path, and a root belongs to one
/// profile; a profile that is not prepared has a root; the default is one of the profiles that are
/// not prepared.
pub fn from_argos(json: &str) -> Result<PerfisFiles, String> {
    let t: ArgosTable = serde_json::from_str(json).map_err(|e| format!("{NOT_JSON} ({e})."))?;
    let whole = |p: &str| p.starts_with('/');
    let mut seen: Vec<&str> = Vec::new();
    let mut roots: Vec<(String, &str)> = Vec::new();
    let mut table = String::new();
    let mut accounts = String::new();
    let mut words = serde_json::Map::new();
    let mut ready = serde_json::Map::new();
    for p in &t.perfis {
        let follows = !p.id.is_empty()
            && p.id.len() <= crate::name::NAME_MAX
            && p.id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !follows {
            return Err(format!(
                "O perfil precisa de um nome com letras minúsculas, números e hífen: {}",
                p.id
            ));
        }
        if seen.contains(&p.id.as_str()) {
            return Err(format!("O perfil aparece duas vezes: {}", p.id));
        }
        seen.push(&p.id);
        // A control character would write lines of its own into the table text.
        let control = |p: &str| p.chars().any(char::is_control);
        for folder in p.pastas.iter() {
            if control(folder) {
                return Err(format!(
                    "A pasta do perfil tem um caractere de controle: {folder:?}"
                ));
            }
            if !whole(folder) {
                return Err(format!(
                    "A pasta do perfil pede o caminho inteiro: {folder}"
                ));
            }
            if normal_path(folder) == "/" {
                return Err("A pasta do perfil não pode ser a raiz do disco.".to_string());
            }
        }
        for account in std::iter::once(&p.claude).chain(p.codex.iter()) {
            if control(account) {
                return Err(format!(
                    "A conta do Claude Code tem um caractere de controle: {account:?}"
                ));
            }
            if !whole(account) {
                return Err(format!(
                    "A conta do Claude Code pede o caminho inteiro: {account}"
                ));
            }
        }
        if let Some(role) = &p.papel_central {
            if control(role) {
                return Err(format!(
                    "O papel da central tem um caractere de controle: {role:?}"
                ));
            }
            if !whole(role) {
                return Err(format!("O papel da central pede o caminho inteiro: {role}"));
            }
        }
        let word = p.rotulo.as_deref().map(str::trim).filter(|w| !w.is_empty());
        if p.preparado {
            let word = word.unwrap_or(&p.id);
            ready.insert(p.id.clone(), serde_json::json!({ "rotulo": word }));
            continue;
        }
        if p.pastas.is_empty() {
            return Err(format!("O perfil {} não tem pasta.", p.id));
        }
        for folder in &p.pastas {
            let root = normal_path(folder);
            if let Some((_, owner)) = roots.iter().find(|(r, o)| *r == root && *o != p.id) {
                return Err(format!(
                    "A pasta {root} é de dois perfis: {owner} e {}",
                    p.id
                ));
            }
            table.push_str(&format!("{}\t{root}\n", p.id));
            roots.push((root, &p.id));
        }
        accounts.push_str(&format!("claude\t{}\t{}\n", p.id, p.claude));
        if let Some(codex) = &p.codex {
            accounts.push_str(&format!("codex\t{}\t{codex}\n", p.id));
        }
        if let Some(word) = word {
            words.insert(p.id.clone(), serde_json::json!({ "rotulo": word }));
        }
    }
    if !roots.iter().any(|(_, owner)| *owner == t.padrao) {
        return Err(format!("O perfil padrão não está na tabela: {}", t.padrao));
    }
    table.push_str(&accounts);
    table.push_str(&format!("padrao\t{}\n", t.padrao));
    let policy = serde_json::json!({ "perfis": words, "preparados": ready }).to_string();
    Ok(PerfisFiles { table, policy })
}

/// The new `profiles.json` text when a writer from outside the window (`argosd profiles set`, the
/// perfis) hands in a table, or why it is refused. The profiles that come replace every outside
/// profile of `current` (already held to the rule), in the order given; the window's
/// (`dono: argos`) stay, after them, in their order; the default is the one that comes. The result
/// is held to [`from_argos`].
pub fn set_from_outside(current: Option<&str>, incoming: &str) -> Result<String, String> {
    let read = |json: &str| {
        serde_json::from_str::<ArgosTable>(json).map_err(|e| format!("{NOT_JSON} ({e})."))
    };
    let mut table = read(incoming)?;
    if let Some(p) = table.perfis.iter().find(|p| p.dono == Owner::Argos) {
        return Err(format!(
            "Um perfil criado na janela só muda pela janela: {}.",
            p.id
        ));
    }
    let window = match current {
        Some(json) => read(json)?
            .perfis
            .into_iter()
            .filter(|p| p.dono == Owner::Argos)
            .collect(),
        None => Vec::new(),
    };
    for w in &window {
        if table.perfis.iter().any(|p| p.id == w.id) {
            return Err(format!(
                "O perfil {} foi criado na janela do Argos; escolha outro nome.",
                w.id
            ));
        }
    }
    table.perfis.extend(window);
    let mut text = serde_json::to_string_pretty(&table).map_err(|e| e.to_string())?;
    text.push('\n');
    from_argos(&text)?;
    Ok(text)
}

/// The file of `profile`'s central role in the Argos's table (`papel_central`, slice 3 part C),
/// as the path it names; None when it names none, the profile is not there or the table is out of
/// the rule. argosd then gives the central the role of today.
pub fn central_role(json: &str, profile: &str) -> Option<String> {
    from_argos(json).ok()?;
    let table: ArgosTable = serde_json::from_str(json).ok()?;
    table
        .perfis
        .iter()
        .find(|p| p.id == profile)?
        .papel_central
        .as_deref()
        .map(normal_path)
}

/// A profile the window's "Novo perfil" asks for: its folders already by their real path, the
/// first where its central opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewProfile {
    pub id: String,
    pub rotulo: Option<String>,
    pub pastas: Vec<String>,
    pub claude: String,
}

/// The new `profiles.json` text with a profile made in the window (`dono: argos`) last, the
/// others as they were, or why it is refused. With no table at all it is the default. A root of
/// the table is compared by its real path (`real`, links resolved; review of #117). While the
/// perfis files are the table (`perfis_files`, and no `profiles.json`), it waits: a table with it
/// alone would stand for `raizes.tsv` and leave every profile of the perfis out.
pub fn add_from_window(
    current: Option<&str>,
    perfis_files: bool,
    new: &NewProfile,
    real: impl Fn(&str) -> Option<String>,
) -> Result<String, String> {
    let mut table = match current {
        Some(json) => {
            serde_json::from_str::<ArgosTable>(json).map_err(|e| format!("{NOT_JSON} ({e})."))?
        }
        None if perfis_files => {
            return Err("A tabela de perfis ainda é a do perfis: o perfil novo entra depois que o perfis gravar a do Argos.".into());
        }
        None => ArgosTable {
            padrao: new.id.clone(),
            perfis: Vec::new(),
        },
    };
    if table.perfis.iter().any(|p| p.id == new.id) {
        return Err(format!("Já existe um perfil com esse nome: {}", new.id));
    }
    for folder in new.pastas.iter().filter(|f| f.starts_with('/')) {
        let root = normal_path(folder);
        if let Some(owner) = table.perfis.iter().find(|p| {
            p.pastas.iter().any(|r| {
                let r = normal_path(r);
                real(&r).unwrap_or(r) == root
            })
        }) {
            return Err(format!("A pasta {root} já é do perfil {}.", owner.id));
        }
    }
    table.perfis.push(ArgosProfile {
        id: new.id.clone(),
        rotulo: new.rotulo.clone(),
        pastas: new.pastas.clone(),
        claude: new.claude.clone(),
        codex: None,
        papel_central: None,
        preparado: false,
        dono: Owner::Argos,
    });
    let mut text = serde_json::to_string_pretty(&table).map_err(|e| e.to_string())?;
    text.push('\n');
    from_argos(&text)?;
    Ok(text)
}

/// The accounts a session of a profile takes from argosd at birth, as variables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Accounts {
    pub claude: Option<String>,
    pub codex: Option<String>,
}

impl Accounts {
    /// `CLAUDE_CONFIG_DIR` and `CODEX_HOME`, those it has.
    pub fn vars(&self) -> Vec<(&'static str, String)> {
        let mut vars = Vec::new();
        if let Some(c) = &self.claude {
            vars.push(("CLAUDE_CONFIG_DIR", c.clone()));
        }
        if let Some(c) = &self.codex {
            vars.push(("CODEX_HOME", c.clone()));
        }
        vars
    }
}

/// The accounts argosd names for a session of `profile`: only for a profile made in the window
/// (`dono: argos`), which the perfis `claude` function does not know, and never the default ones
/// (`~/.claude`, `~/.codex`), where Claude Code would move its `.claude.json` into the folder. A
/// profile of the perfis, a table out of the rule or a profile not in it names nothing: the shell
/// chooses, as before. `real` gives a folder's real path, links resolved (None: as written).
pub fn window_accounts(
    json: &str,
    profile: &str,
    user_home: &str,
    real: impl Fn(&str) -> Option<String>,
) -> Accounts {
    if from_argos(json).is_err() {
        return Accounts::default();
    }
    let Ok(table) = serde_json::from_str::<ArgosTable>(json) else {
        return Accounts::default();
    };
    let Some(p) = table
        .perfis
        .iter()
        .find(|p| p.id == profile && p.dono == Owner::Argos)
    else {
        return Accounts::default();
    };
    // Compared by the real path (review of #113): a link to `~/.claude` is `~/.claude`.
    let real_of = |path: &str| {
        let path = normal_path(path);
        real(&path).unwrap_or(path)
    };
    let named = |folder: &str, default: &str| {
        let default = real_of(&format!("{user_home}/{default}"));
        (real_of(folder) != default).then(|| normal_path(folder))
    };
    Accounts {
        claude: named(&p.claude, ".claude"),
        codex: p.codex.as_deref().and_then(|c| named(c, ".codex")),
    }
}

/// The real path of the account the plugin `argos-session` goes into for a session of
/// `profile` (review of #118): only an account the window profile has of its own. Never the
/// default account (`window_accounts` names none), nor one a profile of the perfis uses,
/// compared by the real path: the perfis `aplicar` manages those, and the `leitura` already
/// teaches their sessions the vocabulary.
pub fn plugin_account(
    json: &str,
    profile: &str,
    user_home: &str,
    real: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    let real_of = |path: &str| {
        let path = normal_path(path);
        real(&path).unwrap_or(path)
    };
    let mine = real_of(&window_accounts(json, profile, user_home, &real).claude?);
    let table = serde_json::from_str::<ArgosTable>(json).ok()?;
    let his = table
        .perfis
        .iter()
        .any(|p| p.dono == Owner::Perfis && real_of(&p.claude) == mine);
    (!his).then_some(mine)
}

/// The name of the mark that the plugin went into `account` (a real path), kept by the account,
/// not the profile (review of #118): two window profiles on one account install once, and a
/// profile made again with another account installs again. FNV-1a 64 in hex, stable across
/// builds, so a mark from an older argosd still counts.
pub fn plugin_mark(account: &str) -> String {
    let hash = account.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = "estudio\t/h/estudio\nclaude\tworkspace\t/h/.claude\ncodex\testudio\t/h/.codex-estudio\npadrao\tworkspace\n";

    #[test]
    fn a_folder_has_the_profile_of_its_root() {
        let t = ProfileTable::parse(TABLE).unwrap();
        assert_eq!(t.of("/h/estudio"), "estudio");
        assert_eq!(t.of("/h/estudio/app"), "estudio");
        assert_eq!(t.of("/h/estudio/"), "estudio");
        assert_eq!(t.of("/h/estudio-antigo"), "workspace");
        assert_eq!(t.of("/h/workspace/apps"), "workspace");
    }

    #[test]
    fn a_resolved_table_reads_the_roots_by_their_real_path() {
        let t = ProfileTable::parse("loja\t/var/h/loja\nbar\t/h/bar\npadrao\toficina\n").unwrap();
        // `/var` is a link to `/private/var`, as on macOS; `/h/bar` does not resolve and stays.
        let real = t.resolved(|root| {
            root.strip_prefix("/var")
                .map(|r| format!("/private/var{r}"))
        });
        assert_eq!(real.of("/private/var/h/loja/agente"), "loja");
        assert_eq!(real.of("/var/h/loja/agente"), "oficina");
        assert_eq!(real.of("/h/bar/x"), "bar");
        assert_eq!(real.default_id(), "oficina");
    }

    #[test]
    fn a_profiles_roots_and_the_roots_of_others_inside_them() {
        let t = ProfileTable::parse(
            "oficina\t/h/oficina\noficina\t/h/sotao/\ncliente\t/h/oficina/negocios/cliente\n\
             longe\t/h/longe\npadrao\toficina\n",
        )
        .unwrap();
        assert_eq!(t.roots_of("oficina"), ["/h/oficina", "/h/sotao"]);
        assert_eq!(t.roots_of("cliente"), ["/h/oficina/negocios/cliente"]);
        assert!(t.roots_of("nenhum").is_empty());
        let mine = t.roots_of("oficina");
        // Another profile's root inside one of the folders is fenced off from it; one beside is not.
        assert_eq!(
            t.fenced_from("oficina", &mine),
            ["/h/oficina/negocios/cliente"]
        );
        // Mutation: the outer root fenced from the inner -> the client's session reads nothing.
        assert!(t.fenced_from("cliente", &t.roots_of("cliente")).is_empty());
        assert!(t.fenced_from("longe", &t.roots_of("longe")).is_empty());
        // A session born outside every root is the default's, and its folder holds the others'
        // roots: every one of them is fenced (the review of #195).
        // Mutation: the fence read from the profile's roots alone -> `/h/longe` is the home's.
        assert_eq!(
            t.fenced_from("oficina", &["/h".to_string(), "/h/oficina".to_string()]),
            ["/h/oficina/negocios/cliente", "/h/longe"]
        );
        // A profile's own root inside another of its own roots is never fenced from it.
        // Mutation: the owner left out of the filter -> the profile fences off its own folder.
        let own =
            ProfileTable::parse("casa\t/h/casa\ncasa\t/h/casa/sotao\npadrao\tcasa\n").unwrap();
        assert!(own.fenced_from("casa", &own.roots_of("casa")).is_empty());
    }

    #[test]
    fn the_fence_fails_closed_where_two_profiles_meet() {
        // A root two profiles share is fenced from each: neither reads the other's notes there.
        let shared = ProfileTable::parse("a\t/h/x\nb\t/h/x\npadrao\ta\n").unwrap();
        assert_eq!(shared.fenced_from("a", &shared.roots_of("a")), ["/h/x"]);
        assert_eq!(shared.fenced_from("b", &shared.roots_of("b")), ["/h/x"]);
        // A inside B inside A: B's root is fenced from A, and A's inner root lies under it, so a
        // note of A there goes where it went before.
        let nested = ProfileTable::parse("a\t/h/x\nb\t/h/x/y\na\t/h/x/y/z\npadrao\ta\n").unwrap();
        assert_eq!(nested.fenced_from("a", &nested.roots_of("a")), ["/h/x/y"]);
        assert!(within("/h/x/y/z/nota.md", "/h/x/y"));
    }

    #[test]
    fn a_real_folder_is_said_under_the_root_as_the_table_writes_it() {
        let t = ProfileTable::parse("oficina\t/h/atalho\nloja\t/h/x\npadrao\tw\n").unwrap();
        let real = |p: &str| (p == "/h/atalho").then(|| "/h/real".to_string());
        // Under a root reached through a link: the link's path, which the rail reads as that profile.
        assert_eq!(t.as_written(real, "/h/real/loja"), "/h/atalho/loja");
        assert_eq!(t.as_written(real, "/h/real"), "/h/atalho");
        assert_eq!(t.of(&t.as_written(real, "/h/real/loja")), "oficina");
        // A root with no link, and a folder under no root, stay as they are.
        assert_eq!(t.as_written(real, "/h/x/a"), "/h/x/a");
        assert_eq!(t.as_written(real, "/h/real-antiga/a"), "/h/real-antiga/a");
        assert_eq!(t.as_written(real, "/h/fora"), "/h/fora");
    }

    #[test]
    fn a_longer_root_wins() {
        let t = ProfileTable::parse("a\t/h/x\nb\t/h/x/y\npadrao\ta\n").unwrap();
        assert_eq!(t.of("/h/x/y/z"), "b");
        assert_eq!(t.of("/h/x/z"), "a");
        let t = ProfileTable::parse("b\t/h/x/y\na\t/h/x\npadrao\ta\n").unwrap();
        assert_eq!(t.of("/h/x/y/z"), "b");
        // The case the four copies are held to (spec perfis §4): the outer root first in the file.
        let t = ProfileTable::parse("x\t/h/x\noficina\t/h/x/oficina\npadrao\tw\n").unwrap();
        assert_eq!(t.of("/h/x/oficina/a"), "oficina");
        assert_eq!(t.of("/h/x/oficina-antiga"), "x");
    }

    #[test]
    fn the_harness_home_rows_are_not_profiles() {
        // The table perfis slice 5 writes (03/11/2026): each profile's Claude Code and Codex homes
        // ride along as three columns, which the profile rule leaves out.
        let t = ProfileTable::parse(
            "workspace\t/h/workspace\nestudio\t/h/estudio\nclaude\tworkspace\t/h/.claude\n\
             codex\tworkspace\t/h/.codex\nclaude\testudio\t/h/.claude-estudio\npadrao\tworkspace\n",
        )
        .unwrap();
        assert_eq!(t.default_id(), "workspace");
        assert_eq!(t.of("/h/estudio/cliente"), "estudio");
        assert_eq!(t.of("/h/.claude-estudio"), "workspace");
        let ids: Vec<_> = t
            .views(&BTreeMap::new())
            .into_iter()
            .map(|v| v.id)
            .collect();
        assert_eq!(ids, ["workspace", "estudio"]);
    }

    #[test]
    fn a_profile_view_names_its_claude_account() {
        // The window says when a new profile shares an account (slice 3 part D).
        let t = ProfileTable::parse(TABLE).unwrap();
        let views = t.views(&BTreeMap::new());
        assert_eq!(views[0].account.as_deref(), Some("/h/.claude"));
        assert_eq!(views[1].account, None);
        assert_eq!(
            serde_json::to_string(&views[0]).unwrap(),
            r#"{"id":"workspace","root":null,"label":null,"account":"/h/.claude"}"#
        );
    }

    #[test]
    fn no_default_line_is_no_table() {
        assert_eq!(ProfileTable::parse("estudio\t/h/estudio\n"), None);
        assert_eq!(ProfileTable::parse(""), None);
    }

    #[test]
    fn no_table_is_all_workspace() {
        assert_eq!(ProfileTable::default().of("/h/estudio"), "workspace");
        assert_eq!(
            ProfileTable::default().views(&BTreeMap::new()),
            vec![ProfileView {
                id: "workspace".into(),
                root: None,
                label: None,
                prepared: false,
                account: None,
                pending: None,
            }]
        );
    }

    #[test]
    fn a_profile_has_the_label_the_policy_gives_it() {
        let policy = r#"{"dados":{},"perfis":{"oficina":{"rotulo":"Oficina"},"x":{}}}"#;
        let found = labels(Some(policy));
        assert_eq!(found.get("oficina").map(String::as_str), Some("Oficina"));
        assert_eq!(found.len(), 1);
        let t = ProfileTable::parse("oficina\t/h/oficina\npadrao\tw\n").unwrap();
        let views = t.views(&found);
        assert_eq!(views[0].label, None);
        assert_eq!(views[1].label.as_deref(), Some("Oficina"));
        assert!(labels(Some("not json")).is_empty());
        assert!(labels(None).is_empty());
    }

    #[test]
    fn a_prepared_profile_is_read_apart_from_the_table() {
        // perfis writes the prepared ones under `preparados`, never under `perfis.<id>`: a label
        // there is not a prepared profile, and a blank or missing word is the id.
        // Mutation: read from `perfis` -> "oficina" would be prepared.
        let policy = r#"{"perfis":{"oficina":{"rotulo":"Oficina"}},
            "preparados":{"loja":{"rotulo":"Loja"},"adega":{"rotulo":"  "},"sotao":{}}}"#;
        let found = prepared(Some(policy));
        assert_eq!(
            found.into_iter().collect::<Vec<_>>(),
            [
                ("adega".to_string(), "adega".to_string()),
                ("loja".to_string(), "Loja".to_string()),
                ("sotao".to_string(), "sotao".to_string()),
            ]
        );
        // A policy from before the key, a broken one, or none: no profile is prepared.
        assert!(prepared(Some(r#"{"perfis":{"oficina":{"rotulo":"Oficina"}}}"#)).is_empty());
        assert!(prepared(Some(r#"{"preparados":["loja"]}"#)).is_empty());
        assert!(prepared(Some("not json")).is_empty());
        assert!(prepared(None).is_empty());
    }

    #[test]
    fn the_prepared_views_are_the_prepared_profiles_the_table_does_not_have() {
        // An id in the table is a profile like the others, whatever the policy says: the day it
        // moves, a stale `preparados` entry cannot hide it. Mutation: no look at the table ->
        // "oficina" twice on the rail, once prepared.
        let t = ProfileTable::parse("oficina\t/h/oficina\npadrao\tw\n").unwrap();
        let p = prepared(Some(
            r#"{"preparados":{"oficina":{"rotulo":"Oficina"},"w":{"rotulo":"W"},"loja":{"rotulo":"Loja"}}}"#,
        ));
        assert_eq!(
            t.prepared_views(&p),
            vec![ProfileView {
                id: "loja".into(),
                root: None,
                label: Some("Loja".into()),
                prepared: true,
                account: None,
                pending: None,
            }]
        );
        // The table's own views never carry one: the centrals are opened from them.
        assert!(t.views(&p).iter().all(|v| !v.prepared));
    }

    #[test]
    fn only_a_prepared_profile_says_so_on_the_wire() {
        // A profile like the others is written as before, so an older window reads it unchanged.
        let plain = ProfileView {
            id: "oficina".into(),
            root: Some("/h/oficina".into()),
            label: None,
            prepared: false,
            account: None,
            pending: None,
        };
        assert_eq!(
            serde_json::to_string(&plain).unwrap(),
            r#"{"id":"oficina","root":"/h/oficina","label":null}"#
        );
        let ready = ProfileView {
            id: "loja".into(),
            root: None,
            label: Some("Loja".into()),
            prepared: true,
            account: None,
            pending: None,
        };
        assert_eq!(
            serde_json::to_string(&ready).unwrap(),
            r#"{"id":"loja","root":null,"label":"Loja","prepared":true}"#
        );
        let old: ProfileView = serde_json::from_str(r#"{"id":"oficina","root":null}"#).unwrap();
        assert!(!old.prepared);
    }

    #[test]
    fn views_list_the_default_first() {
        assert_eq!(
            ProfileTable::parse(TABLE).unwrap().views(&BTreeMap::new()),
            vec![
                ProfileView {
                    id: "workspace".into(),
                    root: None,
                    label: None,
                    prepared: false,
                    account: Some("/h/.claude".into()),
                    pending: None,
                },
                ProfileView {
                    id: "estudio".into(),
                    root: Some("/h/estudio".into()),
                    label: None,
                    prepared: false,
                    account: None,
                    pending: None,
                },
            ]
        );
    }
}

#[cfg(test)]
mod argos_table {
    //! The Argos's own profile table (`~/.argos/profiles.json`): it reads as the two perfis files
    //! it stands for.
    use super::*;
    use crate::background::claude_homes;

    const ARGOS: &str = r#"{
        "padrao": "casa",
        "perfis": [
            {"id": "casa", "rotulo": "Casa", "pastas": ["/h/casa", "/h/sotao/"], "claude": "/h/.claude",
             "codex": "/h/.codex", "papel_central": "/h/papel.md", "dono": "perfis"},
            {"id": "obra", "rotulo": "Obra", "pastas": ["/h/obra"], "claude": "/h/.claude-obra", "dono": "argos"},
            {"id": "loja", "rotulo": "Loja", "pastas": [], "claude": "/h/.claude-loja", "preparado": true, "dono": "perfis"}
        ]
    }"#;
    /// What perfis writes today for the same three profiles.
    const TSV: &str = "casa\t/h/casa\ncasa\t/h/sotao\nobra\t/h/obra\nclaude\tcasa\t/h/.claude\ncodex\tcasa\t/h/.codex\nclaude\tobra\t/h/.claude-obra\npadrao\tcasa\n";
    const POLICY: &str = r#"{"perfis":{"casa":{"rotulo":"Casa"},"obra":{"rotulo":"Obra"}},"preparados":{"loja":{"rotulo":"Loja"}}}"#;

    #[test]
    fn it_reads_as_the_perfis_files_it_stands_for() {
        let files = from_argos(ARGOS).unwrap();
        // Mutation: a root left out, the default lost, or the folders of a prepared profile counted.
        assert_eq!(ProfileTable::parse(&files.table), ProfileTable::parse(TSV));
        assert_eq!(
            ProfileTable::parse(&files.table).unwrap().of("/h/sotao/x"),
            "casa"
        );
        assert_eq!(
            ProfileTable::parse(&files.table).unwrap().of("/h/fora"),
            "casa"
        );
        // The account folders, where the background rosters are read.
        assert_eq!(claude_homes(&files.table), claude_homes(TSV));
        // The words on screen and the prepared ones.
        assert_eq!(labels(Some(&files.policy)), labels(Some(POLICY)));
        assert_eq!(prepared(Some(&files.policy)), prepared(Some(POLICY)));
    }

    #[test]
    fn a_profile_with_no_word_shows_its_id() {
        let files = from_argos(r#"{"padrao":"casa","perfis":[{"id":"casa","pastas":["/h/casa"],"claude":"/h/.claude","dono":"argos"}]}"#).unwrap();
        assert!(labels(Some(&files.policy)).is_empty());
        let views = ProfileTable::parse(&files.table)
            .unwrap()
            .views(&labels(Some(&files.policy)));
        assert_eq!(views[0].id, "casa");
        assert_eq!(views[0].label, None);
    }

    #[test]
    fn a_table_out_of_the_rule_is_refused_with_why() {
        let one = |p: &str| format!(r#"{{"padrao":"casa","perfis":[{p}]}}"#);
        let casa = r#"{"id":"casa","pastas":["/h/casa"],"claude":"/h/.claude","dono":"perfis"}"#;
        let cases: Vec<(String, &str)> = vec![
            ("não é JSON".to_string(), "A tabela de perfis do Argos não é JSON válido"),
            (one(r#"{"id":"Casa","pastas":["/h/casa"],"claude":"/h/.claude","dono":"perfis"}"#), "O perfil precisa de um nome com letras minúsculas, números e hífen: Casa"),
            (format!(r#"{{"padrao":"casa","perfis":[{casa},{casa}]}}"#), "O perfil aparece duas vezes: casa"),
            (one(r#"{"id":"casa","pastas":["h/casa"],"claude":"/h/.claude","dono":"perfis"}"#), "A pasta do perfil pede o caminho inteiro: h/casa"),
            (one(r#"{"id":"casa","pastas":["/h/casa"],"claude":".claude","dono":"perfis"}"#), "A conta do Claude Code pede o caminho inteiro: .claude"),
            (one(r#"{"id":"casa","pastas":[],"claude":"/h/.claude","dono":"perfis"}"#), "O perfil casa não tem pasta."),
            (one(r#"{"id":"casa","pastas":["/h/casa"],"claude":"/h/.claude","dono":"outro"}"#), "A tabela de perfis do Argos não é JSON válido"),
            (one(r#"{"id":"casa","pastas":["/h/casa"],"claude":"/h/.claude","dono":"perfis","cor":"azul"}"#), "A tabela de perfis do Argos não é JSON válido"),
            (format!(r#"{{"padrao":"casa","perfis":[{casa},{{"id":"obra","pastas":["/h/casa/"],"claude":"/h/.c","dono":"argos"}}]}}"#), "A pasta /h/casa é de dois perfis: casa e obra"),
            // Review of #110: a folder or an account with a control character would write lines of
            // its own into the table text (another default, another account).
            (one(r#"{"id":"casa","pastas":["/h/x\npadrao\tobra"],"claude":"/h/.claude","dono":"perfis"}"#), "A pasta do perfil tem um caractere de controle: \"/h/x\\npadrao\\tobra\""),
            (one(r#"{"id":"casa","pastas":["/h/casa"],"claude":"/h/.cl\taude","dono":"perfis"}"#), "A conta do Claude Code tem um caractere de controle: \"/h/.cl\\taude\""),
            (one(r#"{"id":"casa","pastas":["/h/casa"],"claude":"/h/.claude","codex":"/h/.co\ndex","dono":"perfis"}"#), "A conta do Claude Code tem um caractere de controle: \"/h/.co\\ndex\""),
            // And a root of "/" would trim to nothing.
            (one(r#"{"id":"casa","pastas":["/"],"claude":"/h/.claude","dono":"perfis"}"#), "A pasta do perfil não pode ser a raiz do disco."),
            (one(r#"{"id":"casa","pastas":["//"],"claude":"/h/.claude","dono":"perfis"}"#), "A pasta do perfil não pode ser a raiz do disco."),
            (one(r#"{"id":"casa","pastas":["/h/.."],"claude":"/h/.claude","dono":"perfis"}"#), "A pasta do perfil não pode ser a raiz do disco."),
            (r#"{"padrao":"rua","perfis":[]}"#.to_string(), "O perfil padrão não está na tabela: rua"),
            (r#"{"padrao":"loja","perfis":[{"id":"loja","pastas":[],"claude":"/h/.c","preparado":true,"dono":"perfis"}]}"#.to_string(), "O perfil padrão não está na tabela: loja"),
        ];
        for (json, why) in cases {
            let got = from_argos(&json).err().unwrap_or_default();
            assert!(
                got.starts_with(why),
                "{json}\n  esperado: {why}\n  veio: {got}"
            );
        }
    }

    /// The table `argosd profiles set` writes.
    mod set {
        use super::*;

        fn ids(text: &str) -> Vec<String> {
            let v: serde_json::Value = serde_json::from_str(text).unwrap();
            v["perfis"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p["id"].as_str().unwrap().to_string())
                .collect()
        }

        const NOW: &str = r#"{"padrao":"casa","perfis":[
            {"id":"casa","pastas":["/h/casa"],"claude":"/h/.claude","dono":"perfis"},
            {"id":"obra","rotulo":"Obra","pastas":["/h/obra"],"claude":"/h/.claude-obra","dono":"argos"},
            {"id":"velho","pastas":["/h/velho"],"claude":"/h/.claude-velho","dono":"perfis"}
        ]}"#;

        #[test]
        fn with_no_table_it_writes_what_comes() {
            let text = set_from_outside(None, ARGOS_OUTSIDE).unwrap();
            assert!(text.ends_with('\n'));
            assert_eq!(from_argos(&text), from_argos(ARGOS_OUTSIDE));
        }

        const ARGOS_OUTSIDE: &str = r#"{"padrao":"casa","perfis":[
            {"id":"rua","pastas":["/h/rua"],"claude":"/h/.claude-rua","dono":"perfis"},
            {"id":"casa","rotulo":"Casa","pastas":["/h/casa-nova"],"claude":"/h/.claude","codex":"/h/.codex",
             "papel_central":"/h/papel.md","dono":"perfis"}
        ]}"#;

        #[test]
        fn it_keeps_the_window_profiles_after_the_outside_ones() {
            let text = set_from_outside(Some(NOW), ARGOS_OUTSIDE).unwrap();
            // Mutation: the window's dropped, the old outside one kept, or the order turned.
            assert_eq!(ids(&text), ["rua", "casa", "obra"]);
            let t = ProfileTable::parse(&from_argos(&text).unwrap().table).unwrap();
            assert_eq!(t.of("/h/casa-nova/x"), "casa");
            assert_eq!(t.of("/h/obra/x"), "obra");
            assert_eq!(t.of("/h/velho/x"), "casa");
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(v["perfis"][2]["rotulo"], "Obra");
            assert_eq!(v["perfis"][2]["dono"], "argos");
            assert_eq!(v["perfis"][1]["papel_central"], "/h/papel.md");
        }

        #[test]
        fn a_root_is_read_as_the_path_it_names() {
            let files = from_argos(r#"{"padrao":"casa","perfis":[
                {"id":"casa","pastas":["/h//a/./b/../casa/"],"claude":"/h/.claude","dono":"perfis"}]}"#)
            .unwrap();
            // Mutation: the text kept as written -> a root no folder of a session ever matches.
            assert_eq!(files.table.lines().next(), Some("casa\t/h/a/casa"));
        }

        #[test]
        fn the_default_is_always_the_one_that_comes() {
            let incoming = r#"{"padrao":"obra","perfis":[
                {"id":"casa","pastas":["/h/casa"],"claude":"/h/.claude","dono":"perfis"}]}"#;
            let text = set_from_outside(Some(NOW), incoming).unwrap();
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(v["padrao"], "obra");
        }

        #[test]
        fn the_written_text_leaves_out_what_was_not_given() {
            let text = set_from_outside(Some(NOW), ARGOS_OUTSIDE).unwrap();
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            let rua = v["perfis"][0].as_object().unwrap();
            let mut keys: Vec<&str> = rua.keys().map(String::as_str).collect();
            keys.sort_unstable();
            assert_eq!(keys, ["claude", "dono", "id", "pastas"]);
        }

        #[test]
        fn what_breaks_the_rule_is_refused_with_why() {
            let casa =
                r#"{"id":"casa","pastas":["/h/casa"],"claude":"/h/.claude","dono":"perfis"}"#;
            let with = |p: &str| format!(r#"{{"padrao":"casa","perfis":[{casa},{p}]}}"#);
            let cases: Vec<(String, &str)> = vec![
                (
                    "{".to_string(),
                    "A tabela de perfis do Argos não é JSON válido",
                ),
                (
                    with(r#"{"id":"rua","pastas":["/h/rua"],"claude":"/h/.c","dono":"argos"}"#),
                    "Um perfil criado na janela só muda pela janela: rua.",
                ),
                (
                    with(r#"{"id":"obra","pastas":["/h/outra"],"claude":"/h/.c","dono":"perfis"}"#),
                    "O perfil obra foi criado na janela do Argos; escolha outro nome.",
                ),
                (
                    with(r#"{"id":"rua","pastas":["/h/obra/"],"claude":"/h/.c","dono":"perfis"}"#),
                    "A pasta /h/obra é de dois perfis: rua e obra",
                ),
                (
                    r#"{"padrao":"rua","perfis":[]}"#.to_string(),
                    "O perfil padrão não está na tabela: rua",
                ),
                (
                    with(r#"{"id":"Rua","pastas":["/h/rua"],"claude":"/h/.c","dono":"perfis"}"#),
                    "O perfil precisa de um nome com letras minúsculas, números e hífen: Rua",
                ),
                // Review of #112: the window's root written another way is the same root.
                (
                    with(
                        r#"{"id":"rua","pastas":["/h/x/../obra"],"claude":"/h/.c","dono":"perfis"}"#,
                    ),
                    "A pasta /h/obra é de dois perfis: rua e obra",
                ),
                (
                    with(r#"{"id":"rua","pastas":["/h//obra"],"claude":"/h/.c","dono":"perfis"}"#),
                    "A pasta /h/obra é de dois perfis: rua e obra",
                ),
                (
                    with(
                        r#"{"id":"rua","pastas":["/h/./obra/."],"claude":"/h/.c","dono":"perfis"}"#,
                    ),
                    "A pasta /h/obra é de dois perfis: rua e obra",
                ),
            ];
            for (json, why) in cases {
                let got = set_from_outside(Some(NOW), &json).err().unwrap_or_default();
                assert!(
                    got.starts_with(why),
                    "{json}\n  esperado: {why}\n  veio: {got}"
                );
            }
        }
    }

    /// The account a session takes when its profile was made in the window: the perfis `claude`
    /// function knows only `raizes.tsv`, so argosd names the account itself.
    mod accounts {
        use super::*;

        const TABLE: &str = r#"{"padrao":"casa","perfis":[
            {"id":"casa","pastas":["/h/casa"],"claude":"/h/.claude-casa","codex":"/h/.codex-casa","dono":"perfis"},
            {"id":"obra","pastas":["/h/obra"],"claude":"/h/.claude-obra","codex":"/h/.codex-obra","dono":"argos"},
            {"id":"loja","pastas":["/h/loja"],"claude":"/h/.claude/","codex":"/h/.codex","dono":"argos"}
        ]}"#;

        /// No link anywhere: each folder is its own real path.
        fn same(_: &str) -> Option<String> {
            None
        }

        #[test]
        fn a_link_to_the_default_account_is_the_default_account() {
            // Review of #113: compared as written, a link to `~/.claude` would be named.
            let table = r#"{"padrao":"obra","perfis":[
                {"id":"obra","pastas":["/h/obra"],"claude":"/h/conta-link","dono":"argos"}]}"#;
            let real = |p: &str| (p == "/h/conta-link").then(|| "/h/.claude".to_string());
            assert!(window_accounts(table, "obra", "/h", real).vars().is_empty());
        }

        #[test]
        fn the_account_follows_the_profile_the_longer_root_gives() {
            // Review of #113: a window profile inside a root of the perfis, and the other way.
            let inner = r#"{"padrao":"casa","perfis":[
                {"id":"casa","pastas":["/h/casa"],"claude":"/h/.claude-casa","dono":"perfis"},
                {"id":"obra","pastas":["/h/casa/obra"],"claude":"/h/.claude-obra","dono":"argos"}]}"#;
            let outer = r#"{"padrao":"casa","perfis":[
                {"id":"casa","pastas":["/h/casa/dentro"],"claude":"/h/.claude-casa","dono":"perfis"},
                {"id":"obra","pastas":["/h/casa"],"claude":"/h/.claude-obra","dono":"argos"}]}"#;
            let account = |json: &str, cwd: &str| {
                let t = ProfileTable::parse(&from_argos(json).unwrap().table).unwrap();
                window_accounts(json, t.of(cwd), "/h", same).claude
            };
            assert_eq!(
                account(inner, "/h/casa/obra/x"),
                Some("/h/.claude-obra".into())
            );
            assert_eq!(account(inner, "/h/casa/x"), None);
            assert_eq!(account(outer, "/h/casa/dentro/x"), None);
            assert_eq!(account(outer, "/h/casa/x"), Some("/h/.claude-obra".into()));
        }

        #[test]
        fn a_window_profile_names_its_accounts() {
            let a = window_accounts(TABLE, "obra", "/h", same);
            assert_eq!(
                a.vars(),
                [
                    ("CLAUDE_CONFIG_DIR", "/h/.claude-obra".to_string()),
                    ("CODEX_HOME", "/h/.codex-obra".to_string())
                ]
            );
        }

        #[test]
        fn a_profile_of_the_perfis_names_nothing() {
            // Mutation: every profile named -> the perfis reserve and proxy skipped for his own.
            assert!(window_accounts(TABLE, "casa", "/h", same).vars().is_empty());
        }

        #[test]
        fn the_default_accounts_are_never_named() {
            // With CLAUDE_CONFIG_DIR, Claude Code keeps `.claude.json` inside the folder: naming
            // `~/.claude` would move it.
            assert!(
                window_accounts(TABLE, "loja", "/h/", same)
                    .vars()
                    .is_empty()
            );
        }

        #[test]
        fn a_window_account_of_its_own_takes_the_plugin() {
            assert_eq!(
                plugin_account(TABLE, "obra", "/h", same),
                Some("/h/.claude-obra".into())
            );
        }

        #[test]
        fn the_default_account_takes_no_plugin() {
            // Review of #118: without CLAUDE_CONFIG_DIR the install lands in his default account.
            assert_eq!(plugin_account(TABLE, "loja", "/h", same), None);
        }

        #[test]
        fn an_account_of_the_perfis_takes_no_plugin() {
            // Review of #118: "Uma que já existe" may be the account of one of his profiles.
            let shared = r#"{"padrao":"casa","perfis":[
                {"id":"casa","pastas":["/h/casa"],"claude":"/h/.claude-casa","dono":"perfis"},
                {"id":"obra","pastas":["/h/obra"],"claude":"/h/.claude-casa/","dono":"argos"},
                {"id":"rua","pastas":["/h/rua"],"claude":"/h/conta-link","dono":"argos"}]}"#;
            let real = |p: &str| (p == "/h/conta-link").then(|| "/h/.claude-casa".to_string());
            assert_eq!(plugin_account(shared, "obra", "/h", real), None);
            assert_eq!(plugin_account(shared, "rua", "/h", real), None);
            assert_eq!(plugin_account(shared, "casa", "/h", real), None);
        }

        #[test]
        fn two_window_profiles_on_one_account_both_take_it() {
            let both = r#"{"padrao":"obra","perfis":[
                {"id":"obra","pastas":["/h/obra"],"claude":"/h/.claude-obra","dono":"argos"},
                {"id":"loja","pastas":["/h/loja"],"claude":"/h/.claude-obra","dono":"argos"}]}"#;
            assert_eq!(
                plugin_account(both, "loja", "/h", same),
                Some("/h/.claude-obra".into())
            );
        }

        #[test]
        fn the_mark_is_the_accounts() {
            let a = plugin_mark("/h/.claude-obra");
            assert_eq!(a, plugin_mark("/h/.claude-obra"));
            assert_ne!(a, plugin_mark("/h/.claude-loja"));
            assert_eq!(a.len(), 16);
            assert!(a.bytes().all(|b| b.is_ascii_hexdigit()));
            // FNV-1a 64 of the empty text: the hash does not change between builds.
            assert_eq!(plugin_mark(""), "cbf29ce484222325");
        }

        #[test]
        fn no_table_or_an_unknown_profile_names_nothing() {
            assert!(window_accounts(TABLE, "rua", "/h", same).vars().is_empty());
            assert!(window_accounts("{", "obra", "/h", same).vars().is_empty());
            assert!(
                window_accounts(r#"{"padrao":"rua","perfis":[]}"#, "rua", "/h", same)
                    .vars()
                    .is_empty()
            );
        }
    }

    /// The central's role of a profile (slice 3 part C): `papel_central` of the Argos's table.
    mod role {
        use super::*;

        const TABLE: &str = r#"{"padrao":"casa","perfis":[
            {"id":"casa","pastas":["/h/casa"],"claude":"/h/.claude","papel_central":"/h//papeis/central.md","dono":"perfis"},
            {"id":"obra","pastas":["/h/obra"],"claude":"/h/.claude-obra","dono":"argos"}]}"#;

        #[test]
        fn a_profile_names_its_role() {
            assert_eq!(
                central_role(TABLE, "casa").as_deref(),
                Some("/h/papeis/central.md")
            );
        }

        #[test]
        fn no_role_named_is_none() {
            assert_eq!(central_role(TABLE, "obra"), None);
            assert_eq!(central_role(TABLE, "rua"), None);
            assert_eq!(central_role("{", "casa"), None);
        }

        #[test]
        fn a_role_out_of_the_rule_is_refused() {
            let one = |role: &str| {
                format!(
                    r#"{{"padrao":"casa","perfis":[{{"id":"casa","pastas":["/h/casa"],"claude":"/h/.claude","papel_central":{role},"dono":"perfis"}}]}}"#
                )
            };
            assert_eq!(
                from_argos(&one(r#""papel.md""#)).err().as_deref(),
                Some("O papel da central pede o caminho inteiro: papel.md")
            );
            assert_eq!(
                from_argos(&one(r#""/h/pa\npel.md""#)).err().as_deref(),
                Some("O papel da central tem um caractere de controle: \"/h/pa\\npel.md\"")
            );
        }
    }

    /// A profile made in the window, "Novo perfil".
    mod window {
        use super::*;

        const NOW: &str = r#"{"padrao":"casa","perfis":[
            {"id":"casa","pastas":["/h/casa"],"claude":"/h/.claude","dono":"perfis"},
            {"id":"obra","pastas":["/h/obra"],"claude":"/h/.claude-obra","dono":"argos"}]}"#;

        fn new(id: &str, folders: &[&str]) -> NewProfile {
            NewProfile {
                id: id.into(),
                rotulo: None,
                pastas: folders.iter().map(|f| f.to_string()).collect(),
                claude: format!("/h/.claude-{id}"),
            }
        }

        fn ids(text: &str) -> Vec<String> {
            let v: serde_json::Value = serde_json::from_str(text).unwrap();
            v["perfis"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p["id"].as_str().unwrap().to_string())
                .collect()
        }

        /// No link anywhere.
        fn same(_: &str) -> Option<String> {
            None
        }

        #[test]
        fn a_root_of_the_table_written_by_a_link_is_the_folder_it_leads_to() {
            // Review of #117: the new folders come by their real path; a root of the perfis
            // written by a link is compared by its real path too.
            let table = r#"{"padrao":"casa","perfis":[
                {"id":"casa","pastas":["/h/atalho-casa"],"claude":"/h/.claude","dono":"perfis"}]}"#;
            let real = |p: &str| (p == "/h/atalho-casa").then(|| "/h/casa".to_string());
            assert_eq!(
                add_from_window(Some(table), false, &new("estudio", &["/h/casa"]), real)
                    .err()
                    .as_deref(),
                Some("A pasta /h/casa já é do perfil casa.")
            );
        }

        #[test]
        fn it_goes_last_as_the_windows_and_keeps_the_default() {
            let text =
                add_from_window(Some(NOW), false, &new("estudio", &["/h/estudio"]), same).unwrap();
            assert_eq!(ids(&text), ["casa", "obra", "estudio"]);
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(v["padrao"], "casa");
            assert_eq!(v["perfis"][2]["dono"], "argos");
            assert_eq!(v["perfis"][2]["claude"], "/h/.claude-estudio");
        }

        #[test]
        fn with_no_table_at_all_it_is_the_default() {
            let text =
                add_from_window(None, false, &new("estudio", &["/h/estudio"]), same).unwrap();
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(v["padrao"], "estudio");
        }

        #[test]
        fn while_the_perfis_files_are_the_table_it_waits() {
            // His Mac until the perfis writes the Argos's table: a profiles.json with only the new
            // one would stand for raizes.tsv and leave all of his profiles out.
            assert_eq!(
                add_from_window(None, true, &new("estudio", &["/h/estudio"]), same)
                    .err()
                    .as_deref(),
                Some(
                    "A tabela de perfis ainda é a do perfis: o perfil novo entra depois que o perfis gravar a do Argos."
                )
            );
        }

        #[test]
        fn what_breaks_the_rule_is_refused_with_why() {
            let cases: Vec<(NewProfile, &str)> = vec![
                (
                    new("casa", &["/h/outra"]),
                    "Já existe um perfil com esse nome: casa",
                ),
                (
                    new("obra", &["/h/outra"]),
                    "Já existe um perfil com esse nome: obra",
                ),
                (
                    new("estudio", &["/h/casa"]),
                    "A pasta /h/casa já é do perfil casa.",
                ),
                (
                    new("estudio", &["/h/outra", "/h//obra/"]),
                    "A pasta /h/obra já é do perfil obra.",
                ),
                (
                    new("Estudio", &["/h/estudio"]),
                    "O perfil precisa de um nome com letras minúsculas, números e hífen: Estudio",
                ),
                (new("estudio", &[]), "O perfil estudio não tem pasta."),
                (
                    new("estudio", &["estudio"]),
                    "A pasta do perfil pede o caminho inteiro: estudio",
                ),
            ];
            for (profile, why) in cases {
                let got = add_from_window(Some(NOW), false, &profile, same)
                    .err()
                    .unwrap_or_default();
                assert_eq!(got, why, "{profile:?}");
            }
        }
    }
}
