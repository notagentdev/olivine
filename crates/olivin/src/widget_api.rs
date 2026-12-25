//! The agent API on widgets: `widgets.errors` and `widgets.run`.
//! Contract: `docs/contracts.md`, "Stage 22", "The agent API".

use std::future::poll_fn;
use std::pin::Pin;
use std::task::Poll;
use std::time::Duration;

use gpui::{App, AsyncApp, Context, Entity, Task};
use olivin_agent_api::{ApiError, Call, ErrorCode};
use olivin_core::VaultPath;
use olivin_web_view::WidgetFrame;
use serde_json::{Value, json};

use super::Workspace;

const RUN_LIMIT: Duration = Duration::from_secs(10);
const NO_ANSWER: &str = "the widget gave no answer in 10 seconds";
const NO_PLACE: &str = "no place shows the widget";
const CLOSED: &str = "the widget was closed";

fn failed(message: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::Failed, message)
}

/// The `path` of the call as a widget of the vault that is there.
fn widget_path(call: &Call, workspace: &Workspace) -> Result<VaultPath, ApiError> {
    let raw = call.text("path").ok_or_else(|| ApiError::new(ErrorCode::InvalidParams, "missing param: path"))?;
    let path = VaultPath::new(raw)
        .filter(olivin_widgets::is_widget)
        .ok_or_else(|| ApiError::new(ErrorCode::InvalidParams, format!("no widget file: {raw}")))?;
    if workspace.exact_entry(&path).is_none() {
        return Err(ApiError::new(ErrorCode::NotFound, format!("{path} not found")));
    }
    Ok(path)
}

impl Workspace {
    pub(super) fn api_widgets_errors(&self, call: &Call) -> Result<Value, ApiError> {
        let path = widget_path(call, self)?;
        Ok(json!({ "errors": self.widget_errors(&path) }))
    }

    /// Answers when the code is done, after 10 seconds at most.
    pub(super) fn api_widgets_run(&mut self, call: Call, cx: &mut Context<Self>) {
        let (frame, code) = match self.start_widget_run(&call, cx) {
            Ok(started) => started,
            Err(error) => return call.reply(Err(error)),
        };
        cx.spawn(async move |_, cx| {
            let value = match run_within(&frame, &code, cx).await {
                None => Err(failed(NO_ANSWER)),
                Some(Err(error)) => Err(failed(error)),
                Some(Ok(value)) => Ok(json!({ "value": value })),
            };
            call.reply(value);
        })
        .detach();
    }

    /// The frame that shows the widget and the code to run in it.
    fn start_widget_run(&self, call: &Call, cx: &App) -> Result<(Entity<WidgetFrame>, String), ApiError> {
        let path = widget_path(call, self)?;
        let code = call.text("code").ok_or_else(|| ApiError::new(ErrorCode::InvalidParams, "missing param: code"))?;
        let frame = self.widget_frame_of(&path, cx).ok_or_else(|| failed(NO_PLACE))?;
        Ok((frame, code.to_owned()))
    }
}

/// What the code returned, `None` when the widget gave no answer within 10 seconds.
async fn run_within(frame: &Entity<WidgetFrame>, code: &str, cx: &mut AsyncApp) -> Option<Result<Value, String>> {
    let Ok(mut task) = frame.update(cx, |frame, cx| frame.run(code, cx)) else {
        return Some(Err(CLOSED.to_owned()));
    };
    let mut timer = cx.background_executor().timer(RUN_LIMIT);
    first(&mut task, &mut timer).await
}

/// The value of `task`, or `None` when `limit` comes first.
async fn first<T: Unpin>(task: &mut Task<T>, limit: &mut Task<()>) -> Option<T> {
    poll_fn(|cx| {
        if let Poll::Ready(value) = Pin::new(&mut *task).poll(cx) {
            return Poll::Ready(Some(value));
        }
        if Pin::new(&mut *limit).poll(cx).is_ready() { Poll::Ready(None) } else { Poll::Pending }
    })
    .await
}

#[cfg(test)]
#[path = "widget_api_tests.rs"]
mod tests;
