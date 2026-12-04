//! argosd, the background process where the argos sessions live: the PTYs, the screen kept for
//! each, the registry in `~/.argos/` and a private Unix socket. No TCP port, ever.

mod actions;
mod asks_live;
pub mod asks_store;
mod board_store;
mod central;
pub use central::utc_offset;
mod chiefs;
pub mod cli;
mod company_store;
mod confirm_store;
mod drain;
mod front_store;
mod gh;
mod groups_store;
mod janus_watch;
mod jobs;
#[cfg(target_os = "macos")]
pub mod launchd;
mod mail_store;
pub mod mcp;
pub mod mirror;
pub mod notes;
mod pages_store;
mod parity;
mod paths;
mod pause;
mod peek;
#[doc(hidden)]
pub mod peer;
mod pending_source;
mod pending_store;
pub mod platform;
mod procs;
pub mod profiles;
mod recent;
mod remote_store;
mod server;
mod session;
mod sleep;
mod store;
mod talk_store;
mod terminal;
mod today_live;
#[cfg(windows)]
pub mod trampoline;
mod transcript;
pub mod transport;
mod watch_store;
mod waves;
pub(crate) mod worker_stop;

use std::io;

use tokio::sync::watch;

pub use paths::{Paths, socket_path};
/// When a process started, as argosd reads it (`procs::started`): for the tests of the pause.
#[doc(hidden)]
pub use procs::started as process_started;

/// Serves until `shutdown` turns true. Refuses (`argosd já está rodando`) when another argosd
/// answers on the socket in `paths.home`. Every session of an earlier process is closed in the
/// registry: their processes died with it.
pub fn run(paths: Paths, shutdown: watch::Receiver<bool>) -> io::Result<()> {
    let listener = server::bind(&paths.home)?;
    let now = server::now();
    let mut registry = store::load(&paths.home, now)?;
    let back = registry.after_restart(now);
    if back > 0 {
        eprintln!(
            "argosd: {back} sessão(ões) fechada(s) pelo reinício voltam sem esperar as 20 acordadas"
        );
    }
    let mut mail = mail_store::Mail::load(&paths.home, now);
    // No column terminal lives yet: the shells died with the earlier process, so none keeps a row.
    // A message waiting does, as in every later turn (review of #145).
    let before: Vec<(String, Option<String>)> = registry
        .records
        .iter()
        .map(|r| (r.key.clone(), r.claude_session_id.clone()))
        .collect();
    registry.expire(now, |key| mail.waits_for(key, now));
    mail.keep_rows_of(&paths.home, &registry);
    // The old pages: the rows that just left take their files, and a file left for seven days
    // leaves, but never one a row on the rail holds.
    let held = |c: &str| registry.holder_of(c).is_some();
    let mut pages = pages_store::Pages::default();
    for (key, conversation) in before.iter().filter(|(k, _)| registry.get(k).is_none()) {
        let gone = pages.forget(&paths.home, key, conversation.as_deref(), held);
        pages_store::log_forgot(key, gone);
    }
    let old = pages_store::sweep_old(&paths.home, std::time::SystemTime::now(), held);
    if old > 0 {
        eprintln!("argosd: {old} arquivo(s) de páginas parados há 7 dias saíram ao subir");
    }
    store::save(&paths.home, &registry)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("argosd")
        .enable_all()
        .build()?;
    runtime.block_on(server::serve(paths, listener, registry, mail, shutdown))
}
