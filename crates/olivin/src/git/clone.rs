//! "Clone a repository", on the start screen and in the palette: an address and a folder, with progress and "Cancel";
//! the vault opens when it is done. A password Git asks for is asked in the dialog itself.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    Context, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, PathPromptOptions, Render, Task, Window, div,
    prelude::*, px,
};
use olivin_editor::Editor;
use olivin_ui::{FONT_UI_MEDIUM, FONT_UI_SMALL, FONT_UI_SMALLER, RADIUS_L, RADIUS_S, theme};
use olivin_vault::{Ask, AskKind, AskServer, CloneProgress, Git, GitError};

use super::askpass::{address, hand_over};
use crate::{modal, named};

pub(crate) enum CloneEvent {
    /// The clone is done in this folder.
    Done(PathBuf),
    Close,
}

type Outcome = Arc<Mutex<Option<Result<(), GitError>>>>;

pub(crate) struct CloneDialog {
    url: Entity<Editor>,
    folder: Entity<Editor>,
    progress: Arc<Mutex<Option<CloneProgress>>>,
    error: Option<String>,
    /// Set while a clone runs; storing `true` stops it.
    cancel: Option<Arc<AtomicBool>>,
    ask: Option<(Ask, Entity<Editor>)>,
    /// The password the user gave with the address it is for, for "Remember" after the clone.
    answer: Option<(Option<String>, String)>,
    /// The clone is there; the dialog stays only to say that the password was not remembered.
    done: Option<PathBuf>,
    remember: bool,
    task: Option<Task<()>>,
    pub(crate) focus: FocusHandle,
}

impl EventEmitter<CloneEvent> for CloneDialog {}

/// The name of the folder a clone of `url` gets: the last part of the address without `.git`.
pub(crate) fn folder_name(url: &str) -> String {
    let last = url.trim_end_matches(['/', '\\']).rsplit(['/', '\\', ':']).next().unwrap_or_default();
    last.strip_suffix(".git").unwrap_or(last).to_owned()
}

impl CloneDialog {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let url = cx.new(|cx| Editor::single_line(String::new(), "https://example.com/notes.git", cx));
        let folder = cx.new(|cx| Editor::single_line(String::new(), "Folder of the new vault", cx));
        let focus = url.read(cx).focus_handle(cx);
        Self {
            url,
            folder,
            progress: Arc::default(),
            error: None,
            cancel: None,
            ask: None,
            answer: None,
            done: None,
            remember: false,
            task: None,
            focus,
        }
    }

    fn choose_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose where the vault goes".into()),
        };
        let paths = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(parent) = paths.into_iter().next()
            {
                this.update(cx, |this, cx| {
                    let name = folder_name(this.url.read(cx).text());
                    let folder = parent.join(name).to_string_lossy().into_owned();
                    this.folder.update(cx, |field, cx| field.set_text(folder, cx));
                })
                .ok();
            }
        })
        .detach();
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cancel.is_some() || self.done.is_some() {
            return;
        }
        let url = self.url.read(cx).text().trim().to_owned();
        let folder = PathBuf::from(self.folder.read(cx).text().trim());
        if url.is_empty() || !folder.is_absolute() {
            self.error = Some("An address and the whole path of a folder are needed.".into());
            return cx.notify();
        }
        let server = AskServer::start().ok().map(Arc::new);
        let env = server
            .as_ref()
            .zip(std::env::current_exe().ok())
            .and_then(|(server, program)| server.env(&program).ok())
            .unwrap_or_default();
        let cancel = Arc::new(AtomicBool::new(false));
        let outcome: Outcome = Arc::default();
        self.cancel = Some(cancel.clone());
        self.error = None;
        let (progress, done) = (self.progress.clone(), outcome.clone());
        let target = folder.clone();
        cx.background_executor()
            .spawn(async move {
                let result = olivin_vault::clone(
                    &url,
                    &target,
                    env,
                    |step| {
                        if let Ok(mut slot) = progress.lock() {
                            *slot = Some(step);
                        }
                    },
                    &cancel,
                );
                if let Ok(mut slot) = done.lock() {
                    *slot = Some(result);
                }
            })
            .detach();
        self.task = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let listening = server.clone();
                let ask =
                    cx.background_executor().spawn(async move { listening.and_then(|server| server.next()) }).await;
                let finished = outcome.lock().ok().and_then(|mut slot| slot.take());
                let go_on = this.update_in(cx, |this, window, cx| {
                    if let Some(ask) = ask {
                        this.show_ask(ask, window, cx);
                    }
                    if let Some(result) = finished {
                        this.finished(result, folder.clone(), window, cx);
                        return false;
                    }
                    cx.notify();
                    true
                });
                if !matches!(go_on, Ok(true)) {
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn show_ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        let secret = ask.kind == AskKind::Secret;
        let field =
            cx.new(|cx| if secret { Editor::password("", cx) } else { Editor::single_line(String::new(), "", cx) });
        self.focus = field.read(cx).focus_handle(cx);
        window.focus(&self.focus);
        if let Some((old, _)) = self.ask.replace((ask, field)) {
            old.answer(None);
        }
        cx.notify();
    }

    fn focus_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus = self.url.read(cx).focus_handle(cx);
        window.focus(&self.focus);
    }

    fn answer(&mut self, give: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ask, field)) = self.ask.take() else { return };
        let text = field.read(cx).text().to_owned();
        if give && ask.kind == AskKind::Secret {
            self.answer = Some((address(&ask), text.clone()));
        }
        ask.answer(give.then_some(text.as_str()));
        self.focus_address(window, cx);
        cx.notify();
    }

    fn finished(&mut self, result: Result<(), GitError>, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel = None;
        self.task = None;
        if let Some((ask, _)) = self.ask.take() {
            ask.answer(None);
            self.focus_address(window, cx);
        }
        let answer = self.answer.take();
        match result {
            Ok(()) => match answer {
                Some((url, password)) => self.hand_password_over(folder, url, password, cx),
                None => cx.emit(CloneEvent::Done(folder)),
            },
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// The vault opens at once, unless the password could not be remembered: then the dialog says so first.
    fn hand_password_over(&mut self, folder: PathBuf, url: Option<String>, password: String, cx: &mut Context<Self>) {
        let (git, remember) = (Git::new(&folder), self.remember);
        let handed = cx.background_executor().spawn(async move { hand_over(&git, url, None, password, remember) });
        self.done = Some(folder.clone());
        cx.spawn(async move |this, cx| {
            let handed = handed.await;
            this.update(cx, |this, cx| {
                match handed {
                    Ok(()) => cx.emit(CloneEvent::Done(folder)),
                    Err(error) => {
                        this.error = Some(format!("Cloned, but the password was not remembered: {error}"));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match (&self.cancel, &self.done) {
            (Some(cancel), _) => {
                cancel.store(true, Ordering::Relaxed);
                self.answer(false, window, cx);
            }
            (None, Some(folder)) => cx.emit(CloneEvent::Done(folder.clone())),
            (None, None) => cx.emit(CloneEvent::Close),
        }
    }

    /// Takes a question as a running clone does.
    #[cfg(test)]
    pub(crate) fn ask_for_test(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        self.show_ask(ask, window, cx);
    }

    #[cfg(test)]
    pub(crate) fn address_for_test(&self, cx: &gpui::App) -> String {
        self.url.read(cx).text().to_owned()
    }

    #[cfg(test)]
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "enter" if self.ask.is_some() => self.answer(true, window, cx),
            "enter" => self.start(window, cx),
            "escape" => self.cancel(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for CloneDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme(cx).clone();
        let width = f32::from(window.viewport_size().width - px(32.)).min(modal::WIDTH);
        let button = |id: &'static str, label: &'static str| {
            named(div(), id)
                .px_2()
                .py_1()
                .rounded(RADIUS_S)
                .bg(colors.control)
                .cursor_pointer()
                .hover(|style| style.bg(colors.control_hover))
                .child(label)
        };
        let field = |id: &'static str, label: &'static str, editor: Entity<Editor>| {
            div().flex().flex_col().gap_1().child(div().text_color(colors.text_muted).child(label)).child(
                named(div(), id).px_2().py_1().rounded(RADIUS_S).border_1().border_color(colors.border).child(editor),
            )
        };
        let running = self.cancel.is_some();
        let progress = self.progress.lock().ok().and_then(|slot| slot.clone());
        named(div().flex().flex_col().w(px(width)), "clone-dialog")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key_down))
            .bg(colors.background)
            .text_color(colors.text)
            .text_size(FONT_UI_SMALL)
            .border_1()
            .border_color(colors.border)
            .rounded(RADIUS_L)
            .p(px(12.))
            .gap_2()
            .child(div().text_size(FONT_UI_MEDIUM).child("Clone a repository"))
            .child(field("clone-url", "Address", self.url.clone()))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_2()
                    .child(div().flex_1().child(field("clone-folder", "Folder", self.folder.clone())))
                    .child(
                        button("clone-choose", "Choose…")
                            .on_click(cx.listener(|this, _, window, cx| this.choose_folder(window, cx))),
                    ),
            )
            .children(self.ask.as_ref().map(|(ask, editor)| {
                let secret = ask.kind == AskKind::Secret;
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(field("clone-ask", "Git asks", editor.clone()))
                    .child(div().text_size(FONT_UI_SMALLER).text_color(colors.text_muted).child(ask.prompt.clone()))
                    .when(secret, |ask| {
                        ask.child(
                            named(div(), "clone-remember")
                                .cursor_pointer()
                                .child(if self.remember { "☑ Remember" } else { "☐ Remember" })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.remember = !this.remember;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        button("clone-answer", "OK")
                            .on_click(cx.listener(|this, _, window, cx| this.answer(true, window, cx))),
                    )
            }))
            .when(running, |dialog| {
                let text =
                    progress.map_or_else(|| "Starting…".to_owned(), |step| format!("{} {}%", step.step, step.percent));
                dialog.child(named(div().text_color(colors.text_muted), "clone-progress").child(text))
            })
            .children(self.error.clone().map(|error| named(div().text_color(colors.error), "clone-error").child(error)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        button("clone-cancel", if self.done.is_some() { "OK" } else { "Cancel" })
                            .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx))),
                    )
                    .when(!running && self.done.is_none(), |row| {
                        row.child(
                            button("clone-start", "Clone")
                                .on_click(cx.listener(|this, _, window, cx| this.start(window, cx))),
                        )
                    }),
            )
    }
}

#[cfg(test)]
#[test]
fn the_folder_of_an_address() {
    assert_eq!(folder_name("https://example.com/me/notes.git"), "notes");
    assert_eq!(folder_name("git@host:me/my notes.git/"), "my notes");
    assert_eq!(folder_name("/tmp/source"), "source");
}
