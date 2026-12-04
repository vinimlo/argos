// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // At logon on Windows (the installer's Run key): start argosd, detached, and open no window.
    // argosd is a console program, and the Run key starting it straight would show a console.
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some("--argosd") {
        argos_lib::start_argosd();
        return;
    }
    // The accounts proxy: only when one lies beside the window, for an account with its queue.
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some("--contas") {
        argos_lib::start_proxy();
        return;
    }
    // On Linux: `--desinstalar` takes the install away; run from the AppImage, the window installs
    // it and starts the installed one (`appimage::settle`, which does not return then).
    #[cfg(target_os = "linux")]
    {
        if std::env::args().nth(1).as_deref() == Some("--desinstalar") {
            std::process::exit(argos_lib::appimage::uninstall());
        }
        argos_lib::appimage::settle();
    }
    argos_lib::run();
}
