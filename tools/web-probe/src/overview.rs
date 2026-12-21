//! In-memory browser overview. Read the actual demo split trees and terminal frames.
//! The desktop geometry module handles wrapping, split weights and arrow navigation.
use super::*;
use crate::{
    chrome_style as color, keycap,
    terminal_sample::TerminalSample,
    text_field::{EditEvent, TextField},
};
use rmux_core::{
    layout::{Axis as SplitAxis, PaneTree},
    sample_session::DemoTask,
};
#[path = "../../../crates/rmux-desktop/src/agent_filters.rs"]
mod filters;
use filters::Filter;
#[path = "../../../crates/rmux-desktop/src/mission_layout.rs"]
mod geometry;
use geometry::{Plan, Rect};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Map,
    Rows,
    Focus,
    Agents,
}
#[derive(Clone, Copy)]
struct Target {
    workspace: EntityId,
    tab: EntityId,
    pane: EntityId,
}
struct Pane {
    target: Target,
    title: String,
    task: Option<DemoTask>,
    lines: Vec<String>,
}
struct Tab {
    name: String,
    tree: PaneTree<EntityId>,
    panes: Vec<Pane>,
}
struct Project {
    id: EntityId,
    name: String,
    tabs: Vec<Tab>,
}
pub(super) struct Overview {
    projects: Vec<Project>,
    mode: Mode,
    selected: Option<EntityId>,
    nav: Vec<(EntityId, Rect)>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    search: Entity<TextField>,
    filter: usize,
    reveal: bool,
}
impl Overview {
    fn target(&self) -> Option<Target> {
        self.projects
            .iter()
            .flat_map(|p| &p.tabs)
            .flat_map(|t| &t.panes)
            .find(|p| Some(p.target.pane) == self.selected)
            .map(|p| p.target)
    }
    fn choose(&mut self, id: EntityId) {
        self.selected = Some(id);
        self.reveal = true;
    }
    fn agents(&self) -> bool {
        self.mode == Mode::Agents
    }
    fn select_filter(&mut self, filter: Filter) {
        self.filter = filter as usize;
        self.selected = None;
        self.reveal = true;
    }
    fn matches(&self, task: Option<DemoTask>) -> bool {
        if !self.agents() {
            return self.filter == 0 || task.is_some_and(DemoTask::waiting);
        }
        task.is_some_and(|t| match self.filter {
            1 => t.waiting(),
            2 => t == DemoTask::Retry,
            3 => !t.waiting() && t != DemoTask::Retry,
            _ => true,
        })
    }
    fn snapshot(&mut self, host: &BrowserHost, cx: &App) {
        let q = self.search.read(cx).value().trim().to_lowercase();
        let mut projects = Vec::new();
        for i in host.workspace_order(true) {
            let (name, ws, _, _) = &host.workspace_state.entries[i];
            let mut tabs = Vec::new();
            for (index, entity) in ws.read(cx).tabs.iter().enumerate() {
                let tab = entity.read(cx);
                let label = tab
                    .custom_title
                    .clone()
                    .unwrap_or_else(|| format!("Tab {}", index + 1));
                let mut panes = Vec::new();
                for t in &tab.terminals {
                    let id = t.entity_id();
                    let view = t.read(cx);
                    let task = view.task();
                    if !self.matches(task) {
                        continue;
                    }
                    let title = tab.pane_title(id, cx);
                    if !q.is_empty()
                        && ![
                            name.as_str(),
                            &label,
                            &title,
                            task.map_or("", DemoTask::agent),
                            task.map_or("", DemoTask::status),
                        ]
                        .iter()
                        .any(|s| s.to_lowercase().contains(&q))
                    {
                        continue;
                    }
                    panes.push(Pane {
                        target: Target {
                            workspace: ws.entity_id(),
                            tab: entity.entity_id(),
                            pane: id,
                        },
                        title,
                        task,
                        lines: view.preview(),
                    });
                }
                if let Some(tree) = tab
                    .pane_state
                    .layout
                    .as_ref()
                    .and_then(|tree| filter_tree(tree, &panes))
                {
                    tabs.push(Tab {
                        name: label,
                        tree,
                        panes,
                    });
                }
            }
            if !tabs.is_empty() {
                projects.push(Project {
                    id: ws.entity_id(),
                    name: name.clone(),
                    tabs,
                });
            }
        }
        self.projects = projects;
        if self.target().is_none() {
            self.selected = self
                .projects
                .first()
                .map(|p| p.tabs[0].panes[0].target.pane);
            self.reveal = true;
        }
    }
}
fn filter_tree(
    tree: &PaneTree<Entity<TerminalSample>>,
    keep: &[Pane],
) -> Option<PaneTree<EntityId>> {
    match tree {
        PaneTree::Pane(view) => keep
            .iter()
            .any(|p| p.target.pane == view.entity_id())
            .then(|| PaneTree::Pane(view.entity_id())),
        PaneTree::Split {
            axis,
            children,
            weights,
        } => {
            let (mut children, weights): (Vec<_>, Vec<_>) = children
                .iter()
                .zip(weights)
                .filter_map(|(node, w)| Some((filter_tree(node, keep)?, *w)))
                .unzip();
            match children.len() {
                0 => None,
                1 => children.pop(),
                _ => Some(PaneTree::Split {
                    axis: *axis,
                    children,
                    weights,
                }),
            }
        }
    }
}
impl Rect {
    fn element(self) -> Div {
        div()
            .absolute()
            .left(px(self.0))
            .top(px(self.1))
            .w(px(self.2))
            .h(px(self.3))
            .overflow_hidden()
    }
}
fn button(id: impl Into<ElementId>, title: impl Into<SharedString>, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .h(px(29.))
        .rounded_md()
        .cursor_pointer()
        .flex()
        .items_center()
        .gap_1()
        .text_size(px(12.))
        .bg(if active {
            color::selected()
        } else {
            color::surface()
        })
        .text_color(if active {
            color::accent()
        } else {
            color::foreground()
        })
        .hover(|s| s.bg(color::hover_strong()))
        .child(title.into())
}
impl BrowserHost {
    pub(super) fn seed_projects(&self, w: &mut Window, cx: &mut Context<Self>) {
        use DemoTask::*;
        let examples: &[&[(&str, &[(&str, Option<DemoTask>, &str)])]] = &[
            &[
                (
                    "Checkout",
                    &[(
                        "Review",
                        Some(Checkout),
                        "Codex · Checkout\nRun the checkout tests?\n$ pnpm test cart\nType approve or use the button.",
                    )],
                ),
                (
                    "Frontend",
                    &[
                        ("Vite", None, "$ pnpm dev\nReady in 218 ms\nlocalhost:5173"),
                        (
                            "Tests",
                            None,
                            "$ pnpm test\nCart.test.tsx   12 passed\nTotals.test.tsx  8 passed",
                        ),
                    ],
                ),
            ],
            &[(
                "Service",
                &[
                    (
                        "Retry logic",
                        Some(Retry),
                        "Codex · Payments API\nAdded request timeouts\nRunning tests... 48%",
                    ),
                    (
                        "Logs",
                        None,
                        "$ tail api.log\n200 /cart\n200 /health\n201 /payments",
                    ),
                ],
            )],
            &[(
                "Handbook",
                &[(
                    "Quickstart",
                    Some(Handbook),
                    "Claude Code · Quickstart\nWhich example should go first?\nType python or typescript.",
                )],
            )],
            &[(
                "Release",
                &[(
                    "Deploy",
                    Some(Deploy),
                    "Claude Code · Release\nBuild passed. 24 tests passed.\nPreview deployment ready.",
                )],
            )],
        ];
        for ((_, ws, _, _), tabs) in self.workspace_state.entries.iter().zip(examples) {
            ws.update(cx, |ws, cx| {
                for (i, (name, panes)) in tabs.iter().enumerate() {
                    if i > 0 {
                        ws.add_tab(w, cx);
                    }
                    let tab = ws.tabs.active().unwrap().clone();
                    tab.update(cx, |tab, cx| {
                        tab.custom_title = Some((*name).into());
                        for (j, (title, task, text)) in panes.iter().enumerate() {
                            if j > 0 {
                                tab.add_split(
                                    if i == 0 {
                                        SplitAxis::Columns
                                    } else {
                                        SplitAxis::Rows
                                    },
                                    false,
                                    w,
                                    cx,
                                );
                            }
                            let t = tab.terminals[j].clone();
                            tab.labels.insert(t.entity_id(), (*title).into());
                            t.update(cx, |t, _| t.seed(*task, text));
                        }
                        tab.focus_terminal(tab.terminals[0].entity_id(), w, cx);
                    });
                }
                ws.select_tab(0, w, cx);
            });
        }
    }
    pub(super) fn workspace_status(&self, index: usize, cx: &App) -> Option<(String, Rgba)> {
        let task = self.workspace_state.entries[index]
            .1
            .read(cx)
            .tabs
            .iter()
            .flat_map(|tab| &tab.read(cx).terminals)
            .filter_map(|t| t.read(cx).task())
            .min_by_key(|t| {
                if t.waiting() {
                    0
                } else if *t == DemoTask::Retry {
                    1
                } else {
                    2
                }
            })?;
        let tint = if task.waiting() {
            color::warning()
        } else if task == DemoTask::Retry {
            color::accent()
        } else {
            color::success()
        };
        Some((format!("{} · {}", task.agent(), task.status()), tint))
    }
    pub(super) fn waiting(&self, cx: &App) -> usize {
        self.workspace_state
            .entries
            .iter()
            .flat_map(|e| e.1.read(cx).tabs.iter())
            .flat_map(|tab| &tab.read(cx).terminals)
            .filter(|t| t.read(cx).task().is_some_and(DemoTask::waiting))
            .count()
    }
    pub(super) fn destinations(
        &self,
        compact: bool,
        waiting: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let mac = crate::terminal_engine::is_mac();
        div()
            .flex()
            .when(!compact, |d| d.flex_col().pt_1())
            .flex_shrink_0()
            .bg(color::surface())
            .children([false, true].into_iter().map(|agents| {
                let active = self.overview.as_ref().is_some_and(|b| b.agents() == agents);
                sidebar_presentation::destination(if agents { "agents" } else { "mission" }, active)
                    .h(px(37.))
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(13.))
                    .when(compact, |d| d.flex_1().px_1())
                    .hover(|d| d.bg(color::hover()))
                    .text_color(if active {
                        color::accent()
                    } else {
                        color::foreground()
                    })
                    .when(compact || mac || self.sidebar_width >= 230., |d| {
                        d.child(crate::icons::icon(if agents {
                            "agents"
                        } else {
                            "mission"
                        }))
                    })
                    .child(div().min_w_0().flex_1().truncate().child(if agents {
                        "Agents"
                    } else {
                        "Mission Control"
                    }))
                    .when(agents && waiting > 0, |d| {
                        d.child(
                            div()
                                .text_color(color::warning())
                                .child(waiting.to_string()),
                        )
                    })
                    .when(!compact && self.sidebar_width >= 195., |d| {
                        d.child(keycap::cap(match (mac, agents) {
                            (true, true) => "⇧⌘A",
                            (true, false) => "⇧⌘M",
                            (false, true) => "Ctrl+Alt+A",
                            _ => "Ctrl+Alt+O",
                        }))
                    })
                    .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                        if e.standard_click() {
                            this.toggle_overview(agents, w, cx)
                        }
                    }))
            }))
    }
    fn leave(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.overview = None;
        if let Some(e) = self
            .workspace_state
            .entries
            .get(self.workspace_state.active)
        {
            e.1.update(cx, |ws, cx| ws.close_palette(w, cx));
        } else {
            self.empty_focus.focus(w, cx);
        }
        cx.notify();
    }
    pub(super) fn toggle_overview(&mut self, agents: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.overview.as_ref().is_some_and(|b| b.agents() == agents) {
            self.leave(w, cx);
            return;
        }
        self.menu = None;
        self.rename = None;
        let selected = self
            .workspace_state
            .entries
            .get(self.workspace_state.active)
            .and_then(|e| e.1.read(cx).tabs.active())
            .and_then(|t| t.read(cx).active_terminal(None, cx))
            .map(Entity::entity_id);
        let focus = cx.focus_handle();
        let search = cx.new(|cx| {
            let mut f = TextField::new("", cx);
            f.placeholder = Some("Search panes…");
            f
        });
        cx.subscribe_in(&search, w, |this, source, event: &EditEvent, w, cx| {
            let Some(b) = this.overview.as_mut().filter(|b| &b.search == source) else {
                return;
            };
            match event {
                EditEvent::Submitted { .. } => {
                    if let Some(target) = b.target() {
                        this.jump(target, w, cx);
                    }
                }
                EditEvent::Cancelled => {
                    b.focus.focus(w, cx);
                    source.update(cx, |s, cx| s.replace_draft("", cx));
                }
                EditEvent::Changed(_) => {
                    b.reveal = true;
                    cx.notify();
                }
            }
        })
        .detach();
        focus.focus(w, cx);
        self.overview = Some(Overview {
            projects: Vec::new(),
            mode: if agents { Mode::Agents } else { Mode::Map },
            selected,
            nav: Vec::new(),
            scroll: ScrollHandle::new(),
            focus,
            search,
            filter: 0,
            reveal: true,
        });
        cx.notify();
    }
    fn jump(&mut self, target: Target, w: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self
            .workspace_state
            .entries
            .iter()
            .position(|e| e.1.entity_id() == target.workspace)
        else {
            return;
        };
        let ws = self.workspace_state.entries[index].1.clone();
        let Some(i) = ws
            .read(cx)
            .tabs
            .iter()
            .position(|t| t.entity_id() == target.tab)
        else {
            return;
        };
        let tab = ws.read(cx).tabs[i].clone();
        if !tab
            .read(cx)
            .terminals
            .iter()
            .any(|t| t.entity_id() == target.pane)
        {
            return;
        }
        self.select(index, w, cx);
        ws.update(cx, |ws, cx| ws.select_tab(i, w, cx));
        tab.update(cx, |tab, cx| tab.focus_terminal(target.pane, w, cx));
    }
    fn overview_key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.overview.as_mut() else {
            return;
        };
        let k = &event.keystroke;
        if k.modifiers.control
            || k.modifiers.platform
            || k.modifiers.alt
            || b.search.read(cx).focus.is_focused(w)
        {
            return;
        }
        if b.agents()
            && let Some(filter) = Filter::shortcut(&k.key, k.modifiers.shift, b.filter, true)
        {
            b.select_filter(filter);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        match k.key.as_str() {
            "escape" => self.leave(w, cx),
            "enter" => {
                if let Some(t) = b.target() {
                    self.jump(t, w, cx)
                }
            }
            "/" => b.search.read(cx).focus.clone().focus(w, cx),
            "left" | "right" | "up" | "down" | "home" | "end" => b.navigate(&k.key),
            "1" | "2" | "3" | "tab" if !b.agents() => {
                let modes = [Mode::Map, Mode::Rows, Mode::Focus];
                let i = modes.iter().position(|m| *m == b.mode).unwrap_or(0);
                b.mode = modes[match k.key.as_str() {
                    "1" => 0,
                    "2" => 1,
                    "3" => 2,
                    _ => (i + if k.modifiers.shift { 2 } else { 1 }) % 3,
                }];
                b.reveal = true;
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
    pub(super) fn overview_view(
        &mut self,
        width: f32,
        compact: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let waiting = self.waiting(cx);
        let mut b = self.overview.take().unwrap();
        b.snapshot(self, cx);
        let agents = b.agents();
        let narrow = width < 540.;
        let height = f32::from(w.viewport_size().height) - if compact { 37. } else { 0. };
        let area = (width - 24.).max(140.);
        let total = b
            .projects
            .iter()
            .flat_map(|p| &p.tabs)
            .map(|t| t.panes.len())
            .sum::<usize>();
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .h(px(46.))
            .flex_shrink_0()
            .child(
                div()
                    .flex_1()
                    .text_size(px(if narrow { 16. } else { 19. }))
                    .font_weight(FontWeight::BOLD)
                    .child(if agents { "Agents" } else { "Mission Control" }),
            )
            .when(!narrow, |d| {
                d.child(div().text_xs().text_color(color::muted()).child(format!(
                    "{total} {} · Sample",
                    if agents { "agents" } else { "panes" }
                )))
            })
            .when(width >= 390., |d| {
                d.child(
                    div()
                        .w(px(158.))
                        .border_1()
                        .border_color(color::border())
                        .rounded_md()
                        .overflow_hidden()
                        .child(b.search.clone()),
                )
            })
            .child(
                button("exit", "×", false)
                    .on_click(cx.listener(|this, _, w, cx| this.leave(w, cx))),
            );
        let mut tools = div().flex().items_center().flex_shrink_0().gap_1().pb_2();
        if agents {
            for (i, (filter, label)) in Filter::OPTIONS.into_iter().enumerate() {
                let label = if i == 1 && narrow { "Waiting" } else { label };
                tools = tools.child(
                    button(("filter", i), label, b.filter == i)
                        .when(!narrow, |d| d.child(keycap::cap((i + 1).to_string())))
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if let Some(b) = &mut this.overview {
                                b.select_filter(filter);
                                b.focus.focus(w, cx);
                                cx.notify();
                            }
                        })),
                );
            }
        } else {
            for (i, (mode, label)) in [
                (Mode::Map, "Map"),
                (Mode::Rows, "Rows"),
                (Mode::Focus, "Focus"),
            ]
            .into_iter()
            .enumerate()
            {
                tools = tools.child(
                    button(("mode", i), label, b.mode == mode)
                        .when(!narrow, |d| d.child(keycap::cap((i + 1).to_string())))
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if let Some(b) = &mut this.overview {
                                b.mode = mode;
                                b.focus.focus(w, cx);
                                b.reveal = true;
                                cx.notify();
                            }
                        })),
                );
            }
            tools = tools.child(div().flex_1()).child(
                button("waiting", format!("{waiting} waiting"), b.filter == 1)
                    .text_color(if waiting > 0 {
                        color::warning()
                    } else {
                        color::muted()
                    })
                    .on_click(cx.listener(|this, _, w, cx| {
                        if let Some(b) = &mut this.overview {
                            b.filter = 1 - b.filter;
                            b.reveal = true;
                            b.focus.focus(w, cx);
                            cx.notify();
                        }
                    })),
            );
        }
        if b.mode == Mode::Focus && b.projects.len() > 1 {
            let current = b
                .target()
                .and_then(|t| b.projects.iter().position(|p| p.id == t.workspace))
                .unwrap_or(0);
            let next = &b.projects[(current + 1) % b.projects.len()];
            let first = next.tabs[0].panes[0].target.pane;
            tools = tools.child(button("next-project", "›", false).on_click(cx.listener(
                move |this, _, w, cx| {
                    if let Some(b) = &mut this.overview {
                        b.choose(first);
                        b.focus.focus(w, cx);
                        cx.notify();
                    }
                },
            )));
        }
        let mut content = div().relative().flex_shrink_0().w(px(area));
        let mut nav = Vec::new();
        let mut bottom = 0.;
        let mut cards = Vec::new();
        if agents {
            let cols = (area / 340.).floor().clamp(1., 2.) as usize;
            let cw = (area + 10.) / cols as f32 - 10.;
            for p in &b.projects {
                for t in &p.tabs {
                    for pane in &t.panes {
                        let i = cards.len();
                        let r = Rect(
                            (i % cols) as f32 * (cw + 10.),
                            (i / cols) as f32 * 188.,
                            cw,
                            178.,
                        );
                        bottom = r.1 + r.3;
                        cards.push((pane, r, Some(format!("{} · {}", p.name, t.name))));
                    }
                }
            }
        } else {
            let plan = Plan::new(&b, area, height, true);
            bottom = plan.height;
            for (p, r) in plan.projects {
                let first = p.tabs[0].panes[0].target.pane;
                content = content.child(
                    r.element().rounded_lg().bg(color::surface()).p_2().child(
                        div()
                            .id(("project", p.id))
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(plan.side_label, |d| d.w(px(154.)))
                            .cursor_pointer()
                            .hover(|s| s.text_color(color::accent()))
                            .child(div().truncate().child(p.name.clone()))
                            .child(crate::icons::icon("expand"))
                            .on_click(cx.listener(move |this, _, w, cx| {
                                if let Some(b) = &mut this.overview {
                                    b.choose(first);
                                    b.mode = Mode::Focus;
                                    b.focus.focus(w, cx);
                                    cx.notify();
                                }
                            })),
                    ),
                );
            }
            for (tab, r) in plan.tabs {
                content = content.child(
                    r.element()
                        .rounded_md()
                        .bg(color::elevated())
                        .px_2()
                        .pt_1()
                        .child(div().truncate().text_size(px(13.)).child(tab.name.clone())),
                );
            }
            for (pane, r) in plan.panes {
                cards.push((pane, r, None));
            }
        }
        for (pane, r, context) in cards {
            let target = pane.target;
            nav.push((target.pane, r));
            let selected = b.selected == Some(target.pane);
            let task = pane.task;
            let label = task.map_or_else(
                || pane.title.clone(),
                |t| format!("{} · {}", t.agent(), pane.title),
            );
            let tint = match task {
                Some(t) if t.waiting() => color::warning(),
                Some(DemoTask::Retry) => color::accent(),
                _ => color::success(),
            };
            let heading = div()
                .flex()
                .items_center()
                .gap_1()
                .text_size(px(12.))
                .flex_shrink_0()
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(label),
                )
                .when_some(task, |d, t| {
                    d.child(div().text_color(tint).text_size(px(11.)).child(t.status()))
                });
            let lines = ((r.3 - if agents { 66. } else { 34. }) / 16.).max(0.) as usize;
            content = content.child(
                r.element()
                    .id(("overview-pane", target.pane))
                    .rounded_md()
                    .border_1()
                    .px_2()
                    .py_1()
                    .flex()
                    .flex_col()
                    .border_color(if selected {
                        color::accent()
                    } else {
                        color::border()
                    })
                    .bg(if selected {
                        color::selected()
                    } else {
                        color::background()
                    })
                    .cursor_pointer()
                    .hover(|s| s.border_color(color::accent()).bg(color::hover()))
                    .when_some(context, |d, label| {
                        d.child(div().text_sm().mb_1().truncate().child(label))
                    })
                    .child(heading)
                    .child(
                        div()
                            .mt_1()
                            .font_family("Fira Mono")
                            .text_size(px(11.))
                            .line_height(px(16.))
                            .text_color(color::foreground())
                            .children(
                                pane.lines
                                    .iter()
                                    .skip(pane.lines.len().saturating_sub(lines))
                                    .map(|s| div().truncate().child(s.clone())),
                            ),
                    )
                    .when(task == Some(DemoTask::Retry) && r.3 > 74., |d| {
                        d.child(
                            div()
                                .absolute()
                                .bottom(px(6.))
                                .left(px(7.))
                                .right(px(7.))
                                .h(px(3.))
                                .bg(color::border())
                                .child(div().h_full().w(relative(0.48)).bg(color::accent())),
                        )
                    })
                    .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                        if e.standard_click() {
                            this.jump(target, w, cx)
                        }
                    })),
            );
        }
        b.nav = nav;
        if b.reveal && height > 180. && width > 120. {
            let y = b
                .nav
                .iter()
                .find(|(id, _)| Some(*id) == b.selected)
                .map_or(0., |(_, r)| {
                    let available = (height - 150.).max(60.);
                    let top = -f32::from(b.scroll.offset().y);
                    if r.1 <= 75. {
                        0.
                    } else if r.1 < top {
                        (r.1 - 74.).max(0.)
                    } else if r.1 + r.3 > top + available {
                        (r.1 + r.3 - available).max(0.)
                    } else {
                        top
                    }
                });
            b.scroll.set_offset(point(px(0.), px(-y)));
            b.reveal = false;
        }
        let view = div()
            .size_full()
            .flex()
            .flex_col()
            .px_3()
            .bg(color::background())
            .track_focus(&b.focus)
            .key_context("DemoOverview")
            .on_key_down(cx.listener(Self::overview_key))
            .child(header)
            .when(width < 390., |d| {
                d.child(div().mb_1().child(b.search.clone()))
            })
            .child(tools)
            .child(
                div()
                    .id("overview-scroll")
                    .overflow_y_scroll()
                    .flex_1()
                    .min_h_0()
                    .track_scroll(&b.scroll)
                    .child(content.h(px(bottom)).when(total == 0, |d| {
                        d.h(px(74.))
                            .text_sm()
                            .text_color(color::muted())
                            .child("No matches. Try another filter or search.")
                    })),
            )
            .child(
                div()
                    .flex()
                    .h(px(35.))
                    .flex_shrink_0()
                    .items_center()
                    .text_xs()
                    .text_color(color::muted())
                    .when(!narrow, |d| {
                        d.child(keycap::guide(&[
                            ("Tab", if agents { "Filter" } else { "View" }),
                            ("↑↓←→", "Navigate"),
                            ("Enter", "Open"),
                            ("/", "Search"),
                            ("Esc", "Back"),
                        ]))
                    })
                    .when(narrow, |d| {
                        d.child("Tap a pane to open its sample session.")
                    }),
            );
        self.overview = Some(b);
        view
    }
}
