//! A local shell and its terminal grid, independent of any windowing toolkit.

pub mod agent;
mod backend;
pub mod input;
mod links;
pub mod osc_colors;
mod processes;
mod pty_manager;
mod recorder;
mod search;
mod session;
mod shell_config;
mod snapshot;
mod terminal;

pub use alacritty_terminal;
pub use links::DetectedLink;
pub use recorder::RESTORED_MARK;
pub use search::{SearchMatch, SearchOptions};
pub use session::{Session, SessionKind, SessionProgram, prepare_sessions, remove_stale_sockets};
pub use snapshot::clear as forget_output;
pub use terminal::{Keep, SpawnOptions, Terminal, TerminalError, TerminalEvent, TerminalSize, ZedEventListener};

#[cfg(test)]
mod restore_tests;
#[cfg(test)]
mod terminal_tests;
