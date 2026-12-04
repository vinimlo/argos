//! The messages for a sleeping session (his "sim, monta uma fila", 25/11 ~16:30). Written before
//! the code. They wait in the order they came, from any sender, and each is typed once, when the
//! row is awake and at rest.

use argos_core::mail::{
    AWAKE, CLOSED, CROSSES, EMPTY, FAR, MAIL_MAX, Mailbox, NO_DAY, NOT_INSIDE, PAST, REMIND_MAX,
    RESEND_AFTER, RETURNED_CUT, RowMail, SOON, TOO_LONG, TOO_LONG_TO_OPEN, WAKE_AGAIN, WHEN, Way,
    accepts, due_ok, fits, home_of, kept, kept_forked, left_with, may_reach, open_folder, opening,
    ready, remind_at, remind_pair, returned, returned_off_rail, same_client, set_for, typed, wakes,
    way,
};
use argos_core::{janus::Activity, mail::at_rest};

/// Later than every message of these tests: what came is due.
const NOW: i64 = 1_000;

/// A path written with `/`, as this system writes it back (`\` on Windows): what `open_folder`
/// gives is a path of the system it runs on.
fn native(path: &str) -> String {
    path.replace('/', std::path::MAIN_SEPARATOR_STR)
}

/// An `is_dir` that says yes only to `set`, each written with `/`.
fn there(set: &[&str]) -> impl Fn(&str) -> bool {
    let set: Vec<String> = set.iter().map(|p| native(p)).collect();
    move |p: &str| set.iter().any(|s| s == p)
}

#[test]
fn what_waits_for_a_row_tells_its_messages_its_due_reminders_and_the_later_ones() {
    // Review of #287: a due reminder is no message waiting for the row's return, and a reminder
    // of another row is none of its own.
    let mut m = Mailbox::default();
    m.push("k", "obra", "um recado", 10).unwrap();
    m.remind("k", "obra", "venceu", 10, NOW - 1, "/p").unwrap();
    m.remind("k", "obra", "amanhã", 10, NOW + 86_400, "/p")
        .unwrap();
    m.push("outra", "obra", "de outra", 10).unwrap();
    m.remind("outra", "obra", "de outra, venceu", 10, NOW - 1, "/p")
        .unwrap();
    m.remind("outra", "obra", "de outra, depois", 10, NOW + 60, "/p")
        .unwrap();
    assert_eq!(
        m.row_mail("k", NOW),
        RowMail {
            messages: 1,
            due: 1,
            later: 1
        }
    );
    assert_eq!(m.row_mail("ninguem", NOW), RowMail::default());
}

#[test]
fn two_senders_three_messages_keep_their_order_and_count() {
    let mut m = Mailbox::default();
    let a = m.push("dorme", "central", "primeiro", 10).unwrap();
    let b = m.push("dorme", "chefe", "segundo", 11).unwrap();
    m.push("outra", "central", "de outra", 11).unwrap();
    let c = m.push("dorme", "central", "terceiro", 12).unwrap();
    assert_eq!(m.count_for("dorme", NOW), 3);
    let mut seen = Vec::new();
    while let Some(l) = m.first_for("dorme", NOW).cloned() {
        seen.push((l.from.clone(), l.text.clone()));
        assert!(m.delivered(l.id));
    }
    assert_eq!(
        seen,
        [
            ("central".to_string(), "primeiro".to_string()),
            ("chefe".to_string(), "segundo".to_string()),
            ("central".to_string(), "terceiro".to_string()),
        ]
    );
    assert!(a < b && b < c);
    assert_eq!(m.count_for("dorme", NOW), 0);
    assert_eq!(m.count_for("outra", NOW), 1);
}

#[test]
fn a_message_delivered_never_comes_again() {
    let mut m = Mailbox::default();
    let id = m.push("dorme", "central", "uma vez", 10).unwrap();
    assert!(m.delivered(id));
    assert!(!m.delivered(id));
    assert!(m.first_for("dorme", NOW).is_none());
}

#[test]
fn a_message_not_typed_stays_first() {
    // The box was not empty: nothing was delivered, and the same one is next.
    let mut m = Mailbox::default();
    m.push("dorme", "central", "primeiro", 10).unwrap();
    m.push("dorme", "central", "segundo", 11).unwrap();
    let first = m.first_for("dorme", NOW).unwrap().id;
    assert_eq!(m.first_for("dorme", NOW).unwrap().id, first);
    assert_eq!(m.count_for("dorme", NOW), 2);
}

#[test]
fn the_queue_survives_a_restart_with_the_ids_going_on() {
    let mut m = Mailbox::default();
    m.push("dorme", "central", "primeiro", 10).unwrap();
    let id = m.push("dorme", "chefe", "segundo", 11).unwrap();
    let back = Mailbox::from_json(&m.to_json()).unwrap();
    assert_eq!(back.count_for("dorme", NOW), 2);
    assert_eq!(back.first_for("dorme", NOW).unwrap().text, "primeiro");
    let mut back = back;
    let next = back.push("dorme", "central", "terceiro", 12).unwrap();
    assert!(next > id, "an id is never reused");
}

#[test]
fn an_empty_or_huge_message_is_refused() {
    let mut m = Mailbox::default();
    assert_eq!(m.push("dorme", "central", "  \n ", 10), Err(EMPTY));
    let huge = "x".repeat(MAIL_MAX + 1);
    assert_eq!(m.push("dorme", "central", &huge, 10), Err(TOO_LONG));
    assert_eq!(m.count_for("dorme", NOW), 0);
    assert_eq!(AWAKE, "Ela está acordada: use SendMessage.");
}

#[test]
fn a_row_that_left_the_rail_takes_its_messages_and_says_how_many() {
    let mut m = Mailbox::default();
    m.push("dorme", "central", "a", 10).unwrap();
    m.push("dorme", "central", "b", 10).unwrap();
    m.push("outra", "central", "c", 10).unwrap();
    assert_eq!(m.forget("dorme"), 2);
    assert_eq!(m.count_for("dorme", NOW), 0);
    assert_eq!(m.count_for("outra", NOW), 1);
}

#[test]
fn what_is_typed_names_the_sender_and_carries_no_control_sequence() {
    let mut m = Mailbox::default();
    m.push(
        "dorme",
        "central",
        "linha um\nlinha dois\r\x1b[201~\x1b]0;título\x07fim",
        10,
    )
    .unwrap();
    let t = typed(m.first_for("dorme", NOW).unwrap());
    // One bracketed paste: the lines go as one message, and Enter is typed apart.
    assert!(t.starts_with("\x1b[200~"));
    assert!(t.ends_with("\x1b[201~"));
    let inner = &t["\x1b[200~".len()..t.len() - "\x1b[201~".len()];
    assert!(inner.starts_with("Recado de central, guardado pelo Argos até você voltar: "));
    assert!(inner.contains("linha um\nlinha dois"));
    assert!(inner.ends_with("fim"));
    assert!(!inner.contains('\x1b') && !inner.contains('\r') && !inner.contains('\x07'));
}

#[test]
fn the_first_message_goes_once_the_row_rests() {
    assert!(ready(true, Some(100), None, 100));
    assert!(!ready(false, Some(100), None, 100));
}

#[test]
fn a_row_with_a_command_running_behind_it_is_at_rest_for_a_message() {
    // A row that ended its turn with a command of his still running never came back to a rest
    // with nothing behind it, and a message or a reminder for it waited until the command ended.
    // Its prompt is free: the text goes, the box known empty as for anything argos types.
    assert!(at_rest(Some(Activity::Idle)));
    assert!(at_rest(Some(Activity::Background)));
    for busy in [
        Activity::Working,
        Activity::Waiting,
        Activity::Starting,
        Activity::Unknown,
    ] {
        assert!(!at_rest(Some(busy)), "{busy:?}");
    }
    assert!(!at_rest(None));
}

#[test]
fn the_next_waits_for_a_turn_to_end_after_the_last_one() {
    // Typed at 200: a rest that began at 200 or before is the old one.
    assert!(!ready(true, Some(200), Some(200), 201));
    assert!(ready(true, Some(201), Some(200), 201));
    // No new state at all for a while (a turn that ended in the same second): it goes anyway.
    assert!(!ready(true, Some(150), Some(200), 200 + RESEND_AFTER - 1));
    assert!(ready(true, Some(150), Some(200), 200 + RESEND_AFTER));
}

#[test]
fn a_row_asleep_waking_or_with_messages_waiting_takes_the_next_through_the_queue() {
    // (open, asleep, queued, messages waiting)
    assert_eq!(accepts(false, true, false, 0, false), Ok(()));
    assert_eq!(accepts(false, true, true, 0, false), Ok(()));
    // Woken by the first message: the next ones keep the order, behind it.
    assert_eq!(accepts(true, false, false, 2, false), Ok(()));
    assert_eq!(accepts(false, false, true, 1, false), Ok(()));
    // Awake with nothing waiting: SendMessage reaches it.
    assert_eq!(accepts(true, false, false, 0, false), Err(AWAKE));
    // Closed by him, not asleep: nothing would wake it.
    assert_eq!(accepts(false, false, false, 0, false), Err(CLOSED));
}

#[test]
fn a_row_whose_conversation_runs_in_claude_codes_background_takes_the_message() {
    // (open, asleep, queued, messages waiting, forked) — 01/12, 19:29: the central's conversation
    // went into Claude Code's background, and its window kept the name "central" with an inbox no
    // turn reads. A SendMessage to that name was held there for good; argosd keeps it instead and
    // types it into the window, which is attached to the conversation in the background.
    assert_eq!(accepts(true, false, false, 0, true), Ok(()));
    // A row closed is not attached to anything, whatever its last conversation did.
    assert_eq!(accepts(false, false, false, 0, true), Err(CLOSED));
}

#[test]
fn a_letter_kept_for_a_conversation_in_the_background_waits_while_the_row_is_not_on_it() {
    // A letter accepted because the row's window was attached to the conversation in the
    // background goes to that conversation only. If the worker ended or the window went back to
    // its own process, the window may show Claude Code's agent view, where the same keys start a
    // new session: the letter is held, and the next ones are not held behind it.
    const FORK: &str = "9e3c1a57-2f4b-4e8d-a6c0-1d3f5b7e9a24";
    const OTHER: &str = "4a6c8e0b-1d3f-4b5d-8f7a-9c1e3b5d7f02";
    let mut m = Mailbox::default();
    let held = m
        .push_for_fork("k", "remetente", "para o fundo", NOW, FORK)
        .unwrap();
    assert_eq!(m.next_for("k", NOW, Some(FORK)).map(|l| l.id), Some(held));
    assert_eq!(m.count_ready("k", NOW, Some(FORK)), 1);
    for now_on in [None, Some(OTHER)] {
        assert_eq!(m.next_for("k", NOW, now_on), None);
        assert_eq!(m.count_ready("k", NOW, now_on), 0);
    }
    // A plain letter after it goes on, wherever the window is.
    let plain = m.push("k", "remetente", "depois", NOW).unwrap();
    assert_eq!(m.next_for("k", NOW, None).map(|l| l.id), Some(plain));
    assert_eq!(m.next_for("k", NOW, Some(FORK)).map(|l| l.id), Some(held));
    // It is kept as it was, and a file of before reads the same.
    let back = Mailbox::from_json(&m.to_json()).unwrap();
    assert_eq!(
        back.first_for("k", NOW).unwrap().fork.as_deref(),
        Some(FORK)
    );
    assert!(!m.to_json().contains("\"fork\":null"));
}

#[test]
fn a_letter_kept_for_a_conversation_goes_wherever_the_row_runs_it_and_leaves_once_it_moved_on() {
    // Review of #271: after a restart, the row resumes the very conversation it was relinked to
    // (`--resume <fork id>`), in its own window, no longer forked: the letter is ready. Once the
    // row runs another conversation, the letter can never reach its own: it is stranded, to
    // leave the queue and go back.
    const FORK: &str = "9e3c1a57-2f4b-4e8d-a6c0-1d3f5b7e9a24";
    const OTHER: &str = "4a6c8e0b-1d3f-4b5d-8f7a-9c1e3b5d7f02";
    let mut m = Mailbox::default();
    let id = m
        .push_for_fork("k", "remetente", "para o fundo", NOW, FORK)
        .unwrap();
    let plain = m.push("k", "remetente", "comum", NOW).unwrap();
    assert!(m.stranded("k", Some(FORK)).is_empty());
    // A row with no conversation known yet (opening) strands nothing.
    assert!(m.stranded("k", None).is_empty());
    assert_eq!(
        m.stranded("k", Some(OTHER))
            .iter()
            .map(|l| l.id)
            .collect::<Vec<_>>(),
        vec![id]
    );
    assert!(m.stranded("outra", Some(OTHER)).is_empty());
    assert!(m.delivered(id));
    assert_eq!(m.first_for("k", NOW).map(|l| l.id), Some(plain));
}

#[test]
fn a_stranded_letter_goes_back_to_the_row_that_sent_it_or_to_the_central() {
    use argos_core::mail::{Back, Central, Sender, way_back};
    // The sender's own row, by its key: open, or asleep (the letter wakes it).
    for sender in [
        Sender {
            open: true,
            asleep: false,
        },
        Sender {
            open: false,
            asleep: true,
        },
    ] {
        for central in [Central::Open, Central::Closed, Central::Absent] {
            assert_eq!(way_back(Some(sender), central), Back::Sender);
        }
    }
    // Closed by him, not asleep: nothing would wake it, so the central hears it.
    let closed = Sender {
        open: false,
        asleep: false,
    };
    assert_eq!(way_back(Some(closed), Central::Open), Back::Central);
    // Gone from the rail, of another profile, or a letter from before the key was kept: never a
    // row that took the same name since, maybe in a client's folder.
    assert_eq!(way_back(None, Central::Open), Back::Central);
    // The central closed for now (its morning renewal, a wait for the hub): the letter waits for
    // it, never dropped while one will be back.
    assert_eq!(way_back(Some(closed), Central::Closed), Back::Later);
    assert_eq!(way_back(None, Central::Closed), Back::Later);
    // No central in the profile at all: nobody takes it, and the log says so.
    assert_eq!(way_back(None, Central::Absent), Back::Nowhere);
    assert_eq!(way_back(Some(closed), Central::Absent), Back::Nowhere);
}

#[test]
fn a_letter_keeps_the_key_of_the_row_that_sent_it() {
    let mut m = Mailbox::default();
    let id = m.push("k", "remetente", "oi", NOW).unwrap();
    assert!(m.sign(id, "chave-do-remetente"));
    assert!(!m.sign(id + 1, "outra"));
    let back = Mailbox::from_json(&m.to_json()).unwrap();
    assert_eq!(
        back.first_for("k", NOW).unwrap().from_key.as_deref(),
        Some("chave-do-remetente")
    );
    // A file from before the key reads the same, with none.
    let old = Mailbox::from_json(
        r#"{"next":1,"letters":[{"id":1,"to":"k","from":"remetente","text":"oi","at":1}]}"#,
    )
    .unwrap();
    assert_eq!(old.first_for("k", NOW).unwrap().from_key, None);
}

#[test]
fn a_stranded_letter_goes_back_with_its_text() {
    assert_eq!(
        returned("remetente", "central", "o lote da volta"),
        "O recado de remetente para central não foi entregue: ele esperava a conversa de fundo \
         dela, e ela acabou antes. Se ainda vale, mande de novo. O texto era: o lote da volta"
    );
}

#[test]
fn a_returned_letter_near_the_limit_is_cut_to_fit_and_says_so() {
    // A letter of up to MAIL_MAX bytes goes back inside a frame: the frame would push it over the
    // limit, the queue would refuse it, and the letter would reach no one. The quoted text is cut
    // on a character boundary, at every alignment of a four-byte character, and the cut is said.
    for pad in 0..4 {
        let text = format!("{}{}", "a".repeat(pad), "😀".repeat((MAIL_MAX - pad) / 4));
        let back = returned("remetente", "central", &text);
        assert!(back.len() <= MAIL_MAX, "pad {pad}: {} bytes", back.len());
        assert!(
            back.len() > MAIL_MAX - 4,
            "pad {pad}: cut more than one character"
        );
        let head = returned("remetente", "central", "");
        let kept = back
            .strip_prefix(head.as_str())
            .and_then(|b| b.strip_suffix(RETURNED_CUT))
            .unwrap_or_else(|| panic!("pad {pad}: no frame or no notice"));
        assert!(text.starts_with(kept), "pad {pad}");
        let mut m = Mailbox::default();
        assert!(m.push("k", "Argos", &back, NOW).is_ok(), "pad {pad}");
    }
}

#[test]
fn a_returned_letter_that_fits_is_not_cut() {
    let head = returned("remetente", "central", "");
    let text = "b".repeat(MAIL_MAX - head.len());
    assert_eq!(
        returned("remetente", "central", &text),
        format!("{head}{text}")
    );
}

#[test]
fn a_stopped_send_message_to_a_row_in_the_background_says_where_the_message_went() {
    assert_eq!(
        kept_forked("central"),
        "A conversa da sessão central está no fundo do Claude Code, e um SendMessage a ela fica \
         retido. O Argos guardou o recado e o digita na janela dela quando ela estiver parada. Não \
         mande de novo."
    );
}

#[test]
fn a_stopped_send_message_says_where_the_message_went() {
    // What the model reads when the plugin stops its SendMessage to a sleeping session.
    assert_eq!(
        kept("dorme"),
        "A sessão dorme estava dormindo no Argos. O Argos guardou o recado e o entrega quando ela \
         acordar (na fila agora). Não mande de novo."
    );
}

#[test]
fn a_message_or_a_wake_reaches_only_a_row_of_the_senders_profile() {
    // Review of #145: the sender is a session of Argos, read from the rail, never from the request.
    assert_eq!(may_reach("workspace", "workspace"), Ok(()));
    // Another profile's row is, from here, one that is not on the rail.
    assert_eq!(
        may_reach("workspace", "estudio"),
        Err("Essa sessão não existe mais.")
    );
    assert_eq!(
        NOT_INSIDE,
        "Só uma sessão do Argos manda recado ou acorda outra, e de dentro dela."
    );
}

#[test]
fn a_sleeping_row_with_a_message_is_always_on_its_way_to_the_waves() {
    // Review of #145: after a restart the queue of the waves is empty, and nothing put the row
    // back in it. The rule is asked at every turn of the watch, whatever took the row out.
    assert!(wakes(true, false, None, 1_000, WAKE_AGAIN));
    // Already in the queue, or awake: nothing to do.
    assert!(!wakes(true, true, None, 1_000, WAKE_AGAIN));
    assert!(!wakes(false, false, None, 1_000, WAKE_AGAIN));
    // A wake that did not open it (its folder is gone): tried again, but not at every turn.
    assert!(!wakes(
        true,
        false,
        Some(1_000),
        1_000 + WAKE_AGAIN - 1,
        WAKE_AGAIN
    ));
    assert!(wakes(
        true,
        false,
        Some(1_000),
        1_000 + WAKE_AGAIN,
        WAKE_AGAIN
    ));
    assert_eq!(WAKE_AGAIN, 600);
}

#[test]
fn a_row_taken_off_the_rail_says_the_messages_that_went_back() {
    // What argosd end and argos_end add: the messages that waited for it went back, each to its
    // sender or to the central.
    assert_eq!(left_with(0, &[]), None);
    assert_eq!(
        left_with(1, &[]).as_deref(),
        Some("1 recado que esperava por ela foi devolvido.")
    );
    assert_eq!(
        left_with(3, &[]).as_deref(),
        Some("3 recados que esperavam por ela foram devolvidos.")
    );
}

#[test]
fn a_message_nobody_takes_back_is_said_with_who_sent_it() {
    // Review of #286: a message with no sender on the rail and no central open left in silence,
    // and its sender had been told not to send it again.
    let lost = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    assert_eq!(
        left_with(0, &lost(&["obra"])).as_deref(),
        Some("1 recado de obra saiu sem volta: ninguém no trilho o recebe.")
    );
    assert_eq!(
        left_with(2, &lost(&["obra", "horta", "obra"])).as_deref(),
        Some(
            "2 recados que esperavam por ela foram devolvidos. 3 recados de obra e horta \
             saíram sem volta: ninguém no trilho os recebe."
        )
    );
    assert_eq!(
        left_with(0, &lost(&["a", "b", "c"])).as_deref(),
        Some("3 recados de a, b e c saíram sem volta: ninguém no trilho os recebe.")
    );
}

#[test]
fn a_message_for_a_row_taken_off_the_rail_goes_back_with_its_text() {
    assert_eq!(
        returned_off_rail("remetente", "dorme", "o lote da volta"),
        "O recado de remetente para dorme não foi entregue: a linha saiu do trilho antes de \
         acordar. Se ainda vale, mande a outra sessão. O texto era: o lote da volta"
    );
}

#[test]
fn a_message_taken_off_the_rail_near_the_limit_goes_back_cut_to_fit_and_says_so() {
    // Both ways back quote the whole text inside a frame: off the rail, a message of up to
    // MAIL_MAX bytes pushed its frame over the limit, and it left with no one to get it (review
    // of #286). It is cut as a stranded letter is, at every alignment of a four-byte character.
    let head = returned_off_rail("remetente", "dorme", "");
    for pad in 0..4 {
        let text = format!("{}{}", "a".repeat(pad), "😀".repeat((MAIL_MAX - pad) / 4));
        let back = returned_off_rail("remetente", "dorme", &text);
        assert!(back.len() <= MAIL_MAX, "pad {pad}: {} bytes", back.len());
        assert!(
            back.len() > MAIL_MAX - 4,
            "pad {pad}: cut more than one character"
        );
        let kept = back
            .strip_prefix(head.as_str())
            .and_then(|b| b.strip_suffix(RETURNED_CUT))
            .unwrap_or_else(|| panic!("pad {pad}: no frame or no notice"));
        assert!(text.starts_with(kept), "pad {pad}");
        let mut m = Mailbox::default();
        assert!(m.push("k", "Argos", &back, NOW).is_ok(), "pad {pad}");
    }
    let text = "b".repeat(MAIL_MAX - head.len());
    assert_eq!(
        returned_off_rail("remetente", "dorme", &text),
        format!("{head}{text}")
    );
}

#[test]
fn a_message_from_a_sender_waits_until_it_is_delivered() {
    let mut m = Mailbox::default();
    assert_eq!(m.waiting_since("k1", "vigia do Argos"), None);
    let id = m
        .push("k1", "vigia do Argos", "Vigia · 1 exceção", 7)
        .unwrap();
    m.push("k1", "vigia do Argos", "Vigia · 2 exceções", 9)
        .unwrap();
    m.push("k2", "outra", "oi", 2).unwrap();
    assert_eq!(m.waiting_since("k1", "vigia do Argos"), Some(7));
    assert_eq!(m.waiting_since("k2", "vigia do Argos"), None);
    assert_eq!(m.waiting_since("k1", "outra"), None);
    m.delivered(id);
    assert_eq!(m.waiting_since("k1", "vigia do Argos"), Some(9));
}

// ── The reminder: a message with a time (the agent's reminder, which the duck-os kept until now) ──

#[test]
fn a_reminder_counts_only_from_its_time_and_a_due_one_keeps_the_order_of_arrival() {
    let mut m = Mailbox::default();
    let later = m
        .remind("linha", "central", "depois", 10, 500, "/w/apps/x")
        .unwrap();
    assert!(m.first_for("linha", 499).is_none(), "not due yet");
    assert!(m.rows(499).is_empty());
    let now = m.push("linha", "chefe", "agora", 20).unwrap();
    // A plain message is due at once, and goes first while the reminder waits.
    assert_eq!(m.first_for("linha", 499).unwrap().id, now);
    assert_eq!(m.rows(499), ["linha"]);
    // At its time the reminder came first, so it is typed first.
    assert_eq!(m.first_for("linha", 500).unwrap().id, later);
    assert_eq!(m.count_for("linha", NOW), 2);
}

#[test]
fn a_row_that_leaves_the_rail_takes_its_messages_but_never_a_reminder() {
    let mut m = Mailbox::default();
    m.push("linha", "central", "recado", 10).unwrap();
    m.remind("linha", "central", "lembrete", 10, 500, "/w/apps/x")
        .unwrap();
    assert_eq!(m.forget("linha"), 1);
    let left = m.first_for("linha", 500).unwrap();
    assert_eq!(
        (left.text.as_str(), left.due, left.folder.as_deref()),
        ("lembrete", Some(500), Some("/w/apps/x"))
    );
}

#[test]
fn a_reminder_is_typed_into_an_open_row_wakes_a_sleeping_one_and_opens_a_new_one_otherwise() {
    assert_eq!(way(true, true, false, false), Way::Type);
    assert_eq!(way(true, false, true, false), Way::Wake);
    assert_eq!(way(true, false, false, false), Way::Open);
    // A row in the queue of the waves (a "Retomar todas", a restart) comes back by itself: it gets
    // the reminder typed then, never a second session beside it.
    assert_eq!(way(true, false, false, true), Way::Wake);
    // Off the rail: nothing to type into nor to wake.
    assert_eq!(way(false, false, false, false), Way::Open);
}

#[test]
fn a_reminder_goes_from_a_minute_ahead_up_to_thirty_days() {
    assert_eq!(due_ok(NOW, NOW), Err(PAST));
    assert_eq!(due_ok(NOW - 60, NOW), Err(PAST));
    // From a minute ahead: a time closer than that is no reminder.
    assert_eq!(due_ok(NOW + 1, NOW), Err(SOON));
    assert_eq!(due_ok(NOW + 59, NOW), Err(SOON));
    assert_eq!(due_ok(NOW + 60, NOW), Ok(()));
    assert_eq!(due_ok(NOW + REMIND_MAX, NOW), Ok(()));
    assert_eq!(due_ok(NOW + REMIND_MAX + 1, NOW), Err(FAR));
    assert_eq!(REMIND_MAX, 30 * 86_400);
}

#[test]
fn a_reminder_never_crosses_clients() {
    let a = "/u/workspace/negocios/clientes/acme-inventada/app";
    let b = "/u/workspace/negocios/clientes/outra-inventada";
    let mine = "/u/workspace/apps/argos";
    assert_eq!(
        remind_pair(a, "/u/workspace/negocios/clientes/acme-inventada"),
        Ok(())
    );
    assert_eq!(remind_pair(mine, "/u/workspace/apps/outro"), Ok(()));
    assert_eq!(remind_pair(a, b), Err(CROSSES));
    assert_eq!(remind_pair(mine, b), Err(CROSSES));
    assert_eq!(remind_pair(a, mine), Err(CROSSES));
}

#[test]
fn the_reminder_says_it_is_one_typed_or_as_the_first_words_of_a_new_session() {
    let mut m = Mailbox::default();
    m.remind("linha", "obra", "rodar a suíte\x1b[2J", 10, 500, "/w/x")
        .unwrap();
    let l = m.first_for("linha", 500).unwrap();
    assert_eq!(
        typed(l),
        "\x1b[200~Lembrete de obra, guardado pelo Argos para agora: rodar a suíte[2J\x1b[201~"
    );
    assert_eq!(
        opening(l),
        "Lembrete de obra, guardado pelo Argos para agora: rodar a suíte[2J"
    );
}

#[test]
fn a_mailbox_of_before_reads_its_letters_with_no_time() {
    let old = r#"{"next":1,"letters":[{"id":1,"to":"k","from":"c","text":"t","at":5}]}"#;
    let m = Mailbox::from_json(old).unwrap();
    let l = m.first_for("k", 5).unwrap();
    assert_eq!((l.due, l.folder.clone()), (None, None));
    // And a letter with no time writes as before, so an argosd of before reads this one.
    assert_eq!(m.to_json(), old);
}

#[test]
fn the_reminders_due_are_the_timed_ones_whose_time_came_in_the_order_they_came() {
    let mut m = Mailbox::default();
    m.push("a", "c", "recado", 10).unwrap();
    let first = m.remind("b", "c", "um", 10, 400, "/w/b").unwrap();
    m.remind("a", "c", "depois", 11, 900, "/w/a").unwrap();
    let second = m.remind("a", "c", "dois", 12, 300, "/w/a").unwrap();
    let due: Vec<u64> = m.reminders_due(500).iter().map(|l| l.id).collect();
    assert_eq!(due, [first, second]);
}

/// 30/11/2026 21:00 on his clock (UTC-3).
const EVENING: i64 = 1_796_083_200;
const SALVADOR: i64 = -3 * 3600;

#[test]
fn a_reminder_is_set_with_a_day_and_an_hour_or_an_hour_alone_on_his_clock() {
    // An hour alone: the next time his clock shows it, today or tomorrow.
    assert_eq!(remind_at("22:15", EVENING, SALVADOR), Ok(1_796_087_700));
    assert_eq!(remind_at("20:00", EVENING, SALVADOR), Ok(1_796_166_000));
    assert_eq!(remind_at("21:00", EVENING, SALVADOR), Ok(EVENING + 86_400));
    // A day and an hour, the year turning when that day already went.
    assert_eq!(
        remind_at("01/12 09:00", EVENING, SALVADOR),
        Ok(1_796_126_400)
    );
    assert_eq!(
        remind_at("05/01 08:30", EVENING, SALVADOR),
        Ok(1_799_148_600)
    );
    // A day that went, near enough to be this year's, is past: due_ok says so.
    let yesterday = remind_at("29/11 10:00", EVENING, SALVADOR).unwrap();
    assert_eq!(due_ok(yesterday, EVENING), Err(PAST));
    // A day alone, or anything else, asks for the hour.
    for wrong in ["01/12", "amanhã", "25:00", "9h", "9:5", "", "01/12 09:00 x"] {
        assert_eq!(remind_at(wrong, EVENING, SALVADOR), Err(WHEN), "{wrong}");
    }
}

#[test]
fn the_answer_says_the_day_and_the_hour_on_his_clock() {
    assert_eq!(set_for(1_796_126_400, SALVADOR), "01/12 às 09:00");
    assert_eq!(set_for(1_799_148_600, SALVADOR), "05/01 às 08:30");
}

#[test]
fn a_reminder_opens_in_the_nearest_folder_still_there_never_out_of_its_client_nor_above_home() {
    let home = "/u";
    // The folder itself, or the nearest one above it that is there.
    let all = there(&[
        "/u/workspace/apps/x",
        "/u/workspace/apps",
        "/u/workspace",
        "/u",
    ]);
    assert_eq!(
        open_folder("/u/workspace/apps/x", home, &all),
        Some(native("/u/workspace/apps/x"))
    );
    assert_eq!(
        open_folder("/u/workspace/apps/x/sumiu", home, &all),
        Some(native("/u/workspace/apps/x"))
    );
    // A client's folder climbs only within that client: never to the folder of them all, nor out.
    let c = "/u/workspace/negocios/clientes/acme-inventada";
    let gone = there(&[
        "/u/workspace/negocios/clientes",
        "/u/workspace/negocios",
        "/u/workspace",
        "/u",
    ]);
    assert_eq!(open_folder(&format!("{c}/app"), home, &gone), None);
    let client = there(&[
        "/u/workspace/negocios/clientes/acme-inventada",
        "/u/workspace",
    ]);
    assert_eq!(
        open_folder(&format!("{c}/app/sumiu"), home, &client),
        Some(native(c))
    );
    // A folder of no client never climbs into one, and never above his home.
    assert_eq!(
        open_folder("/outro/lugar", home, &there(&["/outro", "/"])),
        None
    );
    assert_eq!(
        open_folder("/u/sumiu", home, &there(&["/u"])),
        Some(native("/u"))
    );
}

/// On Windows a folder is written with `\` (and a drive): the client fence holds there too.
#[cfg(windows)]
#[test]
fn a_windows_folder_keeps_its_client() {
    let home = r"C:\u";
    let c = r"C:\u\workspace\negocios\clientes\acme-inventada";
    assert_eq!(argos_core::pending::client_of(c), Some("acme-inventada"));
    assert_eq!(
        argos_core::pending::client_of(&format!(r"{c}\app")),
        Some("acme-inventada")
    );
    assert_eq!(
        argos_core::pending::client_of(r"C:\u\workspace\negocios\clientes"),
        argos_core::pending::client_of("/u/workspace/negocios/clientes")
    );
    // A client's folder gone never climbs to the folder of them all, nor out of it.
    let gone = |p: &str| {
        [
            r"C:\u\workspace\negocios\clientes",
            r"C:\u\workspace",
            r"C:\u",
        ]
        .contains(&p)
    };
    assert_eq!(open_folder(&format!(r"{c}\app"), home, &gone), None);
    assert_eq!(
        remind_pair(c, r"C:\u\workspace\negocios\clientes\beta"),
        Err(CROSSES)
    );
    assert_eq!(remind_pair(c, r"C:\u\workspace\apps\x"), Err(CROSSES));
    assert!(!same_client(c, r"C:\u\workspace\apps\x"));
    assert!(same_client(c, &format!(r"{c}\app")));
}

// ── review of #249: proofs ──

#[test]
fn review249_a_dotdot_folder_never_climbs_to_the_folder_of_all_clients() {
    // The row's folder, as kept, names "acme" before a `..`: its real client is "beta". With beta
    // gone, the climb must not stop at ".../acme/..", which is the folder of all clients.
    let is_dir = there(&["/u/workspace/negocios/clientes/acme/.."]);
    assert_eq!(
        open_folder(
            "/u/workspace/negocios/clientes/acme/../beta/sub",
            "/u",
            &is_dir
        ),
        None
    );
}

#[test]
fn a_dotdot_folder_climbs_from_where_it_really_is() {
    let is_dir = there(&["/u/workspace/apps"]);
    assert_eq!(
        open_folder("/u/workspace/apps/x/../y/./z", "/u", &is_dir),
        Some(native("/u/workspace/apps"))
    );
}

#[test]
fn two_folders_are_of_the_same_client_by_their_real_paths() {
    // What the argosd compares after reading each folder's real path (a link resolved).
    let acme = "/u/workspace/negocios/clientes/acme-inventada";
    assert!(same_client(acme, &format!("{acme}/app")));
    assert!(same_client("/u/workspace/apps/x", "/u/atalho"));
    assert!(!same_client(acme, "/u/workspace/apps/x"));
    assert!(!same_client(acme, "/u/workspace/negocios/clientes"));
}

#[test]
fn a_reminder_not_due_is_not_counted_as_a_message_waiting() {
    let mut m = Mailbox::default();
    m.remind("k", "c", "amanhã", 10, 5_000, "/w/k").unwrap();
    assert_eq!(m.count_for("k", NOW), 0);
    // So an awake row with only that says AWAKE, and a closed one CLOSED, as with nothing kept.
    assert_eq!(
        accepts(true, false, false, m.count_for("k", NOW), false),
        Err(AWAKE)
    );
    assert_eq!(
        accepts(false, false, false, m.count_for("k", NOW), false),
        Err(CLOSED)
    );
    m.push("k", "c", "agora", 20).unwrap();
    assert_eq!(m.count_for("k", NOW), 1);
    assert_eq!(m.count_for("k", 5_000), 2);
}

#[test]
fn a_reminder_whose_words_would_not_open_a_session_is_refused_when_set() {
    let limit = argos_core::launch::PROMPT_MAX;
    let head = "Lembrete de obra, guardado pelo Argos para agora: "
        .chars()
        .count();
    assert_eq!(fits("obra", &"x".repeat(limit - head)), Ok(()));
    assert_eq!(
        fits("obra", &"x".repeat(limit - head + 1)),
        Err(TOO_LONG_TO_OPEN)
    );
    assert_eq!(
        TOO_LONG_TO_OPEN,
        "O lembrete passa do teto do pedido que abre uma sessão (8000 caracteres, com o nome de quem marcou)."
    );
}

#[test]
fn a_day_that_does_not_exist_in_the_year_says_so() {
    // 30/11/2026: 29/02/2027 does not exist, nor 31/04 in any year.
    assert_eq!(remind_at("29/02 10:00", EVENING, SALVADOR), Err(NO_DAY));
    assert_eq!(remind_at("31/04 10:00", EVENING, SALVADOR), Err(NO_DAY));
    assert_eq!(
        remind_at("31/12 10:00", EVENING, SALVADOR).map(|_| ()),
        Ok(())
    );
}

#[test]
fn the_home_a_reminder_climbs_under_is_the_one_its_folder_is_written_under() {
    // On macOS the temporary home is /var/…, a link to /private/var/…: a folder kept by its real
    // path climbs under the real home, one written as typed under the home as typed.
    let (home, real) = ("/var/h", Some("/private/var/h"));
    assert_eq!(home_of("/private/var/h/work", home, real), "/private/var/h");
    assert_eq!(home_of("/var/h/work", home, real), "/var/h");
    assert_eq!(home_of("/outro/lugar", home, real), "/var/h");
    assert_eq!(home_of("/var/h/work", home, None), "/var/h");
}
