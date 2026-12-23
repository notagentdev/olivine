//! Where a frame of the editor spends its time, for the benchmarks.
//!
//! `layout` measures each stage of a frame with `timed!`, which outside a test
//! is the bare expression. The counters live here, and the benchmarks read them
//! with [`take`] and print them with [`report`].

use std::cell::RefCell;
use std::time::Duration;

/// The stages of a frame, by the names `timed!` adds to.
pub const SLOTS: &[&str] = &[
    "syntax",
    "draw",
    "own",
    "display",
    "shape",
    "runs",
    "paint_text",
    "bands",
    "bars",
    "label",
    "patches",
    "rects",
    "text",
    "blocks",
];

// The tests run side by side, so each thread counts its own frame.
thread_local! {
    static COUNTERS: RefCell<[Duration; SLOTS.len()]> = const { RefCell::new([Duration::ZERO; SLOTS.len()]) };
    static CALLS: RefCell<[u64; SLOTS.len()]> = const { RefCell::new([0; SLOTS.len()]) };
}

/// Adds the time `slot` took to its counter, and counts the call.
pub fn add(slot: &str, elapsed: Duration) {
    let Some(index) = SLOTS.iter().position(|name| *name == slot) else {
        return;
    };
    COUNTERS.with_borrow_mut(|counters| {
        if let Some(counter) = counters.get_mut(index) {
            *counter += elapsed;
        }
    });
    CALLS.with_borrow_mut(|calls| {
        if let Some(calls) = calls.get_mut(index) {
            *calls += 1;
        }
    });
}

/// Adds the time since `start` to `slot`.
pub fn span(slot: &str, start: &std::time::Instant) {
    add(slot, start.elapsed());
}

/// The time of every stage since the last call, and starts the counts again.
pub fn take() -> Vec<(&'static str, Duration)> {
    let counters = COUNTERS.with_borrow_mut(std::mem::take);
    CALLS.with_borrow_mut(|calls| *calls = [0; SLOTS.len()]);
    SLOTS.iter().copied().zip(counters).collect()
}

/// How often stage `slot` ran since the last [`take`].
pub fn count(slot: &str) -> u64 {
    let Some(index) = SLOTS.iter().position(|name| *name == slot) else {
        return 0;
    };
    CALLS.with_borrow(|calls| calls.get(index).copied().unwrap_or(0))
}

/// The time of stage `slot` in what [`take`] returned.
pub fn of(taken: &[(&str, Duration)], slot: &str) -> Duration {
    taken.iter().find(|(name, _)| *name == slot).map_or(Duration::ZERO, |(_, time)| *time)
}

#[test]
fn taking_the_frame_totals_each_stage_and_resets_times_and_calls() {
    take();
    add("draw", Duration::from_millis(2));
    add("shape", Duration::from_millis(4));
    add("draw", Duration::from_millis(1));
    add("unknown", Duration::from_secs(1));
    assert_eq!(count("draw"), 2);
    assert_eq!(count("unknown"), 0);
    let frame = take();
    assert_eq!(of(&frame, "draw"), Duration::from_millis(3));
    assert_eq!(of(&frame, "shape"), Duration::from_millis(4));
    assert_eq!(of(&frame, "unknown"), Duration::ZERO);
    assert_eq!(count("draw"), 0);
    assert!(take().iter().all(|(_, elapsed)| elapsed.is_zero()));
}

/// Prints every stage of `taken`, the slowest first.
pub fn report(label: &str, taken: &[(&str, Duration)]) {
    let total: Duration = taken.iter().map(|(_, time)| *time).sum();
    let mut rows = taken.to_vec();
    rows.sort_by_key(|(_, time)| std::cmp::Reverse(*time));
    println!("editor: {label}, {total:?} in the stages below");
    for (name, time) in rows.into_iter().filter(|(_, time)| !time.is_zero()) {
        println!("    {name:<10} {time:?}");
    }
}
