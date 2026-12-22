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
    state: State,
    badge: &'static str,
}

#[derive(Default)]
struct Feed {
    serial: usize,
    events: VecDeque<Event>,
}
impl gpui::Global for Feed {}

pub(crate) fn clear_if_disabled(cx: &mut App) {
    if !cx.global::<Preferences>().agents_enabled && cx.try_global::<Feed>().is_some() {
        cx.global_mut::<Feed>().events.clear();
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
                && event.provider == record.app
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
        provider: record.app.clone(),
        state: record.state,
        badge,
    });
    feed.events.truncate(LIMIT);
}

#[derive(Default)]
pub(super) struct Panel {
    open: bool,
    selected: Option<usize>,
    scroll: ScrollHandle,
    last_seen: usize,
    last_tick: Option<Instant>,
    note: Option<&'static str>,
}

impl Panel {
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
            board.feed.selected = visible(board, cx).first().map(|event| event.serial);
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
                board.toggle_scope();
                board.feed.selected = visible(board, cx).first().map(|event| event.serial);
                board.feed.scroll = ScrollHandle::new();
                board.feed.note = None;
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
        let provider = if event.provider.is_empty() {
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
