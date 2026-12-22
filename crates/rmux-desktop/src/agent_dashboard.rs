//! The overview never sends input to a reporting terminal.
#[path = "agent_summary.rs"]
mod summary;
#[path = "agent_focus.rs"]
mod focus;
#[path = "agent_feed.rs"]
pub(crate) mod feed;
#[path = "agent_git.rs"]
mod git;
#[path = "agent_tools.rs"]
mod tools;
use super::*;
use crate::chrome_style as color;
use rmux_terminal::program_status::State;

fn pane_tabs(board: &Dashboard, split: bool, cx: &Context<WorkspaceWindow>) -> Div {
    let open = split || board.summary_visible() || board.feed.open();
    let mut strip = div().debug_selector(|| "agent-pane-tabs".into())
        .flex().flex_none().h(px(42.)).gap_1().px_1().pt_1()
        .when(open, |d| d.bg(color::hover()).when(split, |d| d.border_l_1().border_color(color::border())))
        .when(!open, |d| d.bg(color::elevated()).rounded_l_lg().pb_1())
        .when(split, |d| d.w(px(feed::PANEL)))
        .when(!split, |d| d.w_full());
    for (id, label, key, active) in [
        ("toggle-summary", "Summary", "S", board.summary_visible()),
        ("toggle-activity", "Activity", "F", board.feed.open() || (split && !board.summary_visible())),
    ] {
        let tab = div().id(id).debug_selector(move || id.into())
            .relative().flex().flex_1().min_w_0().h_full()
            .items_center().justify_center().gap_2()
            .when(open, |d| d.rounded_t_md())
            .when(!open, |d| d.rounded_md())
            .text_size(px(14.)).cursor_pointer()
            .text_color(color::muted())
            .when(active, |d| d.bg(color::background())
                .text_color(color::foreground()).font_weight(FontWeight::SEMIBOLD)
                .child(div().absolute().top_0().left_2().right_2().h(px(2.))
                    .rounded_full().bg(color::accent())))
            .when(!active, |d| d.hover(|s| s.bg(color::hover_strong()).text_color(color::foreground())))
            .on_click(cx.listener(move |root, e: &ClickEvent, w, cx| {
                if !e.standard_click() { return; }
                cx.stop_propagation();
                if key == "F" {
                    root.toggle_activity(w, cx);
                } else if let Some(b) = &root.dashboard {
                    b.focus.focus(w);
                    root.summary_key("s", w, cx);
                    cx.notify();
                }
            }))
            .child(label)
            .child(crate::keycap::cap(key));
        strip = strip.child(tab);
    }
    strip
}

fn test_summary(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("test result: ")
        || line.starts_with("Tests: ")
        || line.starts_with("Test Suites: ")
}

pub(super) fn needs_attention(state: State) -> bool {
    matches!(state, State::Blocked | State::Error)
}

#[path = "agent_filters.rs"]
mod filters;
use filters::Filter;

impl Filter {
    fn accepts(self, card: &Card) -> bool {
        match self {
            Self::All => true,
            Self::Attention => card.attention(),
            Self::Working => card.state == State::Working && !card.quiet,
            Self::Done => card.state == State::Done,
        }
    }
}

#[derive(PartialEq)]
struct Card {
    id: EntityId,
    generation: u64,
    started: std::time::Instant,
    workspace: EntityId,
    window: Option<AnyWindowHandle>,
    name: String,
    location: String,
    app: String,
    private_provider: &'static str,
    numbers: (usize, usize, usize, usize),
    badge: &'static str,
    state: State,
    progress: Option<u8>,
    output: Option<u64>,
    lines: Vec<String>,
    revision: u64,
    terminal: WeakEntity<TerminalView>,
    directory: Option<std::path::PathBuf>,
    branch: Option<String>,
    task: String,
    message: String,
    elapsed: u64,
    usage: Option<crate::agent_usage::Reading>,
    last_report: Option<crate::agent_usage::Age>,
    review: bool,
    snooze_minutes: Option<u64>,
    quiet: bool,
    quiet_minutes: Option<u64>,
}

impl Card {
    fn redact(&mut self) {
        let (window, workspace, tab, pane) = self.numbers;
        self.name = format!("Workspace {workspace}");
        self.location = if self.window.is_some() {
            format!("Window {window} · Tab {tab} · Pane {pane}")
        } else {
            format!("Tab {tab} · Pane {pane}")
        };
        self.app = self.private_provider.into();
        self.branch = None;
        self.directory = None;
        self.usage = None;
    }
    fn status_tint(&self) -> gpui::Rgba {
        match self.state {
            State::Working if self.quiet => color::warning(),
            State::Blocked => color::warning(),
            State::Error => color::danger(),
            State::Done => color::success(),
            State::Idle => color::muted(),
            State::Working if color::background().g < 0.5 => rgb(0x86b8f5),
            State::Working => rgb(0x245f99),
        }
    }
    fn attention(&self) -> bool {
        self.quiet || needs_attention(self.state)
    }
}

pub(super) struct Dashboard {
    inspector: focus::Inspector,
    tools: tools::Tools,
    feed: feed::Panel,
    summary: Option<summary::Panel>,
    pinned: bool,
    pane_focused: bool,
    cards: Vec<Card>,
    selected: Option<EntityId>,
    explicit_selection: bool,
    stale: bool,
    filter: Filter,
    local: bool,
    expanded: bool,
    columns: usize,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _refresh: Task<()>,
}

pub(super) fn preview(text: &str) -> Vec<String> {
    let mut lines = text
        .lines()
        .rev()
        .map(str::trim_end)
        .filter(|s| !s.is_empty())
        .take(14)
        .map(|line| {
            line.chars()
                .filter(|c| {
                    !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                })
                .take(160)
                .collect()
        })
        .collect::<Vec<_>>();
    lines.reverse();
    lines
}

impl Dashboard {
    fn visible(&self) -> impl Iterator<Item = &Card> {
        self.cards
            .iter()
            .filter(|c| (!self.local || c.window.is_none()) && self.filter.accepts(c))
    }
    fn set_filter(&mut self, filter: Filter) {
        self.filter = filter;
        self.choose_first();
    }
    fn toggle_scope(&mut self, cx: &App) {
        self.summary = None;
        self.local = !self.local;
        if self.feed.open() {
            self.latest_activity(cx);
        }
        self.choose_first();
    }
    fn choose_first(&mut self) {
        let id = self.visible().next().map(|c| c.id);
        self.selected = id;
        self.explicit_selection = false;
        self.stale = false;
        self.expanded = false;
        self.scroll = ScrollHandle::new();
    }
    fn reconcile(&mut self, mut cards: Vec<Card>) -> bool {
        // Preserve existing positions and append newcomers, even after a move.
        let positions: std::collections::HashMap<_, _> = self
            .cards
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id, i))
            .collect();
        cards.sort_by_key(|c| positions.get(&c.id).copied().unwrap_or(usize::MAX));
        if cards == self.cards {
            return false;
        }
        self.cards = cards;
        if !self.visible().any(|c| Some(c.id) == self.selected) {
            let lost = self.selected.is_some() || self.stale;
            self.choose_first();
            self.stale = lost;
        }
        true
    }
}

impl WorkspaceWindow {
    pub(super) fn agents_disabled(&mut self, cx: &mut Context<Self>) {
        self.notice = Some("Enable Agents in Settings → Agents to use this view.".into());
        cx.notify();
    }
    pub(super) fn leave_dashboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dashboard.take().is_some() {
            self.select(self.workspace_state.active, window, cx);
            cx.notify();
        }
    }
    pub(super) fn toggle_dashboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !cx.global::<Preferences>().agents_enabled {
            self.agents_disabled(cx);
            return;
        }
        if self.automation_available(cx).is_err() {
            return;
        }
        if self.dashboard.as_ref().is_some_and(|b|b.inspector.dedicated()){
            self.exit_detail(window,cx);
            return;
        }
        self.close_inspectors(window, cx);
        if self.dashboard.is_some() {
            self.leave_dashboard(window, cx);
            return;
        }
        self.mission = None;
        self.remember_focus(window, cx);
        let focus = cx.focus_handle();
        focus.focus(window);
        let current = window.window_handle();
        let refresh = cx.spawn(async move |root, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(450))
                    .await;
                if !root
                    .update(cx, |root, cx| root.refresh_dashboard(current, cx))
                    .unwrap_or(false)
                {
                    break;
                }
            }
        });
        self.dashboard = Some(Dashboard {
            inspector: Default::default(),
            tools: tools::Tools::default(),
            feed: feed::Panel::default(),
            summary: None,
            pinned: false,
            pane_focused: false,
            cards: Vec::new(),
            selected: None,
            explicit_selection: false,
            stale: false,
            filter: Filter::All,
            local: false,
            expanded: false,
            columns: 1,
            focus,
            scroll: ScrollHandle::new(),
            _refresh: refresh,
        });
        self.refresh_dashboard(current, cx);
        cx.notify();
    }

    #[cfg(all(test, unix, feature = "ui-tests"))]
    pub(super) fn agent_previews_for_test(&self) -> Option<Vec<Option<u64>>> {
        self.dashboard
            .as_ref()
            .map(|d| d.visible().map(|card| card.output).collect())
    }

    fn refresh_dashboard(&mut self, current: AnyWindowHandle, cx: &mut Context<Self>) -> bool {
        let Some(board) = self.dashboard.as_ref() else {
            return false;
        };
        let prefs = cx.global::<Preferences>();
        if !prefs.agents_enabled {
            return false;
        }
        let previews = prefs.agents_previews && !prefs.agents_privacy;
        let old: std::collections::HashMap<_, _> = board.cards.iter().map(|c| (c.id, c)).collect();
        let mut cards = Vec::new();
        self.visit_agents(
            current,
            cx,
            |destination, (index, position), entry, tab_no, tab, pane_no, terminal, summary| {
                let record = &summary.record;
                if !prefs.agents_completed && record.state == State::Done {
                    return;
                }
                let id = terminal.entity_id();
                let view = terminal.read(cx);
                let label = tab
                    .custom_title
                    .clone()
                    .unwrap_or_else(|| format!("Tab {}", tab_no + 1));
                let location = if destination.is_some() {
                    format!("Window {} · {label} · Pane {}", index + 1, pane_no + 1)
                } else {
                    format!("{label} · Pane {}", pane_no + 1)
                };
                let (badge, _) = pane_view::task_badge(record);
                let quiet = view.agent_quiet();
                let mut card = Card {
                    id,
                    generation: view.agent_generation,
                    started:view.agent_started,
                    workspace: entry.workspace.entity_id(),
                    window: destination,
                    name: entry.name.clone(),
                    private_provider: private_agent_provider(&record.id),
                    numbers: (index + 1, position + 1, tab_no + 1, pane_no + 1),
                    location,
                    app: match record.app.as_str() {
                        "" => "Program".into(),
                        "codex" if record.id.is_empty() => "Codex".into(),
                        _ => record.app.clone(),
                    },
                    badge: if quiet { "Quiet" } else { badge },
                    quiet,
                    quiet_minutes: view.agent_quiet_minutes(),
                    state: record.state,
                    progress: record.progress,
                    usage: if summary.count == 1 && crate::agent_usage::allowed(cx) {
                        view.agent_usage.as_ref().and_then(|m| m.dashboard_reading(&record.id, &record.app))
                    } else {
                        None
                    },
                    last_report: view.agent_last_report.map(|at| at.age()),
                    output: None,
                    lines: vec![],
                    terminal: terminal.downgrade(),
                    revision: view.program_status_revision,
                    directory: view
                        .agent_directory
                        .clone()
                        .or_else(|| view.snapshot_directory.clone())
                        .filter(|_| view.session.remote_destination().is_none()),
                    branch: view.git_branch.clone(),
                    task: if previews {
                        if record.title.is_empty() {
                            view.agent_task.clone().unwrap_or_default()
                        } else {
                            record.title.clone()
                        }
                    } else {
                        String::new()
                    },
                    message: if previews {
                        record.message.clone()
                    } else {
                        String::new()
                    },
                    elapsed: view
                        .agent_elapsed
                        .unwrap_or_else(|| view.agent_started.elapsed())
                        .as_secs(),
                    review: view.agent_review,
                    snooze_minutes: view.agent_snooze_minutes(),
                };
                if previews
                    && (!board.local || destination.is_none())
                    && (board.tools.inbox() || board.filter.accepts(&card))
                    && (!board.expanded || board.selected == Some(id))
                {
                    let bytes = view.session.output_bytes();
                    if let Some(previous) = old.get(&id).filter(|c| c.output == Some(bytes)) {
                        card.output = Some(bytes);
                        card.lines = previous.lines.clone();
                    } else if let Ok(Some(frame)) = view.session.try_frame() {
                        card.output = Some(bytes);
                        card.lines = preview(&frame.text_with_limit(32768).0);
                    }
                }
                // Highlight an actual test summary from the visible terminal, never infer a result from progress.
                if card.message.is_empty()
                    && let Some(summary) = card.lines.iter().rev().find(|s| test_summary(s))
                {
                    card.message = summary.clone();
                }
                if prefs.agents_privacy { card.redact(); }
                cards.push(card);
            },
        );
        let board = self.dashboard.as_mut().unwrap();
        if !prefs.agents_completed {
            board.tools.hide_done();
        }
        if !prefs.agents_completed && board.filter == Filter::Done {
            board.filter = Filter::All;
            board.choose_first();
            cx.notify();
        }
        board.tools.sync_inbox(&cards, board.local);
        let activity_changed = board.feed.changed(cx);
        let cards_changed = board.reconcile(cards);
        if cards_changed || activity_changed {
            board.sync_activity(cx);
        }
        if cards_changed || activity_changed || board.tools.channel_changed() {
            cx.notify();
        }
        self.update_schedule_inbox(false, cx);
        self.update_agent_stats(cx);
        true
    }

    fn open_card(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self
            .dashboard
            .as_ref()
            .and_then(|d| d.visible().find(|c| c.id == id))
        else {
            return;
        };
        let (target, workspace) = (card.window, card.workspace);
        let result = if let Some(other) = target {
            other
                .downcast::<Self>()
                .ok_or_else(|| anyhow::anyhow!("Window closed"))
                .and_then(|handle| {
                    handle.update(cx, |root, window, cx| -> Result<()> {
                        root.focus_agent(workspace, id, window, cx)?;
                        activate_destination(window, cx);
                        Ok(())
                    })?
                })
        } else {
            self.focus_agent(workspace, id, window, cx)
        };
        if let Err(error) = result {
            self.notice = Some(format!("Agents — {error}"));
            self.refresh_dashboard(window.window_handle(), cx);
            cx.notify();
        }
    }

    fn dashboard_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if !key.modifiers.modified() && self.inspector_key(&key.key,window,cx){
            cx.stop_propagation();
            return;
        }
        if !self.dashboard.as_ref().is_some_and(|b| b.inspector.single && !b.tools.active()) {
            if !key.modifiers.modified() && self.summary_key(&key.key, window, cx) {
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if self.dashboard.as_ref().is_some_and(|b| b.summary_visible() && (!b.pinned || b.pane_focused)) { return; }
            if !key.modifiers.modified() && self.activity_key(&key.key, window, cx) {
                cx.stop_propagation();
                cx.notify();
                return;
            }
        }
        let Some(board) = self.dashboard.as_mut() else {
            return;
        };
        let m = key.modifiers;
        if board.feed.open() && (!board.pinned || board.pane_focused) && board.focus.is_focused(window) && !board.tools.dialog() && m.shift {
            return;
        }
        if board.tools.active()
            || (!m.modified() && matches!(key.key.as_str(), "i" | "n" | "g" | "h" | "b" | "d"))
        {
            self.agent_tool_key(key, window, cx);
            return;
        }
        if m.platform || m.control || m.alt {
            return;
        }
        if let Some(filter) = Filter::shortcut(
            &key.key,
            m.shift,
            board.filter as usize,
            cx.global::<Preferences>().agents_completed,
        ) {
            board.set_filter(filter);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if m.modified() {
            return;
        }
        let ids = board.visible().map(|c| c.id).collect::<Vec<_>>();
        let pos = ids
            .iter()
            .position(|id| Some(*id) == board.selected)
            .unwrap_or(0);
        match key.key.as_str() {
            "w" => board.toggle_scope(cx),
            "escape" if board.expanded => {
                board.expanded = false;
                board.scroll.scroll_to_item(pos / board.columns);
            }
            "escape" => self.leave_dashboard(window, cx),
            "enter" if board.stale => board.stale = false,
            "enter" => {
                if let Some(id) = board.selected {
                    self.open_card(id, window, cx);
                }
            }
            "space"
                if !ids.is_empty()
                    && cx.global::<Preferences>().agents_previews
                    && !cx.global::<Preferences>().agents_privacy =>
            {
                board.explicit_selection = true;
                board.expanded = !board.expanded;
                board.scroll.scroll_to_item(if board.expanded {
                    0
                } else {
                    pos / board.columns
                });
            }
            "up" | "down" | "left" | "right" | "home" | "end" if !ids.is_empty() => {
                let next = match key.key.as_str() {
                    "up" => pos.saturating_sub(board.columns),
                    "left" => pos.saturating_sub(1),
                    "down" => pos + board.columns,
                    "right" => pos + 1,
                    "home" => 0,
                    _ => ids.len() - 1,
                }
                .min(ids.len() - 1);
                board.selected = Some(ids[next]);
                board.explicit_selection = true;
                board.stale = false;
                if !board.expanded {
                    board.scroll.scroll_to_item(next / board.columns);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn overview_button(
        &self,
        agents: bool,
        count: usize,
        shortcut: Option<String>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (id, icon, title, active) = if agents {
            (
                "agents-sidebar",
                "agents",
                "Agents",
                self.dashboard.is_some(),
            )
        } else {
            (
                "mission-sidebar",
                "mission",
                "Mission Control",
                self.mission.is_some(),
            )
        };
        let sharing = agents && self.remote.is_some();
        let request = sharing && self.remote.as_ref().is_some_and(|host| host.request_pending());
        let screen = sharing && self.remote.as_ref().is_some_and(|host| host.sharing_screen());
        let show_hints = cx.global::<Preferences>().sidebar_shortcut_hints;
        let narrow = width < 200.
            || (width < 225. && shortcut.as_ref().is_some_and(|key| key.chars().count() > 4));
        let tint = if active {
            color::accent()
        } else {
            color::muted()
        };
        crate::sidebar_presentation::destination(id, active)
            .debug_selector(|| id.into())
            .hover(|style| style.bg(color::hover()))
            .mt_1()
            .h(px(36.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_1()
            .text_color(tint)
            .when(show_hints, |b| {
                b.tooltip(move |w, cx| {
                    let action: &dyn Action = if agents {
                        &ToggleAgentDashboard
                    } else {
                        &ToggleMissionControl
                    };
                    let hint = w.focused(cx).and_then(|f| shortcuts::hint(action, &f, w));
                    crate::keycap::tooltip(title, hint, cx)
                })
            })
            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                if e.standard_click() {
                    if agents {
                        this.toggle_dashboard(w, cx)
                    } else {
                        this.toggle_mission(w, cx)
                    }
                }
            }))
            .when(!narrow || !show_hints || shortcut.is_none(), |d| {
                d.child(icons::icon(icon).text_color(tint))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(!narrow && !sharing, |label| label.truncate())
                    .when(sharing, |label| label.flex().flex_col().line_height(px(14.)))
                    .when(narrow, |label| {
                        label.whitespace_normal().line_height(px(14.))
                    })
                    .text_size(px(if narrow { 12. } else { 13. }))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .child(title)
                    .when(sharing, |label| label.child(div().text_size(px(10.))
                        .text_color(if screen || request { color::warning() } else { color::success() })
                        .child(if screen { "Screen on" } else if request { "Request" } else { "Sharing" }))),
            )
            .when(count > 0 && cx.global::<Preferences>().agents_count, |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .mr_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .h(px(18.))
                        .min_w(px(18.))
                        .px(px(4.))
                        .rounded_full()
                        .bg(Rgba { a: 0.12, ..color::warning() })
                        .border_1()
                        .border_color(Rgba { a: 0.32, ..color::warning() })
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color::warning())
                        .child(count.to_string()),
                )
            })
            .when(show_hints, |d| {
                d.when_some(shortcut, |d, key| {
                    d.child(
                        crate::keycap::cap(key)
                            .max_w(px(64.))
                            .debug_selector(move || format!("{id}-shortcut")),
                    )
                })
            })
    }
    pub(super) fn dashboard_view(
        &mut self,
        sidebar_width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefs = cx.global::<Preferences>();
        let previews = prefs.agents_previews && !prefs.agents_privacy;
        let completed = prefs.agents_completed;
        let private = prefs.agents_privacy;
        self.dashboard.as_mut().unwrap().clear_private_summary(cx);
        self.dashboard.as_mut().unwrap().tools.forget_memory(cx);
        self.dashboard.as_mut().unwrap().tools.clear_private_handoff(cx);
        self.dashboard.as_mut().unwrap().tools.clear_private_test(cx);
        self.dashboard.as_mut().unwrap().tools.clear_private_github(cx);
        let width =
            f32::from(window.viewport_size().width) - if self.sidebar && !self.agent_detail_open() { sidebar_width } else { 0. };
        let board = self.dashboard.as_mut().unwrap();
        board.pinned = !board.tools.active() && width >= feed::MIN_SPLIT && crate::agent_tasks::path(cx).is_some();
        if !previews {
            board.expanded = false;
            for card in &mut board.cards {
                if private { card.redact(); }
                card.task.clear();
                card.message.clear();
                card.lines.clear();
                card.output = None;
            }
        }
        board.activity_layout(width, window, cx);
        board.tools.layout_tasks(board.feed.width(width), window, cx);
        let dialog = board.tools.dialog();
        let overlay = dialog.then(|| self.agent_tool_view(window, cx));
        if !dialog && self.dashboard.as_ref().unwrap().tools.active() {
            return self.agent_tool_view(window, cx);
        }
        self.prepare_inspector(width,window,cx);
        if self.dashboard.as_ref().unwrap().inspector.dedicated(){return self.detail_view(cx)}
        let board=self.dashboard.as_mut().unwrap();
        let grid_width = board.summary_width(width);
        board.columns = if grid_width < 640. {
            1
        } else if grid_width < 1120. {
            2
        } else if grid_width < 1480. {
            3
        } else {
            4
        };
        let expanded = board.expanded;
        let local = board.local;
        let columns = if expanded { 1 } else { board.columns };
        let cards: Vec<_> = board
            .visible()
            .filter(|c| !expanded || Some(c.id) == board.selected)
            .collect();
        let height = f32::from(window.viewport_size().height);
        let show_usage = crate::agent_usage::allowed(cx);
        let extra = if show_usage && cards.iter().any(|c| c.usage.is_some()) { 26. } else { 0. };
        let card_height = if expanded {
            (height - 146.).max(310. + extra)
        } else if !previews {
            146. + extra
        } else {
            ((height - 162.) / 2.).clamp(220. + extra, 310. + extra)
        };
        let mut filters = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .px_3()
            .pb_2()
            .flex_shrink_0();
        for (index, (filter, label)) in Filter::OPTIONS.into_iter().enumerate() {
            if filter == Filter::Done && !completed {
                continue;
            }
            let count = board
                .cards
                .iter()
                .filter(|c| (!local || c.window.is_none()) && filter.accepts(c))
                .count();
            let selected = filter == board.filter;
            filters = filters.child(
                div()
                    .id(("agents-filter", index))
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .text_size(px(13.))
                    .border_b_2()
                    .border_color(if selected {
                        color::accent()
                    } else {
                        gpui::transparent_black().into()
                    })
                    .text_color(if selected {
                        color::accent()
                    } else {
                        color::muted()
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(color::hover()))
                    .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                        if e.standard_click()
                            && let Some(board) = this.dashboard.as_mut()
                        {
                            board.set_filter(filter);
                            board.focus.focus(w);
                            cx.notify();
                        }
                    }))
                    .child(format!("{label}  {count}"))
                    .child(crate::keycap::cap((index + 1).to_string())),
            );
        }
        let filters = if crate::agent_tasks::path(cx).is_some() {
            let split = width >= feed::MIN_SPLIT;
            div().flex().flex_none()
                .when(split, |d| d.items_end())
                .when(!split, |d| d.flex_col())
                .child(filters.when(split, |d| d.flex_1().min_w_0().pb_0()))
                .child(focus::controls(board, split, cx))
        } else {
            filters.child(feed::toggle(board, cx).ml_auto())
        };
        let mut grid = div()
            .id("agent-grid")
            .pt_2()
            .flex_1()
            .min_h_0()
            .px_3()
            .pb_2()
            .overflow_y_scroll()
            .track_scroll(&board.scroll)
            .flex()
            .flex_col()
            .gap_2();
        if cards.is_empty() {
            let message = if board.cards.is_empty() {
                "No reports yet. Choose New agent or start a configured session in a terminal."
            } else {
                "No agents match this filter."
            };
            grid = grid.child(
                div()
                    .p_4()
                    .text_sm()
                    .text_color(color::muted())
                    .child(message),
            );
        }
        for group in cards.chunks(columns) {
            let mut row = div()
                .flex()
                .w_full()
                .flex_shrink_0()
                .gap_2()
                .h(px(card_height));
            for c in group {
                let selected = Some(c.id) == board.selected;
                let id = c.id;
                let tint = c.status_tint();
                let status = if let Some(p) = c.progress {
                    format!("{} {p}%", c.badge)
                } else {
                    c.badge.to_string()
                };
                let usage = c.usage.filter(|_| show_usage);
                let mut reserved = if usage.is_some() { 26. } else { 0. };
                if expanded {
                    reserved *= 2.;
                    if c.last_report.is_some() { reserved += 26.; }
                }
                let task = if previews && !c.task.is_empty() {
                    &c.task
                } else {
                    &c.name
                };
                let mut context = format!(
                    "{} · {}",
                    c.app,
                    if task == &c.name {
                        &c.location
                    } else {
                        &c.name
                    }
                );
                if let Some(branch) = &c.branch {
                    context.push_str(&format!(" / {branch}"));
                }
                if task != &c.name && (expanded || c.window.is_some()) {
                    context.push_str(&format!(" · {}", c.location));
                }
                let mut pane = div()
                    .id(("agent-card", id))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .p_3()
                    .gap_2()
                    .border_2()
                    .rounded_lg()
                    .border_color(if selected {
                        color::selected_border()
                    } else {
                        color::border()
                    })
                    .bg(color::elevated())
                    .cursor_pointer()
                    .hover(|s| s.bg(color::hover()))
                    .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                        if e.standard_click() {
                            this.open_card(id, w, cx)
                        }
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(task.clone()),
                            )
                            .child(tools::badge(status, tint)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .mb_1()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(color::muted())
                                    .child(context),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(color::muted())
                                    .child(tools::duration(c.elapsed)),
                            ),
                    );
                let metric = |text: String, warning: bool| {
                    div().flex_shrink_0().truncate().text_xs().line_height(px(18.))
                        .text_color(if warning { color::warning() } else { color::muted() })
                        .child(text)
                };
                if let Some(reading) = usage {
                    let (compact, detail) = reading.lines();
                    pane = pane.child(metric(compact, reading.warning()));
                    if expanded {
                        pane = pane.child(metric(detail, false));
                    }
                }
                if expanded && let Some(age) = c.last_report {
                    pane = pane.child(metric(format!("Last status report · {}", age.label()), age.uncertain()));
                }
                if previews {
                    if !c.message.is_empty() && &c.message != task && !c.lines.contains(&c.message)
                    {
                        pane = pane.child(div().text_sm().truncate().child(c.message.clone()));
                        reserved += 30.;
                    }
                    // Keep the most recent complete line visible below the status and usage.
                    if c.progress.is_none() { reserved -= 12.; }
                    let line_count = (((card_height - 166. - reserved) / 18.).floor() as usize).clamp(1, 14);
                    let mut output = div()
                        .flex_1()
                        .min_h_0()
                        .bg(color::background())
                        .rounded_md()
                        .py_2()
                        .px_3()
                        .overflow_hidden()
                        .font_family(FONT_FAMILY)
                        .text_size(px(13.))
                        .line_height(px(18.));
                    for line in c
                        .lines
                        .iter()
                        .skip(c.lines.len().saturating_sub(line_count))
                    {
                        output = output.child(
                            div()
                                .truncate()
                                .when(line.starts_with("$ "), |d| d.text_color(color::warning()))
                                .when(line.starts_with('✓'), |d| d.text_color(color::success()))
                                .child(line.clone()),
                        );
                    }
                    pane = pane.child(output);
                }
                if let Some(p) = c.progress {
                    pane = pane.child(
                        div()
                            .h(px(4.))
                            .flex_shrink_0()
                            .bg(color::border())
                            .rounded_full()
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(p as f32 / 100.))
                                    .rounded_full()
                                    .bg(tint),
                            ),
                    );
                }
                let revision = c.revision;
                let directory = c.directory.clone();
                let stats = directory
                    .as_ref()
                    .and_then(|dir| board.tools.stats.get(dir))
                    .cloned();
                pane = pane.child(
                    div()
                        .mt_auto()
                        .flex()
                        .items_center()
                        .flex_shrink_0()
                        .text_xs()
                        .gap_2()
                        .when_some(directory, |d, path| {
                            d.child(
                                div()
                                    .id(("agent-changes", id))
                                    .flex_1()
                                    .truncate()
                                    .text_color(color::accent())
                                    .when_some(stats, |d, stats| d.child(tools::counts(stats)))
                                    .when(stats.is_none(), |d| d.child("Worktrees ↗"))
                                    .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                                        cx.stop_propagation();
                                        if e.standard_click() {
                                            this.show_agent_tools("g", Some(path.clone()), w, cx);
                                        }
                                    })),
                            )
                        })
                        .when(c.state == State::Done, |d| {
                            d.child(
                                div()
                                    .id(("review", id))
                                    .text_color(color::accent())
                                    .child(if c.review {
                                        "In review"
                                    } else {
                                        "Queue review"
                                    })
                                    .on_click(cx.listener(move |r, e: &ClickEvent, w, cx| {
                                        cx.stop_propagation();
                                        if e.standard_click() {
                                            r.mark_review((id, revision), w, cx);
                                        }
                                    })),
                            )
                        })
                        .child(
                            div()
                                .ml_auto()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(color::border())
                                .text_color(color::foreground())
                                .child(if needs_attention(c.state) {
                                    "Open request ↗"
                                } else {
                                    "Open terminal ↗"
                                }),
                        ),
                );
                row = row.child(pane);
            }
            for _ in group.len()..columns {
                row = row.child(div().flex_1().min_w_0());
            }
            grid = grid.child(row);
        }
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(color::background())
            .key_context("Agents")
            .track_focus(&board.focus)
            .on_key_down(cx.listener(Self::dashboard_key))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .flex_shrink_0()
                    .when(!self.sidebar && cfg!(target_os = "macos"), |d| {
                        d.pl(px(80.))
                    })
                    .child(
                        div()
                            .debug_selector(|| "agents-heading".into())
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(22.))
                            .on_mouse_down(MouseButton::Left, |_, w, _| {
                                window_geometry::drag_titlebar(w)
                            })
                            .child("Agents"),
                    )
                    .child(
                        div()
                            .id("agent-scope")
                            .debug_selector(|| "agent-scope".into())
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_sm()
                            .rounded_md()
                            .bg(color::elevated())
                            .px_2()
                            .py_1()
                            .cursor_pointer()
                            .hover(|s| s.bg(color::hover()))
                            .child(if local {
                                "This window ⇄"
                            } else {
                                "All windows ⇄"
                            })
                            .child(crate::keycap::cap("W"))
                            .on_click(cx.listener(|this, e: &ClickEvent, w, cx| {
                                if e.standard_click()
                                    && let Some(board) = this.dashboard.as_mut()
                                {
                                    board.toggle_scope(cx);
                                    board.focus.focus(w);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        div().flex_1().h(px(30.)).on_mouse_down(MouseButton::Left, |_, w, _| {
                            window_geometry::drag_titlebar(w)
                        }),
                    )
                    .when(width >= 950., |d| d.child(tools::actions(board, width, cx)))
                    .child(
                        pane_view::pane_control("close-dashboard", "Back to terminal")
                            .on_click(cx.listener(|this, e: &ClickEvent, w, cx| {
                                if e.standard_click() {
                                    this.leave_dashboard(w, cx)
                                }
                            }))
                            .child(icons::icon("close")),
                    ),
            )
            .when(width < 950., |d| {
                d.child(div().px_3().pb_2().child(tools::actions(board, width, cx)))
            })
            .child(filters)
            .child(if board.inspector.single {focus::body(board,grid,cx)} else {summary::body(board, width, grid, cx)})
            .child(
                div()
                    .px_3()
                    .py_2()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(if board.stale {
                        color::warning()
                    } else {
                        color::muted()
                    })
                    .border_t_1()
                    .border_color(color::border())
                    .child(
                        crate::keycap::guide(if board.inspector.single {
                            &[("↑↓←→","Select"),("V","Agent view"),("Enter","Terminal"),("T","All agents"),("R","Refresh"),("Esc","Back")]
                        } else if board.pinned && board.pane_focused && board.summary_visible() {
                            &[("↑↓", "Scroll"), ("A", "AI handoff"), ("R", "Refresh"), ("Esc", "Focus cards")]
                        } else if board.pinned && board.pane_focused && board.feed.open() {
                            &[("↑↓", "Activity"), ("Enter", "Open terminal"), ("Esc", "Focus cards")]
                        } else if !board.pinned && board.summary_visible() {
                            &[("↑↓", "Scroll"), ("A", "AI handoff"), ("R", "Refresh"), ("Esc", "Back")]
                        } else if !board.pinned && board.feed.open() {
                            &[
                                ("↑↓", "Activity"),
                                ("Enter", "Open terminal"),
                                ("Esc", "Close feed"),
                            ]
                        } else if board.stale {
                            &[
                                ("", "Selection changed"),
                                ("Enter", "Confirm highlighted card"),
                            ]
                        } else if expanded {
                            &[
                                ("←→", "Navigate"),
                                ("Enter", "Open terminal"),
                                ("V","Agent view"),
                                ("Esc", "Collapse"),
                            ]
                        } else if previews {
                            &[
                                ("Tab", "Filter"),
                                ("↑↓←→", "Navigate"),
                                ("Enter", "Open terminal"),
                                ("V","Agent view"),
                                ("Space", "Expand"),
                                ("Esc", "Back"),
                            ]
                        } else {
                            &[
                                ("", "Previews hidden"),
                                ("V","Agent view"),
                                ("Enter", "Open terminal"),
                                ("Esc", "Back"),
                            ]
                        })
                        .when(board.stale, |d| d.text_color(color::warning())),
                    ),
            )
            .when_some(overlay, |d, overlay| d.child(overlay))
            .into_any_element()
    }
}

impl WorkspaceWindow {
    pub(crate) fn agent_startup(
        &mut self,
        offer: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |entity, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(120))
                    .await;
                let waiting = cx
                    .update(|w, cx| {
                        entity
                            .update(cx, |root, cx| {
                                if cx.global::<Shutdowns>().quitting {
                                    return false;
                                }
                                if root.automation_available(cx).is_err()
                                    || cx.global::<preferences::ReloadState>().0
                                {
                                    return true;
                                }
                                let prefs = cx.global::<Preferences>();
                                if offer && prefs.offer_agents() {
                                    root.prompt_agents(w, cx);
                                } else if prefs.agents_enabled
                                    && prefs.agents_startup
                                    && root.dashboard.is_none()
                                {
                                    root.toggle_dashboard(w, cx);
                                }
                                false
                            })
                            .unwrap_or(false)
                    })
                    .unwrap_or(false);
                if !waiting {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn enable_agents(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let mut settings = cx.global::<Preferences>().clone();
        let baseline = cx.global::<preferences::AppearanceBaseline>().0.clone();
        // Keep any unrelated Settings draft in memory. Only commit this opt-in.
        let mut accepted = baseline.clone();
        accepted.agents_enabled = true;
        let result = accepted.save_panel_with_receipt(&baseline);
        settings.agents_enabled = true;
        cx.set_global(settings);
        if let Ok(receipt) = &result {
            cx.set_global(preferences::AppearanceBaseline(accepted));
            cx.set_global(preferences::LastSettingsSave(Some(receipt.clone())));
        }
        self.toggle_dashboard(window, cx);
        result.map(|_| ())
    }
}
