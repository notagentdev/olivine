//! What the note dialog sends besides the selection: the text around it and the properties.
//!
//! Each of the two can be taken out of the request and put back, one at a time. The selection
//! itself never can: it is the text the answer replaces. The dialog shows a bounded preview of
//! both and the size of what leaves, so a long note is never sent blind.

use super::*;

/// The most characters of the surrounding text the preview shows.
const PREVIEW_CHARS: usize = 320;
/// The most lines of the surrounding text the preview shows.
const PREVIEW_LINES: usize = 3;
/// The most characters of the properties the preview shows.
const PROPERTY_CHARS: usize = 240;

/// The parts of the request, besides the selection, that the user can take out.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Parts {
    /// The text of the note around the selection.
    pub context: bool,
    /// The front matter of the note.
    pub properties: bool,
    /// Whether the selection is shown for inspection.
    pub selection_preview: bool,
}
impl Default for Parts {
    fn default() -> Self {
        Self { context: true, properties: true, selection_preview: false }
    }
}

/// The request as it will leave: a part the user took out is not in it.
pub(super) fn ask(instruction: String, dialog: &Dialog, parts: Parts) -> ai::Ask {
    let mut snapshot = dialog.snapshot.clone();
    if !parts.context {
        snapshot.context.clear();
    }
    let properties = if parts.properties { dialog.properties.clone() } else { Vec::new() };
    ai::Ask { instruction, note: dialog.note.clone(), properties, snapshot }
}

/// `text` cut to a few lines and a few characters, as the dialog shows it.
fn preview(text: &str) -> String {
    let longer_lines = text.lines().count() > PREVIEW_LINES;
    let mut shown: String = text.lines().take(PREVIEW_LINES).collect::<Vec<_>>().join("\n");
    let longer_chars = shown.chars().count() > PREVIEW_CHARS;
    if longer_chars {
        shown = shown.chars().take(PREVIEW_CHARS).collect();
    }
    if longer_lines || longer_chars {
        shown.push('…');
    }
    shown
}

/// The properties as the request lists them, cut to a few characters.
fn properties_preview(properties: &[(String, String)]) -> String {
    let mut shown = String::new();
    for (key, value) in properties {
        shown.push_str(key);
        shown.push_str(": ");
        shown.push_str(value);
        shown.push('\n');
    }
    let longer = shown.chars().count() > PROPERTY_CHARS;
    if longer {
        shown = shown.chars().take(PROPERTY_CHARS).collect();
    }
    let kept = shown.trim_end().len();
    shown.truncate(kept);
    if longer {
        shown.push('…');
    }
    shown
}

/// How much the request carries, once the removed parts are out.
fn counts(dialog: &Dialog) -> String {
    let mut parts = vec![format!("{} characters selected", dialog.snapshot.selected.chars().count())];
    if dialog.send.context {
        parts.push(format!("{} with the text around it", dialog.snapshot.context.chars().count()));
    }
    if dialog.send.properties {
        match dialog.properties.len() {
            0 => {}
            1 => parts.push("1 property".to_owned()),
            count => parts.push(format!("{count} properties")),
        }
    }
    if parts.len() == 1 {
        parts.push("nothing else leaves".to_owned());
    }
    parts.join(" · ")
}

/// The block of the dialog that shows what leaves and takes parts of it out.
pub(super) fn panel(dialog: &Dialog, cx: &mut Context<Workspace>) -> AnyElement {
    let colors = theme(cx).clone();
    let small = |text: &str| {
        div().text_size(FONT_UI_SMALLER).text_color(colors.text_faint).child(text.to_owned()).into_any_element()
    };
    let block = |text: &str| {
        div()
            .p_2()
            .bg(colors.background)
            .rounded(RADIUS_S)
            .text_size(FONT_UI_SMALLER)
            .text_color(colors.text_muted)
            .child(text.to_owned())
    };
    let mut parts: Vec<AnyElement> = vec![
        heading("What is sent", &colors).into_any_element(),
        named(
            div().text_size(FONT_UI_SMALLER).text_color(colors.text_faint).child(counts(dialog)),
            "assistant-context-counts",
        )
        .into_any_element(),
    ];
    // The selection itself always leaves, but its preview can be inspected or hidden.
    if dialog.send.selection_preview {
        parts.push(
            row("assistant-selection-preview-hide", "Hide selection preview", false, cx, |this, _, cx| {
                this.assistant_selection_preview(false, cx)
            })
            .into_any_element(),
        );
        parts.push(named(block(&preview(&dialog.snapshot.selected)), "assistant-selection-preview").into_any_element());
    } else {
        parts.push(
            row("assistant-selection-preview-show", "Show selection preview", false, cx, |this, _, cx| {
                this.assistant_selection_preview(true, cx)
            })
            .into_any_element(),
        );
    }
    // The text of the note around the selection.
    if dialog.send.context {
        parts.push(
            row("assistant-context-off", "Remove the surrounding text", false, cx, |this, _, cx| {
                this.assistant_send_context(false, cx)
            })
            .into_any_element(),
        );
        parts.push(named(block(&preview(&dialog.snapshot.context)), "assistant-context-preview").into_any_element());
    } else {
        parts.push(
            row("assistant-context-on", "Send the surrounding text again", false, cx, |this, _, cx| {
                this.assistant_send_context(true, cx)
            })
            .into_any_element(),
        );
        parts.push(small("The note around the selection stays here."));
    }
    // The properties of the note, when it has any.
    if dialog.properties.is_empty() {
        parts.push(small("The note has no properties."));
    } else if dialog.send.properties {
        parts.push(
            row("assistant-properties-off", "Remove the properties", false, cx, |this, _, cx| {
                this.assistant_send_properties(false, cx)
            })
            .into_any_element(),
        );
        parts.push(
            named(block(&properties_preview(&dialog.properties)), "assistant-properties-preview").into_any_element(),
        );
    } else {
        parts.push(
            row("assistant-properties-on", "Send the properties again", false, cx, |this, _, cx| {
                this.assistant_send_properties(true, cx)
            })
            .into_any_element(),
        );
        parts.push(small("The properties of the note stay here."));
    }
    named(div().flex().flex_col().gap_1().children(parts), "assistant-context").into_any_element()
}

impl Workspace {
    /// Show or hide the selection preview without changing what leaves the computer.
    pub(crate) fn assistant_selection_preview(&mut self, show: bool, cx: &mut Context<Self>) {
        let Some(dialog) = self.toolbar.assistant.dialog.as_mut() else { return };
        dialog.send.selection_preview = show;
        cx.notify();
    }
    /// Send the text around the selection, or keep it on the computer.
    pub(crate) fn assistant_send_context(&mut self, send: bool, cx: &mut Context<Self>) {
        let Some(dialog) = self.toolbar.assistant.dialog.as_mut() else { return };
        dialog.send.context = send;
        // While the user has not agreed, the line that asks for consent stays as it is.
        if !dialog.consent {
            dialog.status =
                if send { "Surrounding text included".to_owned() } else { "Surrounding text excluded".to_owned() };
            dialog.failed = false;
        }
        cx.notify();
    }
    /// Send the properties of the note, or keep them on the computer.
    pub(crate) fn assistant_send_properties(&mut self, send: bool, cx: &mut Context<Self>) {
        let Some(dialog) = self.toolbar.assistant.dialog.as_mut() else { return };
        dialog.send.properties = send;
        if !dialog.consent {
            dialog.status = if send { "Properties included".to_owned() } else { "Properties excluded".to_owned() };
            dialog.failed = false;
        }
        cx.notify();
    }
}
