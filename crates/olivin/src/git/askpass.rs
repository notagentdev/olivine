//! The password dialog: while a run of Git may reach a remote, the app listens for the questions of its own program
//! started as `GIT_ASKPASS` or `SSH_ASKPASS` (`root::git_askpass`) and asks the user. A password stays in memory for the
//! run; "Remember" hands it to Git's credential helper afterwards. Olivine writes it nowhere and prints it nowhere.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use gpui::{AppContext, Context, Task};
use olivin_vault::{Ask, AskKind, AskServer, Credential, Git};

use super::dialog::GitDialog;
use super::{Purpose, Workspace};

#[derive(Default)]
pub(in super::super) struct Asks {
    server: Option<Arc<AskServer>>,
    poll: Option<Task<()>>,
    /// The answers of the running run, for "Remember".
    url: Option<String>,
    username: Option<String>,
    password: Option<String>,
    remember: bool,
}

/// Hands a password of a run that ended well to Git's credential helper (`remember`), or takes it back from it.
/// The error is why it could not be remembered; a passphrase has no address and never goes to Git.
pub(super) fn hand_over(
    git: &Git,
    url: Option<String>,
    username: Option<String>,
    password: String,
    remember: bool,
) -> Result<(), String> {
    let account = url.and_then(|url| {
        let username = username.or_else(|| user_of(&url).map(str::to_owned))?;
        Some((url, username))
    });
    let result = match account {
        Some((url, username)) => {
            git.credential(&Credential { url, username, password }, remember).map_err(|error| error.to_string())
        }
        None => Err("Git's credential helper keeps only a password for a web address and a user name".to_owned()),
    };
    if remember { result } else { Ok(()) }
}

/// The address of a question, when it is one: a passphrase question quotes the path of the key.
pub(super) fn address(ask: &Ask) -> Option<String> {
    ask.url().filter(|url| url.contains("://")).map(str::to_owned)
}

/// The user name in an address, `me` of `https://me@host`.
fn user_of(url: &str) -> Option<&str> {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let (user, _) = rest.split_once('@')?;
    Some(user.split_once(':').map_or(user, |(user, _)| user))
}

impl Workspace {
    /// Listens for the questions of a run that starts now; the environment the run gets.
    pub(super) fn start_git_asks(&mut self, cx: &mut Context<Self>) -> Vec<(String, String)> {
        let server = match &self.git.asks.server {
            Some(server) => server.clone(),
            None => match AskServer::start() {
                Ok(server) => Arc::new(server),
                Err(error) => {
                    self.report(format!("Git: no password dialog: {error}"), cx);
                    return Vec::new();
                }
            },
        };
        self.git.asks.server = Some(server.clone());
        let Some(env) = std::env::current_exe().ok().and_then(|program| server.env(&program).ok()) else {
            return Vec::new();
        };
        let window = self.window;
        self.git.asks.poll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let listening = server.clone();
                let ask = cx.background_executor().spawn(async move { listening.next() }).await;
                let shown = window.update(cx, |_, window, cx| {
                    this.update(cx, |this, cx| {
                        if let Some(ask) = ask {
                            this.show_git_ask(ask, window, cx);
                        }
                        this.git.busy || matches!(this.git.dialog, Some((_, Purpose::Ask(_))))
                    })
                });
                if !matches!(shown, Ok(Ok(true))) {
                    break;
                }
            }
        }));
        env
    }

    fn show_git_ask(&mut self, ask: Ask, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let secret = ask.kind == AskKind::Secret;
        let prompt = ask.prompt.clone();
        let dialog = cx.new(|cx| {
            let dialog =
                GitDialog::new("Git asks", vec!["Cancel", "OK"], cx).detail(prompt).field(String::new(), secret, cx);
            if secret { dialog.remember() } else { dialog }
        });
        self.show_git_dialog(dialog, Purpose::Ask(ask), window, cx);
    }

    pub(super) fn answer_git_ask(&mut self, ask: Ask, answer: Option<String>, remember: bool) {
        if let Some(answer) = &answer {
            match ask.kind {
                AskKind::Secret => {
                    self.git.asks.url = address(&ask);
                    self.git.asks.password = Some(answer.clone());
                    self.git.asks.remember = remember;
                }
                AskKind::Name if ask.prompt.to_lowercase().starts_with("username") => {
                    self.git.asks.username = Some(answer.clone());
                }
                AskKind::Name => {}
            }
        }
        ask.answer(answer.as_deref());
    }

    /// The run ended: after a success a password the user gave goes to Git's credential helper when "Remember" was on,
    /// and is taken back from it when it was off. Then it is forgotten.
    pub(in super::super) fn end_git_asks(&mut self, root: &Path, success: bool, cx: &mut Context<Self>) {
        let asks = &mut self.git.asks;
        asks.poll = None;
        let (url, username, password) = (asks.url.take(), asks.username.take(), asks.password.take());
        let remember = std::mem::take(&mut asks.remember);
        let Some(password) = password.filter(|_| success) else { return };
        let git = Git::new(root);
        let handed = cx.background_executor().spawn(async move { hand_over(&git, url, username, password, remember) });
        cx.spawn(async move |this, cx| {
            if let Err(error) = handed.await {
                this.update(cx, |this, cx| this.report(format!("Git: the password was not remembered: {error}"), cx))
                    .ok();
            }
        })
        .detach();
    }

    #[cfg(test)]
    pub(in super::super) fn git_ask_env_for_test(&mut self, cx: &mut Context<Self>) -> Vec<(String, String)> {
        self.git.busy = true;
        self.start_git_asks(cx)
    }

    #[cfg(test)]
    pub(in super::super) fn git_remembered_for_test(&self) -> (Option<String>, bool) {
        (self.git.asks.username.clone(), self.git.asks.remember)
    }
}

#[cfg(test)]
#[test]
fn the_user_of_an_address() {
    assert_eq!(user_of("https://me@host/x"), Some("me"));
    assert_eq!(user_of("https://me:pw@host"), Some("me"));
    assert_eq!(user_of("https://host"), None);
}
