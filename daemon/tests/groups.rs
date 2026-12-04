//! Groups of the rail: the window makes, renames and takes away a group, a folder with a label,
//! and each session is in the group whose folder holds its own.

mod support;

use std::fs;

use argos_core::proto::{Group, Message, Request};
use support::{Opts, TestDaemon, reply_error};

fn folder(d: &TestDaemon, name: &str) -> String {
    let path = d.work().join(name);
    fs::create_dir_all(&path).unwrap();
    fs::canonicalize(&path).unwrap().display().to_string()
}

fn make(label: &str, folder: &str) -> Request {
    Request::GroupCreate {
        // With no table of profiles, every folder is in the default one.
        profile: "workspace".into(),
        label: label.into(),
        folder: folder.into(),
        folders: vec![],
        nonce: String::new(),
    }
}

fn groups_heard(c: &mut support::TestClient, pred: impl Fn(&[Group]) -> bool) -> Vec<Group> {
    match c.next_matching(
        |m| matches!(m, Message::Sessions { groups, .. } if pred(groups)),
        support::TIMEOUT,
    ) {
        Message::Sessions { groups, .. } => groups,
        _ => unreachable!(),
    }
}

#[test]
fn a_session_in_the_folder_of_a_group_is_in_it() {
    let d = TestDaemon::start(Opts::default());
    let loja = folder(&d, "loja");
    let mut c = d.client();
    assert_eq!(reply_error(&c.request(make("Loja", &loja))), None);
    let groups = groups_heard(&mut c, |g| !g.is_empty());
    assert_eq!(groups[0].label, "Loja");
    assert_eq!(groups[0].folder, loja);
    let id = groups[0].id.clone();

    let inside = folder(&d, "loja/api");
    let key = c.create("na-loja", &inside);
    let outside = c.create("fora", &d.work_str());
    let sessions = c.next_sessions(|s| s.len() >= 2);
    let of = |k: &str| sessions.iter().find(|s| s.key == k).unwrap().group.clone();
    assert_eq!(of(&key), Some(id.clone()));
    assert_eq!(of(&outside), None);

    // The file keeps it for the next life of the argosd.
    let text = fs::read_to_string(d.paths.home.join("groups.json")).unwrap();
    assert!(text.contains(&id), "{text}");
}

#[test]
fn rename_and_remove_reach_the_rail_and_the_sessions_stay() {
    let d = TestDaemon::start(Opts::default());
    let loja = folder(&d, "loja");
    let mut c = d.client();
    c.request(make("Loja", &loja));
    let id = groups_heard(&mut c, |g| !g.is_empty())[0].id.clone();
    let key = c.create("na-loja", &loja);

    let renamed = c.request(Request::GroupEdit {
        group: id.clone(),
        label: "Loja nova".into(),
        folders: vec![],
        nonce: String::new(),
    });
    assert_eq!(reply_error(&renamed), None);
    groups_heard(&mut c, |g| {
        g.first().is_some_and(|g| g.label == "Loja nova")
    });

    let removed = c.request(Request::GroupRemove {
        group: id.clone(),
        nonce: String::new(),
    });
    assert_eq!(reply_error(&removed), None);
    let sessions = c.next_sessions(|s| s.iter().any(|s| s.key == key && s.group.is_none()));
    assert!(sessions.iter().any(|s| s.key == key && s.open));
}

#[test]
fn what_cannot_be_a_group_is_refused() {
    let d = TestDaemon::start(Opts::default());
    let loja = folder(&d, "loja");
    let mut c = d.client();
    let gone = d.work().join("sumiu").display().to_string();
    assert_eq!(
        reply_error(&c.request(make("Sumiu", &gone))).as_deref(),
        Some(format!("A pasta não existe: {gone}").as_str())
    );
    assert_eq!(
        reply_error(&c.request(make("  ", &loja))).as_deref(),
        Some(argos_core::groups::BAD_LABEL)
    );
    c.request(make("Loja", &loja));
    assert_eq!(
        reply_error(&c.request(make("Outra", &loja))).as_deref(),
        Some(format!("A pasta {loja} já é do grupo Loja.").as_str())
    );
    let other = Request::GroupCreate {
        profile: "pessoal".into(),
        label: "Loja".into(),
        folder: loja.clone(),
        folders: vec![],
        nonce: String::new(),
    };
    assert_eq!(
        reply_error(&c.request(other)).as_deref(),
        Some(
            format!("A pasta {loja} é do perfil workspace; o grupo fica no perfil pessoal.")
                .as_str()
        )
    );
    assert_eq!(
        reply_error(&c.request(Request::GroupRemove {
            group: "nenhum".into(),
            nonce: String::new(),
        }))
        .as_deref(),
        Some(argos_core::groups::GONE)
    );
}

#[test]
fn a_group_keeps_the_folders_its_sessions_also_work_in() {
    let d = TestDaemon::start(Opts::default());
    let loja = folder(&d, "loja");
    let api = folder(&d, "api");
    let docs = folder(&d, "docs");
    let mut c = d.client();
    // The group's own folder and a repeated one are left out, as in a session's.
    let reply = c.request(Request::GroupCreate {
        profile: "workspace".into(),
        label: "Loja".into(),
        folder: loja.clone(),
        folders: vec![api.clone(), loja.clone(), format!("{api}/")],
        nonce: String::new(),
    });
    assert_eq!(reply_error(&reply), None);
    let groups = groups_heard(&mut c, |g| !g.is_empty());
    assert_eq!(groups[0].folders, std::slice::from_ref(&api));
    let id = groups[0].id.clone();

    let edited = c.request(Request::GroupEdit {
        group: id.clone(),
        label: "Loja".into(),
        folders: vec![docs.clone(), api.clone()],
        nonce: String::new(),
    });
    assert_eq!(reply_error(&edited), None);
    let groups = groups_heard(&mut c, |g| g.first().is_some_and(|g| g.folders.len() == 2));
    assert_eq!(groups[0].folders, [docs.clone(), api.clone()]);
    // A session in a folder beyond the group's own is not in it.
    let key = c.create("na-api", &api);
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.key == key));
    assert_eq!(sessions.iter().find(|v| v.key == key).unwrap().group, None);
}

#[test]
fn the_folders_of_a_group_are_refused_as_a_session_s() {
    let d = TestDaemon::start(Opts::default());
    let loja = folder(&d, "loja");
    let mut c = d.client();
    let gone = d.work().join("sumiu").display().to_string();
    let with = |folders: Vec<String>| Request::GroupCreate {
        profile: "workspace".into(),
        label: "Loja".into(),
        folder: loja.clone(),
        folders,
        nonce: String::new(),
    };
    assert_eq!(
        reply_error(&c.request(with(vec![gone.clone()]))).as_deref(),
        Some(format!("A pasta não existe: {gone}").as_str())
    );
    let nine: Vec<String> = (0..9).map(|n| folder(&d, &format!("p{n}"))).collect();
    assert_eq!(
        reply_error(&c.request(with(nine))).as_deref(),
        Some("Um grupo leva até 8 pastas a mais.")
    );
    assert_eq!(
        reply_error(&c.request(with(vec!["relativa".into()]))).as_deref(),
        Some("A pasta a mais pede o caminho inteiro: relativa")
    );
}

#[test]
fn a_group_in_a_profile_whose_root_is_a_link_is_of_that_profile() {
    // The profile's root is reached through a link, as a session's folder is read: by the real path
    // of both, so the folder under the link's target is of that profile.
    let d = TestDaemon::start(Opts {
        table: Some("oficina\t{root}/atalho\npadrao\tworkspace\n".into()),
        ..Opts::default()
    });
    let root = d.paths.user_home.clone();
    let real = root.join("oficina-real/loja");
    fs::create_dir_all(&real).unwrap();
    std::os::unix::fs::symlink(root.join("oficina-real"), root.join("atalho")).unwrap();
    let mut c = d.client();
    let reply = c.request(Request::GroupCreate {
        profile: "oficina".into(),
        label: "Loja".into(),
        folder: real.display().to_string(),
        folders: vec![],
        nonce: String::new(),
    });
    assert_eq!(reply_error(&reply), None);
    let groups = groups_heard(&mut c, |g| !g.is_empty());
    assert_eq!(groups[0].profile, "oficina");
    // Kept as the table writes the root, so a session its "+" opens there is of that profile and
    // in that group on the rail.
    assert_eq!(
        groups[0].folder,
        root.join("atalho/loja").display().to_string()
    );
    let key = c.create("na-loja", &groups[0].folder);
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.key == key));
    let row = sessions.iter().find(|v| v.key == key).unwrap();
    assert_eq!(
        (row.profile.as_str(), row.group.as_deref()),
        ("oficina", Some(groups[0].id.as_str()))
    );
}
