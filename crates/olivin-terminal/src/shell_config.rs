// Ported from NotTerm (MIT), crates/notterm-terminal/src/shell_config.rs.

use std::env;
use std::path::Path;

use portable_pty::CommandBuilder;

use crate::{SpawnOptions, TerminalError};

pub(crate) fn build_command(options: &SpawnOptions) -> Result<CommandBuilder, TerminalError> {
    if !options.cwd.is_dir() {
        return Err(TerminalError::Spawn(format!("Not a directory: {}", options.cwd.display())));
    }

    let mut command = CommandBuilder::new_default_prog();
    // The default builder supplies the user's shell and its login behavior. A
    // program (or arguments) explicitly requested by the caller takes priority.
    if let Some(program) = &options.program {
        command.get_argv_mut().push(program.into());
    } else if !options.args.is_empty() {
        let shell = command.get_shell();
        command.get_argv_mut().push(shell.into());
    }
    command.get_argv_mut().extend(options.args.iter().map(Into::into));
    command.cwd(&options.cwd);

    // A terminal opened from inside NotMux is not another NotMux pane. Do
    // not inherit the pane's identity, shell integration, or agent shims.
    // Nor is it inside the multiplexer the app was started from: a new session would be refused.
    for key in ["TMUX", "TMUX_PANE", "STY", "WINDOW"] {
        command.env_remove(key);
    }
    for (key, _) in env::vars_os() {
        if key.to_string_lossy().starts_with("NOTMUX") {
            command.env_remove(key);
        }
    }
    if let Some(dir) = env::var_os("ZDOTDIR")
        && is_notmux_integration_dir(Path::new(&dir))
    {
        command.env_remove("ZDOTDIR");
        if let Some(original) = env::var_os("NOTMUX_REAL_ZDOTDIR")
            && !original.is_empty()
            && !is_notmux_integration_dir(Path::new(&original))
        {
            command.env("ZDOTDIR", original);
        }
    }
    if let Some(path) = env::var_os("PATH")
        && let Ok(path) = env::join_paths(env::split_paths(&path).filter(|dir| !is_notmux_integration_dir(dir)))
    {
        command.env("PATH", path);
    }
    #[cfg(unix)]
    if command.get_env("LANG").is_none() {
        command.env("LANG", "en_US.UTF-8");
    }
    for (key, value) in &options.env {
        command.env(key, value);
    }
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    command.env("TERM_PROGRAM", "Olivine");
    Ok(command)
}

/// The shell a session is started with when none is configured.
pub(crate) fn user_shell() -> String {
    CommandBuilder::new_default_prog().get_shell()
}

fn is_notmux_integration_dir(dir: &Path) -> bool {
    let leaf = dir.file_name().is_some_and(|name| name == "shims" || name == "shell");
    let in_notmux = dir.parent().is_some_and(|parent| {
        parent.file_name().is_some_and(|name| name == "notmux")
            || env::var_os("NOTMUX_CONFIG_DIR").is_some_and(|config| parent == Path::new(&config))
    });
    (leaf && in_notmux) || dir.to_string_lossy().contains("notmux-shims")
}
