//! Force-directed graph layout.
//!
//! [`Simulation`] is the model: deterministic, single-threaded, one
//! [`Simulation::step`] per tick. [`LayoutHandle`] runs a simulation on its
//! own thread and publishes position snapshots, so a view never waits for
//! physics.
//!
//! The forces follow d3-force: nodes repel each other, linked nodes are pulled
//! towards a rest distance, everything is pulled gently to the origin, and
//! `alpha` cools the motion down until the layout rests. Repulsion is
//! approximated with a Barnes-Hut quadtree, see [`LayoutParams::theta`].

mod runner;
mod simulation;

pub use runner::{LayoutHandle, Snapshot};
pub use simulation::{LayoutParams, Simulation};
