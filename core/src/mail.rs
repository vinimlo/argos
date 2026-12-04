//! The messages for a sleeping session (his "sim, monta uma fila", 25/11 ~16:30). A sleeping
//! row's Claude Code is not running, so a SendMessage cannot reach it: `argos_send`, and the
//! plugin's hook on a SendMessage to it, hand the text to argosd, which keeps it here and types it
//! when the row is awake and at rest. They wait in the order they came, from any sender; each is
//! typed once and leaves only once typed. The rule lives here, with no IO.

use serde::{Deserialize, Serialize};

/// The longest message kept, in bytes.
pub const MAIL_MAX: usize = 64 * 1024;
/// A row that got a message and shows no new state this long (seconds) gets the next anyway.
pub const RESEND_AFTER: i64 = 30;

/// `argos_send` to a row that is awake: SendMessage reaches it, and two paths would deliver twice.
pub const AWAKE: &str = "Ela está acordada: use SendMessage.";
/// `argos_send` to a row that is closed and not asleep.
pub const CLOSED: &str = "Ela está fechada, não dormindo: retome-a antes, ou use argos_open.";
pub const EMPTY: &str = "O recado está vazio.";
pub const TOO_LONG: &str = "O recado passa de 64 KiB.";
/// A message or a wake from anything but a session of Argos speaking from inside itself: the
/// sender is read from the rail, never from the request (review of #145).
pub const NOT_INSIDE: &str =
    "Só uma sessão do Argos manda recado ou acorda outra, e de dentro dela.";

/// Whether a session of `by_profile` reaches a row of `to_profile`: only of its own profile; any
/// other profile's row is, from here, one that is not on the rail.
pub fn may_reach(by_profile: &str, to_profile: &str) -> Result<(), &'static str> {
    if by_profile == to_profile {
        Ok(())
    } else {
        Err(crate::registry::RegistryError::Unknown.message())
    }
}

/// What waits for a row (`Mailbox::row_mail`): its messages, which wait for its return; its
/// reminders already due; and the ones due later.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RowMail {
    pub messages: u32,
    pub due: u32,
    pub later: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Letter {
    pub id: u64,
    /// The row's key.
    pub to: String,
    /// The name of the session that sent it.
    pub from: String,
    pub text: String,
    /// When it came (Unix seconds).
    pub at: i64,
    /// A reminder's time (Unix seconds): it counts only from then. None, a message due at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<i64>,
    /// A reminder's folder: where a new session opens when its row is closed or gone by then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// The conversation in Claude Code's background the row's window was attached to when the
    /// letter was kept for it (`accepts` with `forked`): it is typed only while the window is
    /// still on that conversation, and held otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork: Option<String>,
    /// The key of the row that sent it, read from the rail when it was kept: a letter that goes
    /// back reaches that row, never one that took the same name since. None for a letter from
    /// argos itself, or from before the key was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_key: Option<String>,
}

impl Letter {
    /// Whether it counts at `now`: a message at once, a reminder from its time.
    pub fn is_due(&self, now: i64) -> bool {
        self.due.is_none_or(|d| d <= now)
    }

    /// Whether it may be typed into a row that runs the conversation `current` now (None: not
    /// known yet): a letter kept for a conversation in the background goes to that one only,
    /// whether the row's window is attached to it or the row resumed it in its own window.
    pub fn ready_for(&self, current: Option<&str>) -> bool {
        self.fork.is_none() || self.fork.as_deref() == current
    }
}

/// Every message waiting, oldest first, as `~/.argos/mail.json` keeps them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mailbox {
    /// The next id: never reused, so a message delivered never comes back as another.
    #[serde(default)]
    next: u64,
    #[serde(default)]
    letters: Vec<Letter>,
}

impl Mailbox {
    /// Keeps a message for `to`, after every one already waiting; its id.
    pub fn push(&mut self, to: &str, from: &str, text: &str, at: i64) -> Result<u64, &'static str> {
        self.keep(to, from, text, at, None, None)
    }

    /// Keeps a message for `to`, whose window is attached to the conversation `fork` in Claude
    /// Code's background: typed only while it still is (`Letter::ready_for`); its id.
    pub fn push_for_fork(
        &mut self,
        to: &str,
        from: &str,
        text: &str,
        at: i64,
        fork: &str,
    ) -> Result<u64, &'static str> {
        let id = self.keep(to, from, text, at, None, None)?;
        if let Some(l) = self.letters.iter_mut().find(|l| l.id == id) {
            l.fork = Some(fork.to_string());
        }
        Ok(id)
    }

    /// Keeps a reminder for `to`, due at `due`, with the folder a new session opens in when the
    /// row is closed or gone by then; its id. The time and the folder are checked by the caller
    /// (`due_ok`, `remind_pair`).
    pub fn remind(
        &mut self,
        to: &str,
        from: &str,
        text: &str,
        at: i64,
        due: i64,
        folder: &str,
    ) -> Result<u64, &'static str> {
        self.keep(to, from, text, at, Some(due), Some(folder.to_string()))
    }

    fn keep(
        &mut self,
        to: &str,
        from: &str,
        text: &str,
        at: i64,
        due: Option<i64>,
        folder: Option<String>,
    ) -> Result<u64, &'static str> {
        if text.trim().is_empty() {
            return Err(EMPTY);
        }
        if text.len() > MAIL_MAX {
            return Err(TOO_LONG);
        }
        self.next += 1;
        self.letters.push(Letter {
            id: self.next,
            to: to.to_string(),
            from: from.to_string(),
            text: text.to_string(),
            at,
            due,
            folder,
            fork: None,
            from_key: None,
        });
        Ok(self.next)
    }

    /// When the oldest message from `from` that still waits for `to` came, or None.
    pub fn waiting_since(&self, to: &str, from: &str) -> Option<i64> {
        self.letters
            .iter()
            .filter(|l| l.to == to && l.from == from)
            .map(|l| l.at)
            .min()
    }

    /// The oldest message for `to` that counts at `now`: a reminder before its time waits, and
    /// the ones due go in the order they came.
    pub fn first_for(&self, to: &str, now: i64) -> Option<&Letter> {
        self.letters.iter().find(|l| l.to == to && l.is_due(now))
    }

    /// The oldest message for `to` that counts at `now` and may be typed into its window, which
    /// is on the background conversation `fork` (None: on none): one held for a conversation the
    /// window left does not hold the ones after it.
    pub fn next_for(&self, to: &str, now: i64, fork: Option<&str>) -> Option<&Letter> {
        self.letters
            .iter()
            .find(|l| l.to == to && l.is_due(now) && l.ready_for(fork))
    }

    /// Keeps the key of the row that sent the letter `id`. False when it is not waiting.
    pub fn sign(&mut self, id: u64, key: &str) -> bool {
        self.letters
            .iter_mut()
            .find(|l| l.id == id)
            .map(|l| l.from_key = Some(key.to_string()))
            .is_some()
    }

    /// The letters for `to` kept for a conversation the row no longer runs: it runs `current`
    /// now. They can never reach their conversation, and leave the queue (`returned`). A row
    /// whose conversation is not known yet strands none.
    pub fn stranded(&self, to: &str, current: Option<&str>) -> Vec<&Letter> {
        let Some(current) = current else {
            return Vec::new();
        };
        self.letters
            .iter()
            .filter(|l| l.to == to && l.fork.as_deref().is_some_and(|f| f != current))
            .collect()
    }

    /// How many messages for `to` count at `now` and may be typed with its window on `fork`.
    pub fn count_ready(&self, to: &str, now: i64, fork: Option<&str>) -> usize {
        self.letters
            .iter()
            .filter(|l| l.to == to && l.is_due(now) && l.ready_for(fork))
            .count()
    }

    /// What waits for the row `to` at `now`, as taking it out of the queue of the waves says it.
    pub fn row_mail(&self, to: &str, now: i64) -> RowMail {
        let mut kept = RowMail::default();
        for l in self.letters.iter().filter(|l| l.to == to) {
            match l.due {
                None => kept.messages += 1,
                Some(due) if due <= now => kept.due += 1,
                Some(_) => kept.later += 1,
            }
        }
        kept
    }

    /// How many messages for `to` count at `now`: a reminder before its time is not one waiting.
    pub fn count_for(&self, to: &str, now: i64) -> usize {
        self.letters
            .iter()
            .filter(|l| l.to == to && l.is_due(now))
            .count()
    }

    /// Whether any row has a message waiting.
    pub fn is_empty(&self) -> bool {
        self.letters.is_empty()
    }

    /// The reminders whose time came by `now`, in the order they came: the ones whose row is
    /// closed or gone open a new session (`way`).
    pub fn reminders_due(&self, now: i64) -> Vec<&Letter> {
        self.letters
            .iter()
            .filter(|l| l.due.is_some() && l.is_due(now))
            .collect()
    }

    /// The rows with a message that counts at `now`.
    pub fn rows(&self, now: i64) -> Vec<String> {
        let mut rows: Vec<String> = Vec::new();
        for l in self.letters.iter().filter(|l| l.is_due(now)) {
            if !rows.contains(&l.to) {
                rows.push(l.to.clone());
            }
        }
        rows
    }

    /// The message was typed: it leaves. False when it was not waiting.
    pub fn delivered(&mut self, id: u64) -> bool {
        let before = self.letters.len();
        self.letters.retain(|l| l.id != id);
        self.letters.len() != before
    }

    /// The messages kept for `to`, in their order; never a reminder.
    pub fn messages_for(&self, to: &str) -> Vec<Letter> {
        self.letters
            .iter()
            .filter(|l| l.to == to && l.due.is_none())
            .cloned()
            .collect()
    }

    /// The row left the rail: its messages go with it; how many. A reminder stays: at its time it
    /// opens a new session in its folder.
    pub fn forget(&mut self, to: &str) -> usize {
        let before = self.letters.len();
        self.letters.retain(|l| l.to != to || l.due.is_some());
        before - self.letters.len()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a mailbox always serializes")
    }

    pub fn from_json(text: &str) -> Result<Mailbox, String> {
        serde_json::from_str(text).map_err(|e| e.to_string())
    }
}

/// What a SendMessage the plugin stopped answers the model: the message is kept, not lost.
pub fn kept(name: &str) -> String {
    format!(
        "A sessão {name} estava dormindo no Argos. O Argos guardou o recado e o entrega quando ela \
         acordar (na fila agora). Não mande de novo."
    )
}

/// What a SendMessage the plugin stopped answers the model when the row's conversation runs in
/// Claude Code's background: kept, and typed into the row's window once it rests.
pub fn kept_forked(name: &str) -> String {
    format!(
        "A conversa da sessão {name} está no fundo do Claude Code, e um SendMessage a ela fica \
         retido. O Argos guardou o recado e o digita na janela dela quando ela estiver parada. Não \
         mande de novo."
    )
}

/// The row that sent a stranded letter, found by its key on the rail, in the profile of the row
/// it was for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sender {
    pub open: bool,
    pub asleep: bool,
}

/// Where a stranded letter goes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Back {
    /// To the row that sent it: open, or asleep, which the letter wakes.
    Sender,
    /// To the profile's central, open.
    Central,
    /// Not yet: the profile's central is closed for now, so the letter stays in the queue and is
    /// looked at again at the next Janus tick.
    Later,
    /// Nobody takes it: the log says so.
    Nowhere,
}

/// The profile's central, as a stranded letter finds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Central {
    Open,
    /// On the rail and closed: its morning renewal, a wait for the hub after a restart. It comes
    /// back on its own.
    Closed,
    /// The profile has no central.
    Absent,
}

/// Where a stranded letter goes back: to its sender's own row (`sender`, by its key) when it is
/// open or asleep; else to the profile's central when it is open, and later when it is only
/// closed for now. A sender closed by him and not asleep has nothing to wake it, and a sender gone
/// from the rail, or a letter with no key, never goes to a row that took the same name since.
pub fn way_back(sender: Option<Sender>, central: Central) -> Back {
    match sender {
        Some(s) if s.open || s.asleep => Back::Sender,
        _ => match central {
            Central::Open => Back::Central,
            Central::Closed => Back::Later,
            Central::Absent => Back::Nowhere,
        },
    }
}

/// What ends a returned text cut to fit in a letter (`returned`, `returned_off_rail`).
pub const RETURNED_CUT: &str = " […] (o texto passava do tamanho de um recado e foi cortado aqui)";

/// `head` with `text` after it, as a letter that fits (`MAIL_MAX`): a text the head would push
/// over is cut on a character boundary, and ends with `RETURNED_CUT`. Every way a letter goes
/// back quotes its whole text inside a frame, and a letter the queue refuses reaches no one.
fn quoted_to_fit(head: String, text: &str) -> String {
    if head.len() + text.len() <= MAIL_MAX {
        return head + text;
    }
    let mut end = MAIL_MAX
        .saturating_sub(head.len() + RETURNED_CUT.len())
        .min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{head}{}{RETURNED_CUT}", &text[..end])
}

/// What goes back, as a message from Argos, to the sender of a letter stranded for `to` (or to
/// the central when the sender left the rail): it never reached the conversation it was kept for,
/// and the sender was told not to send it again. It fits in a letter (`quoted_to_fit`).
pub fn returned(from: &str, to: &str, text: &str) -> String {
    quoted_to_fit(
        format!(
            "O recado de {from} para {to} não foi entregue: ele esperava a conversa de fundo \
             dela, e ela acabou antes. Se ainda vale, mande de novo. O texto era: "
        ),
        text,
    )
}

/// What goes back, as a message from Argos, to the sender of a message kept for `to` when that
/// row left the rail before it woke (or to the central when the sender left it too): the sender
/// was told not to send it again, so it never leaves in silence. It fits in a letter
/// (`quoted_to_fit`).
pub fn returned_off_rail(from: &str, to: &str, text: &str) -> String {
    quoted_to_fit(
        format!(
            "O recado de {from} para {to} não foi entregue: a linha saiu do trilho antes de \
             acordar. Se ainda vale, mande a outra sessão. O texto era: "
        ),
        text,
    )
}

/// What taking a row off the rail adds when messages waited for it: the ones that went back, each
/// to its sender or to the central (`returned_off_rail`), and the ones nobody on the rail could
/// take, with who sent them (`lost`, one name per message): none leaves in silence (review of
/// #286).
pub fn left_with(waiting: u32, lost: &[String]) -> Option<String> {
    let back = match waiting {
        0 => None,
        1 => Some("1 recado que esperava por ela foi devolvido.".to_string()),
        n => Some(format!(
            "{n} recados que esperavam por ela foram devolvidos."
        )),
    };
    let gone = match lost.len() {
        0 => None,
        1 => Some(format!(
            "1 recado de {} saiu sem volta: ninguém no trilho o recebe.",
            senders(lost)
        )),
        n => Some(format!(
            "{n} recados de {} saíram sem volta: ninguém no trilho os recebe.",
            senders(lost)
        )),
    };
    match (back, gone) {
        (Some(b), Some(g)) => Some(format!("{b} {g}")),
        (b, g) => b.or(g),
    }
}

/// The senders' names, each once, in the order they came: "a", "a e b", "a, b e c".
fn senders(names: &[String]) -> String {
    let mut once: Vec<&str> = Vec::new();
    for n in names {
        if !once.contains(&n.as_str()) {
            once.push(n);
        }
    }
    match once.split_last() {
        Some((last, [])) => last.to_string(),
        Some((last, rest)) => format!("{} e {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// How long a sleeping row with a message waits before it is put in the queue of the waves again,
/// after a wake that did not open it (seconds).
pub const WAKE_AGAIN: i64 = 600;

/// Whether a row with a message waiting goes into the queue of the waves now (review of #145):
/// asleep and not in it, whatever took it out (a restart empties the queue; a resume that failed
/// took it out), and, after a wake at `last_try`, `again` seconds later, so a row that never
/// opens is not tried at every turn.
pub fn wakes(asleep: bool, queued: bool, last_try: Option<i64>, now: i64, again: i64) -> bool {
    asleep && !queued && last_try.is_none_or(|t| now - t >= again)
}

/// Whether a message for a row goes into the queue: a row asleep or in the queue of the waves,
/// one that still has messages waiting (woken by the first, the next ones keep the order), or one
/// open whose window is attached to a conversation it sent into Claude Code's background
/// (`forked`): that window keeps the row's name and an inbox no turn reads, so a SendMessage to the
/// name is held there for good, and argosd types the message into the window instead. A row awake
/// with nothing waiting is reached by SendMessage, and a row closed by him, not asleep, has nothing
/// to wake it.
pub fn accepts(
    open: bool,
    asleep: bool,
    queued: bool,
    waiting: usize,
    forked: bool,
) -> Result<(), &'static str> {
    if asleep || queued || waiting > 0 || (open && forked) {
        Ok(())
    } else if open {
        Err(AWAKE)
    } else {
        Err(CLOSED)
    }
}

/// What argosd types into the row, before the Enter it types apart: one bracketed paste, so the
/// lines go as one message, naming the sender. Every control character but the line break and the
/// tab leaves the text, so it can neither end the paste nor draw on the terminal.
pub fn typed(letter: &Letter) -> String {
    if letter.due.is_some() {
        return format!("\x1b[200~{}\x1b[201~", opening(letter));
    }
    format!(
        "\x1b[200~Recado de {}, guardado pelo Argos até você voltar: {}\x1b[201~",
        clean(&letter.from),
        clean(&letter.text)
    )
}

/// A reminder's words, typed into its row or as the first prompt of a new session in its folder,
/// naming who set it, with the same characters left out as `typed`.
pub fn opening(letter: &Letter) -> String {
    words(&letter.from, &letter.text)
}

fn words(from: &str, text: &str) -> String {
    format!(
        "Lembrete de {}, guardado pelo Argos para agora: {}",
        clean(from),
        clean(text)
    )
}

/// A reminder whose words would not open a session (`launch::PROMPT_MAX`): refused when set, not
/// found out at its time.
pub const TOO_LONG_TO_OPEN: &str = "O lembrete passa do teto do pedido que abre uma sessão (8000 caracteres, com o nome de quem marcou).";

/// Whether a reminder from `from` saying `text` fits the first prompt of a new session, as it
/// would open one at its time.
pub fn fits(from: &str, text: &str) -> Result<(), &'static str> {
    if words(from, text).chars().count() > crate::launch::PROMPT_MAX {
        Err(TOO_LONG_TO_OPEN)
    } else {
        Ok(())
    }
}

fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect()
}

/// The furthest ahead a reminder goes, in seconds: 30 days.
pub const REMIND_MAX: i64 = 30 * 86_400;
/// A reminder whose time is not ahead of now.
pub const PAST: &str = "A hora do lembrete já passou.";
/// A reminder less than a minute ahead.
pub const SOON: &str = "O lembrete vai de um minuto à frente até 30 dias.";
/// A reminder on a day its year does not have (29/02 out of a leap year, 31/04).
pub const NO_DAY: &str = "Esse dia não existe no ano do lembrete.";
/// The nearest a reminder goes, in seconds.
pub const REMIND_MIN: i64 = 60;
/// A reminder more than `REMIND_MAX` ahead.
pub const FAR: &str = "O lembrete vai até 30 dias à frente.";
/// A reminder that would leave work in another client's folder, or in a client's from none.
pub const CROSSES: &str = "Lembrete não cruza clientes.";

/// Whether a reminder may be due at `due`: after now, and at most `REMIND_MAX` ahead.
pub fn due_ok(due: i64, now: i64) -> Result<(), &'static str> {
    if due <= now {
        Err(PAST)
    } else if due - now < REMIND_MIN {
        Err(SOON)
    } else if due - now > REMIND_MAX {
        Err(FAR)
    } else {
        Ok(())
    }
}

/// The rule of the agent's reminders (the leitura's `allowedPair`): a session in one client's
/// folder never leaves work in another's, nor one of no client in a client's.
pub fn remind_pair(by_folder: &str, folder: &str) -> Result<(), &'static str> {
    if crate::pending::client_of(by_folder) == crate::pending::client_of(folder) {
        Ok(())
    } else {
        Err(CROSSES)
    }
}

/// A reminder's time that does not read.
pub const WHEN: &str = "Diga a hora como dd/mm hh:mm, ou só hh:mm para as próximas 24 h.";

const DAY: i64 = 86_400;

/// When a reminder written `text` is due, on his clock (UTC plus `offset`), in Unix seconds:
/// `dd/mm hh:mm` as a line's `prazo:` reads (`watch::due_at`), or `hh:mm` alone, the next time his
/// clock shows it. A day alone has no hour to wake anyone at: refused, as anything else.
pub fn remind_at(text: &str, now: i64, offset: i64) -> Result<i64, &'static str> {
    let words: Vec<&str> = text.split_whitespace().collect();
    match words.as_slice() {
        [time] if !time.contains('/') => {
            let (h, mi) = hour(time).ok_or(WHEN)?;
            let today = (now + offset).div_euclid(DAY) * DAY - offset;
            let due = today + h * 3600 + mi * 60;
            Ok(if due <= now { due + DAY } else { due })
        }
        [date, time] if hour(time).is_some() => {
            let (d, m) = day(date).ok_or(WHEN)?;
            let due = crate::watch::due_at(text, now, offset).ok_or(NO_DAY)?;
            // The year it lands in is this one, or the next when this one's day went: a day only
            // some later year has (29/02) is not that day.
            let year = |at: i64| crate::watch::civil_from_days((at + offset).div_euclid(DAY)).0;
            let this = year(now);
            let exists = |y: i64| {
                crate::watch::civil_from_days(crate::watch::days_from_civil(y, m, d)) == (y, m, d)
            };
            let landed = year(due);
            if landed == this || (landed == this + 1 && exists(this)) {
                Ok(due)
            } else {
                Err(NO_DAY)
            }
        }
        _ => Err(WHEN),
    }
}

/// `dd/mm`, each of one or two digits, as numbers.
fn day(text: &str) -> Option<(i64, i64)> {
    let (d, m) = text.split_once('/')?;
    let two = |s: &str| {
        ((1..=2).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse::<i64>().ok())
            .flatten()
    };
    let (d, m) = (two(d)?, two(m)?);
    ((1..=31).contains(&d) && (1..=12).contains(&m)).then_some((d, m))
}

/// `hh:mm`, the hour of one or two digits and the minutes of two.
fn hour(text: &str) -> Option<(i64, i64)> {
    let (h, mi) = text.split_once(':')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    ((1..=2).contains(&h.len()) && mi.len() == 2 && digits(h) && digits(mi)).then_some(())?;
    let (h, mi) = (h.parse::<i64>().ok()?, mi.parse::<i64>().ok()?);
    (h <= 23 && mi <= 59).then_some((h, mi))
}

/// A reminder's time as the answer says it: `dd/mm às hh:mm` on his clock.
pub fn set_for(due: i64, offset: i64) -> String {
    let local = due + offset;
    let (_, m, d) = crate::watch::civil_from_days(local.div_euclid(DAY));
    let secs = local.rem_euclid(DAY);
    format!(
        "{d:02}/{m:02} às {:02}:{:02}",
        secs / 3600,
        secs % 3600 / 60
    )
}

/// Where a reminder due for a closed or gone row opens: `folder`, or the nearest folder above it
/// that `is_dir` says is there, climbing only within `folder`'s client (`pending::client_of`, so
/// a client's folder never reaches the folder of them all, nor one of no client a client's) and
/// never above `home`. None when no such folder is there: the reminder opens nothing.
pub fn open_folder(folder: &str, home: &str, is_dir: &impl Fn(&str) -> bool) -> Option<String> {
    // Where it really is: a `..` names a folder it then leaves.
    let folder = lexical(folder);
    let client = crate::pending::client_of(&folder);
    let home = lexical(home);
    let home = std::path::Path::new(&home);
    std::path::Path::new(&folder)
        .ancestors()
        .take_while(|p| p.starts_with(home))
        .map(|p| p.display().to_string())
        .take_while(|p| crate::pending::client_of(p) == client)
        .find(|p| is_dir(p))
}

/// The home a reminder's `folder` climbs under (`open_folder`): his `real` home (the argosd
/// reads it, a link followed) when the folder is kept by its real path under it, else `home` as
/// written.
pub fn home_of<'a>(folder: &str, home: &'a str, real: Option<&'a str>) -> &'a str {
    real.filter(|r| std::path::Path::new(&lexical(folder)).starts_with(r))
        .unwrap_or(home)
}

/// A path with `.` and `..` read away, as written (no link is followed: the argosd compares the
/// real paths it reads, `same_client`).
pub fn lexical(path: &str) -> String {
    use std::path::Component;
    let mut out = std::path::PathBuf::new();
    for c in std::path::Path::new(path).components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out.display().to_string()
}

/// Whether two folders, by their real paths, are of the same client (`pending::client_of`).
pub fn same_client(a: &str, b: &str) -> bool {
    crate::pending::client_of(a) == crate::pending::client_of(b)
}

/// How a reminder that is due reaches its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Typed into the open row, at rest with an empty box, as any message.
    Type,
    /// The sleeping row is woken, and it is typed once open.
    Wake,
    /// The row is closed and not asleep, or off the rail: a new session in its folder.
    Open,
}

/// `queued`: in the queue of the waves (a "Retomar todas", a restart), so it comes back by itself
/// and gets the reminder typed then, never a second session beside it.
pub fn way(on_rail: bool, open: bool, asleep: bool, queued: bool) -> Way {
    match (on_rail, open, asleep || queued) {
        (true, true, _) => Way::Type,
        (true, false, true) => Way::Wake,
        _ => Way::Open,
    }
}

/// Whether a row's prompt takes a message or a reminder: at rest, with or without a command of
/// his running behind it. The command runs on; the text typed now starts the next turn beside
/// it, the box known empty as for anything argos types (a row that left a command running never
/// came back to a rest with nothing behind it, and what waited for it waited for the command).
pub fn at_rest(activity: Option<crate::janus::Activity>) -> bool {
    use crate::janus::Activity;
    matches!(activity, Some(Activity::Idle | Activity::Background))
}

/// Whether the row takes its next message now: at rest, and, after one was typed at
/// `last_delivery`, in a rest that began after it (the turn that message started is over), or with
/// no new state for `RESEND_AFTER` seconds.
pub fn ready(idle: bool, since: Option<i64>, last_delivery: Option<i64>, now: i64) -> bool {
    idle && last_delivery.is_none_or(|d| since.is_some_and(|s| s > d) || now - d >= RESEND_AFTER)
}
