use super::Workspace;
use chrono::{NaiveDate, Utc};
use gpui::{Context, WeakEntity, Window, div, prelude::*, px};
use olivin_tasks::time::Phase;

pub(super) struct Clock {
    pub workspace: WeakEntity<Workspace>,
    pub stats: bool,
}

impl Render for Clock {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = olivin_ui::theme(cx);
        let panel = div().size_full().flex().flex_col().items_center().justify_center().gap_3().text_color(t.text);
        let Some(workspace) = self.workspace.upgrade() else { return panel };
        let state = &workspace.read(cx).tasks;
        let p = &state.pomodoro;
        if self.stats {
            let stats = state.history.stats(NaiveDate::MIN, NaiveDate::MAX, state.zone);
            return panel
                .child("Pomodoro statistics")
                .child(format!("{} of {} sessions completed", stats.completed, stats.attempted))
                .child(format!(
                    "Focus: {} minutes · Breaks: {} minutes",
                    stats.focus.num_minutes(),
                    stats.breaks.num_minutes()
                ));
        }
        let (phase, minutes) = match p.phase {
            Phase::Focus => ("Focus", p.intervals.focus),
            Phase::Short => ("Short break", p.intervals.short),
            Phase::Long => ("Long break", p.intervals.long),
        };
        let seconds = p.finish.map_or(i64::from(minutes) * 60, |end| (end - Utc::now()).num_seconds().max(0));
        let mut controls = div().flex().gap_2();
        for label in [if p.finish.is_some() { "Pause" } else { "Start" }, "Stop", "Reset"] {
            let ws = self.workspace.clone();
            controls = controls.child(
                div()
                    .id(label)
                    .debug_selector(move || format!("pomodoro-{label}"))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .bg(t.control)
                    .cursor_pointer()
                    .hover(|s| s.bg(t.control_hover))
                    .child(label)
                    .on_click(move |_, _, cx| {
                        let _ = ws.update(cx, |ws, cx| {
                            let p = &mut ws.tasks.pomodoro;
                            let now = Utc::now();
                            match label {
                                "Start" => {
                                    p.start(now, None);
                                }
                                "Pause" => {
                                    p.pause(now, None);
                                }
                                "Stop" => {
                                    if let Some(session) = p.stop(now, None) {
                                        ws.tasks.history.save(session, true);
                                    }
                                }
                                _ => p.reset(now, None),
                            }
                            ws.refresh_clocks(cx);
                        });
                    }),
            );
        }
        let history: Vec<_> =
            state.history.recent().into_iter().map(|session| (session.start, session.phase, session.elapsed)).collect();
        let zone = state.zone;
        let muted = t.text_muted;
        panel
            .child(phase)
            .child(div().text_size(px(40.)).child(format!("{:02}:{:02}", seconds / 60, seconds % 60)))
            .child(controls)
            .when(!history.is_empty(), |panel| {
                let height = px(26. * history.len() as f32);
                panel.child(
                    crate::named(div().w_full().h(height).max_h(gpui::relative(0.5)).min_h_0(), "pomodoro-history")
                        .child(
                            gpui::uniform_list("pomodoro-sessions", history.len(), move |range, _, _| {
                                range
                                    .filter_map(|index| {
                                        let (start, phase, elapsed) = history.get(index)?;
                                        Some(
                                            crate::named(
                                                div().h(px(26.)).text_center().text_color(muted),
                                                format!("pomodoro-session-{index}"),
                                            )
                                            .child(format!(
                                                "{} · {:?} · {} min",
                                                start.with_timezone(&zone).format("%Y-%m-%d %H:%M"),
                                                phase,
                                                elapsed.num_minutes()
                                            )),
                                        )
                                    })
                                    .collect()
                            })
                            .size_full(),
                        ),
                )
            })
    }
}
