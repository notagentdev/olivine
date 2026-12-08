//! Where a frame of the editor spends its time, for the benchmarks.
//!
//! `layout` measures each stage of a frame with `timed!`, which outside a test
//! is the bare expression. The counters live here, and the benchmarks read them
//! with [`take`] and print them with [`report`].

use std::sync::atomic::{AtomicU64, Ordering};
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
    "patches",
    "rects",
    "text",
    "blocks",
];

static COUNTERS: [AtomicU64; SLOTS.len()] = [const { AtomicU64::new(0) }; SLOTS.len()];

/// Adds the time `slot` took to its counter.
pub fn add(slot: &str, elapsed: Duration) {
    let Some(counter) = SLOTS.iter().position(|name| *name == slot).and_then(|index| COUNTERS.get(index)) else {
        return;
    };
    counter.fetch_add(u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX), Ordering::Relaxed);
}

/// Adds the time since `start` to `slot`.
pub fn span(slot: &str, start: &std::time::Instant) {
    add(slot, start.elapsed());
}

/// The time of every stage since the last call, and starts the counts again.
pub fn take() -> Vec<(&'static str, Duration)> {
    SLOTS
        .iter()
        .zip(COUNTERS.iter())
        .map(|(name, counter)| (*name, Duration::from_nanos(counter.swap(0, Ordering::Relaxed))))
        .collect()
}

/// The time of stage `slot` in what [`take`] returned.
pub fn of(taken: &[(&str, Duration)], slot: &str) -> Duration {
    taken.iter().find(|(name, _)| *name == slot).map_or(Duration::ZERO, |(_, time)| *time)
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
