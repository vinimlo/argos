//! The accounts proxy on Windows, for a setup that puts it beside the window: the installer
//! carries no proxy and writes no Run key for it. The window's `--contas` opens no window: when
//! this account has its queue (`<argos home>\contas\politica.json`, in the perfis' format) and
//! nothing answers on the proxy's port yet, it starts the copy of the perfis' proxy
//! (`proxy\conta_proxy.py`) with the embedded Python beside the window, detached. The proxy reads
//! each account's token from its folder: no secret goes on its line or in the environment given
//! here.

use std::path::{Path, PathBuf};

use argos_core::windows::{PROXY_PORT, claude_from, proxy_argv};

pub fn start() {
    let Ok(paths) = argosd::Paths::from_env() else {
        return;
    };
    let folder = argosd::platform::accounts_folder(&paths.home);
    if !folder.join("politica.json").is_file() || argosd::platform::answers_on_loopback(PROXY_PORT)
    {
        return;
    }
    let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    else {
        return;
    };
    let python = dir.join("python").join("pythonw.exe");
    let script = dir.join("proxy").join("conta_proxy.py");
    if !python.is_file() || !script.is_file() {
        return;
    }
    let argv = proxy_argv(
        &python.display().to_string(),
        &script.display().to_string(),
        &claude(&paths.claude, &paths.user_home),
        PROXY_PORT,
    );
    let mut command = std::process::Command::new(&argv[0]);
    command
        .args(&argv[1..])
        .current_dir(&folder)
        .env("PERFIS_DIR", &folder);
    crate::client::detached(&mut command);
}

/// The Claude Code the proxy runs to refresh an account's token: as argosd finds it for a session,
/// on the PATH or in the native installer's folder; that folder's when none is found yet, since he
/// may install it later.
fn claude(given: &str, home: &Path) -> String {
    let native: PathBuf = home.join(".local").join("bin");
    let path = std::env::var("PATH").unwrap_or_default();
    claude_from(given, &format!("{path};{}", native.display()), |p| {
        Path::new(p).is_file()
    })
    .unwrap_or_else(|_| native.join("claude.exe").display().to_string())
}
