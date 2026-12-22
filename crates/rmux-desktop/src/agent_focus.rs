//! A focused agent mounts the original terminal entity in its owning window.
//! The swarm inspector stays intact while the selected inspector is in use.
use super::*;
use crate::keycap::cap;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Summary,
    Activity,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Target {
    id: EntityId,
    generation: u64,
}
impl Card {
    fn target(&self) -> Target {
        Target {
            id: self.id,
            generation: self.generation,
        }
    }
    fn live(&self, cx: &App) -> Option<Entity<TerminalView>> {
        let terminal = self.terminal.upgrade()?;
        let v = terminal.read(cx);
        (v.agent_generation == self.generation
            && v.program_status.is_some()
            && !v.session.process_exited())
        .then_some(terminal)
    }
}
struct Facts {
    target: Target,
    turn: Instant,
    path: PathBuf,
    at: Instant,
    data: Option<(Vec<git::FileChange>, git::Changes)>,
    job: Option<Task<()>>,
}
#[derive(Default)]
pub(super) struct Inspector {
    pub single: bool,
    pub tab: Option<Tab>,
    live: Option<Target>,
    detail_tab: Option<Tab>,
    pub split: bool,
    facts: Option<Facts>,
    scroll: ScrollHandle,
}
impl Inspector {
    pub fn dedicated(&self) -> bool {
        self.live.is_some()
    }
    pub fn current(&self) -> Option<Tab> {
        let tab = if self.dedicated() {
            self.detail_tab
        } else {
            self.tab
        };
        tab.or(self.split.then_some(Tab::Summary))
    }
    fn next_tab(&self) -> Option<Tab> {
        match self.current() {
            Some(Tab::Summary) => Some(Tab::Activity),
            Some(Tab::Activity) if !self.split => None,
            _ => Some(Tab::Summary),
        }
    }
    fn set_tab(&mut self, next: Option<Tab>) {
        if self.dedicated() {
            self.detail_tab = next
        } else {
            self.tab = next
        }
        self.scroll = ScrollHandle::new();
    }
}
impl Dashboard {
    fn inspected(&self) -> Option<&Card> {
        if let Some(target) = self.inspector.live {
            return self
                .cards
                .iter()
                .find(|c| c.target() == target && c.window.is_none());
        }
        self.visible()
            .find(|c| Some(c.id) == self.selected && !self.stale)
    }
}
impl WorkspaceWindow {
    pub(crate) fn inspecting_terminal(&self, id: EntityId) -> bool {
        self.dashboard
            .as_ref()
            .and_then(|b| b.inspector.live)
            .is_some_and(|target| target.id == id)
    }
    pub(in crate::window_view) fn agent_detail_open(&self) -> bool {
        self.dashboard
            .as_ref()
            .is_some_and(|b| b.inspector.dedicated())
    }
    fn owns_session(&self, c: &Card, cx: &App) -> bool {
        self.workspace_state
            .entries
            .get(self.workspace_state.active)
            .filter(|e| e.workspace.entity_id() == c.workspace)
            .and_then(|e| e.workspace.read(cx).active_tab())
            .is_some_and(|t| t.read(cx).terminals.iter().any(|v| v.entity_id() == c.id))
    }
    fn prepare_changes(&mut self, cx: &mut Context<Self>) {
        let board = self.dashboard.as_mut().unwrap();
        let source = board
            .inspected()
            .and_then(|c| Some((c.target(), c.started, c.directory.clone()?)));
        let state = &mut board.inspector;
        let Some((target, turn, path)) = source.filter(|_| {
            !cx.global::<Preferences>().agents_privacy && (state.single || state.dedicated())
        }) else {
            state.facts = None;
            return;
        };
        if state
            .facts
            .as_ref()
            .is_some_and(|f| f.target != target || f.turn != turn || f.path != path)
        {
            state.facts = None;
            state.scroll = ScrollHandle::new();
        }
        if state.current() != Some(Tab::Summary)
            || state
                .facts
                .as_ref()
                .is_some_and(|f| f.job.is_some() || f.at.elapsed() < Duration::from_secs(15))
        {
            return;
        }
        let dir = path.clone();
        let job = cx.spawn(async move |root, cx| {
            // Avoid scanning every passing card during keyboard navigation.
            cx.background_executor()
                .timer(Duration::from_millis(140))
                .await;
            let result = cx
                .background_executor()
                .spawn(async move {
                    let root = git::worktree_root(&dir).ok()?;
                    let (files, changes) = git::file_changes(&root, "HEAD").ok()?;
                    Some((files.into_iter().take(12).collect::<Vec<_>>(), changes))
                })
                .await;
            let _ = root.update(cx, |r, cx| {
                let Some(f) = r
                    .dashboard
                    .as_mut()
                    .and_then(|b| b.inspector.facts.as_mut())
                    .filter(|f| f.target == target && f.turn == turn)
                else {
                    return;
                };
                f.data = result;
                f.at = Instant::now();
                f.job = None;
                cx.notify();
            });
        });
        let data = state.facts.take().and_then(|f| f.data);
        state.facts = Some(Facts {
            target,
            turn,
            path,
            at: Instant::now(),
            job: Some(job),
            data,
        });
    }
    fn local_detail(&mut self, target: Target, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(board) = self.dashboard.as_ref() else {
            return false;
        };
        let Some(card) = board
            .cards
            .iter()
            .find(|c| c.target() == target && c.window.is_none() && c.live(cx).is_some())
        else {
            return false;
        };
        if board.tools.active() {
            return false;
        }
        let workspace = card.workspace;
        // Make workspace-level commands target the same pane as keystrokes.
        let board = self.dashboard.take();
        let ok = self.focus_agent(workspace, target.id, w, cx).is_ok();
        self.dashboard = board;
        if !ok {
            return false;
        }
        let board = self.dashboard.as_mut().unwrap();
        if board.visible().any(|c| c.target() == target) {
            board.selected = Some(target.id);
            board.explicit_selection = true;
            board.stale = false;
        }
        board.inspector.live = Some(target);
        board
            .inspector
            .set_tab(board.inspector.split.then_some(Tab::Summary));
        board.pane_focused = false;
        cx.notify();
        true
    }
    fn enter_detail(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.dashboard.as_ref().and_then(Dashboard::inspected) else {
            return;
        };
        let target = card.target();
        let ok = if let Some(other) = card.window {
            other.downcast::<Self>().is_some_and(|h| {
                h.update(cx, |r, w, cx| {
                    if !cx.global::<Preferences>().agents_enabled
                        || r.automation_available(cx).is_err()
                    {
                        return false;
                    }
                    let new = r.dashboard.is_none();
                    if new {
                        r.toggle_dashboard(w, cx);
                    }
                    if !r.local_detail(target, w, cx) {
                        if new {
                            r.leave_dashboard(w, cx);
                        }
                        return false;
                    }
                    activate_destination(w, cx);
                    true
                })
                .unwrap_or(false)
            })
        } else {
            self.local_detail(target, w, cx)
        };
        if !ok {
            self.notice = Some("Agent unavailable. Check the original window.".into());
            cx.notify();
        }
    }
    pub(super) fn exit_detail(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let b = self.dashboard.as_mut().unwrap();
        b.inspector.live = None;
        b.inspector.scroll = ScrollHandle::new();
        b.focus.focus(w);
        cx.notify();
    }
    fn inspector_tab(&mut self, tab: Tab, w: &mut Window, cx: &mut Context<Self>) {
        let b = self.dashboard.as_mut().unwrap();
        let next = if !b.inspector.split && b.inspector.current() == Some(tab) {
            None
        } else {
            Some(tab)
        };
        self.show_inspector_tab(next, w, cx);
    }
    fn show_inspector_tab(&mut self, next: Option<Tab>, w: &mut Window, cx: &mut Context<Self>) {
        let b = self.dashboard.as_mut().unwrap();
        b.inspector.set_tab(next);
        if b.inspector.dedicated()
            && (next.is_none() || b.inspector.split)
            && let Some(term) = b.inspected().and_then(|c| c.live(cx))
        {
            term.read(cx).focus.focus(w)
        } else {
            b.focus.focus(w)
        }
        cx.notify()
    }
    pub(super) fn inspector_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(b) = self.dashboard.as_mut() else {
            return false;
        };
        if b.tools.active() || !b.focus.is_focused(w) {
            return false;
        }
        match key {
            "t" if crate::agent_tasks::path(cx).is_some() => {
                b.inspector.single = !b.inspector.single;
                b.pane_focused = false;
                if b.inspector.single {
                    b.explicit_selection = b.selected.is_some() && !b.stale;
                    b.inspector.set_tab(Some(Tab::Summary))
                }
            }
            "v" => self.enter_detail(w, cx),
            "s" if b.inspector.single => self.inspector_tab(Tab::Summary, w, cx),
            "f" if b.inspector.single => self.inspector_tab(Tab::Activity, w, cx),
            "r" if b.inspector.single => b.inspector.facts = None,
            "e" if b.inspector.single => self.detail_repository(true, w, cx),
            "g" if b.inspector.single && b.inspected().is_some_and(|c| c.directory.is_some()) => {
                self.detail_repository(false, w, cx)
            }
            "pageup" | "pagedown" if b.inspector.single => {
                let s = &b.inspector.scroll;
                let mut p = s.offset();
                p.y = (p.y + s.bounds().size.height * if key == "pageup" { 0.8 } else { -0.8 })
                    .clamp(-s.max_offset().height, px(0.));
                s.set_offset(p);
            }
            "escape" if b.inspector.single && !b.inspector.split && b.inspector.tab.is_some() => {
                b.inspector.set_tab(None)
            }
            _ => return false,
        }
        cx.notify();
        true
    }
    pub(super) fn prepare_inspector(&mut self, width: f32, w: &mut Window, cx: &mut Context<Self>) {
        if self.agent_detail_open()
            && !self
                .dashboard
                .as_ref()
                .and_then(Dashboard::inspected)
                .is_some_and(|c| self.owns_session(c, cx))
        {
            self.exit_detail(w, cx);
            return;
        }
        let b = self.dashboard.as_mut().unwrap();
        if crate::agent_tasks::path(cx).is_none() {
            b.inspector.single = false;
        }
        let split = width >= feed::MIN_SPLIT;
        if b.inspector.dedicated() {
            let Some(term) = b.inspected().and_then(|c| c.live(cx)) else {
                self.exit_detail(w, cx);
                return;
            };
            if b.inspector.split != split {
                b.inspector.set_tab(split.then_some(Tab::Summary));
                if b.focus.is_focused(w) {
                    term.read(cx).focus.focus(w)
                }
            }
        }
        b.inspector.split = split;
        self.prepare_changes(cx);
    }
}
fn row() -> Div {
    div().flex().items_center().gap_2()
}
fn label(text: impl Into<SharedString>) -> Div {
    tools::muted(text).text_xs()
}
pub(super) fn scope(b: &Dashboard, split: bool, cx: &Context<WorkspaceWindow>) -> Div {
    let mut strip = row()
        .px_2()
        .h(px(42.))
        .flex_none()
        .when(split, |d| d.w(px(feed::PANEL)))
        .when(!split, |d| d.w_full());
    for (i, text) in ["All agents", "Selected agent"].into_iter().enumerate() {
        if i == 1 {
            strip = strip.child(cap("T"))
        }
        let active = b.inspector.single == (i == 1);
        strip = strip.child(
            tools::button(
                ("agent-inspect-scope", i),
                text,
                active,
                cx,
                move |r, w, cx| {
                    r.dashboard.as_ref().unwrap().focus.focus(w);
                    if !active {
                        r.inspector_key("t", w, cx);
                    }
                },
            )
            .flex_1()
            .justify_center(),
        );
    }
    strip
}
fn tabs(b: &Dashboard, cx: &Context<WorkspaceWindow>) -> Div {
    let mut strip = row()
        .gap_1()
        .px_1()
        .pt_1()
        .flex_none()
        .bg(color::hover())
        .h(px(42.))
        .when(b.inspector.split, |d| d.w(px(feed::PANEL)))
        .when(!b.inspector.split, |d| d.w_full());
    for (tab, name, key) in [
        (None, "Terminal", "Terminal"),
        (Some(Tab::Summary), "Summary", "S"),
        (Some(Tab::Activity), "Activity", "F"),
    ] {
        if tab.is_none() && (!b.inspector.dedicated() || b.inspector.split) {
            continue;
        }
        let active = b.inspector.current() == tab;
        let cycle = b.inspector.dedicated() && b.inspector.next_tab() == tab;
        strip = strip.child(
            div()
                .id(("inspect-tab", key.as_bytes()[0] as usize))
                .debug_selector(move || format!("inspect-{name}"))
                .flex()
                .flex_1()
                .h_full()
                .items_center()
                .justify_center()
                .gap_2()
                .rounded_t_md()
                .cursor_pointer()
                .text_sm()
                .when(active, |d| {
                    d.bg(color::background())
                        .border_t_2()
                        .border_color(color::accent())
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!active, |d| {
                    d.text_color(color::muted())
                        .hover(|s| s.bg(color::hover_strong()))
                })
                .child(name)
                .when(!b.inspector.dedicated(), |d| d.child(cap(key)))
                .when(cycle, |d| {
                    d.child(
                        cap(if cfg!(target_os = "macos") {
                            "⇧⌘J"
                        } else {
                            "Ctrl Alt Shift J"
                        })
                        .debug_selector(|| "inspect-cycle".into()),
                    )
                })
                .on_click(cx.listener(move |r, e: &ClickEvent, w, cx| {
                    if e.standard_click() {
                        if r.agent_detail_open() {
                            r.show_inspector_tab(tab, w, cx)
                        } else if let Some(tab) = tab {
                            r.inspector_tab(tab, w, cx)
                        }
                    }
                })),
        );
    }
    strip
}
pub(super) fn controls(b: &Dashboard, split: bool, cx: &Context<WorkspaceWindow>) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .child(scope(b, split, cx))
        .child(if b.inspector.single {
            tabs(b, cx)
        } else {
            pane_tabs(b, split, cx)
        })
}
fn token_count(value: u64) -> String {
    let mut digits = value.to_string();
    let mut i = digits.len();
    while i > 3 {
        i -= 3;
        digits.insert(i, ',');
    }
    digits
}

fn usage_panel(reading: crate::agent_usage::Reading) -> Div {
    let (provider, input, output, used, limit, cost) = reading.packet;
    let claude = provider == rmux_protocol::USAGE_CLAUDE;
    let mut panel = div()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .rounded_md()
        .bg(color::surface())
        .border_1()
        .border_color(color::border());
    if !reading.has_data() {
        if !claude {
            return panel
                .debug_selector(|| "codex-usage-help".into())
                .child(tools::title("No request data yet").text_sm())
                .child(label("Check /hooks in Codex for PostModelRequest. A separate server may not send usage to this terminal."));
        }
        let (source, help) = reading.lines();
        return panel
            .child(div().text_sm().child(source))
            .child(label(help));
    }
    let heading = if claude {
        "Latest context"
    } else {
        "Latest model request"
    };
    panel = panel.debug_selector(|| "agent-usage-metrics".into()).child(
        row()
            .flex_wrap()
            .justify_between()
            .child(tools::title(heading).text_sm())
            .child(
                label(reading.age())
                    .when(reading.received.stale(), |d| d.text_color(color::warning())),
            ),
    );
    let metric = |name: &str, value: String| {
        row()
            .flex_wrap()
            .justify_between()
            .child(label(name.to_owned()))
            .child(div().text_sm().child(value))
    };
    if claude {
        if let Some(p) = used {
            let capacity =
                limit.map_or(String::new(), |n| format!(" of {} tokens", token_count(n)));
            let tint = if p >= 9000 {
                color::warning()
            } else {
                color::accent()
            };
            panel = panel
                .child(metric(
                    "Window used",
                    format!("{}{capacity}", rmux_protocol::usage_percent(p)),
                ))
                .child(
                    div().h(px(5.)).rounded_full().bg(color::border()).child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(tint)
                            .w(relative(p as f32 / 10000.)),
                    ),
                );
        } else if let Some(limit) = limit {
            panel = panel.child(metric(
                "Window limit",
                format!("{} tokens", token_count(limit)),
            ));
        } else {
            panel = panel.child(metric("Window used", "Unavailable".into()));
        }
    }
    let count = |value: Option<u64>| value.map_or_else(|| "—".to_owned(), token_count);
    panel = panel.child(metric(
        "Tokens",
        if input.is_none() && output.is_none() {
            "Unavailable".into()
        } else {
            format!("{} in · {} out", count(input), count(output))
        },
    ));
    if claude {
        panel.child(metric(
            "Session cost",
            cost.map_or("Unavailable".into(), |v| {
                format!("Est. {}", rmux_protocol::usage_usd(v))
            }),
        ))
    } else {
        panel
            .child(label("Context and cost unavailable"))
            .child(metric("Request reports", token_count(reading.requests)))
            .child(label("PostModelRequest · May include subagents"))
    }
}

fn pane(b: &Dashboard, c: &Card, cx: &Context<WorkspaceWindow>) -> Div {
    let private = cx.global::<Preferences>().agents_privacy;
    let mut body = div()
        .flex()
        .flex_col()
        .gap_3()
        .px_4()
        .py_3()
        .child(
            row()
                .child(label(c.app.clone()).flex_1().min_w_0().truncate())
                .child(tools::badge(c.badge, c.status_tint())),
        )
        .child(
            tools::title(if c.task.is_empty() {
                c.name.clone()
            } else {
                c.task.clone()
            })
            .line_clamp(2)
            .overflow_hidden(),
        )
        .child(
            label(format!(
                "{} · {}",
                c.name,
                c.branch.as_deref().unwrap_or(&c.location)
            ))
            .truncate(),
        );
    if b.inspector.current() == Some(Tab::Activity) {
        body = body.child(tools::title("Session activity").text_base());
        let history = feed::session(c.id, c.started, cx);
        if history.is_empty() {
            body = body.child(label("No status transitions recorded for this session."));
        }
        for (name, age) in history {
            body = body.child(
                row()
                    .border_l_2()
                    .border_color(color::accent())
                    .pl_2()
                    .child(div().text_sm().child(name))
                    .child(label(age).ml_auto()),
            );
        }
    } else {
        if !c.message.is_empty() {
            body = body.child(div().text_sm().child(c.message.clone()));
        }
        if let Some(result) = c
            .lines
            .iter()
            .rev()
            .find(|l| test_summary(l) && **l != c.message)
        {
            body = body.child(label(result.clone()));
        }
        let elapsed = tools::duration(c.elapsed);
        let progress = c
            .progress
            .map_or(elapsed.clone(), |p| format!("{p}% · {elapsed}"));
        let mut health = div().flex().flex_col().gap_1().child(
            row()
                .flex_wrap()
                .justify_between()
                .child(label(if c.progress.is_some() {
                    "Progress · elapsed"
                } else {
                    "Elapsed"
                }))
                .child(label(progress)),
        );
        if let Some(age) = c.last_report {
            health = health.child(
                row()
                    .flex_wrap()
                    .justify_between()
                    .child(label("Last report"))
                    .child(
                        label(age.label())
                            .when(age.uncertain(), |d| d.text_color(color::warning())),
                    ),
            );
        }
        if let Some(minutes) = c.quiet_minutes {
            health = health.child(
                label(format!("No progress update for {minutes} min")).text_color(color::warning()),
            );
        }
        if let Some(minutes) = c.snooze_minutes {
            health = health.child(label(format!("Inbox snoozed · {minutes}m left")));
        }
        body = body.child(health);
        if let Some(reading) = c.usage.filter(|_| crate::agent_usage::allowed(cx)) {
            body = body.child(usage_panel(reading));
        }
        if !private {
            body = body.child(tools::title("Worktree changes").text_base());
            if let Some((files, counts)) = b.inspector.facts.as_ref().and_then(|f| f.data.as_ref())
            {
                body = body
                    .child(tools::counts(*counts))
                    .child(label("Since HEAD · Shared checkout totals"));
                for file in files {
                    let name = file
                        .path
                        .chars()
                        .filter(|c| {
                            !c.is_control()
                                && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                        })
                        .collect::<String>();
                    let line = row().child(
                        label(name)
                            .font_family(FONT_FAMILY)
                            .min_w_0()
                            .flex_1()
                            .truncate(),
                    );
                    body = body.child(match file.counts {
                        Some((added, removed)) => line
                            .child(label(format!("+{added}")).text_color(color::success()))
                            .child(label(format!("−{removed}")).text_color(color::danger())),
                        None => line.child(label(if file.untracked {
                            "Untracked"
                        } else {
                            "Binary"
                        })),
                    });
                }
                if files.len() < counts.files {
                    body = body.child(label(format!("+{} more files", counts.files - files.len())))
                }
            } else {
                body = body.child(label(
                    if b.inspector.facts.as_ref().is_some_and(|f| f.job.is_some()) {
                        "Reading changes…"
                    } else {
                        "No local changeset available."
                    },
                ));
            }
            if c.directory.is_some() {
                let dedicated = b.inspector.dedicated();
                let mut actions = row().flex_wrap();
                for (id, text, key, review) in [
                    ("agent-detail-worktree", "Worktrees", "K", false),
                    ("agent-detail-diff", "Review diff", "E", true),
                ] {
                    let hint = if dedicated {
                        if cfg!(target_os = "macos") {
                            format!("⇧⌘{key}")
                        } else {
                            format!("Ctrl Alt Shift {key}")
                        }
                    } else if review {
                        "E".into()
                    } else {
                        "G".into()
                    };
                    actions = actions.child(
                        tools::button(id, text, false, cx, move |r, w, cx| {
                            r.detail_repository(review, w, cx)
                        })
                        .child(cap(hint))
                        .justify_center(),
                    );
                }
                body = body.child(actions);
            }
        }
    }
    body
}
pub(super) fn body(
    b: &Dashboard,
    content: impl IntoElement,
    cx: &Context<WorkspaceWindow>,
) -> AnyElement {
    if b.inspector.current().is_none() {
        return content.into_any_element();
    }
    let split = b.inspector.split;
    let panel = div()
        .id("session-inspector")
        .debug_selector(|| "session-inspector".into())
        .overflow_y_scroll()
        .track_scroll(&b.inspector.scroll)
        .h_full()
        .min_h_0()
        .when(split, |d| {
            d.w(px(feed::PANEL))
                .flex_none()
                .border_l_1()
                .border_color(color::border())
        })
        .when(!split, |d| d.w_full())
        .child(b.inspected().map_or_else(
            || tools::muted("Select an agent to see its session.").p_4(),
            |c| pane(b, c, cx),
        ));
    div()
        .flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .when(split, |d| {
            d.child(div().flex().flex_col().min_w_0().flex_1().child(content))
        })
        .child(panel)
        .into_any_element()
}
impl WorkspaceWindow {
    fn detail_repository(&mut self, review: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.dashboard.as_ref().and_then(Dashboard::inspected) else {
            return;
        };
        let Some(path) = card
            .directory
            .clone()
            .filter(|_| !cx.global::<Preferences>().agents_privacy)
        else {
            return;
        };
        if self.agent_detail_open() {
            self.exit_detail(w, cx);
        }
        self.show_agent_tools(if review { "agent-diff" } else { "g" }, Some(path), w, cx);
    }
    fn step_detail(&mut self, forward: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.dashboard.as_ref() else {
            return;
        };
        let ids = b
            .visible()
            .filter(|c| c.window.is_none())
            .map(Card::target)
            .collect::<Vec<_>>();
        let Some(pos) = ids
            .iter()
            .position(|target| Some(*target) == b.inspector.live)
        else {
            return;
        };
        if ids.len() < 2 {
            return;
        }
        let index = (pos + if forward { 1 } else { ids.len() - 1 }) % ids.len();
        let tab = b.inspector.current();
        if self.local_detail(ids[index], w, cx) && self.dashboard.as_ref().unwrap().inspector.split
        {
            self.dashboard.as_mut().unwrap().inspector.set_tab(tab);
        }
    }
    fn detail_key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.dashboard.as_ref() else {
            return;
        };
        if !b.inspector.dedicated() {
            return;
        }
        if !b
            .inspected()
            .is_some_and(|c| self.owns_session(c, cx) && c.live(cx).is_some())
        {
            cx.stop_propagation();
            self.exit_detail(w, cx);
            return;
        }
        let k = &event.keystroke;
        let m = k.modifiers;
        let combo = m.shift
            && if cfg!(target_os = "macos") {
                m.platform && !m.alt && !m.control
            } else {
                m.alt && m.control && !m.platform
            };
        if combo && matches!(k.key.as_str(), "h" | "l") {
            if !event.is_held {
                self.step_detail(k.key == "l", w, cx);
            }
        } else if combo && k.key == "e" {
            self.detail_repository(true, w, cx);
        } else if combo && k.key == "k" {
            self.detail_repository(false, w, cx);
        } else if combo && k.key == "j" {
            self.show_inspector_tab(b.inspector.next_tab(), w, cx);
        } else if combo && k.key == "y" {
            self.leave_dashboard(w, cx);
        } else if b.focus.is_focused(w) && !b.inspector.split && !m.modified() && k.key == "escape"
        {
            if let Some(tab) = b.inspector.current() {
                self.inspector_tab(tab, w, cx);
            }
        } else {
            return;
        }
        cx.stop_propagation();
        cx.notify();
    }
    pub(super) fn detail_view(&self, cx: &Context<Self>) -> AnyElement {
        let b = self.dashboard.as_ref().unwrap();
        let c = b.inspected().unwrap();
        let term = c.terminal.upgrade().unwrap();
        let mac = cfg!(target_os = "macos");
        let heading = row()
            .px_3()
            .py_2()
            .flex_shrink_0()
            .flex_wrap()
            .when(mac, |d| d.pl(px(80.)))
            .child(
                tools::button("agent-focus-back", "‹ Agents", false, cx, Self::exit_detail)
                    .child(cap(if mac { "⇧⌘A" } else { "Ctrl Alt A" })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .on_mouse_down(MouseButton::Left, |_, w, _| {
                        window_geometry::drag_titlebar(w)
                    })
                    .child(format!("{} · {}", c.app, c.name)),
            );
        let controls = row()
            .flex_wrap()
            .px_2()
            .py_1()
            .when(
                b.visible().filter(|x| x.window.is_none()).count() > 1,
                |d| {
                    d.child(
                        tools::button("prev-agent", "‹", false, cx, |r, w, cx| {
                            r.step_detail(false, w, cx)
                        })
                        .child(cap(if mac {
                            "⇧⌘H"
                        } else {
                            "Ctrl Alt Shift H"
                        })),
                    )
                    .child(
                        tools::button("next-agent", "›", false, cx, |r, w, cx| {
                            r.step_detail(true, w, cx)
                        })
                        .child(cap(if mac {
                            "⇧⌘L"
                        } else {
                            "Ctrl Alt Shift L"
                        })),
                    )
                },
            )
            .child(
                tools::button("agent-original", "Open original", false, cx, |r, w, cx| {
                    r.leave_dashboard(w, cx)
                })
                .child(cap(if mac { "⇧⌘Y" } else { "Ctrl Alt Shift Y" })),
            );
        let header = div()
            .flex()
            .items_center()
            .flex_wrap()
            .child(heading.min_w(px(if mac { 300. } else { 240. })).flex_1())
            .child(controls.ml_auto());
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(color::background())
            .track_focus(&b.focus)
            .capture_key_down(cx.listener(Self::detail_key))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .when(!b.inspector.split, |d| d.flex_col())
                    .child(
                        header
                            .flex_1()
                            .min_w_0()
                            .when(!b.inspector.split, |d| d.flex_none().w_full()),
                    )
                    .child(tabs(b, cx)),
            )
            .child(body(
                b,
                div()
                    .debug_selector(|| "live-agent-terminal".into())
                    .size_full()
                    .overflow_hidden()
                    .child(term),
                cx,
            ))
            .into_any_element()
    }
}

#[cfg(all(test, unix, feature = "ui-tests"))]
mod tests {
    use super::{State, Tab, feed, px};
    use crate::{
        preferences::{AppearanceBaseline, Preferences},
        window_view::agent_ui_tests::{pane, report, setup, workspace},
    };
    #[test]
    fn agent_usage_exact_token_counts() {
        assert_eq!(super::token_count(0), "0");
        assert_eq!(super::token_count(1000), "1,000");
        assert_eq!(super::token_count(200000), "200,000");
        assert_eq!(super::token_count(1_000_000_000_000), "1,000,000,000,000");
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[gpui::test]
    fn agent_usage_codex_native_and_hook_reports(cx: &mut gpui::TestAppContext) {
        setup(cx);
        let h = cx.add_window(workspace);
        cx.run_until_parked();
        let packet = (
            rmux_protocol::USAGE_CODEX,
            Some(120),
            Some(8),
            None,
            None,
            None,
        );
        let term = h
            .update(cx, |r, _, cx| {
                let term = pane(r, 1, cx);
                term.update(cx, |v, cx| {
                    let monitor =
                        crate::agent_usage::Monitor::bind(0, &mut vec![], cx.background_executor())
                            .unwrap();
                    monitor.test_sample(packet, 0);
                    v.agent_usage = Some(monitor);
                    v.session
                        .input(
                            concat!(
                                "\x1b[2J\x1b[HLocal fixture completed.\n",
                                "\x1b]7501;state=done:app=codex\x1b\\",
                                "\x1b]7501;state=done:id=rmux-codex:app=Codex\x07\n"
                            )
                            .as_bytes(),
                        )
                        .unwrap();
                });
                term
            })
            .unwrap();
        for _ in 0..200 {
            cx.background_executor
                .advance_clock(std::time::Duration::from_millis(20));
            cx.run_until_parked();
            if cx.update(|cx| {
                term.read(cx)
                    .program_status
                    .as_ref()
                    .is_some_and(|s| s.record.id == "rmux-codex")
            }) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a");
        cx.run_until_parked();
        h.update(cx, |r, _, _| {
            let cards = &r.dashboard.as_ref().unwrap().cards;
            assert_eq!(cards.len(), 1);
            assert_eq!(cards[0].state, State::Done);
            assert_eq!(cards[0].usage.unwrap().packet, packet);
        })
        .unwrap();
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[gpui::test]
    fn agent_dashboard_focus_survives_followup_turn(cx: &mut gpui::TestAppContext) {
        setup(cx);
        let (root, cx) = cx.add_window_view(workspace);
        cx.simulate_resize(gpui::size(px(1190.), px(820.)));
        cx.run_until_parked();
        let term = cx.update(|_, cx| {
            let term = pane(root.read(cx), 1, cx);
            term.update(cx, |v, cx| {
                let monitor =
                    crate::agent_usage::Monitor::bind(0, &mut vec![], cx.background_executor())
                        .unwrap();
                monitor.test_sample(
                    (
                        rmux_protocol::USAGE_CODEX,
                        Some(120),
                        Some(8),
                        None,
                        None,
                        None,
                    ),
                    0,
                );
                v.agent_usage = Some(monitor);
            });
            term
        });
        let send = |cx: &mut gpui::VisualTestContext, text: &str, state: State, id: &str| {
            let line = format!("\x1b[2J\x1b[H{text}\n");
            cx.update(|_, cx| term.read(cx).session.input(line.as_bytes()).unwrap());
            for _ in 0..200 {
                cx.background_executor
                    .advance_clock(std::time::Duration::from_millis(20));
                cx.run_until_parked();
                if cx.update(|_, cx| {
                    term.read(cx)
                        .program_status
                        .as_ref()
                        .is_some_and(|s| s.record.state == state && s.record.id == id)
                }) {
                    cx.background_executor
                        .advance_clock(std::time::Duration::from_millis(550));
                    cx.run_until_parked();
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("Missing {state:?} report for {id}");
        };
        send(
            cx,
            "Local fixture completed.\x1b]7501;state=done:app=codex\x1b\\",
            State::Done,
            "",
        );
        cx.simulate_keystrokes("ctrl-alt-a v");
        cx.run_until_parked();
        assert!(cx.debug_bounds("codex-usage-help").is_some());
        cx.update(|w, cx| {
            assert!(term.read(cx).focus.is_focused(w));
            let board = root.read(cx).dashboard.as_ref().unwrap();
            assert_eq!(board.inspected().unwrap().app, "Codex");
            assert!(!board.inspected().unwrap().usage.unwrap().has_data());
        });
        send(
            cx,
            "Local fixture completed.\x1b]7501;state=done:id=rmux-codex:app=Codex\x07",
            State::Done,
            "rmux-codex",
        );
        cx.update(|_, cx| {
            assert_eq!(
                root.read(cx)
                    .dashboard
                    .as_ref()
                    .unwrap()
                    .inspected()
                    .unwrap()
                    .usage
                    .unwrap()
                    .packet
                    .1,
                Some(120)
            )
        });
        assert!(cx.debug_bounds("agent-usage-metrics").is_some());
        let first = cx.update(|_, cx| term.read(cx).agent_started);
        send(
            cx,
            "Checking the follow-up.\x1b]7501;state=working:app=codex\x1b\\\x1b]7501;state=working:id=rmux-codex:app=Codex\x07",
            State::Working,
            "rmux-codex",
        );
        cx.update(|w, cx| {
            assert!(term.read(cx).focus.is_focused(w));
            assert_ne!(term.read(cx).agent_started, first);
            assert!(root.read(cx).agent_detail_open());
        });
        send(
            cx,
            "Different program.\x1b]7501;state=clear\x07\x1b]7501;state=working:id=build:app=build\x07",
            State::Working,
            "build",
        );
        cx.update(|_, cx| assert!(!root.read(cx).agent_detail_open()));
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[gpui::test]
    fn agent_usage_dashboard_after_suspend(cx: &mut gpui::TestAppContext) {
        setup(cx);
        cx.update(|cx| {
            let mut prefs = cx.global::<Preferences>().clone();
            prefs.agents_stall_minutes = 1;
            prefs.native_notifications = false;
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
        });
        let (root, cx) = cx.add_window_view(workspace);
        cx.simulate_resize(gpui::size(px(1190.), px(820.)));
        cx.run_until_parked();
        let packet = (
            rmux_protocol::USAGE_CLAUDE,
            Some(4215),
            Some(530),
            Some(4312),
            Some(200000),
            Some(125000),
        );
        let terminal = cx.update(|_, cx| {
            let terminal = pane(root.read(cx), 0, cx);
            report(terminal.clone(), "Claude Code", State::Working, cx);
            terminal.update(cx, |v, cx| {
                v.program_status.as_mut().unwrap().record.id = "rmux-claude".into();
                let monitor =
                    crate::agent_usage::Monitor::bind(1, &mut vec![], cx.background_executor())
                        .unwrap();
                monitor.test_sample(packet, 0);
                v.agent_usage = Some(monitor);
                v.agent_last_report = Some(crate::agent_usage::ReportTime::now());
            });
            terminal
        });
        cx.simulate_keystrokes("ctrl-alt-a");
        cx.run_until_parked();
        let card = |cx: &mut gpui::VisualTestContext| {
            cx.update(|_, cx| {
                let board = root.read(cx).dashboard.as_ref().unwrap();
                let c = board
                    .cards
                    .iter()
                    .find(|c| c.id == terminal.entity_id())
                    .unwrap();
                (c.usage.unwrap(), c.last_report.unwrap(), c.quiet)
            })
        };
        assert!(!card(cx).0.warning());
        cx.update(|_, cx| {
            terminal.update(cx, |v, cx| {
                v.agent_usage.as_ref().unwrap().test_sample(packet, 900);
                v.agent_last_report = Some(crate::agent_usage::ReportTime::after_sleep(900));
                v.refresh_stall(cx);
            })
        });
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(550));
        cx.run_until_parked();
        let (reading, status, quiet) = card(cx);
        assert!(reading.warning() && reading.received.stale() && status.stale());
        assert!(!quiet);
        cx.simulate_keystrokes("v");
        cx.run_until_parked();
        assert!(cx.debug_bounds("session-inspector").is_some());
        cx.update(|_, cx| {
            terminal
                .read(cx)
                .agent_usage
                .as_ref()
                .unwrap()
                .test_sample(packet, 0)
        });
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(550));
        cx.run_until_parked();
        let (reading, status, _) = card(cx);
        assert!(!reading.warning() && status.stale());
    }

    #[gpui::test]
    fn agent_dashboard_focus_in_owning_window(cx: &mut gpui::TestAppContext) {
        setup(cx);
        let owner = cx.add_window(workspace);
        let origin = cx.add_window(workspace);
        cx.run_until_parked();
        owner
            .update(cx, |root, _, cx| {
                report(pane(root, 1, cx), "Codex", State::Working, cx)
            })
            .unwrap();
        cx.simulate_keystrokes(origin.into(), "ctrl-alt-a v");
        cx.run_until_parked();
        owner
            .update(cx, |root, w, cx| {
                assert!(root.agent_detail_open());
                assert!(pane(root, 1, cx).read(cx).focus.is_focused(w));
            })
            .unwrap();
        origin
            .update(cx, |root, _, _| {
                assert!(!root.agent_detail_open());
                assert_eq!(root.workspace_state.active, 0);
            })
            .unwrap();
        cx.simulate_keystrokes(
            owner.into(),
            if cfg!(target_os = "macos") {
                "cmd-shift-y"
            } else {
                "ctrl-alt-shift-y"
            },
        );
        cx.run_until_parked();
        owner
            .update(cx, |root, w, cx| {
                assert!(root.dashboard.is_none());
                assert!(pane(root, 1, cx).read(cx).focus.is_focused(w));
            })
            .unwrap();
    }
    #[gpui::test]
    fn agent_dashboard_focus_live_terminal(cx: &mut gpui::TestAppContext) {
        setup(cx);
        let dir = tempfile::tempdir().unwrap();
        let mut prefs = Preferences::agent_test_profile(dir.path().join("prefs.json"));
        prefs.agents_enabled = true;
        cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
        });
        let (root, cx) = cx.add_window_view(workspace);
        cx.simulate_resize(gpui::size(px(1300.), px(800.)));
        cx.run_until_parked();
        let [a, b] = cx.update(|_, cx| {
            [0, 1].map(|i| {
                let term = pane(root.read(cx), i, cx);
                report(
                    term.clone(),
                    if i == 0 { "Codex" } else { "Claude" },
                    State::Working,
                    cx,
                );
                term.update(cx, |view, cx| feed::record(view, cx));
                term
            })
        });
        cx.simulate_keystrokes("ctrl-alt-a t right f");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let board = root.read(cx).dashboard.as_ref().unwrap();
            assert!(board.inspector.single && board.inspector.current() == Some(Tab::Activity));
            let c = board.inspected().unwrap();
            assert_eq!(c.id, b.entity_id());
            assert_eq!(feed::session(c.id, c.started, cx).len(), 1);
        });
        cx.simulate_keystrokes("v");
        cx.run_until_parked();
        let live = cx.debug_bounds("live-agent-terminal").unwrap();
        let panel = cx.debug_bounds("session-inspector").unwrap();
        assert!(live.size.width > px(300.) && live.right() <= panel.left() + px(1.));
        cx.update(|w, cx| {
            assert!(b.read(cx).focus.is_focused(w));
            assert_eq!(root.read(cx).workspace_state.active, 1);
        });
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-shift-h"
        } else {
            "ctrl-alt-shift-h"
        });
        cx.update(|w, cx| assert!(a.read(cx).focus.is_focused(w)));
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-shift-l"
        } else {
            "ctrl-alt-shift-l"
        });
        cx.update(|w, cx| assert!(b.read(cx).focus.is_focused(w)));
        cx.simulate_keystrokes("s f t v g enter");
        for _ in 0..40 {
            cx.run_until_parked();
            if cx.update(|_, cx| b.read(cx).session.output_bytes() > 0) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        cx.update(|_, cx| {
            assert_eq!(a.read(cx).session.output_bytes(), 0);
            assert!(b.read(cx).session.output_bytes() > 0);
            let board = root.read(cx).dashboard.as_ref().unwrap();
            assert!(board.inspector.dedicated() && !board.tools.active());
            assert!(board.inspector.current() == Some(Tab::Summary));
        });
        let verify_hint = |cx: &mut gpui::VisualTestContext, selector: &'static str| {
            cx.run_until_parked();
            let tab = cx.debug_bounds(selector).unwrap();
            let key = cx.debug_bounds("inspect-cycle").unwrap();
            assert!(
                key.left() >= tab.left() && key.right() <= tab.right(),
                "{selector}: {tab:?}, {key:?}"
            );
        };
        verify_hint(cx, "inspect-Activity");
        let cycle = if cfg!(target_os = "macos") {
            "cmd-shift-j"
        } else {
            "ctrl-alt-shift-j"
        };
        cx.simulate_keystrokes(cycle);
        cx.update(|_, cx| {
            assert!(
                root.read(cx)
                    .dashboard
                    .as_ref()
                    .unwrap()
                    .inspector
                    .current()
                    == Some(Tab::Activity)
            )
        });
        verify_hint(cx, "inspect-Summary");
        cx.simulate_resize(gpui::size(px(720.), px(650.)));
        cx.run_until_parked();
        cx.simulate_keystrokes(cycle);
        cx.update(|w, cx| assert!(!b.read(cx).focus.is_focused(w)));
        cx.simulate_keystrokes(cycle);
        verify_hint(cx, "inspect-Terminal");
        cx.simulate_keystrokes(cycle);
        cx.update(|w, cx| assert!(b.read(cx).focus.is_focused(w)));
        cx.simulate_keystrokes(cycle);
        cx.simulate_keystrokes("escape ctrl-alt-a");
        cx.update(|w, cx| {
            let board = root.read(cx).dashboard.as_ref().unwrap();
            assert!(board.focus.is_focused(w) && !board.inspector.dedicated());
            assert!(board.inspector.single && board.inspector.current() == Some(Tab::Activity));
        });
        cx.simulate_keystrokes("t v");
        cx.update(|_, cx| {
            b.update(cx, |t, cx| {
                t.program_status = None;
                cx.notify();
            })
        });
        cx.simulate_keystrokes("x");
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert!(
                !root
                    .read(cx)
                    .dashboard
                    .as_ref()
                    .unwrap()
                    .inspector
                    .dedicated()
            )
        });
    }
}
