//! Permission questions from the local agent API, in receipt order.

use std::collections::VecDeque;
use std::time::Duration;

use gpui::{
    BoxShadow, Context, Entity, EventEmitter, FocusHandle, FontWeight, Pixels, Render, SharedString, StyledText, Task,
    WeakFocusHandle, Window, deferred, div, point, prelude::*, px,
};
use olivin_agent_api::{Answer, Ask};
use olivin_ui::{FONT_UI_MEDIUM, FONT_UI_SMALL, FONT_UI_SMALLER, RADIUS_L, RADIUS_S, theme};

use super::{MODAL_TOP, Workspace};
use crate::modal;
use crate::named;
use crate::switcher::{self, DismissSwitcher, OpenMarked, SelectNext, SelectPrevious};

const ANSWER_DELAY: Duration = Duration::from_millis(500);
const HEADING_PADDING: f32 = 16.;
const ROWS: [(Answer, &str); 3] =
    [(Answer::Deny, "Deny"), (Answer::Once, "Allow once"), (Answer::Always, "Always allow")];

#[derive(Default)]
pub(super) struct AgentAsks {
    current: Option<(Ask, Entity<AgentAskDialog>)>,
    pending: VecDeque<Ask>,
    previous_focus: Option<WeakFocusHandle>,
    poll: Option<Task<()>>,
}

impl AgentAsks {
    pub(super) fn dialog(&self) -> Option<&Entity<AgentAskDialog>> {
        self.current.as_ref().map(|(_, dialog)| dialog)
    }
}

impl Workspace {
    pub(super) fn enqueue_agent_ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        if !ask.waiting() {
            return;
        }
        if self.agent_asks.poll.is_none() {
            self.agent_asks.previous_focus = window.focused(cx).map(|focus| focus.downgrade());
            self.agent_asks.poll = Some(cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if !this.update_in(cx, Self::refresh_agent_asks).unwrap_or(false) {
                        break;
                    }
                }
            }));
        }
        self.agent_asks.pending.push_back(ask);
        self.refresh_agent_asks(window, cx);
    }

    /// Removes abandoned questions, then shows the oldest one still waiting.
    fn refresh_agent_asks(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.agent_asks.pending.retain(Ask::waiting);
        let more = self.agent_asks.pending.len();
        if let Some((ask, dialog)) = &self.agent_asks.current
            && ask.waiting()
        {
            if dialog.read(cx).more != more {
                dialog.update(cx, |dialog, cx| {
                    dialog.more = more;
                    cx.notify();
                });
            }
            return true;
        }
        self.agent_asks.current = None;
        if let Some(ask) = self.agent_asks.pending.pop_front() {
            let dialog = cx.new(|cx| AgentAskDialog::new(&ask, self.agent_asks.pending.len(), cx));
            cx.subscribe_in(&dialog, window, |this, source, answer: &Answer, window, cx| {
                if this.agent_asks.dialog() == Some(source) {
                    if let Some((ask, _)) = this.agent_asks.current.take()
                        && ask.waiting()
                    {
                        ask.answer(*answer);
                    }
                    this.refresh_agent_asks(window, cx);
                }
            })
            .detach();
            window.focus(&dialog.read(cx).focus);
            self.agent_asks.current = Some((ask, dialog));
        } else {
            self.agent_asks.poll = None;
            match self.agent_asks.previous_focus.take() {
                Some(previous) => match previous.upgrade() {
                    Some(focus) => window.focus(&focus),
                    None => self.focus_active(window, cx),
                },
                None => window.blur(),
            }
        }
        cx.notify();
        self.agent_asks.current.is_some()
    }
}

pub(super) struct AgentAskDialog {
    pub(super) focus: FocusHandle,
    heading: SharedString,
    client: Option<SharedString>,
    summary: &'static str,
    rule: SharedString,
    marked: Option<usize>,
    arm_timer: Option<Task<()>>,
    more: usize,
    #[cfg(test)]
    drawn_client: Option<gpui::TextLayout>,
    #[cfg(test)]
    drawn_rule: gpui::TextLayout,
}

impl EventEmitter<Answer> for AgentAskDialog {}

impl AgentAskDialog {
    fn new(ask: &Ask, more: usize, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            heading: format!("Agent {} asks for permission", ask.profile()).into(),
            client: (!ask.client().is_empty()).then(|| format!("Client: {}", ask.client()).into()),
            summary: ask.method().summary,
            rule: ask.rule().replace(char::is_control, " ").into(),
            marked: None,
            arm_timer: None,
            more,
            #[cfg(test)]
            drawn_client: None,
            #[cfg(test)]
            drawn_rule: gpui::TextLayout::default(),
        }
    }

    /// Wrap first, then fit the ellipsis on line three. Truncating at three times the width
    /// would leave an arbitrary amount of text hidden when an earlier line wraps at a word.
    fn truncated_rule(&self, width: Pixels, window: &Window) -> Option<SharedString> {
        let style = window.text_style();
        let text_system = window.text_system();
        let run = style.to_run(self.rule.len());
        let shaped = text_system.shape_text(self.rule.clone(), FONT_UI_SMALL, &[run], Some(width), Some(4)).ok()?;
        let line = shaped.first()?;
        let [second, third, fourth, ..] = line.wrap_boundaries() else { return None };
        let index = |boundary: &gpui::WrapBoundary| {
            line.runs().get(boundary.run_ix)?.glyphs.get(boundary.glyph_ix).map(|glyph| glyph.index)
        };
        let (second, third, fourth) = (index(second)?, index(third)?, index(fourth)?);
        let (first, second, third) =
            (self.rule.get(..second)?, self.rule.get(second..third)?, self.rule.get(third..fourth)?);
        let last: SharedString = format!("{}…", third.trim_end()).into();
        let mut runs = vec![style.to_run(last.len())];
        let last = text_system.line_wrapper(style.font(), FONT_UI_SMALL).truncate_line(last, width, "…", &mut runs);
        Some(format!("{first}\n{second}\n{last}").into())
    }
}

impl Render for AgentAskDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Start on the first frame, so waiting in the queue does not count towards the delay.
        if self.arm_timer.is_none() {
            let timer = cx.background_executor().timer(ANSWER_DELAY);
            self.arm_timer = Some(cx.spawn(async move |this, cx| {
                timer.await;
                this.update(cx, |dialog, cx| {
                    dialog.marked = Some(0);
                    cx.notify();
                })
                .ok();
            }));
        }
        let colors = theme(cx).clone();
        let width = f32::from(window.viewport_size().width - px(32.)).clamp(0., modal::WIDTH);
        let rule = self.truncated_rule(px((width - 2. * HEADING_PADDING - 2.).max(0.)), window);
        let manually_wrapped = rule.is_some();
        let rule = StyledText::new(rule.unwrap_or_else(|| self.rule.clone()));
        let client = self.client.clone().map(StyledText::new);
        #[cfg(test)]
        {
            self.drawn_rule = rule.layout().clone();
            self.drawn_client = client.as_ref().map(|text| text.layout().clone());
        }
        let hover = colors.surface_hover;
        let rows = ROWS.into_iter().enumerate().map(|(index, (answer, label))| {
            named(div(), format!("agent-ask-row-{index}"))
                .h(px(32.))
                .px(px(8.))
                .flex()
                .gap_2()
                .items_center()
                .rounded(RADIUS_S)
                .child(label)
                .when(answer == Answer::Always, |row| {
                    row.child(div().text_color(colors.text_faint).child("adds this rule to the profile"))
                })
                .when_else(
                    self.marked.is_some(),
                    |row| {
                        row.cursor_pointer()
                            .when(self.marked == Some(index), |row| row.bg(hover))
                            .hover(move |style| style.bg(hover))
                            .on_click(cx.listener(move |_, _, _, cx| cx.emit(answer)))
                    },
                    |row| row.text_color(colors.text_faint),
                )
        });
        let panel = named(div(), "agent-ask")
            .track_focus(&self.focus)
            .key_context(switcher::CONTEXT)
            .occlude()
            .flex()
            .flex_col()
            .w(px(width))
            .overflow_hidden()
            .bg(colors.background)
            .text_color(colors.text)
            .text_size(FONT_UI_SMALL)
            .border_1()
            .border_color(colors.border)
            .rounded(RADIUS_L)
            .shadow(vec![BoxShadow {
                color: colors.shadow,
                offset: point(px(0.), px(8.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
            }])
            .child(
                div()
                    .p(px(HEADING_PADDING))
                    .border_b_1()
                    .border_color(colors.border)
                    .child(
                        div().text_size(FONT_UI_MEDIUM).font_weight(FontWeight::SEMIBOLD).child(self.heading.clone()),
                    )
                    .when_some(client, |panel, client| {
                        panel.child(
                            named(div(), "agent-ask-client")
                                .mt_1()
                                .text_size(FONT_UI_SMALLER)
                                .text_color(colors.text_faint)
                                .truncate()
                                .child(client),
                        )
                    })
                    .child(div().mt_3().child(self.summary))
                    .child(
                        named(div(), "agent-ask-rule")
                            .mt_1()
                            .text_color(colors.text_muted)
                            .when_else(
                                manually_wrapped,
                                |rule| rule.whitespace_nowrap(),
                                |rule| rule.whitespace_normal().text_ellipsis(),
                            )
                            .line_clamp(3)
                            .overflow_hidden()
                            .child(rule),
                    ),
            )
            .child(div().px_2().pt_2().children(rows))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(32.))
                    .px_3()
                    .text_size(FONT_UI_SMALLER)
                    .text_color(colors.text_faint)
                    .children(["↑↓ to move", "↵ to choose", "esc to deny"])
                    .when(self.more > 0, |line| {
                        line.child(named(div().ml_auto().child(format!("{} more", self.more)), "agent-ask-more"))
                    }),
            )
            .when(self.marked.is_some(), |panel| {
                panel
                    .on_action(cx.listener(|this, _: &SelectNext, _, cx| {
                        this.marked = this.marked.map(|marked| (marked + 1) % ROWS.len());
                        cx.notify();
                    }))
                    .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| {
                        this.marked = this.marked.map(|marked| (marked + ROWS.len() - 1) % ROWS.len());
                        cx.notify();
                    }))
                    .on_action(cx.listener(|this, _: &OpenMarked, _, cx| {
                        if let Some((answer, _)) = this.marked.and_then(|marked| ROWS.get(marked)) {
                            cx.emit(*answer);
                        }
                    }))
                    .on_action(cx.listener(|_, _: &DismissSwitcher, _, cx| cx.emit(Answer::Deny)))
            });

        deferred(
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .pt(px(MODAL_TOP))
                .child(named(div().absolute().inset_0().bg(colors.scrim).occlude(), "agent-ask-scrim"))
                .child(panel),
        )
        .with_priority(1)
    }
}

#[cfg(test)]
#[path = "agent_ask_tests.rs"]
pub(super) mod agent_ask_tests;
