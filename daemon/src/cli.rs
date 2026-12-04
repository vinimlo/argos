//! The `argosd` commands other programs run (`status`, `list`, `open-central`, `open`, `show`, `end`): each one
//! connects to the socket, says hello, asks one thing and exits. The central (plugin Leitura) and
//! the Janus island talk to argos only through them. Each exits 3 when no background process
//! runs and 4 when it is of another version: the caller does without argos either way.

use std::fs;

use crate::transport::ClientStream as UnixStream;
use base64::Engine as _;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use argos_core::end::{ended_line, pick, refusal};
use argos_core::launch::{PROMPT_MAX, PROMPT_TOO_LONG};
use argos_core::list;
use argos_core::name::free_name;
use argos_core::pending::Item;
use argos_core::proto::{
    self, ClientLine, Message, PROTOCOL_VERSION, Request, SessionView, VERSION_MISMATCH,
};

use crate::server::NO_WINDOW;
use crate::socket_path;

const NOT_RUNNING: &str = "o processo de fundo não está rodando";
/// How long a command waits for an answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
/// How often `show` asks again while the app it opened starts its window.
const SHOW_RETRY: Duration = Duration::from_millis(250);
/// How long `show` waits for the app it opened.
pub const SHOW_WAIT: Duration = Duration::from_secs(10);
/// The app `show` opens when no window is open.
const APP: &str = "/Applications/Argos.app";

/// `N sessões abertas` (or `1 sessão aberta`), exit 0; no background process, exit 3.
pub fn status(home: &Path) -> ExitCode {
    let mut conn = match Conn::open(home) {
        Ok(conn) => conn,
        Err(code) => return code,
    };
    let open = conn.until(|m| match m {
        Message::Sessions { sessions, .. } => Some(sessions.iter().filter(|v| v.open).count()),
        _ => None,
    });
    match open {
        Ok(1) => println!("1 sessão aberta"),
        Ok(n) => println!("{n} sessões abertas"),
        Err(e) => return failed(&e),
    }
    ExitCode::SUCCESS
}

/// `upgrade`, on the Mac: the argosd of the package it runs from (`Argos.app/Contents/MacOS`)
/// takes the installed one's place, by his act alone. It refuses from an Argos terminal, through a pipe and from the installed binary
/// (`argos_core::install::upgrade_refusal`); it counts the open sessions, asks for "reiniciar"
/// typed, then does what `make restart-daemon` does, with the new binary put in between.
#[cfg(target_os = "macos")]
pub fn upgrade(home: &Path, user_home: &Path) -> ExitCode {
    use std::io::IsTerminal as _;

    use argos_core::install::{self, Asker, Layout};

    use crate::launchd;

    let said = |line: &str| {
        eprintln!("{line}");
        ExitCode::from(1)
    };
    let layout = Layout::of(user_home);
    if home != layout.home {
        return said("O argosd upgrade só atualiza o processo de fundo instalado, em ~/.argos.");
    }
    let Ok(exe) = std::env::current_exe().and_then(fs::canonicalize) else {
        return said("Não achei o programa que está rodando.");
    };
    let installed = fs::canonicalize(&layout.argosd).ok();
    let asker = Asker {
        argos_session: std::env::var_os("ARGOS_SESSION").is_some(),
        argos_terminal: std::env::var_os("ARGOS_TERMINAL").is_some(),
        typed_at_a_terminal: io::stdin().is_terminal(),
        from_the_installed_binary: installed.as_deref() == Some(exe.as_path()),
    };
    if let Some(refusal) = install::upgrade_refusal(asker) {
        return said(refusal);
    }
    // Before "reiniciar" is asked for; `launchd::swap` asks again, for the app's update item.
    if let Some(refusal) =
        crate::pause::restart_refusal(&layout.home, launchd::running(&layout.home))
    {
        return said(refusal);
    }
    if !layout.plist.exists() {
        return said(
            "Sem o LaunchAgent: abra o Argos uma vez, que ele instala o processo de fundo.",
        );
    }
    let read = |p: &Path| fs::read(p).ok();
    if install::already(read(&layout.argosd).as_deref(), read(&exe).as_deref()) {
        println!("{}", install::ALREADY);
        return ExitCode::SUCCESS;
    }
    // Silent, the count is not known: never "nenhuma".
    let open = Conn::connect(home).ok().and_then(|mut conn| {
        conn.until(|m| match m {
            Message::Sessions { sessions, .. } => Some(sessions.iter().filter(|v| v.open).count()),
            _ => None,
        })
        .ok()
    });
    let line = open.map_or_else(install::newer_unknown, install::newer);
    print!("{line} Digite reiniciar para seguir: ");
    let _ = io::stdout().flush();
    let mut typed = String::new();
    if io::stdin().read_line(&mut typed).is_err() || !install::says_restart(&typed) {
        return said("Nada mudou.");
    }
    match launchd::swap(&exe, &layout) {
        Ok(line) => {
            println!("{line}");
            ExitCode::SUCCESS
        }
        Err(e) => said(&e),
    }
}

/// `list [--json] [--profile <id>]`: the rail, in its order, as a table for a person or, with
/// `--json`, as the array of sessions the socket sends (every field, `null` included), exit 0; no
/// background process, exit 3.
pub fn list(home: &Path, args: &[String]) -> ExitCode {
    let (mut json, mut profile) = (false, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => json = true,
            "--profile" => match it.next() {
                Some(p) => profile = Some(p.clone()),
                None => return usage(),
            },
            _ => return usage(),
        }
    }
    let mut conn = match Conn::open(home) {
        Ok(conn) => conn,
        Err(code) => return code,
    };
    let rail = match conn.sessions() {
        Ok(rail) => rail,
        Err(e) => return failed(&e),
    };
    let shown = list::of_profile(&rail, profile.as_deref());
    if json {
        println!(
            "{}",
            serde_json::to_string(&shown).expect("sessions always serialize")
        );
    } else {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let home_dir = std::env::var("HOME").unwrap_or_default();
        print!("{}", list::table(&shown, now, &home_dir));
    }
    ExitCode::SUCCESS
}

/// Asks the background process to open a profile's central (none: the default's); prints the
/// reason when it does not.
pub fn open_central(home: &Path, profile: Option<&str>) -> ExitCode {
    let mut conn = match Conn::open(home) {
        Ok(conn) => conn,
        Err(code) => return code,
    };
    let profile = profile.map(str::to_string);
    match conn.request(2, Request::OpenCentral { profile }) {
        Ok(None) => ExitCode::SUCCESS,
        Ok(Some(error)) => {
            println!("{error}");
            ExitCode::from(1)
        }
        Err(e) => failed(&e),
    }
}

/// What `drain` exits with when the argosd that answers is older than the drain: the restart then
/// closes everything at once, as before.
pub const DRAIN_UNKNOWN: u8 = 5;
/// What `drain` exits with when the connection fails before the reply: the bootout closes what is
/// left.
pub const DRAIN_LOST: u8 = 6;

/// `drain`: every open session closes a few at a time, the central last (`Request::Drain`).
/// Prints `fechadas N de M em S s` and exits 0; a refusal (a pause, a drain already running)
/// exits 1 with its phrase, and only a refusal does; an argosd that does not know the drain exits
/// `DRAIN_UNKNOWN`, a connection lost on the way `DRAIN_LOST`; none running, 3.
pub fn drain(home: &Path) -> ExitCode {
    match drain_now(home) {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(fail) => fail.exit(),
    }
}

/// The drain's line, or why it did not run, with the exit code `drain` gives it.
fn drain_now(home: &Path) -> Result<String, Fail> {
    // From a session or a column terminal it would close every session and the asker's own
    // terminal; argosd refuses it too, by the asker's ancestors, to a client without the marks.
    let marked = ["ARGOS_SESSION", "ARGOS_TERMINAL"]
        .iter()
        .any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()));
    if argos_core::drain::asked_from_inside(marked, &[], &[]) {
        return Err(Fail::said(1, argos_core::drain::FROM_INSIDE));
    }
    let lost = |e: &io::Error| Fail {
        code: DRAIN_LOST,
        ..Fail::io(e)
    };
    let mut conn = Conn::connect(home).map_err(|f| match f.code {
        1 => Fail {
            code: DRAIN_LOST,
            ..f
        },
        _ => f,
    })?;
    // The reply comes when the drain ends, up to its ceiling; the rail comes in between.
    // It waits for the `claude stop` of the rows it closed, each up to `STOP_LIMIT`, after its
    // ceiling: a client that stopped reading first would let the bootout kill them midway.
    let within = Duration::from_millis(argos_core::drain::DRAIN_MAX_MS as u64)
        + crate::worker_stop::STOP_LIMIT
        + ANSWER_WITHIN;
    conn.reader
        .get_ref()
        .set_read_timeout(Some(within))
        .map_err(|e| lost(&e))?;
    match conn.reply(2, Request::Drain {}) {
        Ok((None, said)) => Ok(said.unwrap_or_default()),
        Ok((Some(error), _)) if error == crate::server::BAD_REQUEST => {
            Err(Fail::said(DRAIN_UNKNOWN, error))
        }
        Ok((Some(error), _)) => Err(Fail::said(1, error)),
        Err(e) => Err(lost(&e)),
    }
}

/// Before a restart that is not `make restart-daemon` (`argosd upgrade`, the window's update
/// item): the drain first. A refusal stops the restart before anything closed; no argosd, one of
/// another version, or one that does not know the drain leaves the closing to the bootout, all at
/// once, as before.
pub fn drain_before_restart(home: &Path) -> Result<(), String> {
    match drain_now(home) {
        Ok(said) => {
            eprintln!("argosd: {said}");
            Ok(())
        }
        Err(fail) if fail.code == 1 => Err(fail.text),
        Err(_) => Ok(()),
    }
}

fn failed(e: &io::Error) -> ExitCode {
    Fail::io(e).exit()
}

/// Why a command did not do what it was asked: the sentence it says and its exit code. The CLI
/// prints it; `argosd mcp` returns it as the tool's error.
#[derive(Debug)]
pub(crate) struct Fail {
    pub(crate) code: u8,
    pub(crate) text: String,
    stderr: bool,
}

impl Fail {
    fn said(code: u8, text: impl Into<String>) -> Fail {
        Fail {
            code,
            text: text.into(),
            stderr: false,
        }
    }

    fn io(e: &io::Error) -> Fail {
        Fail {
            code: 1,
            text: format!("argosd: {e}"),
            stderr: true,
        }
    }

    fn exit(self) -> ExitCode {
        if self.stderr {
            eprintln!("{}", self.text);
        } else {
            println!("{}", self.text);
        }
        ExitCode::from(self.code)
    }
}

/// A connection that already said hello.
struct Conn {
    writer: UnixStream,
    reader: BufReader<UnixStream>,
    /// The last rail read, whatever was being waited for when it came.
    rail: Option<Vec<SessionView>>,
}

impl Conn {
    fn open(home: &Path) -> Result<Conn, ExitCode> {
        Conn::connect(home).map_err(Fail::exit)
    }

    /// No background process is 3, another version 4.
    fn connect(home: &Path) -> Result<Conn, Fail> {
        Conn::connect_within(home, ANSWER_WITHIN)
    }

    /// The same, with `within` for each answer.
    fn connect_within(home: &Path, within: Duration) -> Result<Conn, Fail> {
        let Ok(writer) = crate::transport::connect(&socket_path(home)) else {
            return Err(Fail::said(3, NOT_RUNNING));
        };
        let reader = writer
            .set_read_timeout(Some(within))
            .and_then(|()| writer.try_clone())
            .map_err(|e| Fail::io(&e))?;
        let mut conn = Conn {
            writer,
            reader: BufReader::new(reader),
            rail: None,
        };
        let hello = Request::Hello {
            version: PROTOCOL_VERSION,
        };
        match conn.request(1, hello) {
            Ok(None) => Ok(conn),
            Ok(Some(error)) => {
                let code = if error == VERSION_MISMATCH { 4 } else { 1 };
                Err(Fail::said(code, error))
            }
            Err(e) => Err(Fail::io(&e)),
        }
    }

    /// Sends a request and returns the error of its reply (`None` when it went well).
    fn request(&mut self, id: u64, request: Request) -> io::Result<Option<String>> {
        Ok(self.reply(id, request)?.0)
    }

    /// Sends a request and returns its reply's error and key.
    fn reply(&mut self, id: u64, request: Request) -> io::Result<(Option<String>, Option<String>)> {
        self.writer
            .write_all(proto::encode(&ClientLine { id, request }).as_bytes())?;
        self.until(|m| match m {
            Message::Reply {
                id: i, error, key, ..
            } if *i == id => Some((error.clone(), key.clone())),
            _ => None,
        })
    }

    /// Sends a dismiss and returns its reply's error, how many of the row's messages went back,
    /// and who sent each one nobody took.
    fn dismissed(
        &mut self,
        id: u64,
        request: Request,
    ) -> io::Result<(Option<String>, u32, Vec<String>)> {
        self.writer
            .write_all(proto::encode(&ClientLine { id, request }).as_bytes())?;
        self.until(|m| match m {
            Message::Reply {
                id: i,
                error,
                mail_left,
                mail_lost,
                ..
            } if *i == id => Some((
                error.clone(),
                mail_left.unwrap_or(0) as u32,
                mail_lost.clone().unwrap_or_default(),
            )),
            _ => None,
        })
    }

    /// The rail as the background process sends it after every change.
    fn sessions(&mut self) -> io::Result<Vec<SessionView>> {
        self.until(|m| match m {
            Message::Sessions { sessions, .. } => Some(sessions.clone()),
            _ => None,
        })
    }

    /// Whether the session `key` shows closed (or gone) on the rail within `wait`. The rail may have
    /// come while a reply was awaited, so the last one read counts.
    fn closed_within(&mut self, key: &str, wait: Duration) -> io::Result<bool> {
        let closed = |rail: &[SessionView]| rail.iter().all(|s| s.key != key || !s.open);
        if self.rail.as_deref().is_some_and(closed) {
            return Ok(true);
        }
        let deadline = Instant::now() + wait;
        while Instant::now() < deadline {
            match self.sessions() {
                Ok(rail) if closed(&rail) => return Ok(true),
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    return Ok(false);
                }
                Err(e) => return Err(e),
            }
        }
        Ok(false)
    }

    /// Reads messages until `pick` takes one.
    fn until<T>(&mut self, pick: impl Fn(&Message) -> Option<T>) -> io::Result<T> {
        let mut line = String::new();
        loop {
            line.clear();
            if self.reader.read_line(&mut line)? == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "o processo de fundo fechou a conexão",
                ));
            }
            let Ok(message) = serde_json::from_str::<Message>(&line) else {
                continue;
            };
            if let Message::Sessions { sessions, .. } = &message {
                self.rail = Some(sessions.clone());
            }
            if let Some(found) = pick(&message) {
                return Ok(found);
            }
        }
    }
}

/// `open <name> <folder> [--add-dir <folder>]... [--resume <id>] [--prompt-file <file>]
/// [--free-name]`: a new session, working also in each `--add-dir` folder;
/// prints its key (exit 0), or the refusal (exit 1); no background process, exit 3. The first
/// prompt comes from a file, or from standard input with `--prompt-file -`, never from this
/// command line.
pub fn open(home: &Path, args: &[String]) -> ExitCode {
    let (mut name, mut cwd, mut resume, mut prompt_file, mut free) =
        (None, None, None, None, false);
    let mut folders = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--resume" => resume = it.next().cloned(),
            "--prompt-file" => prompt_file = it.next().cloned(),
            "--free-name" => free = true,
            // Once per folder the session works in beyond its own.
            "--add-dir" => match it.next() {
                Some(folder) => folders.push(folder.clone()),
                None => return usage(),
            },
            _ if name.is_none() => name = Some(a.clone()),
            _ if cwd.is_none() => cwd = Some(a.clone()),
            _ => return usage(),
        }
    }
    let (Some(name), Some(cwd)) = (name, cwd) else {
        return usage();
    };
    let prompt = match prompt_file {
        None => None,
        // `-` is standard input: the central hands the reminder over without leaving a file.
        Some(path) => match if path == "-" {
            io::read_to_string(io::stdin())
        } else {
            fs::read_to_string(&path)
        } {
            Ok(text) if text.chars().count() > PROMPT_MAX => {
                println!("{PROMPT_TOO_LONG}");
                return ExitCode::from(1);
            }
            Ok(text) => Some(text),
            Err(_) => {
                println!("Não consegui ler o arquivo do pedido: {path}");
                return ExitCode::from(1);
            }
        },
    };
    // A free name is never a post's (the leitura's reminders open with --free-name), of any
    // profile: argosd would refuse it.
    let company = std::env::var("HOME")
        .ok()
        .and_then(|h| fs::read_to_string(Path::new(&h).join(".config/perfis/empresa.json")).ok())
        .unwrap_or_default();
    let is_post = |n: &str| argos_core::company::is_post_anywhere(&company, n);
    let free = free.then_some(&is_post as &dyn Fn(&str) -> bool);
    match create(home, &name, &cwd, resume, prompt, free, folders) {
        Ok((name, key)) => {
            // Asked from inside a session, it may wait its turn in the queue.
            match argos_core::queue::queued_ahead(&key) {
                Some(ahead) => println!("{}", argos_core::queue::queued_text(&name, ahead)),
                None => println!("{key}"),
            }
            ExitCode::SUCCESS
        }
        Err(fail) => fail.exit(),
    }
}

/// The open requests of a row (`pending_list`): the last list of the row before the reply.
pub(crate) fn pending(home: &Path, key: &str) -> Result<Vec<Item>, Fail> {
    let mut conn = Conn::connect(home)?;
    let list = Request::PendingList {
        key: key.to_string(),
    };
    conn.writer
        .write_all(
            proto::encode(&ClientLine {
                id: 2,
                request: list,
            })
            .as_bytes(),
        )
        .map_err(|e| Fail::io(&e))?;
    let mut items = Vec::new();
    loop {
        let got = conn
            .until(|m| match m {
                Message::Pending { key: k, items, .. } if k == key => Some(Ok(items.clone())),
                Message::Reply { id: 2, error, .. } => Some(Err(error.clone())),
                _ => None,
            })
            .map_err(|e| Fail::io(&e))?;
        match got {
            Ok(now) => items = now,
            Err(None) => return Ok(items),
            Err(Some(e)) => return Err(Fail::said(1, e)),
        }
    }
}

/// Every open request of a row's profile (`pending_list`: the row's and every other row's of it,
/// on the rail, closed or gone), for the window's Panorama of a profile whose Pendências are the
/// Argos's; or the sentence of why not.
pub fn profile_pending(home: &Path, key: &str) -> Result<Vec<Item>, String> {
    let fail = |f: Fail| f.text;
    let mut conn = Conn::connect(home).map_err(fail)?;
    let list = Request::PendingList {
        key: key.to_string(),
    };
    conn.writer
        .write_all(
            proto::encode(&ClientLine {
                id: 2,
                request: list,
            })
            .as_bytes(),
        )
        .map_err(|e| Fail::io(&e).text)?;
    let mut items = Vec::new();
    loop {
        let got = conn
            .until(|m| match m {
                Message::Pending {
                    key: k,
                    items,
                    elsewhere,
                    ..
                } if k == key => Some(Ok(items.iter().chain(elsewhere).cloned().collect())),
                Message::Reply { id: 2, error, .. } => Some(Err(error.clone())),
                _ => None,
            })
            .map_err(|e| Fail::io(&e).text)?;
        match got {
            Ok(now) => items = now,
            Err(None) => return Ok(items),
            Err(Some(e)) => return Err(e),
        }
    }
}

/// An agent saw a request done (`pending_check`): what the check did with it.
pub(crate) fn pending_check(
    home: &Path,
    item: &str,
    note: &str,
    by: Option<&str>,
) -> Result<argos_core::pending::Settled, Fail> {
    let check = Request::PendingCheck {
        item: item.to_string(),
        note: note.to_string(),
        by: by.map(str::to_string),
    };
    match Conn::connect(home)?.reply(2, check) {
        Ok((None, word)) => Ok(crate::pending_store::settled_of(word.as_deref())),
        Ok((Some(e), _)) => Err(Fail::said(1, e)),
        Err(e) => Err(Fail::io(&e)),
    }
}

/// What `gh` said of a checked request's PRs and commits (`pending_prove`): it left, or the
/// sentence of why not.
pub(crate) fn pending_prove(
    home: &Path,
    item: &str,
    confirmed: &[argos_core::proof::Need],
    contradicted: &[argos_core::proof::Need],
) -> Result<(), Fail> {
    let prove = Request::PendingProve {
        item: item.to_string(),
        confirmed: confirmed.to_vec(),
        contradicted: contradicted.to_vec(),
    };
    match Conn::connect(home)?.reply(2, prove) {
        Ok((None, _)) => Ok(()),
        Ok((Some(e), _)) => Err(Fail::said(1, e)),
        Err(e) => Err(Fail::io(&e)),
    }
}

/// The last answers `argosd` keeps for a row (`turns`): oldest first.
pub(crate) fn answers(home: &Path, key: &str) -> Result<Vec<argos_core::proto::Answer>, Fail> {
    let mut conn = Conn::connect(home)?;
    let ask = Request::Turns {
        key: key.to_string(),
    };
    conn.writer
        .write_all(
            proto::encode(&ClientLine {
                id: 2,
                request: ask,
            })
            .as_bytes(),
        )
        .map_err(|e| Fail::io(&e))?;
    conn.until(|m| match m {
        Message::Turns { key: k, answers } if k == key => Some(answers.clone()),
        _ => None,
    })
    .map_err(|e| Fail::io(&e))
}

/// The rail as the background process sends it.
pub(crate) fn rail(home: &Path) -> Result<Vec<SessionView>, Fail> {
    Conn::connect(home)?.sessions().map_err(|e| Fail::io(&e))
}

/// The company of `profile` as argosd sends it: the map (none for a profile without one) and the
/// sectors that are on.
pub(crate) fn company(
    home: &Path,
    profile: &str,
) -> Result<(Option<argos_core::company::CompanyView>, Vec<String>), Fail> {
    company_lines(home, profile).map(|(view, on, _)| (view, on))
}

/// Each row's last Estado line, by key, as the company message of `profile` carries them.
pub(crate) type Lines = std::collections::BTreeMap<String, argos_core::company::Line>;

/// The company of `profile` with each row's last Estado line (`argos_round`).
pub(crate) fn company_lines(
    home: &Path,
    profile: &str,
) -> Result<(Option<argos_core::company::CompanyView>, Vec<String>, Lines), Fail> {
    let mut conn = Conn::connect(home)?;
    let ask = Request::Company {
        profile: profile.to_string(),
    };
    conn.writer
        .write_all(
            proto::encode(&ClientLine {
                id: 2,
                request: ask,
            })
            .as_bytes(),
        )
        .map_err(|e| Fail::io(&e))?;
    // A file that does not read is refused with the reply alone, and no map.
    conn.until(|m| match m {
        Message::Company {
            profile: p,
            company,
            on,
            lines,
            ..
        } if p == profile => Some(Ok((company.clone(), on.clone(), lines.clone()))),
        Message::Reply {
            id: 2,
            error: Some(error),
            ..
        } => Some(Err(error.clone())),
        _ => None,
    })
    .map_err(|e| Fail::io(&e))?
    .map_err(|error| Fail::said(1, error))
}

/// The board of the fronts of `profile`, joined with the live rail (`Request::Board`); `open`, the
/// ids of his open requests read, for the fronts with something of his still open first.
pub(crate) fn board(
    home: &Path,
    profile: &str,
    open: Option<Vec<String>>,
) -> Result<argos_core::board::BoardView, Fail> {
    let mut conn = Conn::connect(home)?;
    let ask = Request::Board {
        profile: profile.to_string(),
        open,
    };
    conn.writer
        .write_all(
            proto::encode(&ClientLine {
                id: 2,
                request: ask,
            })
            .as_bytes(),
        )
        .map_err(|e| Fail::io(&e))?;
    conn.until(|m| match m {
        Message::Board { profile: p, board } if p == profile => Some(Ok(board.clone())),
        Message::Reply {
            id: 2,
            error: Some(error),
            ..
        } => Some(Err(error.clone())),
        _ => None,
    })
    .map_err(|e| Fail::io(&e))?
    .map_err(|error| Fail::said(1, error))
}

/// The profiles as the sessions message gives them, each with where its account takes his
/// Pendências from (`ProfileView::pending`).
pub(crate) fn profile_views(home: &Path) -> Result<Vec<argos_core::profile::ProfileView>, Fail> {
    let mut conn = Conn::connect(home)?;
    conn.until(|m| match m {
        Message::Sessions { profiles, .. } => Some(profiles.clone()),
        _ => None,
    })
    .map_err(|e| Fail::io(&e))
}

/// Asks argosd, as the session `by`, to hang `key` on `post`, or release it (`post: None`).
pub(crate) fn company_assign(
    home: &Path,
    key: &str,
    post: Option<&str>,
    by: &str,
) -> Result<(), Fail> {
    let mut conn = Conn::connect(home)?;
    let asked = Request::CompanyAssign {
        key: key.to_string(),
        post: post.map(str::to_string),
        nonce: String::new(),
        by: Some(by.to_string()),
    };
    match conn.request(2, asked) {
        Ok(None) => Ok(()),
        Ok(Some(error)) => Err(Fail::said(1, error)),
        Err(e) => Err(Fail::io(&e)),
    }
}

/// Asks argosd, as the session `by`, to write `sector`'s board of the fronts: the reply's sentence.
pub(crate) fn board_set(
    home: &Path,
    by: &str,
    sector: &str,
    fronts: &serde_json::Value,
) -> Result<String, Fail> {
    let mut conn = Conn::connect(home)?;
    let asked = Request::BoardSet {
        by: by.to_string(),
        sector: sector.to_string(),
        fronts: fronts.clone(),
    };
    match conn.reply(2, asked) {
        Ok((None, said)) => Ok(said.unwrap_or_default()),
        Ok((Some(error), _)) => Err(Fail::said(1, error)),
        Err(e) => Err(Fail::io(&e)),
    }
}

/// How long a company action waits for his answer in the window: argosd always replies first, when
/// he answers or its own time (`ARGOS_CONFIRM_SECS`) runs out.
const ASK_WITHIN: Duration = Duration::from_secs(3600);

/// Asks argosd, as the session `by`, for a company action that needs his ok, and waits for him:
/// true once argosd replied, false when the wait was given up (`abandoned`, or `give_up` passed).
/// Giving up drops the connection, and argosd takes the ask off his screen at once.
pub(crate) fn company_ask(
    home: &Path,
    by: &str,
    ask: argos_core::proto::CompanyAction,
    reason: &str,
    abandoned: &dyn Fn() -> bool,
    give_up: Option<Duration>,
) -> Result<bool, Fail> {
    let mut conn = Conn::connect(home)?;
    let asked = Request::CompanyAsk {
        by: by.to_string(),
        ask,
        reason: reason.to_string(),
    };
    conn.writer
        .write_all(
            proto::encode(&ClientLine {
                id: 2,
                request: asked,
            })
            .as_bytes(),
        )
        .and_then(|()| {
            conn.writer
                .set_read_timeout(Some(Duration::from_millis(200)))
        })
        .map_err(|e| Fail::io(&e))?;
    let started = Instant::now();
    let limit = give_up.unwrap_or(ASK_WITHIN).min(ASK_WITHIN);
    let mut lines = Partial::default();
    loop {
        if abandoned() || started.elapsed() >= limit {
            return Ok(false);
        }
        let Some(line) = lines.line(&mut conn.reader).map_err(|e| Fail::io(&e))? else {
            continue;
        };
        if let Ok(Message::Reply { id: 2, error, .. }) = serde_json::from_str(&line) {
            return match error {
                None => Ok(true),
                Some(error) => Err(Fail::said(1, error)),
            };
        }
    }
}

/// The lines of a connection read under a short timeout. The bytes of a line read in parts are
/// kept across the timeouts and decoded once the line is whole, so a character split between two
/// reads (pt-BR text) is never lost: `read_line` into a `String` drops all it took in a call that a
/// timeout ends in the middle of a character, and the reply would never parse (review of #131).
#[derive(Default)]
struct Partial(Vec<u8>);

impl Partial {
    /// The next whole line, or `None` when the time ran out before it came.
    fn line(&mut self, reader: &mut impl BufRead) -> io::Result<Option<String>> {
        match reader.read_until(b'\n', &mut self.0) {
            Ok(0) => Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "o processo de fundo fechou a conexão",
            )),
            Ok(_) if self.0.ends_with(b"\n") => {
                let line = String::from_utf8_lossy(&self.0).into_owned();
                self.0.clear();
                Ok(Some(line))
            }
            Ok(_) => Ok(None),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }
}

/// A new session: its name (a free one when `free` and the name is taken) and its key.
/// Tells argosd that `by` opened `key` (`argos_open`), so the new session hangs on `by`'s post.
pub(crate) fn company_hang(home: &Path, key: &str, by: &str) -> Result<(), Fail> {
    let mut conn = Conn::connect(home)?;
    let asked = Request::CompanyHang {
        key: key.to_string(),
        by: by.to_string(),
    };
    match conn.request(2, asked) {
        Ok(None) => Ok(()),
        Ok(Some(error)) => Err(Fail::said(1, error)),
        Err(e) => Err(Fail::io(&e)),
    }
}

pub(crate) fn create(
    home: &Path,
    name: &str,
    cwd: &str,
    resume: Option<String>,
    prompt: Option<String>,
    free: Option<&dyn Fn(&str) -> bool>,
    folders: Vec<String>,
) -> Result<(String, String), Fail> {
    let mut conn = Conn::connect(home)?;
    let mut name = name.to_string();
    // With `free`, a name in use gets a number, and a name `free` says is reserved (a post's, for
    // `argos_open`) counts as in use, so the free name is never one. A new session waiting in the
    // queue holds its name too.
    if let Some(reserved) = free {
        let mut names: Vec<String> = conn
            .sessions()
            .map_err(|e| Fail::io(&e))?
            .into_iter()
            .map(|v| v.name)
            .collect();
        if let Ok((classes, _)) = queue_view(home) {
            names.extend(classes.iter().flat_map(|c| {
                let held = c.held.iter().filter_map(|h| h.key.as_deref());
                let waiting = c.waiting.iter().filter_map(|w| w.key.as_deref());
                held.chain(waiting)
                    .filter_map(argos_core::queue::opening)
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            }));
        }
        name = free_name(&name, |n| names.iter().any(|t| t == n) || reserved(n))
            .ok_or_else(|| Fail::said(1, "O trilho está cheio: tire uma sessão fechada."))?;
    }
    let create = Request::Create {
        name: name.clone(),
        cwd: cwd.to_string(),
        resume,
        prompt,
        folders,
        nonce: String::new(),
        auto_title: false,
    };
    match conn.reply(2, create) {
        Ok((None, Some(key))) => Ok((name, key)),
        Ok((error, _)) => Err(Fail::said(1, error.unwrap_or_default())),
        Err(e) => Err(Fail::io(&e)),
    }
}

/// The conversation id of session `key` once the rail has it, waiting at most `wait`: every
/// session has it at birth (a resume's, or the `--session-id` argos chose); a row from before that
/// gets it only when Claude Code registers it.
pub(crate) fn conversation_within(home: &Path, key: &str, wait: Duration) -> Option<String> {
    let mut conn = Conn::connect(home).ok()?;
    let id_of = |rail: &[SessionView]| {
        rail.iter()
            .find(|s| s.key == key)
            .and_then(|s| s.claude_session_id.clone())
    };
    let deadline = Instant::now() + wait;
    conn.writer
        .set_read_timeout(Some(wait.max(Duration::from_millis(1))))
        .ok()?;
    loop {
        if let Some(id) = conn.rail.as_deref().and_then(id_of) {
            return Some(id);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        conn.writer.set_read_timeout(Some(left)).ok()?;
        conn.sessions().ok()?;
    }
}

/// Every line on the screen of the open session `key`, history first, read by an `attach` 0×0,
/// which never resizes it.
pub(crate) fn screen(home: &Path, key: &str) -> Result<Vec<String>, Fail> {
    let mut conn = Conn::connect(home)?;
    let attach = Request::Attach {
        key: key.to_string(),
        cols: 0,
        rows: 0,
    };
    conn.writer
        .write_all(
            proto::encode(&ClientLine {
                id: 2,
                request: attach,
            })
            .as_bytes(),
        )
        .map_err(|e| Fail::io(&e))?;
    // The screen comes before the reply; a refusal comes alone.
    let got = conn
        .until(|m| match m {
            Message::Screen { key: k, data } if k == key => Some(Ok(data.clone())),
            Message::Reply {
                id: 2,
                error: Some(e),
                ..
            } => Some(Err(e.clone())),
            _ => None,
        })
        .map_err(|e| Fail::io(&e))?;
    let data = got.map_err(|e| Fail::said(1, e))?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| Fail::said(1, "A tela veio quebrada."))?;
    Ok(crate::peek::screen_text(&bytes))
}

/// A sleeping row into the queue of the waves; how many rows the queue holds after it.
pub(crate) fn wake(home: &Path, key: &str, by: &str) -> Result<usize, Fail> {
    let mut conn = Conn::connect(home)?;
    // The rail argosd sends on connecting: a new one need not come after the reply.
    let rail = conn.sessions().map_err(|e| Fail::io(&e))?;
    match conn.request(
        2,
        Request::Wake {
            key: key.to_string(),
            by: by.to_string(),
        },
    ) {
        Ok(None) => {}
        Ok(Some(error)) => return Err(Fail::said(1, error)),
        Err(e) => return Err(Fail::io(&e)),
    }
    // The rows queued before it, and the row itself.
    Ok(rail.iter().filter(|s| s.queued && s.key != key).count() + 1)
}

/// A row waiting in the queue of the waves out of it, closed on the rail, asked by the session `by`.
pub(crate) fn unqueue(home: &Path, key: &str, by: &str) -> Result<(), Fail> {
    let mut conn = Conn::connect(home)?;
    match conn.request(
        2,
        Request::Unqueue {
            key: key.to_string(),
            by: by.to_string(),
        },
    ) {
        Ok(None) => Ok(()),
        Ok(Some(error)) => Err(Fail::said(1, error)),
        Err(e) => Err(Fail::io(&e)),
    }
}

/// A message for a sleeping row, from the session `by`, which argosd checks speaks from inside
/// itself and whose name signs the message.
pub(crate) fn send(
    home: &Path,
    to: &str,
    by: &str,
    text: &str,
    due: Option<i64>,
    his: bool,
) -> Result<(), Fail> {
    let mut conn = Conn::connect(home)?;
    match conn.request(
        2,
        Request::Send {
            to: to.to_string(),
            by: by.to_string(),
            text: text.to_string(),
            due,
            his,
        },
    ) {
        Ok(None) => Ok(()),
        Ok(Some(error)) => Err(Fail::said(1, error)),
        Err(e) => Err(Fail::io(&e)),
    }
}

/// A call of the talks between profiles, from the session `by`, which argosd checks speaks from
/// inside itself; the line the session reads.
pub(crate) fn talk(
    home: &Path,
    by: &str,
    call: argos_core::proto::TalkCall,
) -> Result<String, Fail> {
    let mut conn = Conn::connect(home)?;
    let asked = Request::Talk {
        by: by.to_string(),
        call,
    };
    match conn.reply(2, asked) {
        Ok((None, said)) => Ok(said.unwrap_or_default()),
        Ok((Some(error), _)) => Err(Fail::said(1, error)),
        Err(e) => Err(Fail::io(&e)),
    }
}

/// `end`, for the CLI (`scope` none: any session) and for `argosd mcp` (only its profile's). The
/// refusal comes from a list this connection just got, before anything is asked of the session:
/// a row whose terminal runs a command is refused (`RUNNING`) with its session untouched. The
/// row then leaves with the caller's `force`, and the background process asks the terminal
/// again at that instant. A command that starts in the terminal between that list and the
/// dismissal is a race this call can lose: the session it closed stays closed and the row stays,
/// so the answer says both, the line of the session that ended and then the refusal.
pub(crate) fn end_session(
    home: &Path,
    target: &str,
    force: bool,
    scope: Option<&str>,
) -> Result<String, Fail> {
    let mut conn = Conn::connect(home)?;
    let rail = conn.sessions().map_err(|e| Fail::io(&e))?;
    let found = match scope {
        Some(profile) => argos_core::caller::pick_in(&rail, profile, target),
        None => pick(&rail, target),
    };
    let session = found.map_err(|why| Fail::said(1, why))?.clone();
    if let Some(why) = refusal(&session, force) {
        return Err(Fail::said(1, why));
    }
    let key = session.key.clone();
    if session.open {
        let mut closed = false;
        for (id, hang_up) in (2..).zip([force, true]) {
            match conn.request(
                id,
                Request::End {
                    key: key.clone(),
                    force: hang_up,
                },
            ) {
                Ok(None) => {}
                Ok(Some(error)) => return Err(Fail::said(1, error)),
                Err(e) => return Err(Fail::io(&e)),
            }
            match conn.closed_within(&key, ANSWER_WITHIN) {
                Ok(true) => {
                    closed = true;
                    break;
                }
                Ok(false) if !hang_up => {}
                Ok(false) => break,
                Err(e) => return Err(Fail::io(&e)),
            }
        }
        if !closed {
            return Err(Fail::said(1, format!("{} não fechou.", session.name)));
        }
    }
    match conn.dismissed(9, Request::Dismiss { key, force }) {
        // What argosd says went back and what nobody took, not the count before it left.
        Ok((None, back, lost)) => Ok(match argos_core::mail::left_with(back, &lost) {
            Some(left) => format!("{}\n{left}", ended_line(&session)),
            None => ended_line(&session),
        }),
        // The session closed here: say it, before why the row stays.
        Ok((Some(error), _, _)) if session.open => {
            Err(Fail::said(1, format!("{}\n{error}", ended_line(&session))))
        }
        Ok((Some(error), _, _)) => Err(Fail::said(1, error)),
        Err(e) => Err(Fail::io(&e)),
    }
}

/// `screen <name|key> [--lines N]`: the last lines (40 by default) of an open session's screen as
/// text, exit 0; why not, exit 1.
pub fn screen_cmd(home: &Path, args: &[String]) -> ExitCode {
    let (mut target, mut lines) = (None, 40usize);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--lines" => match it.next().and_then(|n| n.parse().ok()) {
                Some(n) => lines = n,
                None => return usage(),
            },
            _ if target.is_none() => target = Some(a.clone()),
            _ => return usage(),
        }
    }
    let Some(target) = target else {
        return usage();
    };
    let shown = rail(home).and_then(|rail| {
        let s = pick(&rail, &target).map_err(|why| Fail::said(1, why))?;
        if !s.open {
            return Err(Fail::said(1, format!("{} está fechada.", s.name)));
        }
        screen(home, &s.key)
    });
    match shown {
        Ok(text) => {
            for line in crate::peek::tail(text, lines) {
                println!("{line}");
            }
            ExitCode::SUCCESS
        }
        Err(fail) => fail.exit(),
    }
}

/// `raw <name|key>`: the last bytes an open session's program wrote, raw, with its size changes
/// among them, as one JSON line (`{"kind":"raw","key",…,"cols","rows","events":[{"output":<base64>}
/// | {"resize":{"cols","rows"}}]}`), for whoever keeps it. The background process keeps them in
/// memory only (defect of 18/11).
pub fn raw_cmd(home: &Path, target: &str) -> ExitCode {
    let got = rail(home).and_then(|rail| {
        let s = pick(&rail, target).map_err(|why| Fail::said(1, why))?;
        if !s.open {
            return Err(Fail::said(1, format!("{} está fechada.", s.name)));
        }
        raw(home, &s.key)
    });
    match got {
        Ok(line) => {
            println!("{line}");
            ExitCode::SUCCESS
        }
        Err(fail) => fail.exit(),
    }
}

fn raw(home: &Path, key: &str) -> Result<String, Fail> {
    let mut conn = Conn::connect(home)?;
    let ask = Request::Raw {
        key: key.to_string(),
    };
    conn.writer
        .write_all(
            proto::encode(&ClientLine {
                id: 2,
                request: ask,
            })
            .as_bytes(),
        )
        .map_err(|e| Fail::io(&e))?;
    conn.until(|m| match m {
        Message::Raw { key: k, .. } if k == key => {
            Some(Ok(proto::encode(m).trim_end().to_string()))
        }
        Message::Reply {
            id: 2,
            error: Some(e),
            ..
        } => Some(Err(Fail::said(1, e.clone()))),
        _ => None,
    })
    .map_err(|e| Fail::io(&e))?
}

/// `show <key>`: the window chooses the session and comes to the front (exit 0). The app opens
/// once either way: with no window open, to start it, and the request is made again until its
/// window answers, for `wait`; with one, to bring it forward, since an app in the background may
/// not take the focus by itself.
pub fn show(home: &Path, key: &str) -> ExitCode {
    show_with(
        home,
        key,
        || {
            let _ = std::process::Command::new("/usr/bin/open")
                .args(["-a", APP])
                .status();
        },
        SHOW_WAIT,
    )
}

/// `show`, with how to open the app and how long to wait given (the tests open a window).
pub fn show_with(home: &Path, key: &str, open_app: impl FnOnce(), wait: Duration) -> ExitCode {
    let mut conn = match Conn::open(home) {
        Ok(conn) => conn,
        Err(code) => return code,
    };
    let ask = |conn: &mut Conn, id| {
        conn.request(
            id,
            Request::Show {
                key: key.to_string(),
            },
        )
    };
    match ask(&mut conn, 2) {
        Ok(None) => {
            open_app();
            return ExitCode::SUCCESS;
        }
        Ok(Some(e)) if e == NO_WINDOW => {}
        Ok(Some(e)) => {
            println!("{e}");
            return ExitCode::from(1);
        }
        Err(e) => return failed(&e),
    }
    open_app();
    let deadline = Instant::now() + wait;
    let mut id = 3;
    while Instant::now() < deadline {
        std::thread::sleep(SHOW_RETRY);
        match ask(&mut conn, id) {
            Ok(None) => return ExitCode::SUCCESS,
            Ok(Some(e)) if e == NO_WINDOW => id += 1,
            Ok(Some(e)) => {
                println!("{e}");
                return ExitCode::from(1);
            }
            Err(e) => return failed(&e),
        }
    }
    println!("{NO_WINDOW}");
    ExitCode::from(1)
}

/// `end <name|key> [--force]`: the session closes as Encerrar closes it in the window and leaves the
/// rail, with the terminal of its row, so a restart of argosd never brings it back; prints how to
/// resume its conversation (exit 0) or why not (exit 1, after that line when the session closed
/// and the row stayed: `end_session`). The central never ends from here, and a session at work,
/// one that left a command running, or one whose terminal runs a command, ends only with
/// `--force`. `/exit` that does not close it within the answer time is followed by a hang-up.
pub fn end(home: &Path, args: &[String]) -> ExitCode {
    let mut force = false;
    let mut target = None;
    for a in args {
        match a.as_str() {
            "--force" => force = true,
            _ if target.is_none() => target = Some(a.as_str()),
            _ => return usage(),
        }
    }
    let Some(target) = target else {
        return usage();
    };
    match end_session(home, target, force, None) {
        Ok(line) => {
            println!("{line}");
            ExitCode::SUCCESS
        }
        Err(fail) => fail.exit(),
    }
}

/// `argosd watch report`: the watcher's count by rule, read from its file.
pub fn watch_report(home: &Path) -> ExitCode {
    println!("{}", crate::watch_store::report(home, crate::server::now()));
    ExitCode::SUCCESS
}

/// `turn --conversation <id> [--pendencias argos | duck-os] [--part]`: a finished turn of the session this
/// runs in (`ARGOS_SESSION`), its answer's text on standard input, never on the command line. The
/// door the `argos-claude` plugin sends a turn by; the background process takes it only from inside
/// that session. With `duck-os` (the plugin's `pendencias`), its requests are not kept here.
/// With `--part`, last, the text is a message the session wrote before a tool in that turn
/// (`turn_part`): its requests come in, and nothing else of the turn changes.
/// `argosd send <name> --by <key>`: the message on standard input, for the sleeping session
/// `name` of the profile of row `key`, from that row (the plugin's hook on a SendMessage). Prints
/// what the stopped SendMessage answers and exits 0 when kept; a refusal (the row is awake, there
/// is no such row) goes to standard error with 1, and the SendMessage goes on as it would.
pub fn send_from_session(home: &Path, args: &[String]) -> ExitCode {
    let [name, flag, by] = args else {
        return usage();
    };
    if flag != "--by" || name.is_empty() || by.is_empty() {
        return usage();
    }
    let mut bytes = Vec::new();
    if io::stdin()
        .take((argos_core::mail::MAIL_MAX + 1) as u64)
        .read_to_end(&mut bytes)
        .is_err()
    {
        eprintln!("Não consegui ler o recado.");
        return ExitCode::from(1);
    }
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let found = Conn::connect(home).and_then(|mut c| {
        let rail = c.sessions().map_err(|e| Fail::io(&e))?;
        let from =
            rail.iter().find(|s| &s.key == by).cloned().ok_or_else(|| {
                Fail::said(1, "argosd send roda de dentro de uma sessão do Argos.")
            })?;
        let to = argos_core::caller::pick_in(&rail, &from.profile, name)
            .map_err(|why| Fail::said(1, why))?
            .clone();
        Ok((to, from))
    });
    let (to, from) = match found {
        Ok(pair) => pair,
        Err(f) => {
            eprintln!("{}", f.text);
            return ExitCode::from(1);
        }
    };
    // argosd checks that this process is inside the session `by`: the argument is never trusted.
    match send(home, &to.key, &from.key, &text, None, false) {
        Ok(()) => {
            if to.paused.is_some() {
                println!("{}", argos_core::pause::kept(&to.name));
            } else if to.open && to.forked {
                println!("{}", argos_core::mail::kept_forked(&to.name));
            } else {
                println!("{}", argos_core::mail::kept(&to.name));
            }
            ExitCode::SUCCESS
        }
        Err(f) => {
            eprintln!("{}", f.text);
            ExitCode::from(1)
        }
    }
}

pub fn turn(home: &Path, args: &[String]) -> ExitCode {
    // `--part`, last: a message the session wrote before a tool, in the same turn.
    let (args, part) = match args.split_last() {
        Some((last, rest)) if last == "--part" => (rest, true),
        _ => (args, false),
    };
    let (conversation, elsewhere) = match args {
        [flag, id] if flag == "--conversation" && !id.is_empty() => (id.clone(), false),
        [flag, id, source, which]
            if flag == "--conversation" && !id.is_empty() && source == "--pendencias" =>
        {
            match which.as_str() {
                "argos" => (id.clone(), false),
                "duck-os" => (id.clone(), true),
                _ => return usage(),
            }
        }
        _ => return usage(),
    };
    let Some(key) = std::env::var("ARGOS_SESSION")
        .ok()
        .filter(|k| !k.is_empty())
    else {
        eprintln!("argosd turn roda dentro de uma sessão do Argos (falta ARGOS_SESSION).");
        return ExitCode::from(1);
    };
    let mut bytes = Vec::new();
    if io::stdin()
        .take(TURN_READ as u64)
        .read_to_end(&mut bytes)
        .is_err()
    {
        eprintln!("Não consegui ler o turno.");
        return ExitCode::from(1);
    }
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let request = if part {
        Request::TurnPart {
            key,
            conversation,
            text,
            elsewhere,
        }
    } else {
        Request::Turn {
            key,
            conversation,
            text,
            elsewhere,
        }
    };
    // A front another session owns comes as a `front` message before the reply: it goes to
    // standard output, which the plugin hands to the session's next turn, and nothing else does.
    let sent = Conn::connect(home).and_then(|mut c| {
        c.writer
            .write_all(proto::encode(&ClientLine { id: 2, request }).as_bytes())
            .map_err(|e| Fail::io(&e))?;
        let mut notice = None;
        loop {
            let got = c
                .until(|m| match m {
                    Message::Front { notice } => Some(Err(notice.clone())),
                    Message::Reply { id: 2, error, .. } => Some(Ok(error.clone())),
                    _ => None,
                })
                .map_err(|e| Fail::io(&e))?;
            match got {
                Err(n) => notice = Some(n),
                Ok(error) => return Ok((error, notice)),
            }
        }
    });
    match sent {
        Ok((None, notice)) => {
            if let Some(n) = notice {
                println!("{n}");
            }
            ExitCode::SUCCESS
        }
        Ok((Some(e), _)) => Fail::said(1, e).exit(),
        Err(fail) => fail.exit(),
    }
}

/// `ask --conversation <id>`: a message he typed in this session (the plugin's
/// `UserPromptSubmit`), its text on standard input, into the book of his asks. The row is
/// `ARGOS_SESSION`. Silent on success; a refusal is said on stderr.
pub fn ask(home: &Path, args: &[String]) -> ExitCode {
    let conversation = match args {
        [flag, id] if flag == "--conversation" && !id.is_empty() => id.clone(),
        _ => return usage(),
    };
    let Some(key) = std::env::var("ARGOS_SESSION")
        .ok()
        .filter(|k| !k.is_empty())
    else {
        eprintln!("argosd ask roda dentro de uma sessão do Argos (falta ARGOS_SESSION).");
        return ExitCode::from(1);
    };
    let mut bytes = Vec::new();
    if io::stdin()
        .take(TURN_READ as u64)
        .read_to_end(&mut bytes)
        .is_err()
    {
        eprintln!("Não consegui ler a pergunta.");
        return ExitCode::from(1);
    }
    let request = Request::Ask {
        key,
        conversation,
        text: String::from_utf8_lossy(&bytes).into_owned(),
    };
    match Conn::connect(home).and_then(|mut c| c.request(2, request).map_err(|e| Fail::io(&e))) {
        Ok(None) => ExitCode::SUCCESS,
        Ok(Some(e)) => Fail::said(1, e).exit(),
        Err(fail) => fail.exit(),
    }
}

/// `fronts`: who owns each front, one per line: the front, the session, its folder and since when.
pub fn fronts(home: &Path) -> ExitCode {
    let listed = Conn::connect(home).and_then(|mut c| {
        c.writer
            .write_all(
                proto::encode(&ClientLine {
                    id: 2,
                    request: Request::Fronts {},
                })
                .as_bytes(),
            )
            .map_err(|e| Fail::io(&e))?;
        c.until(|m| match m {
            Message::Fronts { fronts } => Some(Ok(fronts.clone())),
            Message::Reply {
                id: 2,
                error: Some(e),
                ..
            } => Some(Err(Fail::said(1, e.clone()))),
            _ => None,
        })
        .map_err(|e| Fail::io(&e))?
    });
    match listed {
        Ok(fronts) if fronts.is_empty() => {
            println!("Nenhuma frente tem dona.");
            ExitCode::SUCCESS
        }
        Ok(fronts) => {
            for f in fronts {
                let since = argos_core::front::stamp(f.since, crate::central::utc_offset(f.since));
                println!("{}\t{}\t{}\tdesde {since}", f.front, f.name, f.cwd);
            }
            ExitCode::SUCCESS
        }
        Err(fail) => fail.exit(),
    }
}

/// `state <call>`: the session's record from one of Claude Code's hook events, its JSON on
/// standard input (`argos_core::state`), in `<state_dir>/claude-code-<session>.json`. The
/// `argos-claude` plugin's hooks run it. It always exits 0 and prints nothing: a hook that fails
/// would show in the session.
pub fn state(state_dir: &Path, args: &[String]) -> ExitCode {
    use crate::platform::PrivateMode;
    use argos_core::state::{Call, Next, Who, file_name, next_record, session_of, utc_text};
    let Some(call) = args.first().and_then(|w| Call::parse(w)) else {
        return ExitCode::SUCCESS;
    };
    let mut bytes = Vec::new();
    if io::stdin()
        .take(STATE_READ as u64)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return ExitCode::SUCCESS;
    }
    let Ok(payload) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return ExitCode::SUCCESS;
    };
    let Some(session) = session_of(&payload) else {
        return ExitCode::SUCCESS;
    };
    let file = state_dir.join(file_name(session));
    let prev: Option<serde_json::Value> = fs::read_to_string(&file)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    let modified = fs::metadata(&file)
        .and_then(|m| m.modified())
        .ok()
        .and_then(crate::janus_watch::unix);
    let kept = prev.as_ref().and_then(|p| {
        // A pid of 0 or past pid_t would ask kill(2) about a whole group: no record keeps one.
        let pid = i32::try_from(p.get("pid")?.as_u64()?)
            .ok()
            .filter(|p| *p > 0)?;
        let time = |field: &str| {
            p.get(field)
                .and_then(serde_json::Value::as_str)
                .and_then(argos_core::janus::utc_seconds)
        };
        // SAFETY: signal 0 sends nothing; it only asks whether the process exists.
        #[cfg(unix)]
        let alive = unsafe { libc::kill(pid, 0) } == 0;
        #[cfg(windows)]
        let alive = crate::platform::alive(pid.unsigned_abs());
        // A pid macOS gave to a process that started after the record was written is not the
        // session's (26/11), and the hook's own process takes its place.
        let written = [time("updated_at"), time("since"), modified];
        (alive && !argos_core::pid::reused(crate::procs::started(pid.unsigned_abs()), &written))
            .then(|| Who {
                pid: Some(pid.unsigned_abs()),
                host: p.get("host").filter(|h| !h.is_null()).cloned(),
            })
    });
    let who = kept.unwrap_or_else(|| Who {
        pid: crate::procs::harness_from(crate::platform::parent_id()),
        host: std::env::var("ARGOS_SESSION")
            .ok()
            .filter(|k| !k.is_empty())
            .map(|k| serde_json::json!({"app": "argos", "session": format!("argos:{k}")})),
    });
    let now = utc_text(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0)),
    );
    match next_record(call, &payload, prev.as_ref(), &now, &who) {
        Next::Write(rec) => {
            let made = fs::DirBuilder::new()
                .recursive(true)
                .private_mode(0o700)
                .create(state_dir);
            // Private even when the folder was already there, wider (Janus's `private`).
            let private = made.and_then(|()| crate::platform::set_mode(state_dir, 0o700));
            if private.is_ok() {
                // One temp file per run: the plugin's hooks fire without waiting for each other,
                // and two runs writing one file would publish a record cut by the other.
                let tmp = state_dir.join(format!(
                    ".{}.{}.tmp",
                    file_name(session),
                    std::process::id()
                ));
                let wrote = fs::OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .private_mode(0o600)
                    .open(&tmp)
                    .and_then(|mut f| f.write_all(format!("{rec:#}\n").as_bytes()))
                    .and_then(|()| fs::rename(&tmp, &file));
                if wrote.is_err() {
                    let _ = fs::remove_file(&tmp);
                }
            }
        }
        Next::Touch => {
            if let Ok(f) = fs::File::options().write(true).open(&file) {
                let _ = f.set_modified(std::time::SystemTime::now());
            }
        }
        Next::Remove => {
            let _ = fs::remove_file(&file);
        }
        Next::Nothing => {}
    }
    ExitCode::SUCCESS
}

/// The most of a hook's payload read: a tool's input rides in it.
const STATE_READ: usize = 4 << 20;

/// One byte past the longest turn the background process takes, so a longer one is refused there
/// and not cut here.
const TURN_READ: usize = 262_145;

/// `profiles`: the Argos's profile table as written; `profiles set`: a table from outside the
/// window on standard input. It writes the file itself, never through the socket, so it works right
/// after `make install-daemon`, and the running argosd reads it at its next look.
pub fn profiles(home: &Path, args: &[String]) -> ExitCode {
    match args {
        [] => match crate::profiles::shown(home) {
            Ok(Some(text)) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Ok(None) => {
                println!(
                    "Sem a tabela do Argos: valem ~/.config/perfis/raizes.tsv e politica.json."
                );
                ExitCode::SUCCESS
            }
            Err(why) => {
                eprintln!("{why}");
                ExitCode::from(1)
            }
        },
        [set] if set == "set" => {
            let mut bytes = Vec::new();
            if io::stdin()
                .take(TURN_READ as u64)
                .read_to_end(&mut bytes)
                .is_err()
            {
                eprintln!("Não consegui ler a tabela.");
                return ExitCode::from(1);
            }
            if bytes.len() >= TURN_READ {
                eprintln!("A tabela passa de 256 KiB.");
                return ExitCode::from(1);
            }
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
            let Ok(incoming) = String::from_utf8(bytes) else {
                eprintln!("A tabela não é texto UTF-8.");
                return ExitCode::from(1);
            };
            match crate::profiles::set(home, &incoming, now) {
                Ok(n) => {
                    println!("Tabela de perfis gravada: {n} perfis.");
                    ExitCode::SUCCESS
                }
                Err(why) => {
                    eprintln!("{why}");
                    ExitCode::from(1)
                }
            }
        }
        _ => usage(),
    }
}

/// `pending sweep <file>`: takes off the requests the file names (`{"note", "ids"}`), with the
/// background process stopped (`make restart-daemon SWEEP=<file>`), and prints the counts.
pub fn pending_cmd(home: &Path, args: &[String]) -> ExitCode {
    if args.first().is_some_and(|a| a == "parity") {
        return parity_cmd(home, &args[1..]);
    }
    let [sweep, file] = args else {
        return usage();
    };
    if sweep != "sweep" {
        return usage();
    }
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("Não li {file}: {e}");
            return ExitCode::from(1);
        }
    };
    let list = match argos_core::pending::sweep_list(&text) {
        Ok(list) => list,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::from(1);
        }
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    match crate::pending_store::sweep(home, &list, now, crate::central::utc_offset(now)) {
        Ok(line) => {
            println!("{line}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("{why}");
            ExitCode::from(1)
        }
    }
}

/// `argosd pending parity [--since <unix>] [--max <n>]`: the report of the week of parity, read
/// only (`crate::parity`).
fn parity_cmd(home: &Path, args: &[String]) -> ExitCode {
    let mut since = None;
    let mut max = crate::parity::LOOKUPS_MAX;
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let value = rest.next().and_then(|v| v.parse::<i64>().ok());
        match (flag.as_str(), value) {
            ("--since", Some(v)) => since = Some(v),
            ("--max", Some(v)) if v >= 0 => max = usize::try_from(v).unwrap_or(0),
            _ => return usage(),
        }
    }
    let Some(addr) = crate::mirror::addr(std::env::var("ARGOS_DUCKOS_ADDR").ok()) else {
        eprintln!("Sem duck-os (ARGOS_DUCKOS_ADDR=off): não há com o que comparar.");
        return ExitCode::from(1);
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    match crate::parity::run(home, &addr, since, max, crate::central::utc_offset(now)) {
        Ok(report) => {
            print!("{report}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("{why}");
            ExitCode::from(1)
        }
    }
}

/// The exit of a `vaga` that gave up waiting (`--desiste`): `EX_TEMPFAIL`.
pub const GAVE_UP: u8 = 75;
/// How long a `vaga` whose argosd went away while it waited (a restart) tries to reach it again.
const VAGA_RECONNECT: Duration = Duration::from_secs(60);
/// How often a waiting `vaga` looks at its clock between messages.
const VAGA_TICK: Duration = Duration::from_secs(1);
/// How long a `leve` ask gives argosd, from the connection to the slot. A leve slot never waits
/// for another (no cap): an argosd that takes longer hangs, and the command runs with no slot,
/// counted as with no argosd. Every agent command asks one, so a hung argosd costs this, once.
const LEVE_WITHIN: Duration = Duration::from_secs(2);
const VAGA_USAGE: &str = "uso: argosd vaga <classe> [--chave K] [--ele] [--desiste <min>] \
     [--rotulo P] -- <comando> [args…]\n     argosd vaga <classe> --segura [<pid>] [--ele] \
     [--desiste <min>] [--rotulo P]";
/// What a held slot's wait says when it gives up: the agent reads it in its command's output.
const FULL_HOLD: &str = "fila cheia; rode em segundo plano ou tente depois";
/// The file of the commands that ran with no argosd: one line of the time of each, never the
/// command (`argos_core::queue::Bare`).
pub const BARE_FILE: &str = "sem-fila.log";

struct VagaArgs {
    class: String,
    key: Option<String>,
    his: bool,
    give_up: Option<Duration>,
    label: Option<String>,
    /// `--segura [<pid>]`: the slot is lent to that process, or with no pid to this one's parent
    /// (the shell that runs the command next), and nothing runs here.
    hold: Option<Hold>,
    command: Vec<String>,
}

fn vaga_args(args: &[String]) -> Option<VagaArgs> {
    let (head, command) = match args.iter().position(|a| a == "--") {
        Some(split) => (&args[..split], &args[split + 1..]),
        None => (args, &args[args.len()..]),
    };
    let (class, mut rest) = head.split_first()?;
    if class.starts_with('-') {
        return None;
    }
    let mut out = VagaArgs {
        class: class.clone(),
        key: None,
        his: false,
        give_up: None,
        label: None,
        hold: None,
        command: command.to_vec(),
    };
    while let Some((flag, more)) = rest.split_first() {
        rest = more;
        match flag.as_str() {
            "--ele" => out.his = true,
            "--chave" => {
                let (key, more) = rest.split_first()?;
                out.key = Some(key.clone()).filter(|k| !k.is_empty());
                rest = more;
            }
            "--rotulo" => {
                let (label, more) = rest.split_first()?;
                out.label = Some(label.clone()).filter(|l| !l.is_empty());
                rest = more;
            }
            "--segura" => {
                let pid = rest
                    .first()
                    .and_then(|p| p.parse::<u32>().ok())
                    .filter(|p| *p > 0);
                out.hold = Some(pid.map_or(Hold::Parent, Hold::Pid));
                if pid.is_some() {
                    rest = &rest[1..];
                }
            }
            "--desiste" => {
                let (min, more) = rest.split_first()?;
                let min: u64 = min.parse().ok().filter(|m| *m > 0)?;
                out.give_up = Some(Duration::from_secs(min * 60));
                rest = more;
            }
            _ => return None,
        }
    }
    // A held slot runs nothing here; any other slot runs its command. A held slot takes no key:
    // its shell runs the command right after, so joining a ticket that waits would run it with
    // no slot.
    let runs = args.iter().any(|a| a == "--");
    if out.hold.is_some() == runs
        || (runs && out.command.is_empty())
        || (out.hold.is_some() && out.key.is_some())
    {
        return None;
    }
    Some(out)
}

/// Whom a held slot is lent to.
#[derive(Clone, Copy)]
enum Hold {
    Pid(u32),
    /// The process that started this `vaga`: the shell of the agent's command.
    Parent,
}

impl Hold {
    fn pid(self) -> u32 {
        match self {
            Hold::Pid(pid) => pid,
            Hold::Parent => crate::platform::parent_id(),
        }
    }
}

enum Waited {
    Granted(Conn, u64),
    Joined,
    GaveUp,
    /// No queue to wait in: no argosd, another version, or one that does not know the queue or
    /// this class.
    NoQueue(String),
    /// The connection dropped while waiting.
    Lost,
}

/// `vaga <classe> [--chave K] [--ele] [--desiste <min>] -- <comando>`: waits for a slot of the work
/// queue (`argos_core::queue`), runs the command with its own input and output, gives the slot
/// back and exits with the command's code (a signal is 128 + its number). A repeat of the same
/// key already waiting exits 0 without running; a give-up exits 75. With no argosd, or one that
/// does not know the queue, it says so in a line and runs the command anyway: the queue never
/// stops a job. With `--segura`, a run exits 0, or 75 on a give-up and 2 on a wrong call: the
/// shell stops its command only on those (`|| exit 75`), and a refusal lets it run.
/// A `leve` ask waits for argosd at most `LEVE_WITHIN`, then runs as with no argosd.
pub fn vaga(home: &Path, args: &[String]) -> ExitCode {
    let Some(a) = vaga_args(args) else {
        eprintln!("{VAGA_USAGE}");
        return ExitCode::from(2);
    };
    // The class is this binary's to judge: then a refusal from argosd can only be one of before
    // that class, and the command runs as with no argosd (fail-open).
    let class = match argos_core::queue::Class::for_vaga(&a.class) {
        Ok(class) => class,
        Err(why) => {
            eprintln!("argosd vaga: {why}");
            return ExitCode::from(2);
        }
    };
    let quick = (class == argos_core::queue::Class::Leve).then(|| Instant::now() + LEVE_WITHIN);
    let deadline = a.give_up.map(|d| Instant::now() + d);
    let mut lost_since: Option<Instant> = None;
    loop {
        match vaga_wait(home, &a, deadline, quick) {
            Waited::Granted(conn, ticket) => match a.hold {
                Some(hold) => return vaga_hold(conn, ticket, hold.pid()),
                None => return vaga_run(conn, ticket, &a.command),
            },
            Waited::Joined => {
                let key = a.key.as_deref().unwrap_or("");
                eprintln!("argosd vaga: já na fila ({key})");
                return ExitCode::SUCCESS;
            }
            Waited::GaveUp => {
                let min = a.give_up.map_or(0, |d| d.as_secs() / 60);
                if a.hold.is_some() {
                    eprintln!("argosd vaga: {FULL_HOLD} (esperei {min} min)");
                } else {
                    eprintln!("argosd vaga: desisti depois de {min} min na fila");
                }
                return ExitCode::from(GAVE_UP);
            }
            Waited::NoQueue(why) if lost_since.is_none() || quick.is_some() => {
                eprintln!("argosd sem fila ({why}); rodo sem vaga.");
                return bare(home, &a);
            }
            Waited::Lost if quick.is_some() => {
                eprintln!("argosd sem fila (a conexão caiu); rodo sem vaga.");
                return bare(home, &a);
            }
            Waited::NoQueue(_) | Waited::Lost => {
                let since = *lost_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= VAGA_RECONNECT {
                    eprintln!("argosd sem fila (a conexão caiu e não voltou); rodo sem vaga.");
                    return bare(home, &a);
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    }
}

/// `quick`, a leve ask's limit: past it, argosd hangs, and there is no queue.
fn vaga_wait(
    home: &Path,
    a: &VagaArgs,
    deadline: Option<Instant>,
    quick: Option<Instant>,
) -> Waited {
    let answer = quick.map_or(ANSWER_WITHIN, |_| LEVE_WITHIN);
    let mut conn = match Conn::connect_within(home, answer) {
        Ok(conn) => conn,
        Err(f) => return Waited::NoQueue(f.text),
    };
    let ask = Request::Vaga {
        class: a.class.clone(),
        key: a.key.clone(),
        his: a.his,
        label: a.label.clone(),
    };
    let sent = conn
        .writer
        .write_all(
            proto::encode(&ClientLine {
                id: 2,
                request: ask,
            })
            .as_bytes(),
        )
        .and_then(|()| conn.writer.set_read_timeout(Some(VAGA_TICK)));
    if sent.is_err() {
        return Waited::Lost;
    }
    let mut partial = Partial::default();
    loop {
        if quick.is_some_and(|q| Instant::now() >= q) {
            return Waited::NoQueue(format!(
                "o argosd não deu a vaga leve em {} s",
                LEVE_WITHIN.as_secs()
            ));
        }
        if deadline.is_some_and(|d| Instant::now() >= d) {
            return Waited::GaveUp;
        }
        let line = match partial.line(&mut conn.reader) {
            Err(_) => return Waited::Lost,
            Ok(None) => continue,
            Ok(Some(line)) => line,
        };
        match serde_json::from_str::<Message>(&line) {
            Ok(Message::VagaAhead { ahead, .. }) => {
                eprintln!("argosd vaga: na fila, {ahead} na frente");
            }
            Ok(Message::Reply {
                id: 2,
                error: Some(error),
                ..
            }) => return Waited::NoQueue(old_queue(&error)),
            Ok(Message::Reply { id: 2, key, .. }) => {
                return match key.as_deref() {
                    Some(crate::jobs::JOINED) => Waited::Joined,
                    Some(ticket) => ticket
                        .parse()
                        .map_or(Waited::Lost, |ticket| Waited::Granted(conn, ticket)),
                    None => Waited::Lost,
                };
            }
            _ => {}
        }
    }
}

/// Runs the command in its granted slot: its pid to argosd, the slot back when it ends. The
/// connection is read meanwhile: argosd closes a client whose messages pile up unread.
fn vaga_run(conn: Conn, ticket: u64, command: &[String]) -> ExitCode {
    let Conn {
        mut writer, reader, ..
    } = conn;
    let mut send = |request: Request| {
        let _ = writer.write_all(proto::encode(&ClientLine { id: 3, request }).as_bytes());
    };
    let child = std::process::Command::new(&command[0])
        .args(&command[1..])
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(e) => {
            send(Request::VagaDone { ticket });
            eprintln!("argosd vaga: o comando não rodou ({e})");
            return ExitCode::from(127);
        }
    };
    send(Request::VagaStarted {
        ticket,
        pid: child.id(),
    });
    std::thread::spawn(move || {
        let mut reader = reader;
        let _ = reader.get_ref().set_read_timeout(None);
        let mut sink = Vec::new();
        while reader.read_until(b'\n', &mut sink).is_ok_and(|n| n > 0) {
            sink.clear();
        }
    });
    let status = child.wait();
    send(Request::VagaDone { ticket });
    exit_of(status)
}

/// Why an argosd refused a class this binary knows: one of before the queue, or of before the
/// class.
fn old_queue(error: &str) -> String {
    if error == crate::server::BAD_REQUEST {
        "o argosd de pé não conhece a fila".into()
    } else {
        format!("o argosd de pé é de antes desta classe: {error}")
    }
}

/// A granted slot lent to `pid`, a process that is not ours (the shell of an agent's command): its
/// pid to argosd, and out. The slot is the process's until it is gone (argosd's reap); the reply is
/// read first, so the slot has its pid before this connection drops.
fn vaga_hold(mut conn: Conn, ticket: u64, pid: u32) -> ExitCode {
    let line = proto::encode(&ClientLine {
        id: 3,
        request: Request::VagaStarted { ticket, pid },
    });
    if conn.writer.write_all(line.as_bytes()).is_err() {
        eprintln!("argosd vaga: a conexão caiu antes de dizer o pid; a vaga volta.");
        return ExitCode::SUCCESS;
    }
    let said = conn.until(|m| match m {
        Message::Reply { id: 3, error, .. } => Some(error.clone()),
        _ => None,
    });
    // A refusal lets the command run: the shell stops it only on a give-up.
    if let Ok(Some(why)) = said {
        eprintln!("argosd vaga: {why}; rodo sem vaga.");
    }
    ExitCode::SUCCESS
}

/// With no queue: one line of the time in the file of the commands that ran with no argosd (the
/// file only where argos lives, never the command), then the command alone, or nothing for a held
/// slot, whose command runs right after this.
fn bare(home: &Path, a: &VagaArgs) -> ExitCode {
    if home.is_dir() {
        use crate::platform::PrivateMode;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let _ = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .private_mode(0o600)
            .open(home.join(BARE_FILE))
            .and_then(|mut f| f.write_all(format!("{now}\n").as_bytes()));
    }
    if a.hold.is_some() {
        return ExitCode::SUCCESS;
    }
    run_bare(&a.command)
}

/// The command alone, with no slot.
fn run_bare(command: &[String]) -> ExitCode {
    match std::process::Command::new(&command[0])
        .args(&command[1..])
        .status()
    {
        Ok(status) => exit_of(Ok(status)),
        Err(e) => {
            eprintln!("argosd vaga: o comando não rodou ({e})");
            ExitCode::from(127)
        }
    }
}

/// The command's own code; a signal is 128 + its number, as the shell says it.
fn exit_of(status: io::Result<std::process::ExitStatus>) -> ExitCode {
    let Ok(status) = status else {
        return ExitCode::from(1);
    };
    if let Some(code) = status.code() {
        return ExitCode::from((code & 0xff) as u8);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return ExitCode::from((128 + signal).min(255) as u8);
        }
    }
    ExitCode::from(1)
}

/// The work queue as argosd has it now.
pub(crate) fn queue_view(
    home: &Path,
) -> Result<
    (
        Vec<argos_core::queue::ClassView>,
        Option<argos_core::queue::Bare>,
    ),
    Fail,
> {
    let mut conn = Conn::connect(home)?;
    conn.writer
        .write_all(
            proto::encode(&ClientLine {
                id: 2,
                request: Request::Queue {},
            })
            .as_bytes(),
        )
        .map_err(|e| Fail::io(&e))?;
    conn.until(|m| match m {
        Message::Queue { classes, bare } => Some((classes.clone(), *bare)),
        _ => None,
    })
    .map_err(|e| Fail::io(&e))
}

/// `fila`: every class of the work queue, what holds its slots and what waits; exit 0.
pub fn fila(home: &Path) -> ExitCode {
    match queue_view(home) {
        Ok((classes, bare)) => {
            print!("{}", argos_core::queue::render(&classes));
            if let Some(bare) = bare {
                print!("{}", argos_core::queue::render_bare(&bare));
            }
            ExitCode::SUCCESS
        }
        Err(f) => f.exit(),
    }
}

pub fn usage() -> ExitCode {
    eprintln!(
        "uso: argosd [status | list [--json] [--profile <perfil>] | open-central [perfil] | open <nome> <pasta> [--add-dir <pasta>]... [--resume <id>] [--prompt-file <arquivo | ->] [--free-name] | show <key> | end <nome | key> [--force] | screen <nome | key> [--lines N] | raw <nome | key> | turn --conversation <id> [--pendencias argos | duck-os] [--part] | send <nome> --by <key> | state <working | question | permission | finished | ended> | fronts | drain | watch report | vaga <classe> [--chave K] [--ele] [--desiste <min>] -- <comando> | fila | profiles [set] | pending sweep <arquivo> | pending parity [--since <unix>] [--max <n>] | upgrade | ask --conversation <id> | mcp]"
    );
    ExitCode::from(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// A socket under a read timeout: each piece is one read, and `None` is a timeout.
    struct Pieces(VecDeque<Option<Vec<u8>>>);

    impl Read for Pieces {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.0.pop_front() {
                None => Ok(0),
                Some(None) => Err(io::Error::from(io::ErrorKind::WouldBlock)),
                Some(Some(piece)) => {
                    buf[..piece.len()].copy_from_slice(&piece);
                    Ok(piece.len())
                }
            }
        }
    }

    #[test]
    fn a_character_split_by_a_timeout_still_reaches_the_whole_line() {
        let line = format!("{{\"error\":\"{}\"}}\n", argos_core::confirm::GONE);
        let line = line.as_str();
        let bytes = line.as_bytes();
        // Between the two bytes of the "ç" of "confirmação".
        let cut = line.find('ç').unwrap() + 1;
        let mut reader = BufReader::new(Pieces(VecDeque::from([
            Some(bytes[..cut].to_vec()),
            None,
            Some(bytes[cut..].to_vec()),
        ])));
        let mut lines = Partial::default();
        // The first piece and the timeout after it, in one read: no line yet.
        assert_eq!(lines.line(&mut reader).unwrap(), None);
        assert_eq!(lines.line(&mut reader).unwrap().as_deref(), Some(line));
        let end = lines.line(&mut reader).unwrap_err();
        assert_eq!(end.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn read_line_alone_loses_the_split_character() {
        // Why `Partial` is there: the std reader drops the bytes of the call the timeout ends.
        let line = "{\"error\":\"Ele disse não.\"}\n";
        let cut = line.find('ã').unwrap() + 1;
        let mut reader = BufReader::new(Pieces(VecDeque::from([
            Some(line.as_bytes()[..cut].to_vec()),
            None,
            Some(line.as_bytes()[cut..].to_vec()),
        ])));
        let mut text = String::new();
        assert!(reader.read_line(&mut text).is_err());
        let _ = reader.read_line(&mut text);
        assert_ne!(text, line);
    }
}
