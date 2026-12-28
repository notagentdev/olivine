//! Permission questions from the local agent API, in receipt order.

use std::collections::VecDeque;
use std::time::Duration;

use gpui::{
    BoxShadow, Context, Entity, EventEmitter, FocusHandle, FontWeight, Render, SharedString, StyledText, Task,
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
            self.notify_agent_ask(&ask, cx);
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

/// A longer rule scrolls.
const RULE_HEIGHT: f32 = 160.;

pub(super) struct AgentAskDialog {
    pub(super) focus: FocusHandle,
    heading: SharedString,
    client: Option<SharedString>,
    summary: &'static str,
    rule: SharedString,
    marked: Option<usize>,
    arm_timer: Option<Task<()>>,
    more: usize,
    scroll: gpui::ScrollHandle,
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
            scroll: gpui::ScrollHandle::new(),
            #[cfg(test)]
            drawn_client: None,
            #[cfg(test)]
            drawn_rule: gpui::TextLayout::default(),
        }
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
        let rule = StyledText::new(self.rule.clone());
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
                        // The whole rule can be read before it is allowed; a long one scrolls, the answers stay in view.
                        div()
                            .mt_1()
                            .relative()
                            .child(
                                named(div(), "agent-ask-rule")
                                    .max_h(px(RULE_HEIGHT))
                                    .overflow_y_scroll()
                                    .track_scroll(&self.scroll)
                                    .text_color(colors.text_muted)
                                    .whitespace_normal()
                                    .child(rule),
                            )
                            .child(olivin_ui::scrollbar("agent-ask-rule-bar", gpui::Axis::Vertical, &self.scroll)),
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
