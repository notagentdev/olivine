//! The agent API on widgets: `widgets.errors` and `widgets.run`.
//! Contract: `docs/contracts.md`, "Stage 22", "The agent API".

use gpui::Context;
use olivin_agent_api::{ApiError, Call, ErrorCode};
use serde_json::Value;

use super::Workspace;

impl Workspace {
    pub(super) fn api_widgets_errors(&self, _call: &Call) -> Result<Value, ApiError> {
        Err(ApiError::new(ErrorCode::Failed, "not there yet"))
    }

    /// Answers when the code is done, after 10 seconds at most.
    pub(super) fn api_widgets_run(&mut self, call: Call, _cx: &mut Context<Self>) {
        call.reply(Err(ApiError::new(ErrorCode::Failed, "not there yet")));
    }
}
