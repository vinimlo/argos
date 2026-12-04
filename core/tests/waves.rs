//! "Retomar todas" in waves.
//! Written before the code: `argos_core::waves` does not exist yet, so this file does not build
//! until it does. The rule has no IO; the daemon reads the two sysctls and the clock and asks it.
//!
//! The numbers come from the measurement of 25/11: 14 and 11 `claude` born in the same second, about
//! 310 MB each, the compressor taking 3 GB in one minute, and `kern.memorystatus_vm_pressure_level`
//! at 2 all day, so the pressure level is never the gate: the available percentage is.

use argos_core::queue::{AWAKE_MAX, Ask, Asked, Class, Queue, Urgency};
use argos_core::waves::{
    GROWTH_WINDOW_MS, Gate, Kind, MAX_GROWTH, MAX_STARTING, MAX_SWAPOUT, MIN_LEVEL, MIN_SETTLE_MS,
    Memory, OlderOffer, Record, SETTLE_MAX_MS, SHUT_MAX_MS, admit, older_answers, resume_all_takes,
    settled, settled_by, settled_within,
};

const GIB: u64 = 1 << 30;

fn roomy() -> Option<Memory> {
    Some(Memory {
        level: 40,
        compressor_growth: 0,
        swapouts: None,
    })
}

// --- the gate -------------------------------------------------------------------------------

#[test]
fn the_constants_are_the_ones_the_plan_measured_for() {
    assert_eq!(MAX_STARTING, 3);
    assert_eq!(MIN_LEVEL, 15);
    assert_eq!(MAX_GROWTH, GIB);
    // The clock of the waves is in milliseconds (review of #143: whole seconds let a session born
    // at X.99 s count as settled 10 ms later).
    assert_eq!(GROWTH_WINDOW_MS, 10_000);
    assert_eq!(SHUT_MAX_MS, 60_000);
    assert_eq!(SETTLE_MAX_MS, 30_000);
}

#[test]
fn with_room_and_nothing_starting_the_next_one_goes() {
    assert_eq!(admit(0, roomy(), 0), Gate::Open);
}

#[test]
fn up_to_three_start_at_once_and_the_fourth_waits() {
    assert_eq!(admit(2, roomy(), 0), Gate::Open);
    assert_eq!(admit(3, roomy(), 0), Gate::Full);
    assert_eq!(admit(7, roomy(), 0), Gate::Full);
}

#[test]
fn low_available_memory_shuts_the_gate() {
    let low = Some(Memory {
        level: MIN_LEVEL - 1,
        compressor_growth: 0,
        swapouts: None,
    });
    assert_eq!(admit(0, low, 0), Gate::Short);
    let at_the_line = Some(Memory {
        level: MIN_LEVEL,
        compressor_growth: 0,
        swapouts: None,
    });
    assert_eq!(admit(0, at_the_line, 0), Gate::Open);
}

#[test]
fn a_compressor_growing_fast_shuts_the_gate_even_with_room() {
    // 11:36 on 25/11: 3 GB into the compressor in one minute, with 6 GB still "available".
    let growing = Some(Memory {
        level: 40,
        compressor_growth: MAX_GROWTH,
        swapouts: None,
    });
    assert_eq!(admit(0, growing, 0), Gate::Short);
    let slower = Some(Memory {
        level: 40,
        compressor_growth: MAX_GROWTH - 1,
        swapouts: None,
    });
    assert_eq!(admit(0, slower, 0), Gate::Open);
}

#[test]
fn the_pressure_level_is_not_an_input() {
    // A Mac with the swap nearly full says "warn" with 29% available (25/11, 15:45): that is
    // room enough. Memory has no level field to gate on; this test only pins the type.
    let m = Memory {
        level: 29,
        compressor_growth: 0,
        swapouts: None,
    };
    assert_eq!(admit(0, Some(m), 0), Gate::Open);
}

#[test]
fn a_gate_shut_for_a_minute_lets_one_through_when_nothing_is_starting() {
    let low = Some(Memory {
        level: 5,
        compressor_growth: 0,
        swapouts: None,
    });
    assert_eq!(admit(0, low, SHUT_MAX_MS - 1), Gate::Short);
    assert_eq!(admit(0, low, SHUT_MAX_MS), Gate::Open);
    // one at a time: with one still starting, the minute does not open it
    assert_eq!(admit(1, low, SHUT_MAX_MS * 5), Gate::Short);
}

#[test]
fn the_count_cap_holds_even_past_the_minute() {
    let low = Some(Memory {
        level: 5,
        compressor_growth: 0,
        swapouts: None,
    });
    assert_eq!(admit(MAX_STARTING, low, SHUT_MAX_MS * 10), Gate::Full);
}

#[test]
fn unreadable_memory_falls_back_to_the_count_alone() {
    // Linux in the node's tests, or a sysctl that failed: never stuck, never a burst.
    assert_eq!(admit(0, None, 0), Gate::Open);
    assert_eq!(admit(2, None, 0), Gate::Open);
    assert_eq!(admit(3, None, 0), Gate::Full);
}

// --- when a starting session stops counting -------------------------------------------------

#[test]
fn a_session_is_starting_until_its_first_janus_record() {
    assert!(!settled(100, 105, false));
    assert!(settled(100, 105, true));
}

#[test]
fn a_session_with_no_record_stops_counting_after_thirty_seconds() {
    // A Claude Code that never writes a record (no hooks, an old janus-emit) must not hold the
    // queue: past SETTLE_MAX_MS it no longer counts as starting.
    assert!(!settled(100, 100 + SETTLE_MAX_MS - 1, false));
    assert!(settled(100, 100 + SETTLE_MAX_MS, false));
}

#[test]
fn the_daemon_may_shorten_the_thirty_seconds() {
    // `ARGOS_WAVES_SETTLE_MS`, for the daemon's tests, whose fake Claude Code writes no record.
    assert!(!settled_within(100, 100, false, 1_000));
    assert!(settled_within(100, 1_100, false, 1_000));
    assert!(settled_within(100, 100, true, 1_000));
    assert_eq!(
        settled(100, 100 + SETTLE_MAX_MS, false),
        settled_within(100, 100 + SETTLE_MAX_MS, false, SETTLE_MAX_MS)
    );
}

#[test]
fn a_session_born_late_in_a_second_still_waits_the_whole_settle() {
    // Born at 4.990 s, read at 5.000 s: in whole seconds that was a second apart, settled with a
    // one-second wait. In milliseconds it is 10 ms, still starting.
    assert!(!settled_within(4_990, 5_000, false, 1_000));
    assert!(!settled_within(4_990, 5_989, false, 1_000));
    assert!(settled_within(4_990, 5_990, false, 1_000));
}

// --- the order, now the sessao class of the work queue (`argos_core::queue`) -----------------
// A "Retomar todas" asks every row as his, so its order is the waves' order of before.

fn c(key: &str, kind: Kind, last: Option<i64>) -> Ask {
    Ask {
        class: Class::Sessao,
        key: Some(key.into()),
        urgency: Urgency::His,
        kind,
        last,
        back: false,
        called: false,
    }
}

fn waiting(q: &Queue) -> Vec<String> {
    q.view(0)[0]
        .waiting
        .iter()
        .map(|w| w.key.clone().unwrap())
        .collect()
}

fn order(asks: Vec<Ask>) -> Vec<String> {
    let mut q = Queue::default();
    for a in asks {
        q.ask(a, 0);
    }
    waiting(&q)
}

#[test]
fn centrals_first_then_posts_then_fronts_then_the_rest() {
    let v = vec![
        c("rest", Kind::Rest, Some(900)),
        c("front", Kind::Front, Some(100)),
        c("chief", Kind::Post, None),
        c("central", Kind::Central, None),
    ];
    assert_eq!(order(v), ["central", "chief", "front", "rest"]);
}

#[test]
fn a_chief_of_the_start_goes_right_after_the_central() {
    // Review of #238: a chief has no known life, and as a post it went after every post with
    // one. The design puts the chiefs right after the central.
    let v = vec![
        c("occupant", Kind::Post, Some(900)),
        c("rest", Kind::Rest, Some(950)),
        c("chief", Kind::Chief, None),
        c("central", Kind::Central, None),
    ];
    assert_eq!(order(v), ["central", "chief", "occupant", "rest"]);
}

#[test]
fn inside_a_kind_the_most_recent_life_comes_first() {
    let v = vec![
        c("old", Kind::Front, Some(100)),
        c("new", Kind::Front, Some(300)),
        c("mid", Kind::Front, Some(200)),
    ];
    assert_eq!(order(v), ["new", "mid", "old"]);
}

#[test]
fn a_row_with_no_known_last_life_goes_last_in_its_kind() {
    let v = vec![
        c("unknown", Kind::Rest, None),
        c("known", Kind::Rest, Some(1)),
    ];
    assert_eq!(order(v), ["known", "unknown"]);
}

#[test]
fn ties_keep_the_rail_order() {
    let v = vec![
        c("first", Kind::Rest, None),
        c("second", Kind::Rest, None),
        c("third", Kind::Rest, Some(5)),
        c("fourth", Kind::Rest, Some(5)),
    ];
    assert_eq!(order(v), ["third", "fourth", "first", "second"]);
}

// --- the queue ------------------------------------------------------------------------------

fn id(asked: Asked) -> u64 {
    match asked {
        Asked::Waiting(id) | Asked::Joined(id) => id,
    }
}

#[test]
fn the_queue_hands_out_in_order_and_empties() {
    let mut q = Queue::default();
    let b = id(q.ask(c("b", Kind::Front, Some(1)), 0));
    let a = id(q.ask(c("a", Kind::Central, None), 0));
    assert!(q.waiting_key(Class::Sessao, "a").is_some());
    assert_eq!(q.grant_starts(0, None, 0, 0, AWAKE_MAX), vec![a, b]);
    assert_eq!(q.waiting(Class::Sessao), 0);
    assert_eq!(q.waiting_key(Class::Sessao, "a"), None);
}

#[test]
fn his_click_takes_a_row_out_of_the_queue() {
    // "retomar" on a row "na fila" opens it now: the daemon takes it and resumes it at once.
    let mut q = Queue::default();
    let a = id(q.ask(c("a", Kind::Rest, None), 0));
    let b = id(q.ask(c("b", Kind::Rest, None), 0));
    assert_eq!(q.waiting_key(Class::Sessao, "b"), Some(b));
    assert!(q.cancel(b));
    assert!(!q.cancel(b));
    assert_eq!(q.grant_starts(0, None, 0, 0, AWAKE_MAX), vec![a]);
}

#[test]
fn a_second_retomar_todas_adds_nothing_twice() {
    // One Retomar todas per profile arrives in two minutes; the same row never queues twice, and
    // a new one is placed by the order, not at the end.
    let mut q = Queue::default();
    let a = id(q.ask(c("a", Kind::Rest, Some(1)), 0));
    assert_eq!(q.ask(c("a", Kind::Rest, Some(1)), 1), Asked::Joined(a));
    q.ask(c("central", Kind::Central, None), 1);
    assert_eq!(waiting(&q), ["central", "a"]);
}

#[test]
fn a_row_that_left_the_rail_leaves_the_queue() {
    let mut q = Queue::default();
    let gone = id(q.ask(c("gone", Kind::Rest, None), 0));
    let kept = id(q.ask(c("kept", Kind::Rest, None), 0));
    assert_eq!(
        q.retain_waiting(Class::Sessao, |key| key != "gone"),
        vec![gone]
    );
    assert_eq!(q.grant_starts(0, None, 0, 0, AWAKE_MAX), vec![kept]);
}

// --- the swap and the start hooks (the restart of 29/11) ---------------------------------------

#[test]
fn the_restart_constants_are_the_measured_ones() {
    // 512 MiB of 16 KiB pages in ten seconds; the mnemo opening's 15 s.
    assert_eq!(MAX_SWAPOUT, 32_768);
    assert_eq!(MIN_SETTLE_MS, 15_000);
}

#[test]
fn a_swap_storm_shuts_the_gate() {
    // 22:51:3x on 29/11: 56% "available", the compressor shrinking, the swap taking pages.
    let storm = Some(Memory {
        level: 56,
        compressor_growth: 0,
        swapouts: Some(MAX_SWAPOUT),
    });
    assert_eq!(admit(0, storm, 0), Gate::Short);
    let calm = Some(Memory {
        level: 56,
        compressor_growth: 0,
        swapouts: Some(MAX_SWAPOUT - 1),
    });
    assert_eq!(admit(0, calm, 0), Gate::Open);
    // The minute still lets one through, and the count still caps.
    assert_eq!(admit(0, storm, SHUT_MAX_MS), Gate::Open);
    assert_eq!(admit(MAX_STARTING, storm, 0), Gate::Full);
}

#[test]
fn memory_without_swap_leaves_the_gate_as_before() {
    for level in [0, MIN_LEVEL - 1, MIN_LEVEL, 60] {
        for growth in [0, MAX_GROWTH - 1, MAX_GROWTH] {
            let none = Some(Memory {
                level,
                compressor_growth: growth,
                swapouts: None,
            });
            let zero = Some(Memory {
                level,
                compressor_growth: growth,
                swapouts: Some(0),
            });
            assert_eq!(admit(0, none, 0), admit(0, zero, 0), "{level} {growth}");
        }
    }
}

#[test]
fn the_start_record_alone_does_not_settle() {
    // The record of the start comes before the mnemo opening is done (22:50:46-51:01 on 29/11).
    assert!(!settled_by(0, 5_000, Record::Start, SETTLE_MAX_MS));
    assert!(!settled_by(
        0,
        MIN_SETTLE_MS - 1,
        Record::Start,
        SETTLE_MAX_MS
    ));
    assert!(settled_by(0, MIN_SETTLE_MS, Record::Start, SETTLE_MAX_MS));
    // A record past the start: the hooks are done.
    assert!(settled_by(0, 2_000, Record::Past, SETTLE_MAX_MS));
    assert!(settled_by(0, 0, Record::Past, SETTLE_MAX_MS));
    // No record: the ceiling, as before.
    assert!(!settled_by(0, MIN_SETTLE_MS, Record::None, SETTLE_MAX_MS));
    assert!(settled_by(0, SETTLE_MAX_MS, Record::None, SETTLE_MAX_MS));
    // The daemon's shorter ceiling (its tests) caps the start's wait too.
    assert!(settled_by(0, 1_000, Record::Start, 1_000));
    assert!(settled_by(0, 1_000, Record::None, 1_000));
}

#[test]
fn resume_all_takes_the_rows_of_the_last_restart_and_the_older_ones_only_when_asked() {
    // 01/12, 23:04: a Retomar todas put 31 rows of older restarts into the queue.
    assert!(resume_all_takes(true, false));
    assert!(!resume_all_takes(false, false));
    assert!(resume_all_takes(false, true));
    assert!(resume_all_takes(true, true));
}

#[test]
fn a_note_brings_the_older_rows_only_while_they_are_the_rows_it_counted() {
    let keys = |k: &[&str]| k.iter().map(|k| k.to_string()).collect::<Vec<_>>();
    let offer = OlderOffer {
        id: "1700000000000-1".into(),
        profile: Some("estudio".into()),
        keys: keys(&["a", "b"]),
    };
    assert!(older_answers(
        Some(&offer),
        "1700000000000-1",
        Some("estudio"),
        &keys(&["a", "b"])
    ));
    // A note of another life of argosd: the new one keeps no offer, or another.
    assert!(!older_answers(
        None,
        "1700000000000-1",
        Some("estudio"),
        &keys(&["a", "b"])
    ));
    assert!(!older_answers(
        Some(&offer),
        "1700000000000-2",
        Some("estudio"),
        &keys(&["a", "b"])
    ));
    // Of another profile, or of all of them.
    assert!(!older_answers(
        Some(&offer),
        "1700000000000-1",
        Some("outro"),
        &keys(&["a", "b"])
    ));
    assert!(!older_answers(
        Some(&offer),
        "1700000000000-1",
        None,
        &keys(&["a", "b"])
    ));
    // A row of this life closed since, or one of them opened or left the rail.
    assert!(!older_answers(
        Some(&offer),
        "1700000000000-1",
        Some("estudio"),
        &keys(&["a", "b", "c"])
    ));
    assert!(!older_answers(
        Some(&offer),
        "1700000000000-1",
        Some("estudio"),
        &keys(&["a"])
    ));
}
