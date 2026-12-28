// Ported from NotTerm (MIT), crates/notterm-terminal/src/pty_manager.rs.

use std::io::{ErrorKind, Read, Write};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use async_channel::Sender;
use parking_lot::Mutex;
use portable_pty::{CommandBuilder, PtySize, native_pty_system};

use crate::TerminalError;
use crate::backend::{LocalBackend, PtyState};

pub(crate) fn spawn(
    command: CommandBuilder,
    size: PtySize,
    mut output: impl FnMut(&[u8], &Sender<Vec<u8>>) + Send + 'static,
    exited: impl FnOnce(Option<i32>) + Send + 'static,
) -> Result<LocalBackend, TerminalError> {
    let pair = native_pty_system().openpty(size).map_err(spawn_error)?;
    let mut reader = pair.master.try_clone_reader().map_err(spawn_error)?;
    let mut writer = pair.master.take_writer().map_err(spawn_error)?;
    let (input, writes) = async_channel::unbounded::<Vec<u8>>();
    let (drained, drain) = mpsc::channel();

    thread::Builder::new()
        .name("terminal-input".into())
        .spawn(move || {
            while let Ok(bytes) = writes.recv_blocking() {
                if writer.write_all(&bytes).and_then(|()| writer.flush()).is_err() {
                    break;
                }
            }
            writes.close();
        })
        .map_err(spawn_error)?;

    let reply_input = input.clone();
    thread::Builder::new()
        .name("terminal-output".into())
        .spawn(move || {
            let mut buffer = [0; 8192];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => {
                        if let Some(bytes) = buffer.get(..n) {
                            output(bytes, &reply_input);
                        }
                    }
                    Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            let _ = drained.send(());
        })
        .map_err(spawn_error)?;

    let child = match pair.slave.spawn_command(command) {
        Ok(child) => child,
        Err(error) => {
            input.close();
            return Err(spawn_error(error));
        }
    };
    drop(pair.slave);
    let state = Arc::new(Mutex::new(PtyState {
        master: Some(pair.master),
        child: Some((child.process_id(), child.clone_killer())),
    }));
    let backend = LocalBackend { state: state.clone(), input: input.clone(), client_only: false };

    // Keep ownership recoverable if creating the wait thread fails. Its
    // blocking wait never holds the lock used by kill or resize.
    let child = Arc::new(Mutex::new(child));
    let waiter_child = child.clone();
    let waiter = thread::Builder::new().name("terminal-exit".into()).spawn(move || {
        let code = waiter_child
            .lock()
            .wait()
            .ok()
            .and_then(|status| status.signal().is_none().then(|| i32::try_from(status.exit_code()).ok()).flatten());
        let master = {
            let mut state = state.lock();
            state.child = None;
            state.master.take()
        };
        input.close();
        // ConPTY requires closing the pseudo-console to let its output pipe
        // reach EOF. Do not close it with the state locked: it may flush output.
        drop(master);
        // Usually the reader finishes first. A background process can keep
        // the slave open after the shell exits; do not make Exit depend on it.
        let _ = drain.recv_timeout(Duration::from_millis(300));
        exited(code);
    });
    if let Err(error) = waiter {
        backend.kill();
        let _ = child.lock().wait();
        return Err(spawn_error(error));
    }
    Ok(backend)
}

fn spawn_error(error: impl std::fmt::Display) -> TerminalError {
    TerminalError::Spawn(error.to_string())
}
