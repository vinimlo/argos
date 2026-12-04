//! A session born with no name (a group's "+"): it opens with no `-n`, so Claude Code titles its
//! conversation from the first prompt, and the row takes that title and the name it gives, once.

mod support;

use std::fs;

use argos_core::proto::Request;
use argos_core::registry::Registry;
use support::{Opts, TestClient, TestDaemon, reply_error, reply_key};

fn registry_on_disk(d: &TestDaemon) -> Registry {
    Registry::from_json(&fs::read_to_string(d.paths.home.join("sessions.json")).unwrap()).unwrap()
}

fn create(c: &mut TestClient, name: &str, cwd: &str, auto_title: bool) -> String {
    let reply = c.request(Request::Create {
        name: name.into(),
        cwd: cwd.into(),
        resume: None,
        prompt: None,
        folders: vec![],
        nonce: String::new(),
        auto_title,
    });
    assert_eq!(reply_error(&reply), None);
    let key = reply_key(&reply).unwrap();
    c.attach(&key, 100, 30);
    c.wait_text(&key, "args:");
    key
}

const TITLE: &str = "Login no Safari com sessão expirada";

#[test]
fn a_session_born_with_no_name_takes_its_title_and_a_name_from_it() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let key = create(&mut c, "loja", &d.work_str(), true);
    // Born with no `-n`: the stand-in writes its argv under the name it was given, none.
    assert!(d.work().join("argv-.bin").exists());
    assert!(registry_on_disk(&d).get(&key).unwrap().auto_title);

    c.input(&key, "rotulo\r");
    let sessions = c.next_sessions(|s| {
        s.iter()
            .any(|v| v.key == key && v.title.as_deref() == Some(TITLE))
    });
    let row = sessions.iter().find(|v| v.key == key).unwrap();
    assert_eq!(row.name, "login-no-safari-com-sessao-expirada");
    let kept = registry_on_disk(&d);
    let r = kept.get(&key).unwrap();
    assert_eq!(r.title.as_deref(), Some(TITLE));
    assert!(!r.auto_title);
}

#[test]
fn a_session_he_named_never_takes_a_title() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let key = create(&mut c, "loja", &d.work_str(), false);
    assert!(d.work().join("argv-loja.bin").exists());
    c.input(&key, "rotulo\r");
    c.input(&key, "depois\r");
    c.wait_text(&key, "eco:depois");
    std::thread::sleep(std::time::Duration::from_millis(400));
    let sessions = TestClient::current(&d.socket());
    let row = sessions.iter().find(|v| v.key == key).unwrap();
    assert_eq!((row.name.as_str(), row.title.as_deref()), ("loja", None));
}

#[test]
fn renaming_takes_the_title_away() {
    let d = TestDaemon::start(Opts::default());
    let mut c = d.client();
    let key = create(&mut c, "loja", &d.work_str(), true);
    c.input(&key, "rotulo\r");
    c.next_sessions(|s| s.iter().any(|v| v.key == key && v.title.is_some()));
    // `/rename` inside the session: the stand-in's title says the new name.
    c.input(&key, "titulo\r");
    let sessions = c.next_sessions(|s| s.iter().any(|v| v.key == key && v.name == "novo-nome"));
    let row = sessions.iter().find(|v| v.key == key).unwrap();
    assert_eq!(row.title, None);
}
