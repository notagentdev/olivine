//! A local shell and its terminal grid, independent of any windowing toolkit.

mod backend;
pub mod input;
mod links;
pub mod osc_colors;
mod pty_manager;
mod shell_config;
mod terminal;

pub use alacritty_terminal;
pub use links::DetectedLink;
pub use terminal::{SpawnOptions, Terminal, TerminalError, TerminalEvent, TerminalSize, ZedEventListener};

#[cfg(test)]
mod terminal_tests;
