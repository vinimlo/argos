//! The processes above a process, as `ps` names them: a turn comes from inside its session when
//! the session's process is among the sender's ancestors, and a tool's caller is the session
//! whose process is among its own.

/// The processes above `pid`, its parent first, at most 16, stopping at 1.
pub fn ancestors_of(pid: u32) -> Vec<u32> {
    let mut chain = Vec::new();
    let mut pid = parent_of(pid);
    while let Some(p) = pid {
        if p <= 1 || chain.len() >= 16 || chain.contains(&p) {
            break;
        }
        chain.push(p);
        pid = parent_of(p);
    }
    chain
}

/// What a shell is called in `ps`: a hook's command runs under one, and the record's process is
/// the first above the hook that is not one (Janus's `harness_pid`).
#[cfg(unix)]
const SHELLS: [&str; 6] = ["sh", "bash", "zsh", "dash", "fish", "ksh"];
/// On Windows a hook runs under Git Bash, PowerShell or cmd.
#[cfg(windows)]
const SHELLS: [&str; 9] = [
    "sh",
    "bash",
    "zsh",
    "dash",
    "fish",
    "ksh",
    "pwsh",
    "powershell",
    "cmd",
];

/// The first process from `pid` up that is not a shell, from one `ps` call.
pub fn harness_from(pid: u32) -> Option<u32> {
    #[cfg(windows)]
    let table = crate::platform::win::processes()?;
    #[cfg(unix)]
    let table = table()?;
    let mut at = pid;
    for _ in 0..64 {
        let (parent, comm) = table.get(&at)?;
        let name = shell_name(comm);
        if !SHELLS.contains(&name) {
            return Some(at);
        }
        at = *parent;
    }
    None
}

/// The program's name in a `ps` command, without its folder or a login shell's `-`.
#[cfg(unix)]
fn shell_name(comm: &str) -> &str {
    comm.rsplit('/')
        .next()
        .unwrap_or(comm)
        .trim_start_matches('-')
}

/// The same from an image name of the process table, which ends in `.exe`.
#[cfg(windows)]
fn shell_name(comm: &str) -> &str {
    let name = comm.rsplit(['/', '\\']).next().unwrap_or(comm);
    name.strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".EXE"))
        .unwrap_or(name)
}

#[cfg(test)]
thread_local! {
    /// In a test, `table` answers nothing on this thread, as a `ps` that does not answer.
    pub(crate) static NO_PS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// pid → (parent, command) of every process, from one `ps` call.
#[cfg(unix)]
pub fn table() -> Option<argos_core::pause::Table> {
    #[cfg(test)]
    if NO_PS.with(std::cell::Cell::get) {
        return None;
    }
    let out = std::process::Command::new("/bin/ps")
        .args(["-axo", "pid=,ppid=,comm="])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let table: std::collections::HashMap<u32, (u32, String)> = text
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let pid = parts.next()?.parse().ok()?;
            let ppid = parts.next()?.parse().ok()?;
            let comm = parts.collect::<Vec<_>>().join(" ");
            Some((pid, (ppid, comm)))
        })
        .collect();
    Some(table)
}

/// `root` and what runs below it now, in the order a pause stops them (`pause::freeze_order`):
/// the processes in `outside` and a `caffeinate` stay out, with what runs below them. Nothing
/// when `ps` does not answer. A pause of many rows reads `table` once for all of them instead.
#[cfg(unix)]
#[cfg_attr(not(test), allow(dead_code))]
pub fn tree(root: u32, outside: &std::collections::HashSet<u32>) -> Vec<u32> {
    table()
        .map(|t| argos_core::pause::freeze_order(root, &t, outside))
        .unwrap_or_default()
}

/// When `pid` started, in Unix seconds, or None when nothing can say (the process is gone, or
/// neither the kernel nor `ps` answers). macOS reuses pids, so a record's pid that is alive may be
/// another process (`argos_core::pid::reused`).
pub fn started(pid: u32) -> Option<i64> {
    #[cfg(unix)]
    {
        let pid = libc::pid_t::try_from(pid).ok().filter(|p| *p > 0)?;
        started_by_kernel(pid).or_else(|| started_by_ps(pid))
    }
    #[cfg(windows)]
    {
        crate::platform::started(pid)
    }
}

/// The start the kernel keeps, by `sysctl(KERN_PROC_PID)`, as `ps` reads it: it answers for a
/// process of any user (`proc_pidinfo` answers 0 for one of root's, the case of 26/11).
#[cfg(target_os = "macos")]
fn started_by_kernel(pid: libc::pid_t) -> Option<i64> {
    let buf = kinfo_proc(pid)?;
    // SAFETY: `kinfo_proc` gives at least 648 bytes, and a `timeval` starts the first of them.
    let start: libc::timeval = unsafe { std::ptr::read_unaligned(buf.as_ptr().cast()) };
    (start.tv_sec > 0).then_some(start.tv_sec)
}

/// The parent the kernel keeps, by `sysctl(KERN_PROC_PID)` as `ps` reads it, with no process
/// started: a `ps` cost 4 to 7 ms a step (up to 42 at the p95), and a queue ticket walks five
/// steps up from an agent's shell to find the central.
#[cfg(target_os = "macos")]
pub(crate) fn parent_by_kernel(pid: u32) -> Option<u32> {
    let buf = kinfo_proc(libc::pid_t::try_from(pid).ok()?)?;
    // `kp_eproc.e_ppid`: `kp_proc` is 296 bytes, and `e_ppid` sits 264 bytes into `kp_eproc`.
    let ppid = i32::from_ne_bytes(buf[560..564].try_into().ok()?);
    u32::try_from(ppid).ok()
}

/// The parent from `/proc/<pid>/stat`: field 4, the second after the command.
#[cfg(target_os = "linux")]
pub(crate) fn parent_by_kernel(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The command, in parentheses, may hold spaces and parentheses: the fields follow the last.
    let after = &stat[stat.rfind(')')? + 1..];
    after.split_whitespace().nth(1)?.parse().ok()
}

/// The kernel's `struct kinfo_proc` (648 bytes) of `pid`, which the libc crate does not declare
/// for macOS. It answers for a process of any user.
#[cfg(target_os = "macos")]
fn kinfo_proc(pid: libc::pid_t) -> Option<[u8; 1024]> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid];
    let mut buf = [0u8; 1024];
    let mut len = buf.len();
    // SAFETY: the name has 4 levels, `buf` holds `len` bytes, and nothing new is set.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            4,
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    // A pid with no process answers 0 with no bytes.
    (rc == 0 && len >= 648).then_some(buf)
}

/// The start from `/proc`: the boot time (`btime` of `/proc/stat`) and the clock ticks after it
/// that `/proc/<pid>/stat` says the process started at. The same at every read, as on the Mac,
/// so a pause's record of a process matches it again.
#[cfg(target_os = "linux")]
fn started_by_kernel(pid: libc::pid_t) -> Option<i64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The command, in parentheses, may hold spaces and parentheses: the fields follow the last.
    let after = &stat[stat.rfind(')')? + 1..];
    // `starttime` is field 22; the state, field 3, is the first after the command.
    let ticks: i64 = after.split_whitespace().nth(19)?.parse().ok()?;
    let boot: i64 = std::fs::read_to_string("/proc/stat")
        .ok()?
        .lines()
        .find_map(|l| l.strip_prefix("btime ")?.trim().parse().ok())?;
    // SAFETY: sysconf only reads a constant of the system.
    let hz = i64::from(i32::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) }).ok()?);
    (hz > 0).then(|| boot + ticks / hz)
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "linux"))))]
fn started_by_kernel(_pid: libc::pid_t) -> Option<i64> {
    None
}

/// The start from how long `ps -o etime=` says the process has run, in every locale (`lstart`
/// is in his: "qui 26 nov").
#[cfg(unix)]
fn started_by_ps(pid: libc::pid_t) -> Option<i64> {
    let out = std::process::Command::new("/bin/ps")
        .args(["-o", "etime=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    let ran = argos_core::pid::elapsed(&String::from_utf8_lossy(&out.stdout))
        .filter(|_| out.status.success())?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some(i64::try_from(now).ok()? - ran)
}

fn parent_of(pid: u32) -> Option<u32> {
    crate::platform::parent_of(pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_child_is_in_the_tree_of_this_process() {
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("5")
            .spawn()
            .unwrap();
        let me = std::process::id();
        let all = tree(me, &std::collections::HashSet::new());
        let at = |p: u32| all.iter().position(|&q| q == p);
        assert_eq!(at(me), Some(0), "{all:?}");
        assert!(at(child.id()).is_some(), "{all:?}");
        let without = tree(me, &std::collections::HashSet::from([child.id()]));
        assert!(!without.contains(&child.id()), "{without:?}");
        assert!(without.contains(&me));
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn a_process_started_before_now() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        // Both ways, so the one the other platform uses is proved here too.
        let pid = child.id() as libc::pid_t;
        for got in [started(child.id()), started_by_ps(pid)] {
            let got = got.expect("a live process has a start");
            assert!((now - 2..=now + 10).contains(&got), "{got} vs {now}");
        }
        if cfg!(any(target_os = "macos", target_os = "linux")) {
            let first = started_by_kernel(pid).expect("the kernel says it");
            // The same at every read: a pause matches a process by it.
            assert_eq!(started_by_kernel(pid), Some(first));
        }
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(started(child.id()), None);
        assert_eq!(started(0), None);
    }

    #[test]
    fn this_process_is_below_its_parent() {
        let chain = ancestors_of(std::process::id());
        assert_eq!(chain.first(), Some(&std::os::unix::process::parent_id()));
    }

    /// The kernel says every parent `ps` says, root's processes too, with no process started.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn the_kernel_says_each_parent_as_ps_does() {
        let table = table().expect("ps answers");
        let mut checked = 0;
        for (&pid, (ppid, _)) in &table {
            // A process may end, or lose its parent to init, between the two reads.
            let Some(got) = parent_by_kernel(pid) else {
                continue;
            };
            assert!(got == *ppid || got == 1, "{pid}: ps {ppid}, kernel {got}");
            checked += 1;
        }
        assert!(checked >= table.len() / 2, "{checked} of {}", table.len());
    }

    #[cfg(unix)]
    #[test]
    fn a_child_has_this_process_as_parent_and_none_once_gone() {
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id();
        assert_eq!(crate::platform::parent_of(pid), Some(std::process::id()));
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(crate::platform::parent_of(pid), None);
    }
}
