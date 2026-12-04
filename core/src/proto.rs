//! The protocol of the socket between the window and the background process: one JSON object
//! per line, each ending in `\n`; terminal bytes travel in standard base64.

use serde::{Deserialize, Serialize};

pub use crate::groups::Group;
use crate::janus::{Activity, Host};
use crate::pending::{Item, Seen};
pub use crate::profile::ProfileView;
use crate::reading::Reading;

/// A window and a background process talk only when they share this number. 2 is v1's: a v0
/// process would drop a `Create`'s `resume` and `prompt` without a word.
pub const PROTOCOL_VERSION: u32 = 2;

/// The reply to a `Hello` of another version (and to anything sent before a good `Hello`).
pub const VERSION_MISMATCH: &str =
    "O processo de fundo é de outra versão: rode make restart-daemon.";
/// The reply to an `Attach` of a session whose screen died with an earlier background process.
pub const NO_SCREEN: &str = "A tela dessa sessão não ficou guardada.";

/// What a window asks. An `Attach` or `Resize` with `cols` or `rows` 0 keeps the session's size:
/// a client that is not the window reads without resizing it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Hello {
        version: u32,
    },
    Create {
        name: String,
        cwd: String,
        #[serde(default)]
        resume: Option<String>,
        #[serde(default)]
        prompt: Option<String>,
        /// The folders it works in beyond `cwd`; left out when there is none, so the line is the
        /// one an older background process reads.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        folders: Vec<String>,
        /// The window's, with this connection's nonce: only the window opens a row with the name
        /// of a company post, which makes it the post's occupant. Left out by every other client.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        nonce: String,
        /// Born with no name, for Claude Code to title it from the first prompt (a group's "+"):
        /// `name` is kept until the title comes. Left out when false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        auto_title: bool,
    },
    Attach {
        key: String,
        cols: u16,
        rows: u16,
    },
    Input {
        key: String,
        data: String,
    },
    Resize {
        key: String,
        cols: u16,
        rows: u16,
    },
    Resume {
        key: String,
    },
    /// The rows the restart this life began with closed (`Record::back`), into the queue of the
    /// waves; with `older`, the id of the reply's `older_offer` it answers, the other closed rows
    /// that reply counted too, only while argosd still has that offer and they are the same rows.
    ResumeAll {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        older: Option<String>,
    },
    /// A sleeping row (`sleep`) goes into the queue of the waves (`argos_wake`).
    Wake {
        key: String,
        /// The session that asks, speaking from inside itself (review of #145).
        by: String,
    },
    /// A row waiting in the queue of the waves leaves it and stays closed on the rail
    /// (`argos_unqueue`).
    Unqueue {
        key: String,
        /// The session that asks, speaking from inside itself.
        by: String,
    },
    /// A message for a sleeping row of `by`'s profile, from the session `by`, kept until it is
    /// typed into the row awake (`mail`; `argos_send`, `argosd send` and the plugin's hook on a
    /// SendMessage).
    Send {
        to: String,
        /// The session that sends it, speaking from inside itself: its name on the rail signs the
        /// message, never a text of the request (review of #145).
        by: String,
        text: String,
        /// A reminder's time (Unix seconds): kept until then, for an awake row too, and at its
        /// time typed, the row woken, or a new session opened in its folder (`argos_remind`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        due: Option<i64>,
        /// A reminder of his (`argos_remind` with `dele`): besides the session's reminder, a
        /// request of his with its time, in the sender's Pendências, which the Hoje shows.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        his: bool,
    },
    /// The same, for the sessions of one profile.
    ResumeProfile {
        profile: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        older: Option<String>,
    },
    Rename {
        key: String,
        name: String,
    },
    /// Ends a session: `/exit` typed when it is at rest, else its process is hung up. `force`
    /// hangs it up either way (`argosd end --force`, once `/exit` did not close it).
    End {
        key: String,
        #[serde(default)]
        force: bool,
    },
    /// Takes a closed session off the rail. `force` is for a session that still has a column
    /// terminal running a command.
    Dismiss {
        key: String,
        #[serde(default)]
        force: bool,
    },
    /// A profile's central; none is the default's, as a window from before the profiles asks.
    OpenCentral {
        #[serde(default)]
        profile: Option<String>,
    },
    /// Puts a session right before another, or at the end with none.
    Reorder {
        key: String,
        #[serde(default)]
        before: Option<String>,
    },
    Show {
        key: String,
    },
    /// A slash command a program types into an open session (the quota governor's `/effort
    /// high`): only at rest with nothing behind it and only into an input box known to be empty,
    /// checked and written together (`argos_core::command`). The reply says why not.
    Command {
        key: String,
        text: String,
    },
    /// Opens the session's column terminal if there is none, and attaches to it at this size.
    /// Each of the four column terminal requests carries the `nonce` the reply to this
    /// connection's `hello` gave: without it, or with another, the request is refused.
    TerminalOpen {
        key: String,
        cols: u16,
        rows: u16,
        #[serde(default)]
        nonce: String,
    },
    TerminalInput {
        key: String,
        data: String,
        #[serde(default)]
        nonce: String,
    },
    TerminalResize {
        key: String,
        cols: u16,
        rows: u16,
        #[serde(default)]
        nonce: String,
    },
    /// Places a command at the column terminal's prompt without running it.
    TerminalPlace {
        key: String,
        text: String,
        #[serde(default)]
        nonce: String,
    },
    /// A Para você or a Decisão sua the window drew in a session's terminal. Like the three after
    /// it, only the window's, with this connection's nonce.
    PendingSeen {
        seen: Seen,
        #[serde(default)]
        nonce: String,
    },
    /// He took one off. A request's id goes by `item` here and in the two after: `id` is the line's.
    PendingRemove {
        item: String,
        #[serde(default)]
        nonce: String,
    },
    /// He parted a repeat from the one it went under (`Pending::separate`).
    PendingSeparate {
        item: String,
        #[serde(default)]
        nonce: String,
    },
    /// He put back one he took off, within `pending::RESTORE_SECS`.
    PendingRestore {
        item: String,
        #[serde(default)]
        nonce: String,
    },
    /// The open requests of a row: a `Message::Pending` to this client, then the reply.
    PendingList {
        key: String,
    },
    /// An agent saw one done: the note goes on it, and a proof the Argos reads takes it into the
    /// fold (`Pending::check_in`). The reply's `key` says what the check did (`Settled`).
    PendingCheck {
        item: String,
        note: String,
        /// The row whose session checked it, when it says; kept only when it is on the rail.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
    },
    /// What `gh` said of the PRs and commits a checked task's note cites, from the session's
    /// `argosd mcp` (`proof::judged`), for the argosd to weigh (`Pending::prove_in`).
    PendingProve {
        item: String,
        #[serde(default)]
        confirmed: Vec<crate::proof::Need>,
        #[serde(default)]
        contradicted: Vec<crate::proof::Need>,
    },
    /// His "Limpar" on the fold "Saiu porque foi feito" (`Pending::clear`).
    PendingClear {
        items: Vec<String>,
        #[serde(default)]
        nonce: String,
    },
    /// A finished turn of a row's conversation, its answer's text whole: its requests enter the
    /// Pendências (spec §4.1, item 3). Only from a process inside that row's session.
    Turn {
        key: String,
        conversation: String,
        text: String,
        /// The account's Pendências are the duck-os' (`argosd turn --pendencias duck-os`): the
        /// turn still feeds the answers, the fronts and the company, and no request is kept.
        /// Left out when false, so the line is the one an older background process reads.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        elsewhere: bool,
    },
    /// A message the session wrote before a tool, in a finished turn of a row's conversation
    /// (`argosd turn --part`): its requests enter as a turn's do, and it goes to the old pages as
    /// a part. The state line, the front, the answers kept and his book stay the final answer's.
    /// An op of its own, so an older background process refuses it instead of reading a turn.
    TurnPart {
        key: String,
        conversation: String,
        text: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        elsewhere: bool,
    },
    /// A message he typed in a row's conversation, its text whole (livro de pedidos): it enters
    /// the book of his asks. Only from a process inside that row's session, as `Turn`.
    Ask {
        key: String,
        conversation: String,
        text: String,
    },
    /// What the Volta lens shows for a profile (the default one without it): a `Message::Asks`
    /// to this client, then the reply. Only the window's, with this connection's nonce: his text
    /// leaves argosd only to the window.
    Asks {
        #[serde(default)]
        profile: Option<String>,
        #[serde(default)]
        nonce: String,
    },
    /// The Hoje lens's block "É com você" for a profile (the default one without it): a
    /// `Message::Today` to this client, then the reply. Only the window's, with this connection's
    /// nonce, as `Asks`: it reads the times of his messages.
    Today {
        #[serde(default)]
        profile: Option<String>,
        #[serde(default)]
        nonce: String,
    },
    /// He looked at the Hoje of a profile (the default one without it): argosd keeps the time in
    /// `today.json`, the cut of what left his screen since. Only the window's.
    TodaySeen {
        #[serde(default)]
        profile: Option<String>,
        #[serde(default)]
        nonce: String,
        /// The time of the `today` he looked at (its `at`): what left after it is still news.
        /// None, or a time ahead of argosd's clock, marks now.
        #[serde(default)]
        at: Option<i64>,
    },
    /// His undo, on the Hoje, of a request the rule took off (`Pending::keep`): it stays his until
    /// it is asked again. Only the window's.
    TodayKeep {
        item: String,
        #[serde(default)]
        nonce: String,
    },
    /// The last answers of a row that `argosd` keeps in memory, from its turns: for `argos_read`
    /// when the duck-os mirror is away (spec §4.6). Any client.
    Turns {
        key: String,
    },
    /// One old page of a row's current conversation, from argosd's file of it
    /// (`argos_core::pages`): the newest page without `before`, the page that ends just before
    /// the entry `before` with it. A `Message::Pages` to this client, then the reply. Only the
    /// window's, with this connection's nonce: a page holds his own words, which leave argosd
    /// only to the window.
    Pages {
        key: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<u64>,
        #[serde(default)]
        nonce: String,
    },
    /// The last bytes an open session's program wrote, raw, with its size changes among them,
    /// kept in memory only (`argosd raw`; defect of 18/11). Any client, like `attach`.
    Raw {
        key: String,
    },
    /// Who owns each front (`argos_core::front`): a `Message::Fronts` to this client, then the
    /// reply. Any client.
    Fronts {},
    /// Asks a slot of the work queue (`argos_core::queue`, `argosd vaga`): the reply comes when it
    /// is granted, with the ticket as its key, or at once with `junta` when the same class and key
    /// already wait. Meanwhile a `Message::VagaAhead` says each new place. `his`: a line he runs.
    /// Any client; the central is the one whose process is under the central session.
    Vaga {
        class: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
        #[serde(default)]
        his: bool,
        /// The program's word, for the list (`argos_core::queue::Tag`); never the command.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    /// The job of a granted slot runs under `pid`: the slot is the job's from now on, given back
    /// when the pid is gone. Only the client the slot was granted to.
    VagaStarted {
        ticket: u64,
        pid: u32,
    },
    /// The job of a slot ended: the slot is back. Only the client the slot was granted to.
    VagaDone {
        ticket: u64,
    },
    /// The work queue: a `Message::Queue` to this client, then the reply. Any client.
    Queue {},
    /// A profile's company (`argos_core::company`): a `Message::Company` to this client, then the
    /// reply. Any client.
    Company {
        profile: String,
    },
    /// Writes one sector's board of the fronts (`argos_front_board`): the session `by`, from inside
    /// itself, when it is the profile's central or that sector's chief (`argos_core::board`).
    BoardSet {
        by: String,
        sector: String,
        fronts: serde_json::Value,
    },
    /// The board of a profile joined with the live rail: a `Message::Board` to this client, then
    /// the reply. Any client. `open` holds the open requests' ids the window read, if it read them.
    Board {
        profile: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        open: Option<Vec<String>>,
    },
    /// Hangs a session on a post, or takes it off one (`post: null`). The window, with this
    /// connection's nonce; or, with `by`, the session `by` from inside itself (`argos_company_assign`),
    /// when the company's rule lets it.
    CompanyAssign {
        key: String,
        #[serde(default)]
        post: Option<String>,
        #[serde(default)]
        nonce: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
    },
    /// "Novo perfil" (slice 3 part D): a profile of the window's own in the Argos's table. Only
    /// the window's, with this connection's nonce.
    ProfileCreate {
        /// Its id; `id` is the line's.
        profile: String,
        #[serde(default)]
        rotulo: Option<String>,
        pastas: Vec<String>,
        /// An account folder that exists; none: a new one, `~/.claude-<id>`.
        #[serde(default)]
        conta: Option<String>,
        #[serde(default)]
        nonce: String,
    },
    /// "Novo grupo": a folder with a label in `profile`, whose sessions the rail shows together.
    /// Only the window's, with this connection's nonce.
    GroupCreate {
        profile: String,
        label: String,
        folder: String,
        /// The folders its sessions also work in, as a session's own; left out when there is none.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        folders: Vec<String>,
        #[serde(default)]
        nonce: String,
    },
    /// "Editar grupo": its label and the folders beyond its own, which stays. The window only.
    GroupEdit {
        /// The group's id; `id` is the line's.
        group: String,
        label: String,
        #[serde(default)]
        folders: Vec<String>,
        #[serde(default)]
        nonce: String,
    },
    /// Takes a group away; its sessions stay. The window only.
    GroupRemove {
        group: String,
        #[serde(default)]
        nonce: String,
    },
    /// The session `key` was just opened by `by` (`argos_open`): it becomes a task of the post `by`
    /// holds, or of the post `by` is a task of; of none, it stays on the bench. Any client.
    CompanyHang {
        key: String,
        by: String,
    },
    /// Turns a sector of a profile's company on (its chief opens) or off (its chief writes the
    /// desk and closes). The window only (slice 3.5, part E).
    CompanyPower {
        profile: String,
        sector: String,
        on: bool,
        #[serde(default)]
        nonce: String,
    },
    /// The window, with this connection's nonce, says it shows confirmations: argosd sends it each
    /// `Message::Confirm` and `Message::ConfirmGone` from then on. A window of before never says it.
    ConfirmListen {
        #[serde(default)]
        nonce: String,
    },
    /// The session `by`, from inside itself (`argos_company_power`), asks for a company action that
    /// needs his ok in the window. The reply comes when he answered, refused or let it expire, and
    /// says what happened; `reason` is the session's own words, shown marked as such.
    CompanyAsk {
        by: String,
        ask: CompanyAction,
        #[serde(default)]
        reason: String,
    },
    /// His answer to the confirmation `ask`, from the window only, with this connection's nonce.
    ConfirmAnswer {
        ask: u64,
        yes: bool,
        #[serde(default)]
        nonce: String,
    },
    /// A challenge for his phone to register a passkey with (`argos_core::remote`): a
    /// `Message::RemoteChallenge`, then the reply. Any client.
    RemoteKeyChallenge {},
    /// His phone offers a passkey: checked, then the window asks him (action `key`, with the code
    /// he compares). The reply comes when that confirmation ends. Any client; the credential id
    /// goes as `credential`, for `id` is the line's.
    RemoteKeyOffer {
        challenge: String,
        credential: String,
        spki: String,
        client_data: String,
        #[serde(default)]
        label: String,
    },
    /// Takes a phone's key out. The window only, with this connection's nonce.
    RemoteKeyRemove {
        credential: String,
        #[serde(default)]
        nonce: String,
    },
    /// The phone's keys, never the keys themselves: a `Message::RemoteKeys`, then the reply. Any
    /// client.
    RemoteKeys {},
    /// His phone asks to turn a sector on or off: opening changes nothing. The asking connection
    /// gets a `Message::RemoteAsk` with the challenge to sign, and the reply when it ends. Any
    /// client.
    CompanyAskRemote {
        profile: String,
        ask: CompanyAction,
    },
    /// His phone's answer to its ask `ask`: a no as it is, a yes only with a signature that checks.
    /// Any client.
    ConfirmAnswerRemote {
        ask: u64,
        yes: bool,
        #[serde(default)]
        assertion: Option<crate::remote::Assertion>,
    },
    /// Pauses every session (`argos_core::pause`): what runs freezes, what rests closes. Only the
    /// window's, with this connection's nonce. With a pause on, it changes nothing.
    Pause {
        #[serde(default)]
        nonce: String,
    },
    /// Ends the pause: the frozen rows go on at once, the ones it closed go into the waves. Only
    /// the window's, with this connection's nonce. With no pause on, it changes nothing.
    PauseResume {
        #[serde(default)]
        nonce: String,
    },
    /// Takes one row out of the pause, frozen or closed by it ("retomar esta"). Only the window's,
    /// with this connection's nonce.
    PauseResumeOne {
        key: String,
        #[serde(default)]
        nonce: String,
    },
    /// Closes every open session a few at a time, the central last, before argosd stops
    /// (`argos_core::drain`); the reply comes when it ends, with what it closed. Any client: the
    /// restart runs it from iTerm. Refused while a pause holds.
    Drain {},
    /// A call of the talks between profiles (`argos_core::talk`) from the session `by`, speaking
    /// from inside itself: its row says its profile and whether it is the central, never the
    /// request. The reply's `key` is the line the session reads.
    Talk {
        by: String,
        call: TalkCall,
    },
}

/// One call of the talks between profiles (`Request::Talk`), with the duck-os's words for the
/// actions.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "call", rename_all = "snake_case")]
pub enum TalkCall {
    /// A new conversation with a profile the caller's declares.
    Open {
        to: String,
        kind: String,
        subject: String,
        text: String,
    },
    Reply {
        conversation: String,
        text: String,
    },
    /// The exit door, the writer's central only: `liberar`, or `devolver` with a reason.
    Review {
        message: String,
        action: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// The entry door: `passar` (to the session named), `guardar` or `encerrar` (with a reason).
    Decide {
        conversation: String,
        action: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// The caller's own conversations, with what of each reached it.
    Mine {},
}

/// How a row stands in a pause that holds.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PausedAs {
    /// Its process tree is stopped where it was (or its `/exit` is on its way).
    Frozen,
    /// The pause closed it at rest; the resume brings it back through the waves.
    Closed,
}

/// A company action that needs his ok (`Request::CompanyAsk`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum CompanyAction {
    /// Turns the sector `sector` of the asker's profile on or off.
    Power { sector: String, on: bool },
    /// Opens the occupant of the vacant post `post` of the asker's profile (slice 4).
    Hire { post: String },
}

/// An owned front, as `fronts` lists it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FrontView {
    /// The front as its owner wrote it.
    pub front: String,
    /// The owner's row and its name.
    pub key: String,
    pub name: String,
    /// Its folder: two fronts are one only inside one folder.
    pub cwd: String,
    /// When it took the front, Unix seconds.
    pub since: i64,
}

/// One thing that happened to a session's screen, as `raw` tells it: what its program wrote
/// (base64) or a size change.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RawEvent {
    Output(String),
    Resize { cols: u16, rows: u16 },
}

/// A finished answer of a row, as `argosd` keeps it in memory (never on disk, never in a log).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub conversation: String,
    pub text: String,
    /// When it arrived, in seconds after the epoch.
    pub at: i64,
}

/// A request on the wire: `{"id":3,"op":"attach",...}`. The reply carries the same id.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClientLine {
    pub id: u64,
    #[serde(flatten)]
    pub request: Request,
}

/// What the background process sends: a reply to a request, the sessions of the rail (after
/// every change), a session's whole screen (after an attach) and a session's new output.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Message {
    Reply {
        id: u64,
        error: Option<String>,
        key: Option<String>,
        /// Messages that waited for the row and went back to their senders (or the central) as
        /// it left, only in a successful dismiss reply.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mail_left: Option<usize>,
        /// Who sent each message that waited for the row and that nobody on the rail could take
        /// back as it left (no sender, no central), only in a successful dismiss reply and only
        /// when there is one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mail_lost: Option<Vec<String>>,
        /// The closed rows a "Retomar todas" left out, closed before the last restart, only in its
        /// successful reply and only when there is one: they come only with `older`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        older_left: Option<usize>,
        /// With `older_left`: the id a second Retomar todas sends in `older` to bring those rows.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        older_offer: Option<String>,
        /// Only in the reply to the `hello` of a connection whose peer is the window: that
        /// connection's own secret, which each of its column terminal requests carries. Absent
        /// from every other reply, which stays the line it always was.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        nonce: Option<String>,
    },
    Sessions {
        sessions: Vec<SessionView>,
        #[serde(default)]
        outside: Vec<OutsideView>,
        #[serde(default)]
        profiles: Vec<ProfileView>,
        /// The groups of every profile (`groups`); left out when there is none, so the line is
        /// the one a window from before reads.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        groups: Vec<Group>,
    },
    Screen {
        key: String,
        data: String,
    },
    Output {
        key: String,
        data: String,
    },
    /// Sent to the window only, right after the reply to its `hello`: argosd's build id
    /// (`install::this_build`), which a packaged window compares with its own. A window from
    /// before skips a kind it does not know.
    Build {
        build: String,
    },
    /// A column terminal's whole screen (after a `terminal_open`).
    TerminalScreen {
        key: String,
        data: String,
    },
    /// A column terminal's new output.
    TerminalOutput {
        key: String,
        data: String,
    },
    /// Choose this session and come to the front.
    Show {
        key: String,
    },
    /// The open requests of a row: to a client that asked, and to every window after a change.
    Pending {
        key: String,
        items: Vec<Item>,
        /// Every other row's of its profile on the rail, in the order asked (`Pending::view`);
        /// none from an argosd before it.
        #[serde(default)]
        elsewhere: Vec<Item>,
        /// The fold "Saiu porque foi feito" of its profile, newest first; none from an argosd
        /// before it.
        #[serde(default)]
        cleared: Vec<Item>,
    },
    /// The last answers of a row, oldest first, to the client that asked (`turns`).
    Turns {
        key: String,
        answers: Vec<Answer>,
    },
    /// One old page of a row's current conversation, oldest first, to the client that asked
    /// (`pages`), and the cursor of the page before it (`None` at the file's start). A row with
    /// no conversation, off the rail or with no file yet has no entries. `before` echoes the
    /// cursor it answers (`None`, the newest page), so a late page of an earlier ask is never
    /// taken for the next one; an argosd from before the echo sends none.
    Pages {
        key: String,
        conversation: Option<String>,
        #[serde(default)]
        before: Option<u64>,
        entries: Vec<crate::pages::Entry>,
        older: Option<u64>,
    },
    /// The Volta of a profile (`argos_core::asks::volta`), to the window that asked (`asks`).
    Asks {
        profile: String,
        volta: crate::asks::Volta,
    },
    /// The block "É com você" of a profile (`argos_core::today::mine`), to the window that asked
    /// (`today`).
    Today {
        profile: String,
        mine: crate::today::Mine,
        /// His last look at it, else his last message in the profile; none before either.
        #[serde(default)]
        since: Option<i64>,
        /// What the rule took off his screen after `since`, newest first, with its proof.
        #[serde(default)]
        left: Vec<crate::today::Left>,
        /// When argosd read what this message says: the window sends it back with his look.
        #[serde(default)]
        at: i64,
        /// What happened after `since`, one line per front (`today::news`).
        #[serde(default)]
        news: Vec<crate::today::News>,
        /// The fronts moving without him, and the count of the rest (`today::fronts`).
        #[serde(default)]
        fronts: crate::today::Fronts,
    },
    /// What `raw` asked for, to the client that asked: the size the kept stretch starts at, and
    /// what came after, oldest first.
    Raw {
        key: String,
        cols: u16,
        rows: u16,
        events: Vec<RawEvent>,
    },
    /// To the session whose turn declared a front another session owns, before the reply to
    /// its `turn`: what it reads in its next turn (`argos_core::front::notice_text`).
    Front {
        notice: String,
    },
    /// The place of a ticket of the work queue, to the client that asked it (`vaga`): how many go
    /// before it in its class. Sent when it changes.
    VagaAhead {
        ticket: u64,
        ahead: usize,
    },
    /// The work queue, to the client that asked (`queue`): every class, what holds its slots and
    /// what waits.
    Queue {
        classes: Vec<crate::queue::ClassView>,
        /// The commands that ran with no argosd, since the one before this started.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bare: Option<crate::queue::Bare>,
    },
    /// The owned fronts, to the client that asked (`fronts`), oldest first.
    Fronts {
        fronts: Vec<FrontView>,
    },
    /// A profile's company map, to the client that asked (`company`): none when the profile has no
    /// company, and the last state line of each of its rows that has one, by key.
    Company {
        profile: String,
        company: Option<crate::company::CompanyView>,
        lines: std::collections::BTreeMap<String, crate::company::Line>,
        /// The sectors that are on (`company_power`), by id.
        #[serde(default)]
        on: Vec<String>,
    },
    /// A profile's board of the fronts, joined with the live rail (`board`).
    Board {
        profile: String,
        board: crate::board::BoardView,
    },
    /// A confirmation for him, to every window that listens (`confirm_listen`): the dialog's
    /// question, what the yes does and the verb of its button, the profile it acts on, the
    /// session that asked, its reason in its own words, and how many seconds he has.
    Confirm {
        ask: u64,
        profile: String,
        title: String,
        what: String,
        verb: String,
        by: String,
        reason: String,
        secs: u64,
        /// When it leaves his screen by itself (unix seconds): a window that connects in the
        /// middle, and hears the same line again, counts down from it, not from `secs`.
        #[serde(default)]
        until: i64,
        /// What is asked, `power`, `hire` or `key`: the window draws its icon by it.
        #[serde(default)]
        action: String,
        /// For a phone's key (`key`): the 6 digits he compares with the phone.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
    },
    /// The confirmation `ask` left his screen: answered, expired or withdrawn.
    ConfirmGone {
        ask: u64,
    },
    /// A challenge for the phone to register a passkey with, to the client that asked: base64url,
    /// used once, alive `argos_core::remote::CHALLENGE_SECS`; and the RP ID and `user.id`.
    RemoteChallenge {
        challenge: String,
        rp_id: String,
        user: String,
    },
    /// The phone's keys, to the client that asked: whether the phone is configured at all.
    RemoteKeys {
        configured: bool,
        keys: Vec<crate::remote::KeyView>,
    },
    /// The phone's ask is open, to the connection that asked: the challenge to sign and the
    /// dialog's words, until `until` (unix seconds).
    RemoteAsk {
        ask: u64,
        challenge: String,
        rp_id: String,
        title: String,
        what: String,
        verb: String,
        until: i64,
    },
    /// The pause, to every window after each change and after its `hello`: since when it holds
    /// (none when it does not), whether this system can pause at all, and what the window says of
    /// it now (the band while it holds, the resume's line right after it ends, else none).
    Pause {
        since: Option<i64>,
        available: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        said: Option<String>,
    },
}

/// A session as the rail shows it. `activity` is `None` for a closed session.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionView {
    pub key: String,
    pub number: u8,
    pub name: String,
    pub cwd: String,
    pub central: bool,
    pub open: bool,
    pub activity: Option<Activity>,
    pub reason: Option<String>,
    pub claude_session_id: Option<String>,
    pub closed_at: Option<i64>,
    pub reading: Reading,
    pub pid: Option<u32>,
    #[serde(default)]
    pub arriving: bool,
    /// The perfis id of its folder.
    #[serde(default)]
    pub profile: String,
    /// When it last received an `input` in this life of the background process (Unix seconds),
    /// from a window or a program; null with none. As of when the list was made: a key typed
    /// does not send the list again. Always on the wire, so its absence means an argosd that
    /// does not say.
    #[serde(default)]
    pub last_input_at: Option<i64>,
    /// The session's column terminal; absent is an argosd from before it.
    #[serde(default)]
    pub terminal: Option<TerminalView>,
    /// The folders it works in beyond `cwd`, as its record keeps them; none from an argosd of
    /// before them.
    #[serde(default)]
    pub folders: Vec<String>,
    /// Its window is attached to a conversation it sent into Claude Code's background (a fork):
    /// that conversation runs in Claude Code's daemon, and an `/exit` in the window only detaches
    /// from it. False from an argosd that does not say.
    #[serde(default)]
    pub forked: bool,
    /// How many of its requests are open (`Request::PendingList`); 0 from an argosd before them.
    #[serde(default)]
    pub pending: u32,
    /// Closed and waiting in the queue of a "Retomar todas" (`waves`): it opens when the gate
    /// lets it, or at once on a resume. False from an argosd before the waves.
    #[serde(default)]
    pub queued: bool,
    /// Closed because it slept (`sleep`): it wakes on a resume or `argos_wake`. False from an
    /// argosd before the sleep.
    #[serde(default)]
    pub asleep: bool,
    /// How many of the messages waiting for it it can get (`mail`): one left over from a
    /// background conversation it left waits for the central, and is not counted; 0 from an
    /// argosd before them.
    #[serde(default)]
    pub mail: u32,
    /// Closed, with an id no account of Claude Code wrote down: nothing to resume, and "Retomar
    /// todas" does not count it (`conversation::empty`, 69838f03); false from an argosd before it.
    #[serde(default)]
    pub empty: bool,
    /// In the pause that holds, frozen or closed by it (`pause`); none from an argosd before it.
    #[serde(default)]
    pub paused: Option<PausedAs>,
    /// The id of the group its folder is in (`groups::Groups::of`); none outside every group and
    /// from an argosd before the groups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The words the rail shows in place of its name: the title Claude Code gave the conversation
    /// of a row born with no name (`Record::title`). None for a row he named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// A session's column terminal as the rail knows it: whether its shell is alive and whether it
/// is running a command. `busy` is as of when the list was made, like `last_input_at`: a command
/// that starts or ends in the shell does not send the list again. The background process decides
/// its refusals with the live state, asked of the PTY at that instant, and a client never takes
/// `busy` for the state now.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TerminalView {
    pub open: bool,
    pub busy: bool,
}

/// A Claude Code session alive outside argos (iTerm, the Claude app), seen through its Janus file.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct OutsideView {
    pub claude_session_id: String,
    pub cwd: String,
    pub title: Option<String>,
    pub activity: Activity,
    pub reason: Option<String>,
    pub host: Host,
    pub reading: Reading,
    /// The perfis id of its folder.
    #[serde(default)]
    pub profile: String,
}

/// One line of the protocol, `\n` included.
pub fn encode<T: Serialize>(v: &T) -> String {
    let mut line = serde_json::to_string(v).expect("protocol values always serialize");
    line.push('\n');
    line
}

/// A request line from a window, with or without its `\n`.
pub fn decode_client(line: &str) -> Result<ClientLine, String> {
    serde_json::from_str(line.trim_end_matches(['\n', '\r'])).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_round_trip() {
        let key = || "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17".to_string();
        let all = vec![
            Request::Hello { version: 1 },
            Request::ProfileCreate {
                profile: "estudio".into(),
                rotulo: Some("Estúdio".into()),
                pastas: vec!["/Users/alguem/estudio".into()],
                conta: None,
                nonce: String::new(),
            },
            Request::Create {
                name: "forja-x".into(),
                cwd: "/Users/v/workspace".into(),
                resume: None,
                prompt: Some("Revise o PR.".into()),
                folders: vec![],
                nonce: String::new(),
                auto_title: false,
            },
            Request::Show { key: key() },
            Request::Attach {
                key: key(),
                cols: 120,
                rows: 40,
            },
            Request::Input {
                key: key(),
                data: "b2xhDQ==".into(),
            },
            Request::Resize {
                key: key(),
                cols: 80,
                rows: 24,
            },
            Request::Resume { key: key() },
            Request::ResumeAll { older: None },
            Request::Rename {
                key: key(),
                name: "outro".into(),
            },
            Request::End {
                key: key(),
                force: false,
            },
            Request::Dismiss {
                key: key(),
                force: false,
            },
            Request::Dismiss {
                key: key(),
                force: true,
            },
            Request::TerminalOpen {
                key: key(),
                cols: 100,
                rows: 30,
                nonce: "9c1e4a7b-0d2f-4e6a-8b3c-5d7e9f1a2b4c".into(),
            },
            Request::TerminalInput {
                key: key(),
                data: "bHMNCg==".into(),
                nonce: "9c1e4a7b-0d2f-4e6a-8b3c-5d7e9f1a2b4c".into(),
            },
            Request::TerminalResize {
                key: key(),
                cols: 90,
                rows: 20,
                nonce: String::new(),
            },
            Request::TerminalPlace {
                key: key(),
                text: "ls -la".into(),
                nonce: "9c1e4a7b-0d2f-4e6a-8b3c-5d7e9f1a2b4c".into(),
            },
            Request::OpenCentral { profile: None },
            Request::Command {
                key: key(),
                text: "/effort high".into(),
            },
            Request::PendingSeen {
                seen: Seen {
                    key: key(),
                    conversation: Some("c-inventada".into()),
                    kind: crate::pending::Kind::Decision,
                    title: "Trocar agora?".into(),
                    body: "Recomendo no fim do mês.".into(),
                    commands: vec!["make troca".into()],
                    profile: None,
                    name: None,
                },
                nonce: "9c1e4a7b-0d2f-4e6a-8b3c-5d7e9f1a2b4c".into(),
            },
            Request::PendingRemove {
                item: "0123456789abcdef".into(),
                nonce: String::new(),
            },
            Request::PendingRestore {
                item: "0123456789abcdef".into(),
                nonce: String::new(),
            },
            Request::PendingSeparate {
                item: "0123456789abcdef".into(),
                nonce: String::new(),
            },
            Request::PendingList { key: key() },
            Request::PendingCheck {
                item: "0123456789abcdef".into(),
                note: "vi o #140".into(),
                by: Some(key()),
            },
            Request::PendingProve {
                item: "0123456789abcdef".into(),
                confirmed: vec![crate::proof::Need {
                    kind: crate::proof::NeedKind::Pr,
                    reference: "12".into(),
                    repo: Some("dono-x/oficina".into()),
                }],
                contradicted: vec![],
            },
            Request::PendingClear {
                items: vec!["0123456789abcdef".into()],
                nonce: String::new(),
            },
            Request::Turn {
                key: key(),
                conversation: "c-inventada".into(),
                text: "Feito.".into(),
                elsewhere: false,
            },
            Request::Turn {
                key: key(),
                conversation: "c-inventada".into(),
                text: "Feito.".into(),
                elsewhere: true,
            },
            Request::TurnPart {
                key: key(),
                conversation: "c-inventada".into(),
                text: "Vou olhar antes.".into(),
                elsewhere: false,
            },
            Request::Ask {
                key: key(),
                conversation: "c-inventada".into(),
                text: "como está a vitrine inventada?".into(),
            },
            Request::Asks {
                profile: Some("trabalho".into()),
                nonce: "n".into(),
            },
            Request::Asks {
                profile: None,
                nonce: String::new(),
            },
            Request::Today {
                profile: Some("trabalho".into()),
                nonce: "n".into(),
            },
            Request::TodaySeen {
                profile: Some("trabalho".into()),
                nonce: "n".into(),
                at: Some(90),
            },
            Request::TodayKeep {
                item: "0123456789abcdef".into(),
                nonce: "n".into(),
            },
            Request::Pages {
                key: key(),
                before: None,
                nonce: "n".into(),
            },
            Request::Pages {
                key: key(),
                before: Some(41),
                nonce: String::new(),
            },
        ];
        // A turn of an older plugin, without the field, keeps its requests here as before; and a
        // turn kept here is the line an older background process reads.
        assert_eq!(
            decode_client(r#"{"id":7,"op":"turn","key":"k","conversation":"c","text":"t"}"#)
                .unwrap()
                .request,
            Request::Turn {
                key: "k".into(),
                conversation: "c".into(),
                text: "t".into(),
                elsewhere: false,
            }
        );
        assert!(
            !encode(&ClientLine {
                id: 8,
                request: Request::Turn {
                    key: "k".into(),
                    conversation: "c".into(),
                    text: "t".into(),
                    elsewhere: false,
                },
            })
            .contains("elsewhere")
        );
        for (id, request) in all.into_iter().enumerate() {
            let line = ClientLine {
                id: id as u64,
                request,
            };
            let text = encode(&line);
            assert!(text.ends_with('\n'), "{text}");
            assert_eq!(decode_client(&text).unwrap(), line, "{text}");
        }
        assert_eq!(
            decode_client(r#"{"id":3,"op":"resume_all"}"#).unwrap(),
            ClientLine {
                id: 3,
                request: Request::ResumeAll { older: None }
            }
        );
        assert!(decode_client(r#"{"id":4,"op":"format_disk"}"#).is_err());
        // What the quota governor sends (infra/perfis, `governador.py`).
        assert_eq!(
            decode_client(r#"{"id":6,"op":"command","key":"k","text":"/effort high"}"#)
                .unwrap()
                .request,
            Request::Command {
                key: "k".into(),
                text: "/effort high".into()
            }
        );
        let to_the_end = decode_client(r#"{"id":5,"op":"reorder","key":"k"}"#).unwrap();
        assert_eq!(
            to_the_end.request,
            Request::Reorder {
                key: "k".into(),
                before: None
            }
        );
    }

    #[test]
    fn open_central_reads_with_or_without_a_profile() {
        // A window from before the profiles asks with no profile: the default's central.
        let old = decode_client(r#"{"id":1,"op":"open_central"}"#).unwrap();
        assert_eq!(old.request, Request::OpenCentral { profile: None });
        let new = decode_client(r#"{"id":2,"op":"open_central","profile":"oficina"}"#).unwrap();
        assert_eq!(
            new.request,
            Request::OpenCentral {
                profile: Some("oficina".into())
            }
        );
    }

    #[test]
    fn session_view_wire_names() {
        let view = SessionView {
            key: "k".into(),
            number: 2,
            name: "forja-x".into(),
            cwd: "/Users/v/estudio/app".into(),
            central: false,
            open: true,
            activity: Some(Activity::Waiting),
            reason: Some("question".into()),
            claude_session_id: None,
            closed_at: None,
            reading: Reading::Duckos,
            pid: Some(4242),
            arriving: false,
            profile: "estudio".into(),
            last_input_at: None,
            terminal: None,
            folders: Vec::new(),
            forked: false,
            pending: 0,
            queued: false,
            asleep: false,
            mail: 0,
            empty: false,
            paused: None,
            group: None,
            title: None,
        };
        // With no input the field is there, null: a session without it is one from an argosd that
        // does not say, which nothing may type into.
        let quiet = encode(&view);
        assert!(quiet.contains(r#""last_input_at":null"#), "{quiet}");
        let typed = encode(&SessionView {
            last_input_at: Some(1_793_000_000),
            ..view.clone()
        });
        assert!(typed.contains(r#""last_input_at":1793000000"#), "{typed}");
        // A list from an argosd of before reads, with no time.
        let old = r#"{"key":"k","number":2,"name":"a","cwd":"/x","central":false,"open":true,"activity":"idle","reason":null,"claude_session_id":null,"closed_at":null,"reading":"duckos","pid":7}"#;
        assert_eq!(
            serde_json::from_str::<SessionView>(old)
                .unwrap()
                .last_input_at,
            None
        );
        // Nor does it say the line is on a conversation in Claude Code's background.
        assert!(!serde_json::from_str::<SessionView>(old).unwrap().forked);
        assert!(quiet.contains(r#""forked":false"#), "{quiet}");
        let json = encode(&Message::Sessions {
            sessions: vec![view],
            outside: vec![],
            profiles: vec![ProfileView {
                id: "estudio".into(),
                root: Some("/Users/v/estudio".into()),
                label: Some("Estudio".into()),
                prepared: false,
                account: None,
                pending: None,
            }],
            groups: vec![],
        });
        assert!(json.contains(r#""profile":"estudio""#), "{json}");
        assert!(
            json.contains(
                r#""profiles":[{"id":"estudio","root":"/Users/v/estudio","label":"Estudio"}]"#
            ),
            "{json}"
        );
        assert!(json.starts_with(r#"{"kind":"sessions","#), "{json}");
        assert!(json.contains(r#""activity":"waiting""#), "{json}");
        assert!(json.contains(r#""reading":"duckos""#), "{json}");
        let reply = encode(&Message::Reply {
            id: 7,
            error: None,
            key: Some("k".into()),
            mail_left: None,
            mail_lost: None,
            older_left: None,
            older_offer: None,
            nonce: None,
        });
        assert_eq!(
            reply,
            "{\"kind\":\"reply\",\"id\":7,\"error\":null,\"key\":\"k\"}\n"
        );
    }

    #[test]
    fn the_groups_travel_only_when_there_are_some() {
        let line = decode_client(
            r#"{"id":3,"op":"group_create","profile":"obra","label":"Vitrine","folder":"/w/g","nonce":"n"}"#,
        )
        .unwrap();
        assert_eq!(
            line.request,
            Request::GroupCreate {
                profile: "obra".into(),
                label: "Vitrine".into(),
                folder: "/w/g".into(),
                folders: vec![],
                nonce: "n".into(),
            }
        );
        let none = encode(&Message::Sessions {
            sessions: vec![],
            outside: vec![],
            profiles: vec![],
            groups: vec![],
        });
        assert!(!none.contains("groups"), "{none}");
        let some = encode(&Message::Sessions {
            sessions: vec![],
            outside: vec![],
            profiles: vec![],
            groups: vec![Group {
                id: "g1".into(),
                profile: "obra".into(),
                label: "Vitrine".into(),
                folder: "/w/g".into(),
                folders: vec![],
            }],
        });
        assert!(
            some.contains(
                r#""groups":[{"id":"g1","profile":"obra","label":"Vitrine","folder":"/w/g"}]"#
            ),
            "{some}"
        );
        // A line from before the groups reads with none.
        let old: Message =
            serde_json::from_str(r#"{"kind":"sessions","sessions":[],"outside":[]}"#).unwrap();
        assert!(matches!(old, Message::Sessions { groups, .. } if groups.is_empty()));
    }

    #[test]
    fn create_reads_with_or_without_the_new_fields() {
        let line = decode_client(r#"{"id":1,"op":"create","name":"a","cwd":"/x"}"#).unwrap();
        assert_eq!(
            line.request,
            Request::Create {
                name: "a".into(),
                cwd: "/x".into(),
                resume: None,
                prompt: None,
                folders: vec![],
                nonce: String::new(),
                auto_title: false,
            }
        );
        let id = "f2a9c4e7-1b3d-4f6e-9a8c-2d4b6f8e0a17";
        let line = decode_client(&format!(
            r#"{{"id":2,"op":"create","name":"a","cwd":"/x","resume":"{id}"}}"#
        ))
        .unwrap();
        assert!(
            matches!(line.request, Request::Create { resume: Some(r), prompt: None, .. } if r == id)
        );
    }

    #[test]
    fn terminal_wire_names() {
        let tag = |r: Request| {
            let text = encode(&ClientLine { id: 1, request: r });
            serde_json::from_str::<serde_json::Value>(&text).unwrap()["op"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let k = || "k".to_string();
        assert_eq!(
            tag(Request::TerminalOpen {
                key: k(),
                cols: 80,
                rows: 24,
                nonce: String::new(),
            }),
            "terminal_open"
        );
        assert_eq!(
            tag(Request::TerminalInput {
                key: k(),
                data: "eA==".into(),
                nonce: String::new(),
            }),
            "terminal_input"
        );
        assert_eq!(
            tag(Request::TerminalResize {
                key: k(),
                cols: 80,
                rows: 24,
                nonce: String::new(),
            }),
            "terminal_resize"
        );
        assert_eq!(
            tag(Request::TerminalPlace {
                key: k(),
                text: "ls".into(),
                nonce: String::new(),
            }),
            "terminal_place"
        );
        // The nonce goes by that name, and a request without it reads with none.
        let placed = encode(&ClientLine {
            id: 2,
            request: Request::TerminalPlace {
                key: k(),
                text: "ls".into(),
                nonce: "n-1".into(),
            },
        });
        assert!(placed.contains(r#""nonce":"n-1""#), "{placed}");
        assert_eq!(
            decode_client(r#"{"id":3,"op":"terminal_open","key":"k","cols":80,"rows":24}"#)
                .unwrap()
                .request,
            Request::TerminalOpen {
                key: k(),
                cols: 80,
                rows: 24,
                nonce: String::new(),
            }
        );
        let screen = encode(&Message::TerminalScreen {
            key: k(),
            data: "eA==".into(),
        });
        assert_eq!(
            screen,
            "{\"kind\":\"terminal_screen\",\"key\":\"k\",\"data\":\"eA==\"}\n"
        );
        let output = encode(&Message::TerminalOutput {
            key: k(),
            data: "eA==".into(),
        });
        assert_eq!(
            output,
            "{\"kind\":\"terminal_output\",\"key\":\"k\",\"data\":\"eA==\"}\n"
        );
        assert_eq!(serde_json::from_str::<Message>(&output).unwrap(), {
            Message::TerminalOutput {
                key: k(),
                data: "eA==".into(),
            }
        });
    }

    #[test]
    fn dismiss_reply_preserves_the_removed_mail_count() {
        for n in [0, 2] {
            let line = serde_json::json!({"kind":"reply", "id":3, "error":null, "key":"row", "mail_left":n});
            let reply: Message = serde_json::from_value(line.clone()).unwrap();
            assert_eq!(serde_json::to_value(reply).unwrap(), line);
        }
    }

    #[test]
    fn resume_all_asks_for_the_older_rows_only_by_saying_so() {
        // A window or client of before sends no `older`, and gets the rows of the last restart.
        let plain = decode_client(r#"{"id":1,"op":"resume_all"}"#).unwrap();
        assert_eq!(plain.request, Request::ResumeAll { older: None });
        let line = serde_json::to_value(&plain).unwrap();
        assert_eq!(line, serde_json::json!({"id":1,"op":"resume_all"}));
        let asked = decode_client(
            r#"{"id":2,"op":"resume_profile","profile":"p","older":"1700000000000-3"}"#,
        )
        .unwrap();
        assert_eq!(
            asked.request,
            Request::ResumeProfile {
                profile: "p".into(),
                older: Some("1700000000000-3".into())
            }
        );
        // The reply says how many older rows stayed and the offer that brings them, and is the
        // line it always was with none.
        let line = serde_json::json!({"kind":"reply", "id":3, "error":null, "key":null, "older_left":31, "older_offer":"1700000000000-3"});
        let reply: Message = serde_json::from_value(line.clone()).unwrap();
        assert_eq!(serde_json::to_value(reply).unwrap(), line);
    }

    #[test]
    fn the_build_is_a_message_of_its_own() {
        // Sent to the window after the hello reply: a window from before skips a kind it does not
        // know, and the reply stays the line it always was.
        let line = encode(&Message::Build {
            build: "0.1.0+1e9a2e8d30dd".into(),
        });
        assert_eq!(
            line,
            "{\"kind\":\"build\",\"build\":\"0.1.0+1e9a2e8d30dd\"}\n"
        );
        let back: Message = serde_json::from_str(&line).unwrap();
        assert_eq!(
            back,
            Message::Build {
                build: "0.1.0+1e9a2e8d30dd".into()
            }
        );
    }

    #[test]
    fn a_reply_without_a_nonce_is_the_line_it_always_was() {
        let plain = Message::Reply {
            id: 7,
            error: None,
            key: Some("k".into()),
            mail_left: None,
            mail_lost: None,
            older_left: None,
            older_offer: None,
            nonce: None,
        };
        assert_eq!(
            encode(&plain),
            "{\"kind\":\"reply\",\"id\":7,\"error\":null,\"key\":\"k\"}\n"
        );
        let refused = Message::Reply {
            id: 8,
            error: Some("Não deu.".into()),
            key: None,
            mail_left: None,
            mail_lost: None,
            older_left: None,
            older_offer: None,
            nonce: None,
        };
        assert_eq!(
            encode(&refused),
            "{\"kind\":\"reply\",\"id\":8,\"error\":\"Não deu.\",\"key\":null}\n"
        );
        // A reply of before reads, with none.
        assert_eq!(
            serde_json::from_str::<Message>(r#"{"kind":"reply","id":7,"error":null,"key":"k"}"#)
                .unwrap(),
            plain
        );
        // The window's hello reply carries it, last.
        let hello = Message::Reply {
            id: 1,
            error: None,
            key: None,
            mail_left: None,
            mail_lost: None,
            older_left: None,
            older_offer: None,
            nonce: Some("9c1e4a7b-0d2f-4e6a-8b3c-5d7e9f1a2b4c".into()),
        };
        let line = encode(&hello);
        assert_eq!(
            line,
            "{\"kind\":\"reply\",\"id\":1,\"error\":null,\"key\":null,\"nonce\":\"9c1e4a7b-0d2f-4e6a-8b3c-5d7e9f1a2b4c\"}\n"
        );
        assert_eq!(serde_json::from_str::<Message>(&line).unwrap(), hello);
    }

    #[test]
    fn terminal_view_and_dismiss_defaults() {
        // A list from an argosd of before the column terminal reads, with no terminal.
        let old = r#"{"key":"k","number":2,"name":"a","cwd":"/x","central":false,"open":true,"activity":"idle","reason":null,"claude_session_id":null,"closed_at":null,"reading":"duckos","pid":7}"#;
        assert_eq!(
            serde_json::from_str::<SessionView>(old).unwrap().terminal,
            None
        );
        let new = old.replace(
            r#""pid":7"#,
            r#""pid":7,"terminal":{"open":true,"busy":false}"#,
        );
        assert_eq!(
            serde_json::from_str::<SessionView>(&new).unwrap().terminal,
            Some(TerminalView {
                open: true,
                busy: false
            })
        );
        // A dismiss from before `force` is a plain one.
        assert_eq!(
            decode_client(r#"{"id":1,"op":"dismiss","key":"k"}"#)
                .unwrap()
                .request,
            Request::Dismiss {
                key: "k".into(),
                force: false
            }
        );
    }

    #[test]
    fn an_ask_is_op_ask_on_the_wire() {
        let line = r#"{"id":9,"op":"ask","key":"k","conversation":"c","text":"oi"}"#;
        let decoded = decode_client(line).unwrap();
        assert_eq!(
            decoded.request,
            Request::Ask {
                key: "k".into(),
                conversation: "c".into(),
                text: "oi".into(),
            }
        );
        assert_eq!(encode(&decoded).trim_end(), line);
    }

    #[test]
    fn show_round_trips() {
        let line = encode(&ClientLine {
            id: 3,
            request: Request::Show { key: "k".into() },
        });
        assert_eq!(
            decode_client(&line).unwrap().request,
            Request::Show { key: "k".into() }
        );
        let m = encode(&Message::Show { key: "k".into() });
        assert_eq!(m, "{\"kind\":\"show\",\"key\":\"k\"}\n");
        assert_eq!(
            serde_json::from_str::<Message>(&m).unwrap(),
            Message::Show { key: "k".into() }
        );
    }

    #[test]
    fn pages_asks_for_the_newest_page_without_a_cursor() {
        // The first page asks with no `before`, and a page asked with none is the line it reads.
        assert_eq!(
            decode_client(r#"{"id":9,"op":"pages","key":"k","nonce":"n"}"#)
                .unwrap()
                .request,
            Request::Pages {
                key: "k".into(),
                before: None,
                nonce: "n".into(),
            }
        );
        let line = encode(&ClientLine {
            id: 9,
            request: Request::Pages {
                key: "k".into(),
                before: None,
                nonce: "n".into(),
            },
        });
        assert_eq!(
            line,
            "{\"id\":9,\"op\":\"pages\",\"key\":\"k\",\"nonce\":\"n\"}\n"
        );
        assert_eq!(
            decode_client(r#"{"id":9,"op":"pages","key":"k","before":12,"nonce":"n"}"#)
                .unwrap()
                .request,
            Request::Pages {
                key: "k".into(),
                before: Some(12),
                nonce: "n".into(),
            }
        );
        // Without a nonce it still reads, and argosd refuses it as not the window: a page holds
        // his own words, which leave argosd only to the window.
        assert_eq!(
            decode_client(r#"{"id":9,"op":"pages","key":"k"}"#)
                .unwrap()
                .request,
            Request::Pages {
                key: "k".into(),
                before: None,
                nonce: String::new(),
            }
        );
    }

    #[test]
    fn the_pages_message_names_its_kind_and_reads_back() {
        let message = Message::Pages {
            key: "k".into(),
            conversation: Some("0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d".into()),
            before: Some(13),
            entries: vec![
                crate::pages::Entry {
                    n: 11,
                    at: 1_795_000_011,
                    who: crate::pages::Who::Him,
                    text: "Uma pergunta inventada.".into(),
                    cut: true,
                },
                crate::pages::Entry {
                    n: 12,
                    at: 1_795_000_012,
                    who: crate::pages::Who::Answer,
                    text: "Uma resposta inventada.".into(),
                    cut: false,
                },
            ],
            older: Some(11),
        };
        let line = encode(&message);
        assert!(
            line.starts_with(r#"{"kind":"pages","key":"k","conversation":"0a1b2c3d-"#),
            "{line}"
        );
        assert!(
            line.contains(
                r#"{"n":12,"at":1795000012,"who":"answer","text":"Uma resposta inventada."}"#
            ),
            "{line}"
        );
        assert!(line.ends_with("\"older\":11}\n"), "{line}");
        assert!(line.contains(r#""before":13,"entries":["#), "{line}");
        // An entry marked cut carries the mark; one that is whole, none.
        assert!(
            line.contains(r#""text":"Uma pergunta inventada.","cut":true}"#),
            "{line}"
        );
        assert_eq!(serde_json::from_str::<Message>(&line).unwrap(), message);
        // A page from an argosd before the echo reads as the newest's.
        let old = r#"{"kind":"pages","key":"k","conversation":null,"entries":[],"older":null}"#;
        assert!(matches!(
            serde_json::from_str::<Message>(old).unwrap(),
            Message::Pages { before: None, .. }
        ));
        // A row with no conversation, or none written yet: nothing, and no page before it.
        let none = encode(&Message::Pages {
            key: "k".into(),
            conversation: None,
            before: None,
            entries: vec![],
            older: None,
        });
        assert_eq!(
            none,
            "{\"kind\":\"pages\",\"key\":\"k\",\"conversation\":null,\"before\":null,\"entries\":[],\"older\":null}\n"
        );
    }

    #[test]
    fn the_pending_message_names_its_kind_and_reads_back() {
        let message = Message::Pending {
            key: "k".into(),
            items: vec![crate::pending::Item {
                id: "0123456789abcdef".into(),
                key: "k".into(),
                conversation: None,
                kind: crate::pending::Kind::Task,
                title: "Rodar o roteiro.".into(),
                body: String::new(),
                commands: vec![],
                state: crate::pending::State::Open,
                seen_at: 100,
                removed_at: None,
                note: None,
                checked_at: None,
                checked_by: None,
                cleared_at: None,
                left_from: None,
                arrivals: Vec::new(),
                recommendation: None,
                answer: None,
                repeats: Vec::new(),
                order: 0,
                profile: None,
                session_name: None,
                kept_at: None,
                due: None,
            }],
            elsewhere: vec![],
            cleared: vec![],
        };
        let line = encode(&message);
        assert!(line.starts_with(r#"{"kind":"pending","key":"k""#), "{line}");
        assert!(line.contains(r#""kind":"task""#), "{line}");
        assert_eq!(serde_json::from_str::<Message>(&line).unwrap(), message);
        // A list from an argosd before the other rows reads with none elsewhere.
        let before = r#"{"kind":"pending","key":"k","items":[]}"#;
        assert!(matches!(
            serde_json::from_str::<Message>(before).unwrap(),
            Message::Pending { elsewhere, .. } if elsewhere.is_empty()
        ));
        // A row from an argosd before the requests reads with none open.
        let old = r#"{"key":"k","number":2,"name":"forja-x","cwd":"/tmp","central":false,"open":false,"activity":null,"reason":null,"claude_session_id":null,"closed_at":null,"reading":"duckos","pid":null}"#;
        let read: SessionView = serde_json::from_str(old).unwrap();
        assert_eq!(read.pending, 0);
    }

    #[test]
    fn asks_is_op_asks_and_its_message_reads_back() {
        let line = r#"{"id":4,"op":"asks","profile":"trabalho","nonce":"n"}"#;
        let decoded = decode_client(line).unwrap();
        assert_eq!(
            decoded.request,
            Request::Asks {
                profile: Some("trabalho".into()),
                nonce: "n".into(),
            }
        );
        assert_eq!(encode(&decoded).trim_end(), line);
        // Without a nonce it still reads, and argosd refuses it as not the window.
        assert_eq!(
            decode_client(r#"{"id":4,"op":"asks"}"#).unwrap().request,
            Request::Asks {
                profile: None,
                nonce: String::new(),
            }
        );
        let message = Message::Asks {
            profile: "trabalho".into(),
            volta: crate::asks::Volta {
                title_count: 1,
                items: vec![crate::asks::VoltaItem {
                    id: "0123456789abcdef".into(),
                    key: "k".into(),
                    hour: "09:10".into(),
                    question: "pergunta inventada".into(),
                    label: Some("Para você".into()),
                    lead: Some("Rode o roteiro inventado.".into()),
                    waiting: None,
                }],
                seen: Vec::new(),
            },
        };
        let line = encode(&message);
        assert!(
            line.starts_with(r#"{"kind":"asks","profile":"trabalho""#),
            "{line}"
        );
        assert_eq!(serde_json::from_str::<Message>(&line).unwrap(), message);
    }

    #[test]
    fn today_is_op_today_and_its_message_reads_back() {
        let line = r#"{"id":5,"op":"today","profile":"trabalho","nonce":"n"}"#;
        assert_eq!(
            decode_client(line).unwrap().request,
            Request::Today {
                profile: Some("trabalho".into()),
                nonce: "n".into(),
            }
        );
        assert_eq!(
            decode_client(r#"{"id":5,"op":"today"}"#).unwrap().request,
            Request::Today {
                profile: None,
                nonce: String::new(),
            }
        );
        let message = Message::Today {
            profile: "trabalho".into(),
            mine: crate::today::Mine {
                untimed: vec![crate::today::Group {
                    front: "a vitrine".into(),
                    who: crate::today::Who::Central {
                        name: "vitrine".into(),
                    },
                    hour: None,
                    since: 100,
                    entries: Vec::new(),
                    expired: None,
                }],
                ..Default::default()
            },
            since: Some(90),
            left: Vec::new(),
            at: 95,
            news: vec![crate::today::News {
                front: "a vitrine".into(),
                text: "Subiu a vitrine.".into(),
                at: 95,
                by: crate::today::NewsBy::Board {
                    sector: "loja".into(),
                },
            }],
            fronts: crate::today::Fronts {
                moving: vec![crate::today::FrontLine {
                    sector_id: "loja".into(),
                    id: "vitrine".into(),
                    sector: "A loja".into(),
                    front: "A vitrine".into(),
                    short: "fotos no ar → o ok dele".into(),
                    key: None,
                }],
                stopped: 2,
                closed: 1,
            },
        };
        let line = encode(&message);
        assert!(
            line.starts_with(r#"{"kind":"today","profile":"trabalho""#),
            "{line}"
        );
        assert!(
            line.contains(r#""who":{"kind":"central","name":"vitrine"}"#),
            "{line}"
        );
        assert_eq!(serde_json::from_str::<Message>(&line).unwrap(), message);
    }

    #[test]
    fn his_look_and_his_keep_are_ops_of_the_hoje() {
        assert_eq!(
            decode_client(r#"{"id":6,"op":"today_seen","profile":"trabalho","nonce":"n"}"#)
                .unwrap()
                .request,
            Request::TodaySeen {
                profile: Some("trabalho".into()),
                nonce: "n".into(),
                at: None,
            }
        );
        assert_eq!(
            decode_client(r#"{"id":7,"op":"today_keep","item":"0123456789abcdef","nonce":"n"}"#)
                .unwrap()
                .request,
            Request::TodayKeep {
                item: "0123456789abcdef".into(),
                nonce: "n".into(),
            }
        );
        // A window of before the look reads a message without it.
        let old = r#"{"kind":"today","profile":"p","mine":{"timed":[],"untimed":[],"tally":{"open":0,"waiting":0,"answered":0,"replaced":0,"repeated":0,"nobody":0}}}"#;
        match serde_json::from_str::<Message>(old).unwrap() {
            Message::Today {
                since,
                left,
                news,
                fronts,
                ..
            } => assert!(
                since.is_none()
                    && left.is_empty()
                    && news.is_empty()
                    && fronts == crate::today::Fronts::default()
            ),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_drain_is_a_bare_op() {
        assert_eq!(
            decode_client(r#"{"id":3,"op":"drain"}"#).unwrap().request,
            Request::Drain {}
        );
        let line = encode(&ClientLine {
            id: 3,
            request: Request::Drain {},
        });
        assert_eq!(line, "{\"id\":3,\"op\":\"drain\"}\n");
    }
}
