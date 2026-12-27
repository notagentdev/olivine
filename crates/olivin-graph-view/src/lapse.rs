//! The time-lapse: the graph grows in the order in which its files were made.
//!
//! Every node has a time at which it comes in (the creation time of its file; a node that
//! is no file, such as a tag, comes with the first node that links to it). A link comes
//! in when both of its ends are there. The layout is the one of the whole graph, so a node
//! comes in at the place the layout gives it. Contract: `docs/contracts.md`, "Stage 26".

use std::{
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use super::Scene;

/// How long the whole span of time takes to play at speed 1.0.
const SECONDS_AT_SPEED_ONE: f64 = 30.0;
/// The longest time one step of the clock counts: a window that was not drawn for a while
/// does not jump ahead when it is drawn again.
pub(crate) const LONGEST_STEP: Duration = Duration::from_millis(250);
/// A node grows to its size over this share of the span, from [`FIRST_SCALE`].
const GROW_SHARE: f64 = 1.0 / 60.0;
const FIRST_SCALE: f32 = 0.25;

/// The speeds the bar offers; any positive number is taken by `set_time_lapse_speed`.
pub const TIME_LAPSE_SPEEDS: [f32; 5] = [0.5, 1.0, 2.0, 4.0, 8.0];

/// Where a time-lapse stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeLapse {
    /// The time of the first node to come in, and of the last.
    pub start: SystemTime,
    pub end: SystemTime,
    /// The time the graph shows: the nodes made up to it are there.
    pub now: SystemTime,
    /// How far along the span `now` is: 0.0 to 1.0.
    pub fraction: f32,
    pub playing: bool,
    /// 1.0 plays the whole span in 30 seconds.
    pub speed: f32,
    /// How many nodes and links are there now, and how many the graph has.
    pub nodes: usize,
    pub links: usize,
    pub total_nodes: usize,
    pub total_links: usize,
}

/// What one frame draws: which nodes and links are there, and how far each node has grown.
pub(crate) struct LapseFrame {
    /// Per node: 0.0 while it is not there, else the share of its size.
    scale: Vec<f32>,
    /// The links that are there, in document order and best first.
    pub(crate) slots: Vec<u32>,
    pub(crate) rank: Vec<u32>,
    /// The nodes that are there, in the order labels are given out.
    pub(crate) labels: Vec<u32>,
    nodes: usize,
}

impl LapseFrame {
    /// How much of its size the node has: 0.0 when it is not there.
    pub(crate) fn scale(&self, node: usize) -> f32 {
        self.scale.get(node).copied().unwrap_or(0.0)
    }

    pub(crate) fn is_there(&self, node: usize) -> bool {
        self.scale(node) > 0.0
    }
}

pub(crate) struct Lapse {
    /// The time of each node that has one, by id, in seconds since 1970.
    times: HashMap<String, f64>,
    /// When each node of the scene comes in.
    appear: Vec<f64>,
    start: f64,
    end: f64,
    now: f64,
    pub(crate) playing: bool,
    speed: f32,
    /// When the clock was last read while playing.
    last: Option<Instant>,
    pub(crate) frame: Rc<LapseFrame>,
    links: usize,
}

fn seconds(time: SystemTime) -> f64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => after.as_secs_f64(),
        Err(before) => -before.duration().as_secs_f64(),
    }
}

fn system_time(seconds: f64) -> SystemTime {
    let span = Duration::try_from_secs_f64(seconds.abs()).unwrap_or_default();
    if seconds >= 0.0 { UNIX_EPOCH + span } else { UNIX_EPOCH - span }
}

impl Lapse {
    pub(crate) fn new(times: HashMap<String, SystemTime>, scene: &Scene) -> Self {
        let mut lapse = Self {
            times: times.into_iter().map(|(id, time)| (id, seconds(time))).collect(),
            appear: Vec::new(),
            start: 0.0,
            end: 0.0,
            now: 0.0,
            playing: false,
            speed: 1.0,
            last: None,
            frame: Rc::new(LapseFrame {
                scale: Vec::new(),
                slots: Vec::new(),
                rank: Vec::new(),
                labels: Vec::new(),
                nodes: 0,
            }),
            links: 0,
        };
        lapse.arrange(scene);
        lapse.now = lapse.start;
        lapse.rebuild(scene);
        lapse
    }

    /// Works out when each node of `scene` comes in. A node without a time of its own comes
    /// with the first of the nodes it is linked to that has one, and one without such a
    /// neighbour is there from the start.
    pub(crate) fn arrange(&mut self, scene: &Scene) {
        let own: Vec<Option<f64>> = scene.ids.iter().map(|id| self.times.get(id).copied()).collect();
        let mut appear: Vec<Option<f64>> = Vec::with_capacity(own.len());
        for (node, time) in own.iter().enumerate() {
            appear.push(time.or_else(|| {
                scene
                    .neighbours_of(node as u32)
                    .iter()
                    .filter_map(|&neighbour| own.get(neighbour as usize).copied().flatten())
                    .min_by(f64::total_cmp)
            }));
        }
        let known = appear.iter().flatten().copied();
        self.start = known.clone().min_by(f64::total_cmp).unwrap_or(0.0);
        self.end = known.max_by(f64::total_cmp).unwrap_or(self.start);
        self.appear = appear.into_iter().map(|time| time.unwrap_or(self.start)).collect();
        self.now = self.now.clamp(self.start, self.end);
    }

    /// Works out the frame for the time `now`.
    pub(crate) fn rebuild(&mut self, scene: &Scene) {
        let grow = ((self.end - self.start) * GROW_SHARE).max(f64::MIN_POSITIVE);
        let scale: Vec<f32> =
            self.appear
                .iter()
                .map(|&appear| {
                    if appear > self.now { 0.0 } else { (((self.now - appear) / grow) as f32).clamp(FIRST_SCALE, 1.0) }
                })
                .collect();
        let there = |node: u32| scale.get(node as usize).is_some_and(|&scale| scale > 0.0);
        let linked = |slot: &&u32| {
            scene.edges.get(**slot as usize).is_some_and(|&(source, target)| there(source) && there(target))
        };
        let slots: Vec<u32> = scene.slots.iter().filter(linked).copied().collect();
        let rank: Vec<u32> = scene.edge_rank.iter().filter(linked).copied().collect();
        let labels: Vec<u32> = scene.label_order.iter().copied().filter(|&node| there(node)).collect();
        self.links = slots.len();
        let nodes = labels.len();
        self.frame = Rc::new(LapseFrame { scale, slots, rank, labels, nodes });
    }

    pub(crate) fn state(&self, scene: &Scene) -> TimeLapse {
        let span = self.end - self.start;
        TimeLapse {
            start: system_time(self.start),
            end: system_time(self.end),
            now: system_time(self.now),
            fraction: if span > 0.0 { (((self.now - self.start) / span) as f32).clamp(0.0, 1.0) } else { 1.0 },
            playing: self.playing,
            speed: self.speed,
            nodes: self.frame.nodes,
            links: self.links,
            total_nodes: scene.len(),
            total_links: scene.edges.len(),
        }
    }

    pub(crate) fn at_end(&self) -> bool {
        self.now >= self.end
    }

    /// Starts or stops the clock. Starting at the end plays from the start.
    pub(crate) fn set_playing(&mut self, playing: bool, now: Instant, scene: &Scene) {
        if playing && self.at_end() {
            self.now = self.start;
            self.rebuild(scene);
        }
        self.playing = playing;
        self.last = playing.then_some(now);
    }

    pub(crate) fn set_speed(&mut self, speed: f32) {
        self.speed = if speed.is_finite() && speed > 0.0 { speed } else { 1.0 };
    }

    /// Shows the time `fraction` of the way along the span.
    pub(crate) fn seek(&mut self, fraction: f32, now: Instant, scene: &Scene) {
        let fraction = if fraction.is_nan() { 0.0 } else { f64::from(fraction).clamp(0.0, 1.0) };
        self.now = self.start + (self.end - self.start) * fraction;
        self.last = self.playing.then_some(now);
        if self.playing && self.at_end() {
            self.playing = false;
        }
        self.rebuild(scene);
    }

    /// Moves the time on by what the clock says passed since it was last read.
    pub(crate) fn tick(&mut self, now: Instant, scene: &Scene) -> bool {
        if !self.playing {
            return false;
        }
        let passed = self.last.map_or(Duration::ZERO, |last| now.saturating_duration_since(last).min(LONGEST_STEP));
        self.last = Some(now);
        self.advance(passed, scene);
        true
    }

    /// Plays `passed` of real time.
    pub(crate) fn advance(&mut self, passed: Duration, scene: &Scene) {
        let along = passed.as_secs_f64() * f64::from(self.speed) / SECONDS_AT_SPEED_ONE;
        self.now = (self.now + (self.end - self.start) * along).min(self.end);
        if self.at_end() {
            self.playing = false;
            self.last = None;
        }
        self.rebuild(scene);
    }
}
