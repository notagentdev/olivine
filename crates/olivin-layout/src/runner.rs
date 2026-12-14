use std::io;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use olivin_core::Vec2;

use crate::{LayoutParams, Simulation};

/// Simulation steps per second while the layout is moving.
const STEPS_PER_SECOND: u32 = 120;

/// The layout at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    /// One position per node, in node order.
    pub positions: Vec<Vec2>,
    /// The layout has come to rest; no new snapshot follows until something
    /// reheats it.
    pub settled: bool,
    /// Increases with every simulation step.
    pub generation: u64,
}

enum Command {
    Pin(u32, Vec2),
    Unpin(u32),
    Reheat(f32),
    SetParams(LayoutParams),
    Replace(Simulation),
}

/// A simulation running on its own thread.
///
/// The thread steps at a fixed rate while the layout moves and sleeps without
/// using CPU once it has settled. Dropping the handle stops the thread.
pub struct LayoutHandle {
    commands: Sender<Command>,
    latest: Arc<Mutex<Arc<Snapshot>>>,
}

impl LayoutHandle {
    /// Starts stepping `simulation` in the background.
    pub fn spawn(simulation: Simulation) -> io::Result<Self> {
        let (commands, receiver) = mpsc::channel();
        let latest = Arc::new(Mutex::new(Arc::new(snapshot_of(&simulation, 0))));
        let published = latest.clone();
        thread::Builder::new().name("olivin-layout".into()).spawn(move || run(simulation, receiver, published))?;
        Ok(Self { commands, latest })
    }

    /// The most recent layout. Cheap: clones an `Arc`.
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.latest.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Holds `node` at `position`, e.g. while the user drags it.
    pub fn pin(&self, node: u32, position: Vec2) {
        self.send(Command::Pin(node, position));
    }

    pub fn unpin(&self, node: u32) {
        self.send(Command::Unpin(node));
    }

    /// Makes the layout move again, see [`Simulation::reheat`].
    pub fn reheat(&self, alpha: f32) {
        self.send(Command::Reheat(alpha));
    }

    pub fn set_params(&self, params: LayoutParams) {
        self.send(Command::SetParams(params));
    }

    /// Continues with a different graph. Build `simulation` with
    /// [`Simulation::with_positions`] to keep nodes where they are.
    pub fn replace(&self, simulation: Simulation) {
        self.send(Command::Replace(simulation));
    }

    fn send(&self, command: Command) {
        // The thread only ends when this handle is dropped, so a failed send
        // cannot happen while `self` is alive; nothing to report.
        let _ = self.commands.send(command);
    }
}

fn snapshot_of(simulation: &Simulation, generation: u64) -> Snapshot {
    Snapshot { positions: simulation.positions().to_vec(), settled: simulation.is_settled(), generation }
}

fn run(mut simulation: Simulation, commands: Receiver<Command>, latest: Arc<Mutex<Arc<Snapshot>>>) {
    let step_time = Duration::from_secs(1) / STEPS_PER_SECOND;
    let mut generation = 0;
    loop {
        if simulation.is_settled() {
            // Nothing moves: wait for the next command instead of spinning.
            match commands.recv() {
                Ok(command) => apply(&mut simulation, command),
                Err(_) => return,
            }
        }
        loop {
            match commands.try_recv() {
                Ok(command) => apply(&mut simulation, command),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }

        let started = Instant::now();
        simulation.step();
        generation += 1;
        let snapshot = Arc::new(snapshot_of(&simulation, generation));
        *latest.lock().unwrap_or_else(PoisonError::into_inner) = snapshot;
        thread::sleep(step_time.saturating_sub(started.elapsed()));
    }
}

fn apply(simulation: &mut Simulation, command: Command) {
    match command {
        Command::Pin(node, position) => {
            simulation.pin(node, position);
            // A pinned node that moved must show up even in a settled layout.
            simulation.reheat(0.05);
        }
        Command::Unpin(node) => simulation.unpin(node),
        Command::Reheat(alpha) => simulation.reheat(alpha),
        Command::SetParams(params) => {
            simulation.set_params(params);
            simulation.reheat(0.3);
        }
        Command::Replace(replacement) => *simulation = replacement,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_until(handle: &LayoutHandle, done: impl Fn(&Snapshot) -> bool) -> Arc<Snapshot> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let snapshot = handle.snapshot();
            if done(&snapshot) {
                return snapshot;
            }
            assert!(Instant::now() < deadline, "timed out, last snapshot: {snapshot:?}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn runs_settles_and_wakes_up_again() {
        let params = LayoutParams { alpha_decay: 0.2, ..LayoutParams::default() };
        let handle = LayoutHandle::spawn(Simulation::new(3, &[(0, 1)], params)).unwrap();
        assert_eq!(handle.snapshot().positions.len(), 3);

        let settled = wait_until(&handle, |s| s.settled);
        assert!(settled.generation > 0);

        let target = Vec2::new(300.0, 300.0);
        handle.pin(2, target);
        let moved = wait_until(&handle, |s| s.generation > settled.generation && s.settled);
        assert_eq!(moved.positions[2], target);

        handle.reheat(0.5);
        let resumed = wait_until(&handle, |s| s.generation > moved.generation && s.settled);
        assert_eq!(resumed.positions[2], target);

        handle.replace(Simulation::new(5, &[], params));
        wait_until(&handle, |s| s.positions.len() == 5);
    }
}
