//! A local alert belongs to the profile, never to an arbitrary terminal.
use super::*;
use agent_tasks::schedules::alerts;

impl Root {
    fn can_open_schedule_alert(&self, cx: &App) -> bool {
        self.automation_available(cx).is_ok()
            && self.memory_rows.is_none()
            && self.dashboard.as_ref().is_none_or(|b| {
                !b.inspector.dedicated()
                    && !b.tools.busy
                    && !b.tools.dialog()
                    && (b.tools.inbox() || !b.tools.active())
                    && b.summary.as_ref().is_none_or(|panel| panel.can_leave())
            })
    }
    pub(crate) fn open_schedule_alert(&mut self, id: u64, w: &mut Window, cx: &mut Cx) -> bool {
        if !self.can_open_schedule_alert(cx)
            || alerts::current(cx).is_none_or(|(current, _)| current != id)
        {
            return false;
        }
        if self.dashboard.is_none() {
            self.toggle_dashboard(w, cx);
        }
        if self.dashboard.is_none() {
            return false;
        }
        self.show_agent_tools("i", None, w, cx);
        self.change_bucket(4);
        alerts::dismiss(id, cx);
        true
    }

    pub(crate) fn schedule_toast(&self, w: &Window, cx: &mut Cx) -> Option<AnyElement> {
        let (id, counts) = alerts::popup(cx)?;
        if !w.is_window_active()
            || self.notice.is_some()
            || !self.can_open_schedule_alert(cx)
            || self
                .dashboard
                .as_ref()
                .is_some_and(|b| b.tools.inbox() && b.tools.bucket == 4)
        {
            return None;
        }
        let tint = if counts.failed > 0 {
            color::danger()
        } else if counts.review > 0 {
            color::warning()
        } else {
            color::accent()
        };
        let open = button(
            "open-scheduled-inbox",
            "Open Inbox",
            false,
            cx,
            move |root, w, cx| {
                root.open_schedule_alert(id, w, cx);
            },
        );
        let dismiss =
            pane_view::pane_control("dismiss-scheduled-alert", "Dismiss scheduled task alert")
                .on_click(move |event, _, cx| {
                    if event.standard_click() {
                        alerts::dismiss(id, cx);
                    }
                })
                .text_color(color::muted())
                .text_size(px(18.))
                .child("×");
        Some(
            div()
                .id("schedule-alert")
                .absolute()
                .right(px(16.))
                .bottom(px(if self.dashboard.is_some() {
                    if f32::from(w.viewport_size().width) < 960. {
                        76.
                    } else {
                        52.
                    }
                } else {
                    16.
                }))
                .max_w(relative(0.92))
                .occlude()
                .shadow_lg()
                .rounded_lg()
                .bg(color::elevated())
                .border_1()
                .border_color(color::border())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .flex()
                .items_center()
                .flex_wrap()
                .gap_3()
                .p_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w_0()
                        .child(badge("Scheduled tasks", tint).font_weight(FontWeight::SEMIBOLD))
                        .child(
                            div()
                                .text_sm()
                                .text_color(color::foreground())
                                .child(counts.message()),
                        ),
                )
                .child(open)
                .child(dismiss)
                .into_any_element(),
        )
    }
}
