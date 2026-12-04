//! The edges where Unix and Windows differ, so the rest of argosd reads the same on both. The Unix
//! side is what argosd did before, moved here unchanged.
//!
//! On Windows a file's mode has no meaning: `~/.argos` lives in the user's profile folder, whose
//! ACL gives it to the user, SYSTEM and the administrators, as `0600` leaves a file to its owner
//! and root.

use std::fs;
use std::io;
use std::path::Path;

/// `mode` on the way a file or a folder is created: on Unix its permission bits, on Windows
/// nothing (the folder's ACL).
pub trait PrivateMode {
    fn private_mode(&mut self, mode: u32) -> &mut Self;
}

#[cfg(unix)]
impl PrivateMode for fs::OpenOptions {
    fn private_mode(&mut self, mode: u32) -> &mut Self {
        use std::os::unix::fs::OpenOptionsExt;
        self.mode(mode)
    }
}

#[cfg(unix)]
impl PrivateMode for fs::DirBuilder {
    fn private_mode(&mut self, mode: u32) -> &mut Self {
        use std::os::unix::fs::DirBuilderExt;
        self.mode(mode)
    }
}

#[cfg(windows)]
impl PrivateMode for fs::OpenOptions {
    fn private_mode(&mut self, _mode: u32) -> &mut Self {
        self
    }
}

#[cfg(windows)]
impl PrivateMode for fs::DirBuilder {
    fn private_mode(&mut self, _mode: u32) -> &mut Self {
        self
    }
}

/// Sets the permission bits of `path` on Unix; nothing on Windows.
pub fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
    }
    #[cfg(windows)]
    {
        let _ = (path, mode);
        Ok(())
    }
}

/// Reads into `buf` from `offset` of `file`, without regard to where its cursor is: `pread` on
/// Unix; on Windows a positioned read, which moves the cursor (a file opened to append still
/// writes at its end).
pub fn read_at(file: &fs::File, buf: &mut [u8], offset: u64) -> io::Result<usize> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::read_at(file, buf, offset)
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::FileExt::seek_read(file, buf, offset)
    }
}

/// Sets the permission bits of an open `file` on Unix (`fchmod`, no second lookup of its path);
/// nothing on Windows.
pub fn set_file_mode(file: &fs::File, mode: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(mode))
    }
    #[cfg(windows)]
    {
        let _ = (file, mode);
        Ok(())
    }
}

/// Puts a folder's entries on the disk after a rename into it. On Windows a folder cannot be
/// opened as a file (Access denied), and NTFS journals the rename itself: nothing to do.
pub fn sync_dir(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        fs::File::open(path)?.sync_all()
    }
    #[cfg(windows)]
    {
        let _ = path;
        Ok(())
    }
}

/// The connection a request came on, borrowed: a socket's descriptor on Unix, a pipe's handle on
/// Windows. Who is on the other end is read from it (`peer.rs`).
#[cfg(unix)]
pub type Conn<'a> = std::os::fd::BorrowedFd<'a>;
#[cfg(windows)]
pub type Conn<'a> = std::os::windows::io::BorrowedHandle<'a>;

/// What borrows a `Conn`.
#[cfg(unix)]
pub use std::os::fd::AsFd as AsConn;
#[cfg(windows)]
pub use std::os::windows::io::AsHandle as AsConn;

/// Borrows the connection of `stream`.
#[cfg(unix)]
pub fn conn(stream: &impl AsConn) -> Conn<'_> {
    stream.as_fd()
}
#[cfg(windows)]
pub fn conn(stream: &impl AsConn) -> Conn<'_> {
    stream.as_handle()
}

/// Whether something answers on `port` of the loopback within 300 ms: the accounts proxy, before a
/// session is born through it.
pub fn answers_on_loopback(port: u16) -> bool {
    let at = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    std::net::TcpStream::connect_timeout(&at, std::time::Duration::from_millis(300)).is_ok()
}

/// The folder of the accounts proxy on Windows, under argos's home: its queue (`politica.json`, in
/// the perfis' format) and its state. With no queue there, the proxy does not start and a session
/// goes straight to the account.
pub fn accounts_folder(home: &Path) -> std::path::PathBuf {
    home.join("contas")
}

/// This process's parent.
pub fn parent_id() -> u32 {
    #[cfg(unix)]
    {
        std::os::unix::process::parent_id()
    }
    #[cfg(windows)]
    {
        win::parent_of(std::process::id()).unwrap_or(0)
    }
}

/// The parent of `pid`, or None (gone, or nothing can say).
pub fn parent_of(pid: u32) -> Option<u32> {
    // The kernel's own record where there is one: a `ps` per step was most of a queue ticket.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        crate::procs::parent_by_kernel(pid).filter(|p| *p != pid)
    }
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "linux"))))]
    {
        std::process::Command::new("/bin/ps")
            .args(["-o", "ppid=", "-p", &pid.to_string()])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .and_then(|t| t.trim().parse().ok())
            .filter(|p| *p != pid)
    }
    #[cfg(windows)]
    {
        win::parent_of(pid).filter(|p| *p != pid && *p != 0)
    }
}

/// Whether a process `pid` exists, ours or not (`kill(pid, 0)` on Unix). 0 and 1 never do: on
/// Unix they would ask about a whole group or init.
pub fn alive(pid: u32) -> bool {
    if pid <= 1 {
        return false;
    }
    #[cfg(unix)]
    {
        let Ok(pid) = libc::pid_t::try_from(pid) else {
            return false;
        };
        // SAFETY: signal 0 sends nothing; it only asks whether the process exists.
        let rc = unsafe { libc::kill(pid, 0) };
        rc == 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(windows)]
    {
        win::alive(pid)
    }
}

/// When `pid` started, in Unix seconds, from the kernel; None when it cannot say.
#[cfg(windows)]
pub fn started(pid: u32) -> Option<i64> {
    win::started(pid)
}

/// Takes the exclusive lock of `file` (`flock` on Unix, `LockFileEx` on Windows), waiting for it
/// or not; false when it is held elsewhere or on an error. Closing the file lets it go.
pub fn lock(file: &fs::File, wait: bool) -> bool {
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let how = if wait {
            libc::LOCK_EX
        } else {
            libc::LOCK_EX | libc::LOCK_NB
        };
        // SAFETY: the descriptor is the file's, open for the call.
        unsafe { libc::flock(file.as_raw_fd(), how) == 0 }
    }
    #[cfg(windows)]
    {
        win::lock(file, wait)
    }
}

/// Local time minus UTC at `now`, in seconds, as the machine's time zone says; 0 if it cannot say.
pub fn utc_offset(now: i64) -> i64 {
    #[cfg(unix)]
    {
        let t = now as libc::time_t;
        // SAFETY: `localtime_r` only writes into `tm`, a plain C struct on this stack.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
            return 0;
        }
        tm.tm_gmtoff
    }
    #[cfg(windows)]
    {
        let _ = now;
        win::utc_offset()
    }
}

#[cfg(windows)]
pub(crate) mod win {
    use std::fs;
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, FILETIME, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
        STILL_ACTIVE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::IO::OVERLAPPED;
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};

    /// What `GetTimeZoneInformation` answers while daylight saving time is on.
    const TIME_ZONE_ID_DAYLIGHT: u32 = 2;

    /// A process handle that closes itself.
    pub(crate) struct Process(pub(crate) HANDLE);

    impl Drop for Process {
        fn drop(&mut self) {
            // SAFETY: the handle was opened by `open` and is closed once.
            unsafe { CloseHandle(self.0) };
        }
    }

    // SAFETY: a process handle is a kernel object; any thread may use or close it.
    unsafe impl Send for Process {}
    unsafe impl Sync for Process {}

    /// Opens `pid` to read its exit code, times and image name.
    pub(crate) fn open(pid: u32) -> Option<Process> {
        // SAFETY: plain call; a null handle is the failure.
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        (!h.is_null()).then_some(Process(h))
    }

    pub(crate) fn alive(pid: u32) -> bool {
        match open(pid) {
            Some(p) => {
                let mut code: u32 = 0;
                // SAFETY: the handle is open; `code` is ours.
                let ok = unsafe { GetExitCodeProcess(p.0, &mut code) } != 0;
                ok && code == STILL_ACTIVE as u32
            }
            // A process of another user that we may not open still exists (EPERM on Unix).
            None => (unsafe { GetLastError() }) == ERROR_ACCESS_DENIED,
        }
    }

    /// 100 ns ticks from 1601 to 1970.
    const EPOCH_TICKS: u64 = 116_444_736_000_000_000;

    /// When the process behind `p` was created, in 100 ns ticks since 1601.
    pub(crate) fn created(p: &Process) -> Option<u64> {
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut c, mut e, mut k, mut u) = (zero, zero, zero, zero);
        // SAFETY: the handle is open; the four FILETIMEs are ours.
        let ok = unsafe { GetProcessTimes(p.0, &mut c, &mut e, &mut k, &mut u) } != 0;
        ok.then(|| (u64::from(c.dwHighDateTime) << 32) | u64::from(c.dwLowDateTime))
    }

    pub(crate) fn started(pid: u32) -> Option<i64> {
        let ticks = created(&open(pid)?)?;
        i64::try_from(ticks.checked_sub(EPOCH_TICKS)? / 10_000_000).ok()
    }

    pub(crate) fn parent_of(pid: u32) -> Option<u32> {
        // SAFETY: a snapshot of every process; the handle is closed below.
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap == INVALID_HANDLE_VALUE {
            return None;
        }
        let snap = Process(snap);
        // SAFETY: a zeroed PROCESSENTRY32W with its size set is what the calls ask for.
        let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = unsafe { Process32FirstW(snap.0, &mut entry) } != 0;
        while more {
            if entry.th32ProcessID == pid {
                return Some(entry.th32ParentProcessID);
            }
            // SAFETY: as above.
            more = unsafe { Process32NextW(snap.0, &mut entry) } != 0;
        }
        None
    }

    /// pid → (parent, program name) of every process, from one snapshot.
    pub(crate) fn processes() -> Option<std::collections::HashMap<u32, (u32, String)>> {
        // SAFETY: a snapshot of every process; the handle is closed by `Process`'s drop.
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap == INVALID_HANDLE_VALUE {
            return None;
        }
        let snap = Process(snap);
        let mut table = std::collections::HashMap::new();
        // SAFETY: a zeroed PROCESSENTRY32W with its size set is what the calls ask for.
        let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = unsafe { Process32FirstW(snap.0, &mut entry) } != 0;
        while more {
            let len = entry
                .szExeFile
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            table.insert(entry.th32ProcessID, (entry.th32ParentProcessID, name));
            // SAFETY: as above.
            more = unsafe { Process32NextW(snap.0, &mut entry) } != 0;
        }
        Some(table)
    }

    pub(crate) fn lock(file: &fs::File, wait: bool) -> bool {
        let mut flags = LOCKFILE_EXCLUSIVE_LOCK;
        if !wait {
            flags |= LOCKFILE_FAIL_IMMEDIATELY;
        }
        // SAFETY: a zeroed OVERLAPPED locks from offset 0; the handle is the file's.
        let mut over: OVERLAPPED = unsafe { std::mem::zeroed() };
        unsafe {
            LockFileEx(
                file.as_raw_handle() as HANDLE,
                flags,
                0,
                u32::MAX,
                u32::MAX,
                &mut over,
            ) != 0
        }
    }

    pub(crate) fn utc_offset() -> i64 {
        // SAFETY: the call only fills the struct.
        let mut tz: TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
        let which = unsafe { GetTimeZoneInformation(&mut tz) };
        let mut bias = i64::from(tz.Bias);
        if which == TIME_ZONE_ID_DAYLIGHT {
            bias += i64::from(tz.DaylightBias);
        } else {
            bias += i64::from(tz.StandardBias);
        }
        -bias * 60
    }
}
