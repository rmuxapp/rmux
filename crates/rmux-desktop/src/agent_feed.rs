//! Ordered process-local activity. No tasks, titles, paths or terminal text are retained.
use super::*;
use std::{collections::VecDeque, time::Instant};
const LIMIT: usize = 128;
pub(super) const PANEL: f32 = 344.;
pub(super) const MIN_SPLIT: f32 = 850.;

#[derive(Clone)]
struct Event {
    serial: usize,
    terminal: EntityId,
    started: Instant,
    seen: Instant,
    provider: String,
    private_provider: &'static str,
    state: State,
    badge: &'static str,
}

#[derive(Default)]
struct Feed {
    serial: usize,
    events: VecDeque<Event>,
}
impl gpui::Global for Feed {}

pub(crate) fn enforce_preferences(cx: &mut App) {
    let prefs = cx.global::<Preferences>();
    let (enabled, private) = (prefs.agents_enabled, prefs.agents_privacy);
    if (enabled && !private) || cx.try_global::<Feed>().is_none() {
        return;
    }
    let feed = cx.global_mut::<Feed>();
    if !enabled {
        feed.events.clear();
    } else {
        // A program can put arbitrary text in its app label. Discard it
        // permanently for retained events when privacy is enabled.
        for event in &mut feed.events {
            event.private_provider.clone_into(&mut event.provider);
        }
    }
}

pub(crate) fn record(view: &TerminalView, cx: &mut Context<TerminalView>) {
    let Some(status) = &view.program_status else {
        return;
    };
    let prefs = cx.global::<Preferences>();
    if !prefs.agents_enabled || (!prefs.agents_completed && status.record.state == State::Done) {
        return;
    }
    let record = &status.record;
    let private_provider = private_agent_provider(&record.id);
    let provider = if prefs.agents_privacy {
        private_provider
    } else {
        record.app.as_str()
    };
    let terminal = cx.entity_id();
    let badge = pane_view::task_badge(record).0;
    let feed = cx.default_global::<Feed>();
    // Progress-only updates should not push approvals out of the buffer.
    if feed
        .events
        .iter()
        .find(|event| event.terminal == terminal)
        .is_some_and(|event| {
            event.started == view.agent_started
                && event.badge == badge
                && event.provider == provider
        })
    {
        return;
    }
    feed.serial = feed.serial.wrapping_add(1);
    feed.events.push_front(Event {
        serial: feed.serial,
        terminal,
        started: view.agent_started,
        seen: Instant::now(),
        provider: provider.to_owned(),
        private_provider,
        state: record.state,
        badge,
    });
    feed.events.truncate(LIMIT);
}

#[derive(Default)]
pub(super) struct Panel {
    open: bool,
    selected: Option<usize>,
    selected_row: usize,
    rows: Vec<usize>,
    layout: Option<(f32, f32, bool, bool)>,
    newest_seen: usize,
    scroll: ScrollHandle,
    last_seen: usize,
    last_tick: Option<Instant>,
    note: Option<&'static str>,
}

impl Panel {
    // GPUI includes both rows when their shared edge is at the viewport top.
    // Ignore the preceding row when none of its content is visible.
    fn first_visible(&self) -> usize {
        let scroll = &self.scroll;
        let top = scroll.top_item();
        if scroll
            .bounds_for_item(top)
            .is_some_and(|item| item.bottom() + scroll.offset().y <= scroll.bounds().top())
        {
            top + 1
        } else {
            top
        }
    }

    pub(super) fn width(&self, available: f32) -> f32 {
        if self.open && available >= MIN_SPLIT {
            available - PANEL
        } else {
            available
        }
    }
    pub(super) fn changed(&mut self, cx: &App) -> bool {
        if !self.open {
            return false;
        }
        let Some(feed) = cx.try_global::<Feed>() else {
            return false;
        };
        let refresh_age = !feed.events.is_empty()
            && self
                .last_tick
                .is_none_or(|tick| tick.elapsed().as_secs() >= 30);
        if self.last_seen == feed.serial && !refresh_age {
            return false;
        }
        self.last_tick = Some(Instant::now());
        self.last_seen = feed.serial;
        true
    }
    pub(super) fn open(&self) -> bool {
        self.open
    }
}

impl Event {
    fn card<'a>(&self, board: &'a Dashboard, cx: &App) -> Option<&'a Card> {
        board.cards.iter().find(|card| {
            card.id == self.terminal
                && card
                    .terminal
                    .upgrade()
                    .is_some_and(|term| term.read(cx).agent_started == self.started)
        })
    }
    fn age(&self) -> String {
        let seconds = self.seen.elapsed().as_secs();
        match seconds {
            0..60 => "now".into(),
            60..3600 => format!("{}m", seconds / 60),
            3600..86400 => format!("{}h", seconds / 3600),
            _ => format!("{}d", seconds / 86400),
        }
    }
}

pub(super) fn session(id: EntityId, started: Instant, cx: &App) -> Vec<(&'static str, String)> {
    let completed = cx.global::<Preferences>().agents_completed;
    cx.try_global::<Feed>()
        .into_iter()
        .flat_map(|f| f.events.iter())
        .filter(|e| {
            e.terminal == id && e.started == started && (completed || e.state != State::Done)
        })
        .map(|e| (e.badge, e.age()))
        .collect()
}

fn visible<'a>(board: &Dashboard, cx: &'a App) -> Vec<&'a Event> {
    let completed = cx.global::<Preferences>().agents_completed;
    cx.try_global::<Feed>()
        .into_iter()
        .flat_map(|f| f.events.iter())
        .filter(|event| {
            (completed || event.state != State::Done)
                && (!board.local
                    || event
                        .card(board, cx)
                        .is_some_and(|card| card.window.is_none()))
        })
        .collect()
}

impl Dashboard {
    pub(super) fn latest_activity(&mut self, cx: &App) {
        self.feed.rows = visible(self, cx).iter().map(|e| e.serial).collect();
        let first = self.feed.rows.first().copied();
        self.feed.selected = first;
        self.feed.selected_row = 0;
        self.feed.newest_seen = first.unwrap_or_default();
        self.feed.scroll = ScrollHandle::new();
        self.feed.note = None;
    }

    pub(super) fn activity_layout(
        &mut self,
        width: f32,
        window: &Window,
        cx: &mut Context<WorkspaceWindow>,
    ) {
        if !self.feed.open {
            return;
        }
        let prefs = cx.global::<Preferences>();
        let layout = (
            width,
            f32::from(window.viewport_size().height),
            prefs.agents_privacy,
            prefs.agents_completed,
        );
        if self.feed.layout.replace(layout) != Some(layout) {
            let top = self.feed.first_visible();
            let reading = (self.feed.scroll.offset().y < px(0.)
                && !(top..=self.feed.scroll.bottom_item()).contains(&self.feed.selected_row))
            .then(|| self.feed.rows.get(top).copied())
            .flatten();
            self.sync_activity(cx);
            if let Some(selected) = self.feed.selected
                && (!self.pinned || self.pane_focused)
            {
                // GPUI resolves scroll_to_item against the preceding viewport
                // during prepaint. Wait for the resized list to publish bounds.
                cx.defer_in(window, move |root, _, cx| {
                    let Some(board) = &root.dashboard else { return };
                    if board.feed.open
                        && board.feed.selected == Some(selected)
                        && board.feed.layout == Some(layout)
                    {
                        if let Some(serial) = reading {
                            if let Some(index) = board.feed.rows.iter().position(|&id| id == serial)
                            {
                                board.feed.scroll.scroll_to_top_of_item(index);
                            }
                        } else {
                            board.feed.scroll.scroll_to_item(board.feed.selected_row);
                        }
                        cx.notify();
                    }
                });
            }
        }
    }

    pub(super) fn sync_activity(&mut self, cx: &App) {
        if !self.feed.open {
            return;
        }
        if self.feed.selected.is_none() && self.feed.note.is_none() {
            self.latest_activity(cx);
            return;
        }
        let events = visible(self, cx);
        let feed = &mut self.feed;
        let old = feed.selected_row;
        let scroll = &feed.scroll;
        let top = feed.first_visible();
        let cursor_visible = feed.selected.is_some() && (top..=scroll.bottom_item()).contains(&old);
        // A wheel or trackpad can leave the cursor far outside the viewport.
        // Re-anchor the report being read by serial, even if the cursor was
        // evicted. At the very top let new reports arrive normally.
        if !cursor_visible
            && scroll.offset().y < px(0.)
            && let Some(&serial) = feed.rows.get(top)
            && let Some(index) = events.iter().position(|e| e.serial == serial)
            && index != top
        {
            scroll.scroll_to_top_of_item(index);
        }
        feed.rows.clear();
        feed.rows.extend(events.iter().map(|e| e.serial));
        let Some(id) = feed.selected else { return };
        let Some(next) = feed.rows.iter().position(|&serial| serial == id) else {
            // Never retarget Enter when retention or a filter removes a report.
            feed.selected = None;
            feed.note = Some("Report no longer shown. Select another report.");
            return;
        };
        if old != next && cursor_visible {
            scroll.scroll_to_item(next);
        }
        self.feed.selected_row = next;
    }
}

impl WorkspaceWindow {
    pub(super) fn toggle_activity(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(board) = &mut self.dashboard else {
            return;
        };
        if board.tools.dialog() {
            return;
        }
        board.pane_focused = true;
        if board.pinned && board.feed.open {
            board.focus.focus(w);
            cx.notify();
            return;
        }
        // Switching tabs keeps the snapshot. Closing the pane discards both tabs.
        if board.feed.open {
            board.summary = None;
        }
        board.feed = Panel {
            open: !board.feed.open,
            ..Panel::default()
        };
        if board.feed.open {
            board.latest_activity(cx);
        }
        board.focus.focus(w);
        cx.notify();
    }
    fn open_activity(&mut self, serial: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(board) = &self.dashboard else { return };
        let local = board.local;
        let Some(event) = visible(board, cx)
            .into_iter()
            .find(|e| e.serial == serial)
            .cloned()
        else {
            self.activity_gone(cx);
            return;
        };
        // Resolve the owner again. A terminal can have moved to another
        // tab or window since the event was drawn, or started a new task.
        let mut target = None;
        self.visit_agents(
            w.window_handle(),
            cx,
            |dest, _, entry, _, _, _, term, summary| {
                if term.entity_id() == event.terminal
                    && term.read(cx).agent_started == event.started
                    && (!local || dest.is_none())
                    && (summary.record.state != State::Done
                        || cx.global::<Preferences>().agents_completed)
                {
                    target = Some((dest, entry.workspace.entity_id()));
                }
            },
        );
        let Some((dest, workspace)) = target else {
            self.activity_gone(cx);
            return;
        };
        let result = if let Some(other) = dest {
            other
                .downcast::<Self>()
                .ok_or_else(|| anyhow::anyhow!("Window closed"))
                .and_then(|handle| {
                    handle.update(cx, |root, w, cx| -> Result<()> {
                        root.focus_agent(workspace, event.terminal, w, cx)?;
                        activate_destination(w, cx);
                        Ok(())
                    })?
                })
        } else {
            self.focus_agent(workspace, event.terminal, w, cx)
        };
        if result.is_err() {
            self.activity_gone(cx);
        }
    }
    fn activity_gone(&mut self, cx: &mut Context<Self>) {
        if let Some(board) = &mut self.dashboard {
            board.feed.note = Some("That session is no longer available.");
            cx.notify();
        }
    }
    pub(super) fn activity_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(board) = &mut self.dashboard else {
            return false;
        };
        if !board.focus.is_focused(w) || board.tools.dialog() {
            return false;
        }
        if board.pinned && key != "f" {
            if !board.pane_focused {
                return false;
            }
            if board.feed.open && matches!(key, "escape" | "tab") {
                board.pane_focused = false;
                return true;
            }
        }
        if key == "f" || (board.feed.open && key == "escape") {
            self.toggle_activity(w, cx);
            return true;
        }
        if !board.feed.open {
            return false;
        }
        match key {
            "down" | "up" | "home" | "end" => {
                let events = visible(board, cx);
                let pos = events
                    .iter()
                    .position(|e| Some(e.serial) == board.feed.selected);
                let last = events.len().saturating_sub(1);
                let next = match key {
                    "home" => 0,
                    "end" => last,
                    "down" => pos.map_or(0, |n| (n + 1).min(last)),
                    _ => pos.unwrap_or(0).saturating_sub(1),
                };
                board.feed.selected = events.get(next).map(|e| e.serial);
                board.feed.selected_row = next;
                if next == 0 {
                    board.feed.newest_seen = board.feed.selected.unwrap_or_default();
                }
                board.feed.scroll.scroll_to_item(next);
                board.feed.note = None;
            }
            "enter" => {
                if let Some(id) = board.feed.selected {
                    self.open_activity(id, w, cx);
                }
            }
            "tab" => self.toggle_activity(w, cx),
            "w" => {
                board.toggle_scope(cx);
                if board.tools.inbox() {
                    board.tools.sync_inbox(&board.cards, board.local);
                }
            }
            "n" | "g" | "i" | "h" | "b" | "d" if !board.tools.active() => {
                board.summary = None;
                board.feed = Panel::default();
                return false;
            }
            // Never route a feed keystroke into a hidden inbox or Git action.
            _ => {}
        }
        true
    }
}

pub(super) fn toggle(board: &Dashboard, cx: &Context<WorkspaceWindow>) -> Stateful<Div> {
    tools::button(
        "toggle-activity",
        "Activity",
        board.feed.open,
        cx,
        WorkspaceWindow::toggle_activity,
    )
    .debug_selector(|| "toggle-activity".into())
    .child(crate::keycap::cap("F"))
}

pub(super) fn body(
    board: &Dashboard,
    available: f32,
    content: impl IntoElement,
    cx: &Context<WorkspaceWindow>,
) -> AnyElement {
    if !board.feed.open && !board.pinned {
        return content.into_any_element();
    }
    let prefs = cx.global::<Preferences>();
    let events = visible(board, cx);
    let new_count = events
        .iter()
        .take_while(|e| e.serial > board.feed.newest_seen)
        .count();
    let mut list = div()
        .id("activity-events")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&board.feed.scroll)
        .px_2();
    if events.is_empty() {
        list = list.child(tools::muted("No activity yet. New agent reports appear here.").p_2());
    }
    for event in events {
        let id = event.serial;
        let tint = match event.state {
            State::Done => color::success(),
            State::Blocked => color::warning(),
            State::Error => color::danger(),
            State::Working => color::accent(),
            _ => color::muted(),
        };
        let card = event.card(board, cx);
        let provider = if prefs.agents_privacy {
            event.private_provider
        } else if event.provider.is_empty() {
            "Program"
        } else {
            event.provider.as_str()
        };
        let label = match card {
            Some(c) if !prefs.agents_privacy => format!("{provider} · {}", c.name),
            Some(_) => provider.to_owned(),
            None => format!("{provider} · Unavailable"),
        };
        list = list.child(
            div()
                .id(("activity-event", id))
                .w_full()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(
                    if (!board.pinned || board.pane_focused) && board.feed.selected == Some(id) {
                        color::accent()
                    } else {
                        gpui::transparent_black().into()
                    },
                )
                .when(card.is_some(), |d| {
                    d.cursor_pointer()
                        .hover(|d| d.bg(color::hover()))
                        .on_click(cx.listener(move |root, e: &ClickEvent, w, cx| {
                            if e.standard_click() {
                                root.open_activity(id, w, cx);
                                cx.stop_propagation();
                            }
                        }))
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(tools::badge(event.badge, tint))
                        .child(tools::muted(event.age()).text_xs()),
                )
                .child(
                    div()
                        .mt_1()
                        .text_sm()
                        .line_clamp(1)
                        .overflow_hidden()
                        .child(label),
                )
                .when_some(card.filter(|_| !prefs.agents_privacy), |d, c| {
                    d.child(
                        tools::muted(c.location.clone())
                            .text_xs()
                            .line_clamp(1)
                            .overflow_hidden(),
                    )
                }),
        );
    }
    let split = available >= MIN_SPLIT;
    let panel = div()
        .id("activity-panel")
        .debug_selector(|| "activity-panel".into())
        .flex()
        .flex_col()
        .h_full()
        .min_h_0()
        .gap_2()
        .border_l_1()
        .border_color(color::border())
        .when(split, |d| d.w(px(PANEL)).flex_none())
        .when(!split, |d| d.w_full())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .flex_wrap()
                .flex_none()
                .min_h(px(40.))
                .px_3()
                .pt_2()
                .child(
                    if board.tools.active() || crate::agent_tasks::path(cx).is_none() {
                        tools::title(if board.local {
                            "This window"
                        } else {
                            "Activity"
                        })
                        .text_base()
                    } else {
                        tools::muted(if board.local {
                            "This window"
                        } else {
                            "All windows"
                        })
                        .text_xs()
                    },
                )
                .when(board.feed.open && new_count > 0, |d| {
                    let label = if !board.pinned && (split || available < 440.) {
                        format!("↑ {new_count} new")
                    } else if new_count == 1 {
                        "↑ 1 new report".into()
                    } else {
                        format!("↑ {new_count} new reports")
                    };
                    d.child(
                        tools::button("activity-new", label, true, cx, |root, w, cx| {
                            if let Some(board) = &mut root.dashboard {
                                board.latest_activity(cx);
                                board.pane_focused = true;
                                board.focus.focus(w);
                                cx.notify();
                            }
                        })
                        .debug_selector(|| "activity-new".into())
                        .when(!board.pinned, |b| b.mr_2())
                        .ml_auto()
                        .justify_center()
                        .flex_none()
                        .when(!board.pinned || board.pane_focused, |b| {
                            b.child(crate::keycap::cap("Home"))
                        }),
                    )
                })
                .when(!board.pinned, |d| {
                    d.child(
                        tools::button(
                            "close-activity",
                            "Close",
                            false,
                            cx,
                            WorkspaceWindow::toggle_activity,
                        )
                        .debug_selector(|| "close-activity".into())
                        .child(crate::keycap::cap("Esc")),
                    )
                }),
        )
        .when_some(board.feed.note, |d, note| {
            d.child(tools::muted(note).px_3().text_color(color::warning()))
        })
        .child(list);
    div()
        .flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .when(split, |d| {
            d.child(div().flex().flex_col().flex_1().min_w_0().child(content))
        })
        .child(panel)
        .into_any_element()
}

#[cfg(all(test, unix, feature = "ui-tests"))]
mod tests {
    use super::{Feed, LIMIT, Panel, State, record, visible};
    use crate::Preferences;
    use crate::window_view::agent_ui_tests::{pane, report, setup, workspace};

    #[gpui::test]
    fn agent_activity_virtual_layout_and_close(cx: &mut gpui::TestAppContext) {
        setup(cx);
        let (root, cx) = cx.add_window_view(workspace);
        cx.simulate_resize(gpui::size(gpui::px(1420.), gpui::px(720.)));
        cx.run_until_parked();
        cx.simulate_keystrokes("ctrl-alt-a f");
        cx.run_until_parked();
        let wide = cx.debug_bounds("activity-panel").unwrap();
        assert_eq!(wide.size.width, gpui::px(super::PANEL));
        assert!(wide.size.height > gpui::px(200.) && wide.right() <= gpui::px(1420.));
        cx.simulate_resize(gpui::size(gpui::px(760.), gpui::px(520.)));
        cx.run_until_parked();
        let narrow = cx.debug_bounds("activity-panel").unwrap();
        assert!(narrow.size.width > wide.size.width && narrow.right() <= gpui::px(760.));
        let button = cx.debug_bounds("toggle-activity").unwrap();
        assert!(
            button.right() <= gpui::px(760.) && button.bottom() <= narrow.top(),
            "{button:?} vs {narrow:?}"
        );
        cx.simulate_click(button.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        // GPUI retains the last debug bounds for removed elements.
        cx.update(|_, cx| assert!(!root.read(cx).dashboard.as_ref().unwrap().feed.open()));
        cx.simulate_keystrokes("f");
        cx.run_until_parked();
        cx.update(|_, cx| assert!(root.read(cx).dashboard.as_ref().unwrap().feed.open()));
        let button = cx.debug_bounds("close-activity").unwrap();
        cx.simulate_click(button.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, cx| assert!(!root.read(cx).dashboard.as_ref().unwrap().feed.open()));
    }
    #[gpui::test]
    fn agent_activity_uses_stable_targets_and_respects_scope(cx: &mut gpui::TestAppContext) {
        setup(cx);
        let local = cx.add_window(workspace);
        let other = cx.add_window(workspace);
        cx.run_until_parked();
        for (window, state) in [
            (local, State::Working),
            (other, State::Blocked),
            (local, State::Working),
        ] {
            window
                .update(cx, |r, _, cx| {
                    let term = pane(r, 1, cx);
                    report(term.clone(), "Codex", state, cx);
                    term.update(cx, |v, cx| record(v, cx));
                })
                .unwrap();
        }
        cx.simulate_keystrokes(local.into(), "ctrl-alt-a f");
        local
            .update(cx, |root, _, cx| {
                let board = root.dashboard.as_ref().unwrap();
                assert!(board.feed.open());
                assert_eq!(visible(board, cx).len(), 2);
                assert_eq!(visible(board, cx)[0].state, State::Blocked);
                assert_eq!(board.feed.selected, Some(2));
            })
            .unwrap();
        cx.simulate_keystrokes(local.into(), "w");
        local
            .update(cx, |root, _, cx| {
                let board = root.dashboard.as_ref().unwrap();
                assert_eq!(visible(board, cx).len(), 1);
                assert_eq!(
                    visible(board, cx)[0].terminal,
                    pane(root, 1, cx).entity_id()
                );
            })
            .unwrap();
        cx.simulate_keystrokes(local.into(), "home");
        local
            .update(cx, |root, _, cx| {
                let term = pane(root, 1, cx);
                term.update(cx, |v, cx| {
                    v.agent_started = std::time::Instant::now() + std::time::Duration::from_secs(1);
                    record(v, cx);
                });
            })
            .unwrap();
        cx.simulate_keystrokes(local.into(), "enter");
        local
            .update(cx, |root, _, _| {
                assert!(root.dashboard.as_ref().unwrap().feed.note.is_some());
                assert_eq!(root.workspace_state.active, 0);
            })
            .unwrap();
        cx.simulate_keystrokes(local.into(), "home enter");
        local
            .update(cx, |root, _, _| {
                assert!(root.dashboard.is_none());
                assert_eq!(root.workspace_state.active, 1);
            })
            .unwrap();
    }

    #[gpui::test]
    fn agent_activity_keeps_cursor_visible_until_eviction(cx: &mut gpui::TestAppContext) {
        setup(cx);
        let (root, cx) = cx.add_window_view(workspace);
        cx.simulate_resize(gpui::size(gpui::px(1380.), gpui::px(820.)));
        let term = cx.update(|_, cx| {
            let term = pane(root.read(cx), 1, cx);
            report(term.clone(), "Codex", State::Working, cx);
            term
        });
        let burst = |cx: &mut gpui::VisualTestContext, n: usize| {
            cx.update(|_, cx| {
                term.update(cx, |v, cx| {
                    for _ in 0..n {
                        let report = &mut v.program_status.as_mut().unwrap().record;
                        report.state = if report.state == State::Working {
                            State::Blocked
                        } else {
                            State::Working
                        };
                        record(v, cx);
                    }
                })
            });
            cx.background_executor
                .advance_clock(std::time::Duration::from_millis(500));
            cx.run_until_parked();
        };
        burst(cx, 10);
        cx.simulate_keystrokes("ctrl-alt-a f end");
        cx.run_until_parked();
        burst(cx, 8);
        cx.simulate_resize(gpui::size(gpui::px(760.), gpui::px(600.)));
        cx.run_until_parked();
        burst(cx, 2);
        cx.update(|_, cx| {
            let b = root.read(cx).dashboard.as_ref().unwrap();
            let h = &b.feed;
            assert_eq!(h.selected, Some(1));
            assert_eq!(h.selected_row, 19);
            let item = h.scroll.bounds_for_item(19).unwrap();
            let viewport = h.scroll.bounds();
            let offset = h.scroll.offset().y;
            assert!(
                item.top() + offset >= viewport.top()
                    && item.bottom() + offset <= viewport.bottom(),
                "{item:?} offset {offset:?} viewport {viewport:?}"
            );
        });
        let latest = cx.debug_bounds("activity-new").unwrap();
        cx.simulate_click(latest.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let h = &root.read(cx).dashboard.as_ref().unwrap().feed;
            assert_eq!(h.selected, Some(20));
            assert_eq!(h.newest_seen, 20);
            assert_eq!(h.scroll.offset().y, gpui::px(0.));
        });
        burst(cx, LIMIT);
        cx.simulate_keystrokes("enter");
        cx.update(|_, cx| {
            let r = root.read(cx);
            let h = &r.dashboard.as_ref().unwrap().feed;
            assert!(h.selected.is_none() && h.note.is_some());
            assert_eq!(r.workspace_state.active, 0);
        });
        cx.simulate_keystrokes("home enter");
        cx.update(|_, cx| {
            assert!(root.read(cx).dashboard.is_none());
            assert_eq!(root.read(cx).workspace_state.active, 1);
        });
    }

    #[gpui::test]
    fn agent_activity_private_labels_and_manual_scroll(cx: &mut gpui::TestAppContext) {
        setup(cx);
        let h = cx.add_window(workspace);
        cx.simulate_window_resize(h.into(), gpui::size(gpui::px(1260.), gpui::px(780.)));
        cx.run_until_parked();
        let term = h
            .update(cx, |r, _, cx| {
                let term = pane(r, 0, cx);
                r.workspace_state.entries[0].name = "Sensitive workspace".into();
                report(term.clone(), "Sensitive label", State::Working, cx);
                term.update(cx, |v, cx| {
                    v.git_branch = Some("Sensitive branch".into());
                    let record = &mut v.program_status.as_mut().unwrap().record;
                    record.id = "rmux-codex".into();
                    record.title = "Sensitive prompt".into();
                    record.message = "Sensitive message".into();
                    super::record(v, cx);
                });
                term
            })
            .unwrap();
        let burst = |cx: &mut gpui::TestAppContext, n: usize| {
            term.update(cx, |v, cx| {
                for _ in 0..n {
                    let report = &mut v.program_status.as_mut().unwrap().record;
                    report.state = if report.state == State::Working {
                        State::Blocked
                    } else {
                        State::Working
                    };
                    record(v, cx);
                }
            });
            cx.background_executor
                .advance_clock(std::time::Duration::from_millis(550));
            cx.run_until_parked();
        };
        burst(cx, 36);
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a f");
        cx.run_until_parked();
        h.update(cx, |r, _, cx| {
            let b = r.dashboard.as_ref().unwrap();
            assert_eq!(b.cards[0].app, "Sensitive label");
            assert_eq!(b.cards[0].name, "Sensitive workspace");
            assert_eq!(
                cx.global::<Feed>().events.front().unwrap().provider,
                "Sensitive label"
            );
            let scroll = &b.feed.scroll;
            scroll.set_offset(gpui::point(gpui::px(0.), gpui::px(-985.)));
            cx.notify();
        })
        .unwrap();
        cx.run_until_parked();
        let top = h
            .update(cx, |r, _, _| {
                let feed = &r.dashboard.as_ref().unwrap().feed;
                assert!(feed.scroll.top_item() > 5);
                feed.rows[feed.first_visible()]
            })
            .unwrap();
        burst(cx, 8);
        h.update(cx, |r, _, cx| {
            let feed = &r.dashboard.as_ref().unwrap().feed;
            let index = feed.rows.iter().position(|&id| id == top).unwrap();
            let scroll = &feed.scroll;
            let y = scroll.bounds_for_item(index).unwrap().top() + scroll.offset().y;
            assert!(
                (y - scroll.bounds().top()).abs() <= gpui::px(1.),
                "{y:?} vs {:?}",
                scroll.bounds()
            );
            assert_eq!(feed.selected, Some(37));
            let mut prefs = cx.global::<Preferences>().clone();
            prefs.agents_privacy = true;
            cx.set_global(prefs);
            cx.refresh_windows();
        })
        .unwrap();
        cx.run_until_parked();
        let check = |cx: &mut gpui::TestAppContext| {
            h.update(cx, |r, _, cx| {
                let b = r.dashboard.as_ref().unwrap();
                let index = b.feed.rows.iter().position(|&id| id == top).unwrap();
                let scroll = &b.feed.scroll;
                let y = scroll.bounds_for_item(index).unwrap().top() + scroll.offset().y;
                assert!(
                    (y - scroll.bounds().top()).abs() <= gpui::px(1.),
                    "{y:?} vs {:?}, index {index}, top {}, offset {:?}, item {:?}",
                    scroll.bounds(),
                    b.feed.first_visible(),
                    scroll.offset(),
                    scroll.bounds_for_item(index)
                );
                let card = &b.cards[0];
                assert_eq!(card.app, "Codex");
                assert_eq!(card.name, "Workspace 1");
                assert_eq!(card.location, "Tab 1 · Pane 1");
                assert!(card.branch.is_none() && card.directory.is_none());
                assert!(card.message.is_empty() && card.task.is_empty() && card.lines.is_empty());
                assert!(
                    cx.global::<Feed>()
                        .events
                        .iter()
                        .all(|e| e.provider == "Codex")
                );
            })
            .unwrap();
        };
        check(cx);
        cx.simulate_window_resize(h.into(), gpui::size(gpui::px(740.), gpui::px(850.)));
        cx.run_until_parked();
        check(cx);
        burst(cx, 2);
        check(cx);
        cx.simulate_keystrokes(h.into(), "home");
        cx.run_until_parked();
        h.update(cx, |r, _, _| {
            assert_eq!(r.dashboard.as_ref().unwrap().feed.newest_seen, 47)
        })
        .unwrap();
    }

    #[gpui::test]
    fn agent_activity_bounded_and_collapsible(cx: &mut gpui::TestAppContext) {
        setup(cx);
        let window = cx.add_window(workspace);
        cx.run_until_parked();
        window
            .update(cx, |r, _, cx| {
                let term = pane(r, 0, cx);
                report(term.clone(), "Claude", State::Working, cx);
                term.update(cx, |v, cx| {
                    for i in 0..LIMIT + 5 {
                        v.program_status.as_mut().unwrap().record.state = if i % 2 == 0 {
                            State::Working
                        } else {
                            State::Done
                        };
                        record(v, cx);
                    }
                    let feed = cx.global::<Feed>();
                    assert_eq!(feed.events.len(), LIMIT);
                    assert_eq!(feed.events.back().unwrap().serial, 6);
                });
            })
            .unwrap();
        cx.simulate_keystrokes(window.into(), "ctrl-alt-a f escape");
        window
            .update(cx, |r, _, cx| {
                let b = r.dashboard.as_ref().unwrap();
                assert!(!b.feed.open());
                assert_eq!(Panel::default().width(1120.), 1120.);
                let mut p = cx.global::<Preferences>().clone();
                p.agents_completed = false;
                cx.set_global(p);
                assert!(visible(b, cx).iter().all(|e| e.state != State::Done));
            })
            .unwrap();
        cx.simulate_keystrokes(window.into(), "i f");
        window
            .update(cx, |r, _, _| {
                let b = r.dashboard.as_ref().unwrap();
                assert!(b.tools.inbox() && b.feed.open());
                assert_eq!(b.feed.width(1120.), 1120. - super::PANEL);
                assert_eq!(b.feed.width(580.), 580.);
            })
            .unwrap();
        cx.simulate_keystrokes(window.into(), "escape escape n f");
        window
            .update(cx, |r, _, _| {
                let b = r.dashboard.as_ref().unwrap();
                assert!(b.tools.dialog() && !b.feed.open());
            })
            .unwrap();
    }
}
