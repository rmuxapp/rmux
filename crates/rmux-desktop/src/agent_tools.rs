//! Secondary views owned by Agents. Review writes the Git index only after explicit confirmation.
#[path = "agent_devices.rs"]
mod devices;
#[path = "agent_github.rs"]
mod github;
#[path = "agent_history_view.rs"]
mod history;
#[path = "agent_memory.rs"]
mod memory;
#[path = "agent_schedule_inbox.rs"]
mod schedule_inbox;
#[path="agent_schedule_toast.rs"]
mod schedule_toast;
#[path = "agent_sources.rs"]
mod sources;
#[path = "agent_task_view.rs"]
mod task_view;
use crate::agent_tasks;
use crate::agent_remote::dispatch::{Target as DeviceJob, Receipt};
#[path = "agent_review.rs"]
mod review;
use super::*;
use anyhow::{Context as _, ensure};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use text_field::{EditEvent, TextField};
#[derive(Clone, Copy)]
enum InboxAction {
    Open,
    Snooze,
    Review,
}

type Root = WorkspaceWindow;
type Cx<'a> = Context<'a, Root>;

#[derive(Clone, Copy)]
struct LaunchSettings {
    scroll: usize,
    colors: [Option<Color>; 3],
    palette: Option<[Color; 256]>,
}
impl LaunchSettings {
    #[cfg(unix)]
    fn prepare(
        self,
        path: &Path,
        cmd: &[std::ffi::OsString],
        environment: &[(std::ffi::OsString, std::ffi::OsString)],
        split: bool,
        only: bool,
    ) -> Result<(PreparedTerminal, Option<PreparedTerminal>)> {
        self.prepare_checked(path, cmd, environment, split, only, || Ok(()))
    }

    fn prepare_checked<G>(
        self,
        path: &Path,
        cmd: &[std::ffi::OsString],
        environment: &[(std::ffi::OsString, std::ffi::OsString)],
        split: bool,
        only: bool,
        authorize: impl FnOnce() -> Result<G>,
    ) -> Result<(PreparedTerminal, Option<PreparedTerminal>)> {
        let Self {
            scroll,
            colors,
            palette,
        } = self;
        let prepare = || -> Result<_> {
            let shell = || {
                TerminalView::prepare(
                    shell_history::shell(80, 24, Some(path), scroll, None)?,
                    colors,
                    palette,
                )
            };
            let second = split.then(shell).transpose()?;
            let first = if only {
                shell()?
            } else {
                let _authorization = authorize()?;
                TerminalView::prepare(
                    Session::command_in_with_environment(
                        cmd,
                        80,
                        24,
                        Some(path),
                        scroll,
                        environment,
                    )?,
                    colors,
                    palette,
                )?
            };
            Ok((first, second))
        };
        let (first, second) = prepare().with_context(|| {
            format!(
                "Could not launch in {}. Existing worktrees were kept.",
                path.display()
            )
        })?;
        Ok((first, second))
    }
}
struct PreparedLaunch {
    path: PathBuf,
    first: PreparedTerminal,
    second: Option<PreparedTerminal>,
    capture: Option<crate::agent_resume::Capture>,
    membership: Option<crate::agent_channel::Membership>,
    usage: Option<crate::agent_usage::Monitor>,
    run: Option<agent_tasks::Run>,
    name: String,
    only: bool,
    provider: usize,
    summary: String,
}
#[derive(Default, PartialEq, Eq, Copy, Clone)]
enum Page {
    #[default]
    Cards,
    Devices,
    Launch,
    Inbox,
    History,
    Tasks,
    Trees,
    Create,
}
#[derive(Default)]
pub(super) struct Tools {
    device_job: Option<Box<DeviceJob>>,
    page: Page,
    memory: memory::Memory,
    history: history::History,
    recovery: Option<std::sync::Arc<PathBuf>>,
    tasks: task_view::Tasks,
    task_return: Option<task_view::ReturnTo>,
    scheduled: schedule_inbox::Queue,
    inbox_return: Option<schedule_inbox::Bookmark>,
    task_list_layout: Option<(Page, f32, Pixels)>,
    channel_revision: u64,
    usage: bool,
    fields: Vec<Entity<TextField>>,
    provider: usize,
    isolated: bool,
    split: bool,
    presets: Vec<Preset>,
    busy: bool,
    message: String,
    sources: sources::Sources,
    tree_source: Option<PathBuf>,
    tree_aliases: HashMap<PathBuf, PathBuf>,
    trees: Vec<git::Tree>,
    tree_scroll: ScrollHandle,
    detail_scroll: ScrollHandle,
    index: usize,
    patch: Option<review::Review>,
    github: Option<github::Panel>,
    clean_only: bool,
    request: Option<(EntityId, u64)>,
    changed: bool,
    bucket: usize,
    list_scroll: ScrollHandle,
    pub(super) stats: HashMap<PathBuf, git::Changes>,
    next_stats: Option<Instant>,
    _scan: Option<Task<()>>,
}
pub(super) fn duration(sec: u64) -> String {
    format!("{}m {:02}s", sec / 60, sec % 60)
}
impl Tools {
    pub(super) fn channel_changed(&mut self) -> bool {
        if self.page != Page::Tasks {
            return false;
        }
        let revision = crate::agent_channel::revision();
        std::mem::replace(&mut self.channel_revision, revision) != revision
    }
    pub(super) fn active(&self) -> bool {
        self.page != Page::Cards
    }
    #[cfg(all(test, unix, feature = "ui-tests"))]
    pub(super) fn at_task_list(&self) -> bool {
        self.page == Page::Tasks && !self.tasks.nested() && self.tasks.list_selection().is_some()
    }
    pub(super) fn dialog(&self) -> bool {
        matches!(self.page, Page::Launch | Page::Create)
    }
    pub(super) fn inbox(&self) -> bool {
        self.page == Page::Inbox
    }
    pub(super) fn hide_done(&mut self) {
        if matches!(self.bucket, 1 | 3) {
            self.bucket = 0;
            self.request = None;
            self.changed = false;
        }
    }
    fn accepts(&self, c: &Card, local: bool) -> bool {
        (!local || c.window.is_none())
            && match self.bucket {
                0 => c.attention() && c.snooze_minutes.is_none(),
                1 => c.state == State::Done && !c.review,
                3 => c.state == State::Done && c.review,
                2 => c.attention() && c.snooze_minutes.is_some(),
                _ => false,
            }
    }
    pub(super) fn sync_inbox(&mut self, cards: &[Card], local: bool) {
        if !self.inbox() {
            return;
        }
        if !cards
            .iter()
            .any(|c| self.accepts(c, local) && Some((c.id, c.revision)) == self.request)
        {
            self.changed |= self.request.is_some();
            self.request = cards
                .iter()
                .find(|c| self.accepts(c, local))
                .map(|c| (c.id, c.revision));
        }
    }
    fn value(&self, i: usize, cx: &App) -> String {
        self.fields[i].read(cx).value().trim().to_owned()
    }
    fn repo(&self, cx: &App) -> PathBuf {
        PathBuf::from(self.value(0, cx))
    }
    fn select_tree(&mut self, index: usize) {
        self._scan = None;
        self.message.clear();
        if self.index != index {
            self.detail_scroll = ScrollHandle::new();
        }
        self.index = index;
        if index < self.trees.len() {
            let row = self.trees[..index]
                .iter()
                .enumerate()
                .filter(|(i, tree)| self.tree_visible(*i, tree))
                .count();
            self.tree_scroll.scroll_to_item(row);
        }
    }
    fn filter_trees(&mut self, clean_only: bool) {
        self.clean_only = clean_only;
        self.tree_scroll = ScrollHandle::new();
        let index = self
            .trees
            .iter()
            .enumerate()
            .position(|(i, tree)| self.tree_visible(i, tree))
            .unwrap_or(usize::MAX);
        self.select_tree(index);
    }
    fn tree_visible(&self, i: usize, t: &git::Tree) -> bool {
        !self.clean_only || (i != t.base_index && t.clean && t.merged && !t.locked)
    }
}
pub(super) fn button(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    active: bool,
    cx: &Cx,
    click: impl Fn(&mut Root, &mut Window, &mut Cx) + 'static,
) -> Stateful<Div> {
    let title = title.into();
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_1()
        .px_2()
        .py_1()
        .text_sm()
        .rounded_md()
        .border_1()
        .border_color(if active {
            color::accent()
        } else {
            color::border()
        })
        .text_color(if active {
            color::accent()
        } else {
            color::foreground()
        })
        .bg(if active {
            color::selected()
        } else {
            color::elevated()
        })
        .cursor_pointer()
        .hover(|d| d.border_color(color::accent()).opacity(0.86))
        .on_click(cx.listener(move |r, e: &ClickEvent, w, cx| {
            if e.standard_click() {
                cx.stop_propagation();
                click(r, w, cx);
                cx.notify();
            }
        }))
        .when(!title.is_empty(), |d| d.child(title))
}
pub(super) fn actions(b: &Dashboard, width: f32, cx: &Cx) -> Div {
    let count = b
        .cards
        .iter()
        .filter(|c| (!b.local || c.window.is_none()) && c.attention() && c.snooze_minutes.is_none())
        .count();
    let mut row = div().flex().items_center().gap_2().flex_wrap();
    for (id, title, key) in [
        ("i", format!("Inbox {count}"), "I"),
        ("b", "Tasks".into(), "B"),
        ("g", "Worktrees".into(), "G"),
        ("h", "History".into(), "H"),
        ("d", "Devices".into(), "D"),
        ("n", "+ New agent".into(), "N"),
    ] {
        if id == "d" && agent_tasks::path(cx).is_none() {
            continue;
        }
        if id == "h" && !cx.global::<Preferences>().agents_history {
            continue;
        }
        row = row.child(
            button(id, title, id == "n", cx, move |r, w, cx| {
                r.show_agent_tools(id, None, w, cx)
            })
            .when(id == "n", primary)
            .when(id != "n", |d| d.py_2())
            .debug_selector(move || format!("agents-action-{id}"))
            .when(width > 830. || (440.0..710.).contains(&width), |d| {
                d.child(crate::keycap::cap(key))
            }),
        );
    }
    row
}
fn primary(d: Stateful<Div>) -> Stateful<Div> {
    d.px_3()
        .py_2()
        .font_weight(FontWeight::SEMIBOLD)
        .bg(color::accent())
        .text_color(color::on_accent())
        .border_color(color::accent())
}
fn tab(d: Stateful<Div>, selected: bool) -> Stateful<Div> {
    d.bg(color::background())
        .rounded_none()
        .border_0()
        .border_b_2()
        .pb_2()
        .border_color(if selected {
            color::accent()
        } else {
            color::background()
        })
        .text_color(if selected {
            color::accent()
        } else {
            color::muted()
        })
}
pub(super) fn badge(label: impl Into<SharedString>, tint: Rgba) -> Div {
    div()
        .flex()
        .gap_1()
        .items_center()
        .flex_shrink_0()
        .text_size(px(13.))
        .text_color(tint)
        .child(div().size(px(7.)).rounded_full().bg(tint))
        .child(label.into())
}
pub(super) fn counts(changes: git::Changes) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .text_size(px(13.))
        .text_color(color::muted())
        .child(format!(
            "{} {}",
            changes.files,
            if changes.files == 1 { "file" } else { "files" }
        ))
        .child(
            div()
                .text_color(color::success())
                .child(format!("+{}", changes.added)),
        )
        .child(
            div()
                .text_color(color::danger())
                .child(format!("−{}", changes.removed)),
        )
}
fn retired_host_notice(phase: agent_tasks::Phase, setup: bool, unknown: bool) -> Div {
    use agent_tasks::Phase::*;
    let detail = match phase {
        Running if unknown => "Check the original computer and worktree before resolving this task. An agent may still be running. This step cannot restart.",
        Running if setup => "Launch is blocked. Refresh Tasks after setup stops to check for a partial worktree.",
        Running => "The original agent can keep working. This step cannot restart.",
        Failed if setup => "The agent did not start. Check the original computer for a partial worktree. This step cannot be requeued.",
        Queued => "This step cannot start. Cancel it in Tasks before assigning another computer.",
        Review => "Review the existing work. Approval cannot start other steps from this assignment.",
        _ => "Check the original computer for saved changes. This step cannot be requeued.",
    };
    scheduled_notice("Host assignment ended", detail)
        .debug_selector(|| "scheduled-retired".into())
}
fn scheduled_stop_notice(reason: agent_tasks::ScheduledStop, previous: bool) -> Div {
    let label = if previous {
        format!("Previous attempt · {}", reason.label())
    } else {
        reason.label().to_string()
    };
    scheduled_notice(label, reason.detail())
}
fn scheduled_notice(label: impl Into<SharedString>, detail: impl Into<SharedString>) -> Div {
    div()
        .debug_selector(|| "scheduled-stop".into())
        .flex()
        .flex_col()
        .gap_1()
        .pl_3()
        .border_l_2()
        .border_color(color::warning())
        .child(title(label).text_sm().text_color(color::warning()))
        .child(muted(detail))
}
fn scroll_page(scroll: &ScrollHandle, key: &str) -> bool {
    if !matches!(key, "pageup" | "pagedown" | "home" | "end") {
        return false;
    }
    let mut offset = scroll.offset();
    let page = scroll.bounds().size.height * 0.85;
    let bottom = -scroll.max_offset().height;
    offset.y = match key {
        "home" => px(0.),
        "end" => bottom,
        "pageup" => offset.y + page,
        _ => offset.y - page,
    }
    .clamp(bottom, px(0.));
    scroll.set_offset(offset);
    true
}

fn panel() -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .min_w_0()
        .bg(color::elevated())
        .border_1()
        .border_color(color::border())
        .rounded_lg()
}
fn row() -> Div {
    div().flex().items_center().gap_2().flex_wrap()
}
pub(super) fn muted(s: impl Into<SharedString>) -> Div {
    div().text_sm().text_color(color::muted()).child(s.into())
}
pub(super) fn title(s: impl Into<SharedString>) -> Div {
    div()
        .text_lg()
        .font_weight(FontWeight::SEMIBOLD)
        .child(s.into())
}
fn field(t: &Tools, i: usize, label: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .flex_1()
        .min_w_0()
        .child(
            row()
                .justify_between()
                .child(muted(label.to_owned()).text_size(px(13.)))
                .when(i == 3 && t.tasks.review_scroll().is_none(), |d| {
                    d.child(
                        crate::keycap::pair("Shift+Enter", "New line")
                            .text_xs()
                            .text_color(color::muted()),
                    )
                }),
        )
        .child(
            div()
                .bg(color::elevated())
                .border_1()
                .border_color(color::border())
                .rounded_md()
                .px_2()
                .py_1()
                .when(i == 3, |d| {
                    d.bg(color::background())
                        .py_2()
                        .border_color(color::selected_border())
                })
                .when(t.page == Page::Trees, |d| {
                    d.debug_selector(|| "tree-path".into())
                })
                .child(t.fields[i].clone()),
        )
}
impl Root {
    fn begin_recovery(&mut self, path: &Path) -> std::sync::Weak<PathBuf> {
        let owner = self.tool().recovery.insert(std::sync::Arc::new(path.to_owned()));
        std::sync::Arc::downgrade(owner)
    }
    pub(in crate::window_view) fn enforce_recovery_settings(&mut self, cx: &App) {
        if let Some(b) = &mut self.dashboard
            && let Some(file) = &b.tools.recovery
            && (!crate::agent_resume::enabled(cx)
                || crate::agent_history::active_path(cx).as_ref() != Some(file.as_ref()))
        {
            b.tools.recovery = None;
        }
    }
    fn tool(&mut self) -> &mut Tools {
        &mut self.dashboard.as_mut().unwrap().tools
    }
    fn back_to_cards(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(b) = &mut self.dashboard else { return };
        if b.tools.busy {
            return;
        }
        if b.tools.tasks.drafting || b.tools.tasks.launch.is_some() {
            self.show_agent_tools("b", None, w, cx);
            return;
        }
        if b.tools.page == Page::Tasks
            && let Some(back) = b.tools.inbox_return.take()
            && back.current(cx)
        {
            back.restore(self, w, cx);
            return;
        }
        b.tools.inbox_return = None;
        b.tools.memory = Default::default();
        b.tools.github = None;
        b.tools.page = Page::Cards;
        b.tools.task_return = None;
        b.tools.scheduled = Default::default();
        b.tools.history = history::History::default();
        b.tools.tasks = task_view::Tasks::default();
        b.tools.fields.clear();
        b.tools.message.clear();
        b.tools.patch = None;
        b.tools.trees.clear();
        b.tools.sources = Default::default();
        b.tools._scan = None;
        b.focus.focus(w);
        cx.notify();
    }
    pub(super) fn show_agent_tools(
        &mut self,
        key: &str,
        path: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if self.dashboard.as_ref().is_none_or(|b| b.tools.busy) {
            return;
        }
        let review = key == "agent-diff";
        let key = if review { "g" } else { key };
        let (sources, path) = if key == "g" {
            self.tree_sources(path, cx)
        } else {
            (Default::default(), path)
        };
        let path = if key == "g" {
            path
        } else {
            path.or_else(|| {
                self.workspace_state
                    .entries
                    .get(self.workspace_state.active)?
                    .workspace
                    .read(cx)
                    .active_tab()?
                    .read(cx)
                    .cached_directory(cx)
            })
            .or_else(|| cx.global::<InitialDirectory>().0.clone())
        }
        .unwrap_or_default();
        let repo = path.to_string_lossy().to_string();
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("Agent");
        let b = self.dashboard.as_mut().unwrap();
        b.focus.focus(w);
        let t = &mut b.tools;
        b.summary = None;
        b.pane_focused = false;
        b.feed = feed::Panel::default();
        if !matches!(key, "b" | "g") {
            t.inbox_return = None;
        }
        if key != "b" {
            t.task_return = None;
        }
        t.device_job = None;
        t.scheduled = Default::default();
        t.tasks = task_view::Tasks::default();
        t.memory = Default::default();
        t.usage = false;
        t.github = None;
        t._scan = None;
        t.page = match key {
            "d" => Page::Devices,
            "b" | "schedules" => Page::Tasks,
            "i" => Page::Inbox,
            "h" => Page::History,
            "g" => Page::Trees,
            "create" => Page::Create,
            _ => Page::Launch,
        };
        b.expanded = false;
        t.message.clear();
        t.changed = false;
        t.bucket = 0;
        t.request = None;
        t.list_scroll = ScrollHandle::new();
        t.sources = sources;
        t.trees.clear();
        t.tree_source = None;
        t.index = 0;
        t.clean_only = false;
        t.patch = None;
        t.isolated = t.page == Page::Create;
        t.sync_inbox(&b.cards, b.local);
        t.fields.clear();
        let len = match t.page {
            Page::Trees | Page::History => 1,
            Page::Launch => 6,
            Page::Create => 3,
            _ => 0,
        };
        let first = if t.page == Page::History {
            ""
        } else {
            repo.as_str()
        };
        for text in [first, "HEAD", "", "", name, ""].into_iter().take(len) {
            let f = if t.fields.len() == 3 {
                cx.new(TextField::task)
            } else {
                cx.new(|cx| TextField::new(text, cx))
            };
            cx.subscribe_in(&f, w, |r, field, e: &EditEvent, w, cx| {
                let Some(b) = &mut r.dashboard else { return };
                let Some(i) = b.tools.fields.iter().position(|f| f == field) else {
                    return;
                };
                match e {
                    EditEvent::Cancelled => r.back_to_cards(w, cx),
                    EditEvent::Submitted { .. } if b.tools.page == Page::Trees => {
                        r.scan_trees(w, cx)
                    }
                    EditEvent::Submitted { .. } if b.tools.tasks.drafting => r.save_task(w, cx),
                    EditEvent::Submitted { .. } => b.focus.focus(w),
                    EditEvent::Changed(_) => {
                        if i == 0 {
                            b.tools.memory = Default::default();
                        }
                        if b.tools.page == Page::History {
                            b.tools.history.go_to(0);
                        }
                        if i == 0
                            && b.tools.page == Page::Trees
                            && b.tools.tree_source.as_ref() != Some(&b.tools.repo(cx))
                        {
                            b.tools.trees.clear();
                            b.tools.patch = None;
                            b.tools._scan = None;
                        }
                        b.tools.message.clear();
                        cx.notify();
                    }
                }
            })
            .detach();
            t.fields.push(f);
        }
        if t.page == Page::Inbox {
            self.update_schedule_inbox(true, cx);
        } else if t.page == Page::Tasks {
            if key == "schedules" {
                t.tasks.open_schedules();
            }
            self.task_request(None, w, cx);
        } else if t.page == Page::History {
            if crate::agent_history::active_path(cx).is_some() {
                t.fields[0].read(cx).focus.focus(w);
                self.history_request(crate::agent_history::Op::List, cx);
            }
        } else if t.page == Page::Launch {
            t.fields[3].read(cx).focus.focus(w);
            if let Some(file) = cx.global::<Preferences>().agent_presets_path() {
                let job = cx
                    .background_executor()
                    .spawn(async move { read_presets(&file) });
                t._scan = Some(cx.spawn(async move |root, cx| {
                    let result = job.await;
                    let _ = root.update(cx, |r, cx| {
                        if let Some(b) = &mut r.dashboard {
                            match result {
                                Ok(p) => b.tools.presets = p,
                                Err(e) => b.tools.message = e.to_string(),
                            }
                            cx.notify();
                        }
                    });
                }));
            }
        } else if t.page == Page::Trees && !repo.is_empty() {
            self.scan_for_review(review, w, cx);
        }
        cx.notify();
    }
    pub(super) fn update_agent_stats(&mut self, cx: &mut Cx) {
        let Some(b) = &mut self.dashboard else { return };
        if cx.global::<Preferences>().agents_privacy {
            b.tools.stats.clear();
            b.tools.next_stats = None;
            return;
        }
        if b.tools.next_stats.is_some_and(|n| Instant::now() < n) {
            return;
        }
        let dirs = b
            .cards
            .iter()
            .filter_map(|c| c.terminal.upgrade()?.read(cx).agent_directory.clone())
            .collect::<std::collections::BTreeSet<_>>();
        b.tools
            .stats
            .retain(|p, _| b.cards.iter().any(|c| c.directory.as_ref() == Some(p)));
        if dirs.is_empty() {
            return;
        }
        b.tools.next_stats = Some(Instant::now() + Duration::from_secs(30));
        let focus = b.focus.clone();
        let job = cx.background_executor().spawn(async move {
            dirs.into_iter()
                .take(16)
                .filter_map(|p| Some((p.clone(), git::stats(&p).ok()?)))
                .collect()
        });
        cx.spawn(async move |root, cx| {
            let stats: HashMap<PathBuf, git::Changes> = job.await;
            let _ = root.update(cx, |r, cx| {
                if let Some(b) = &mut r.dashboard
                    && b.focus == focus
                {
                    if cx.global::<Preferences>().agents_privacy { return; }
                    b.tools.stats.extend(stats);
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn change_bucket(&mut self, i: usize) {
        let b = self.dashboard.as_mut().unwrap();
        b.tools.list_scroll = ScrollHandle::new();
        b.tools.bucket = i;
        b.tools.request = None;
        b.tools.changed = false;
        b.tools.sync_inbox(&b.cards, b.local);
    }
    pub(super) fn mark_review(&mut self, target: (EntityId, u64), w: &mut Window, cx: &mut Cx) {
        self.refresh_dashboard(w.window_handle(), cx);
        if let Some(c) = self.dashboard.as_ref().and_then(|b| {
            b.cards
                .iter()
                .find(|c| (c.id, c.revision) == target && c.state == State::Done)
        }) && let Some(term) = c.terminal.upgrade()
        {
            term.update(cx, |v, _| v.agent_review = !v.agent_review);
            self.refresh_dashboard(w.window_handle(), cx);
        }
    }
    fn request_action(
        &mut self,
        target: (EntityId, u64),
        action: InboxAction,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        self.refresh_dashboard(w.window_handle(), cx);
        let b = self.dashboard.as_mut().unwrap();
        if b.tools.request != Some(target) {
            return;
        }
        let Some(c) = b
            .cards
            .iter()
            .find(|c| c.id == target.0 && c.revision == target.1)
        else {
            return;
        };
        match action {
            InboxAction::Open => {
                b.filter = Filter::All;
                b.selected = Some(target.0);
                b.expanded = false;
                self.open_card(target.0, w, cx);
                return;
            }
            InboxAction::Snooze if c.attention() => {
                let snooze = c.snooze_minutes.is_none().then(|| crate::agent_stall::Snooze::new(c.revision));
                if let Some(term) = c.terminal.upgrade() {
                    term.update(cx, |v, _| {
                        if v.program_status_revision == c.revision && v.agent_needs_attention() {
                            v.agent_snooze = snooze;
                        }
                    });
                }
            }
            InboxAction::Review if c.state == State::Done => {
                if let Some(term) = c.terminal.upgrade() {
                    term.update(cx, |v, _| v.agent_review = !c.review);
                }
            }
            _ => return,
        }
        b.tools.request = None;
        b.tools.changed = false;
        b.tools.list_scroll.scroll_to_item(0);
        self.refresh_dashboard(w.window_handle(), cx);
    }
    pub(super) fn agent_tool_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Cx) {
        let b = self.dashboard.as_mut().unwrap();
        let t = &mut b.tools;
        let m = k.modifiers;
        if m.alt || m.platform || m.control {
            return;
        }
        if t.busy {
            return;
        }
        let key = k.key.as_str();
        if t.testing() {
            if self.check_key(key, w, cx) {
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        if t.handing_off() {
            if self.handoff_key(key, w, cx) {
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        if t.page == Page::Launch
            && !t.tasks.drafting
            && t.memory.editor.is_none()
            && t.memory.preview.is_none()
            && t.memory.stale.is_none()
            && b.focus.is_focused(w)
            && key == "u"
            && crate::agent_usage::allowed(cx)
        {
            t.usage = !t.usage;
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if t.page == Page::Launch
            && (b.focus.is_focused(w) || (t.memory.editor.is_some() && key == "tab"))
            && self.memory_action(key, w, cx)
        {
            cx.notify();
            cx.stop_propagation();
            return;
        }
        let b = self.dashboard.as_mut().unwrap();
        let t = &mut b.tools;
        if t.page == Page::Tasks
            && t.tasks.workflow_guide(cx).is_some()
            && !b.focus.is_focused(w)
            && key != "tab"
        {
            return;
        }
        if t.page == Page::Tasks && self.task_key(key, w, cx) {
            cx.notify();
            cx.stop_propagation();
            return;
        }
        let b = self.dashboard.as_mut().unwrap();
        let t = &mut b.tools;
        if t.page == Page::Devices {
            self.device_key(key, w, cx);
        } else if t.github.is_some() {
            self.github_key(key, w, cx);
        } else if key == "escape" {
            if t.patch.is_some() {
                t._scan = None;
                t.message.clear();
                t.patch = None;
            } else if t.page == Page::Trees && t.task_return.is_some() {
                self.show_agent_tools("b", None, w, cx);
            } else if t.page == Page::Trees && !t.sources.picking {
                self.switch_source(w, cx);
            } else {
                self.back_to_cards(w, cx);
            }
        } else if t.patch.is_some() {
            if !self.review_key(key, w, cx) {
                return;
            }
        } else if t.page == Page::Trees
            && b.focus.is_focused(w)
            && key != "tab"
            && t.sources.picking
        {
            if !self.source_key(key, w, cx) {
                return;
            }
        } else if t.page == Page::Trees && b.focus.is_focused(w) && key == "r" {
            self.scan_trees(w, cx);
        } else if key == "tab"
            && !t.fields.is_empty()
            && (t.page != Page::Trees || t.sources.picking)
        {
            let ids: Vec<usize> = match t.page {
                Page::Trees | Page::History | Page::Tasks => vec![0],
                Page::Create => vec![0, 1, 2],
                _ if t.review_source().is_some() && t.isolated => vec![3, 2, 4],
                _ if t.review_source().is_some() => vec![3, 4],
                _ if t.isolated => vec![0, 3, 1, 2, 4, 5],
                _ => vec![0, 3, 4, 5],
            };
            let n = ids.len();
            let i = ids
                .iter()
                .position(|&i| t.fields[i].read(cx).focus.is_focused(w))
                .map_or(0, |i| (i + if m.shift { n - 1 } else { 1 }) % n);
            t.fields[ids[i]].read(cx).focus.focus(w);
        } else if !t.active() {
            self.show_agent_tools(key, None, w, cx);
        } else if t.page == Page::History && b.focus.is_focused(w) {
            if !self.history_key(key, w, cx) {
                return;
            }
        } else if t.page == Page::Trees && b.focus.is_focused(w) && !t.trees.is_empty() {
            match key {
                "up" | "down" => {
                    let count = t.trees.len();
                    let offset = if key == "up" { count - 1 } else { 1 };
                    let mut i = t.index.min(count - 1);
                    for _ in 0..count {
                        i = (i + offset) % count;
                        if t.tree_visible(i, &t.trees[i]) {
                            t.select_tree(i);
                            break;
                        }
                    }
                }
                "pageup" | "pagedown" => {
                    let mut offset = t.detail_scroll.offset();
                    let page = t.detail_scroll.bounds().size.height * 0.9;
                    offset.y = (offset.y + if key == "pageup" { page } else { -page })
                        .clamp(-t.detail_scroll.max_offset().height, px(0.));
                    t.detail_scroll.set_offset(offset);
                }
                "g" => self.github_key("g", w, cx),
                "enter" => self.inspect_patch(git::ReviewScope::Branch, None, cx),
                _ => return,
            }
        } else if t.inbox() {
            let ids: Vec<_> = b
                .cards
                .iter()
                .filter(|c| t.accepts(c, b.local))
                .map(|c| (c.id, c.revision))
                .collect();
            match key {
                "1" | "2" | "3" | "4" | "5" | "tab" => {
                    let visible = |i| match i {
                        1 | 3 => cx.global::<Preferences>().agents_completed,
                        4 => agent_tasks::path(cx).is_some(),
                        _ => true,
                    };
                    let next = if key == "tab" {
                        let mut next = t.bucket;
                        loop {
                            next = (next + if m.shift { 4 } else { 1 }) % 5;
                            if visible(next) {
                                break next;
                            }
                        }
                    } else {
                        let i = usize::from(key.as_bytes()[0] - b'1');
                        if !visible(i) {
                            return;
                        }
                        i
                    };
                    self.change_bucket(next);
                }
                _ if t.bucket == 4 => {
                    if !self.scheduled_inbox_key(key, w, cx) {
                        return;
                    }
                }
                "up" | "down" if !ids.is_empty() => {
                    let i = ids.iter().position(|&x| Some(x) == t.request).unwrap_or(0);
                    t.request = Some(
                        ids[if key == "up" {
                            i.saturating_sub(1)
                        } else {
                            (i + 1).min(ids.len() - 1)
                        }],
                    );
                    if let Some(pos) = ids.iter().position(|&x| Some(x) == t.request) {
                        t.list_scroll.scroll_to_item(pos);
                    }
                    t.changed = false;
                }
                "enter" if t.changed => t.changed = false,
                "enter" | "s" | "r" if !t.changed => {
                    let Some(target) = t.request else { return };
                    let action = match (key, t.bucket) {
                        ("enter", _) => InboxAction::Open,
                        ("s", 0 | 2) => InboxAction::Snooze,
                        ("r", 1 | 3) => InboxAction::Review,
                        _ => return,
                    };
                    self.request_action(target, action, w, cx);
                }
                _ => return,
            }
        } else {
            return;
        }
        cx.stop_propagation();
        cx.notify();
    }
    fn choose_repo(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        let input = self.tool().fields[0].clone();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose repository".into()),
        });
        cx.spawn_in(w, async move |root, cx| {
            let result: Result<Option<PathBuf>> =
                async { Ok(picker.await??.and_then(|paths| paths.into_iter().next())) }.await;
            drop(permit);
            let _ = cx.update(|w, cx| {
                root.update(cx, |r, cx| {
                    let Some(b) = &mut r.dashboard else { return };
                    if b.tools.fields.first() != Some(&input) {
                        return;
                    }
                    match result {
                        Ok(Some(path)) => {
                            if let Some(path) = path.to_str() {
                                input.update(cx, |f, cx| f.replace_draft(path, cx));
                                if b.tools.page == Page::Trees {
                                    r.scan_trees(w, cx);
                                }
                            } else {
                                b.tools.message = "This folder name is not valid UTF-8.".into();
                            }
                        }
                        Ok(None) => {}
                        Err(e) => b.tools.message = e.to_string(),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }
    fn scan_trees(&mut self, w: &mut Window, cx: &mut Cx) {
        self.scan_for_review(false, w, cx);
    }
    fn scan_for_review(&mut self, review: bool, w: &mut Window, cx: &mut Cx) {
        let b = self.dashboard.as_mut().unwrap();
        b.focus.focus(w);
        let t = &mut b.tools;
        let path = t.repo(cx);
        let grouped = t.sources.grouped;
        if !grouped && path.as_os_str().is_empty() {
            t.message = "Choose a source or enter a local repository.".into();
            cx.notify();
            return;
        }
        if t.sources.picking || t.tree_source.as_ref().is_some_and(|p| p != &path) {
            t.sources.origin = None;
        }
        t.sources.picking = false;
        let paths = if grouped {
            t.sources.paths()
        } else {
            vec![path.clone()]
        };
        let previous = t.trees.get(t.index).map(|tree| tree.path.clone());
        t.tree_source = Some(path);
        t.tree_scroll = ScrollHandle::new();
        t.detail_scroll = ScrollHandle::new();
        t.message = "Reading local worktrees…".into();
        t.trees.clear();
        t.index = 0;
        t.clean_only = false;
        t.patch = None;
        t.tree_aliases.clear();
        let job = cx
            .background_executor()
            .spawn(async move { sources::scan(paths, grouped) });
        t._scan = Some(cx.spawn(async move |r, cx| {
            let result = job.await;
            let _ = r.update(cx, |r, cx| {
                let Some(b) = &mut r.dashboard else { return };
                let t = &mut b.tools;
                match result {
                    Ok(sources::Scan {
                        trees,
                        index,
                        aliases,
                        skipped,
                    }) => {
                        t.message = if skipped > 0 {
                            format!("Skipped {skipped} unavailable or non-Git folders.")
                        } else {
                            String::new()
                        };
                        t.index = previous
                            .as_ref()
                            .and_then(|path| trees.iter().position(|tree| &tree.path == path))
                            .unwrap_or(index);
                        t.tree_scroll.scroll_to_item(t.index);
                        t.tree_aliases = aliases;
                        for c in &b.cards {
                            if let Some(dir) = &c.directory
                                && let Some(tree) = trees.iter().find(|tree| {
                                    &tree.path == t.tree_aliases.get(dir).unwrap_or(dir)
                                })
                            {
                                if let Some(counts) = tree.changes {
                                    t.stats.insert(dir.clone(), counts);
                                } else {
                                    t.stats.remove(dir);
                                }
                            }
                        }
                        t.trees = trees;
                        if review {
                            r.inspect_patch(git::ReviewScope::Branch, None, cx);
                        }
                    }
                    Err(e) => t.message = format!("{e:#}"),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    fn inspect_patch(&mut self, scope: git::ReviewScope, file: Option<String>, cx: &mut Cx) {
        let t = self.tool();
        let Some(tree) = t.trees.get(t.index) else {
            return;
        };
        let path = tree.path.clone();
        let main = t.trees[tree.base_index].path.clone();
        let branch = tree.branch.clone();
        let previous = t.patch.as_ref().map(|review| review.data.checkout.clone());
        let compare = t.patch.as_mut().is_some_and(review::Review::begin_refresh);
        t.message = "Comparing tracked files…".into();
        let dir = path.clone();
        let job = cx
            .background_executor()
            .spawn(async move {
                let patch = git::read_review(&dir, &main, scope, file.as_deref(), true)?;
                ensure!(
                    previous.as_ref().is_none_or(|checkout| *checkout == patch.checkout)
                        && (if branch.starts_with("Detached · ") {
                            patch.checkout.branch.starts_with(&branch)
                        } else {
                            git::matches_branch(&dir, &branch)?
                        }),
                    "Checkout changed. Return to Worktrees and refresh."
                );
                let stamp = if compare { review::check::refresh(&dir) } else { None };
                Ok::<_, anyhow::Error>((patch, stamp))
            });
        t._scan = Some(cx.spawn(async move |r, cx| {
            let result = job.await;
            let _ = r.update(cx, |r, cx| {
                let Some(b) = &mut r.dashboard else { return };
                let t = &mut b.tools;
                if t.trees.get(t.index).is_none_or(|tree| tree.path != path) {
                    return;
                }
                match result {
                    Ok((patch, stamp)) => {
                        t.message.clear();
                        let mut next = review::Review::new(patch);
                        if let Some(old) = &mut t.patch {
                            next.keep_file_scroll(old);
                            next.restore_check(old, stamp);
                        }
                        t.patch = Some(next);
                    }
                    Err(e) => t.message = e.to_string(),
                }
                cx.notify();
            });
        }));
    }
    fn save_preset(&mut self, cx: &mut Cx) {
        let t = self.tool();
        if t.busy {
            return;
        }
        let Some(file) = cx.global::<Preferences>().agent_presets_path() else {
            t.message = "No configuration folder".into();
            return;
        };
        let name = t.value(5, cx);
        if name.is_empty() || name.len() > 64 {
            t.message = "Enter a preset name (up to 64 bytes).".into();
            return;
        }
        let p = Preset {
            name,
            repo: t.repo(cx),
            base: t.value(1, cx),
            workspace: t.value(4, cx),
            provider: t.provider,
            isolated: t.isolated,
            split: t.split,
        };
        t.busy = true;
        let job = cx
            .background_executor()
            .spawn(async move { write_preset(&file, p) });
        let focus = self.dashboard.as_ref().unwrap().focus.clone();
        cx.spawn(async move |r, cx| {
            let result = job.await;
            let _ = r.update(cx, |r, cx| {
                if let Some(b) = &mut r.dashboard
                    && b.focus == focus
                {
                    b.tools.busy = false;
                    match result {
                        Ok(p) => {
                            b.tools.presets = p;
                            b.tools.message = "Preset saved.".into();
                        }
                        Err(e) => b.tools.message = e.to_string(),
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn launch_agent(&mut self, w: &mut Window, cx: &mut Cx) {
        self.launch_with(w, cx, None, agent_command);
    }
    fn launch_with(
        &mut self,
        w: &mut Window,
        cx: &mut Cx,
        resume: Option<(PathBuf, crate::agent_history::Entry)>,
        command: impl FnOnce(usize, &str) -> Result<Vec<std::ffi::OsString>> + Send + 'static,
    ) {
        self.launch_from(w, cx, resume, None, command);
    }
    fn launch_from(
        &mut self,
        w: &mut Window,
        cx: &mut Cx,
        mut resume: Option<(PathBuf, crate::agent_history::Entry)>,
        device: Option<(DeviceJob, Receipt)>,
        command: impl FnOnce(usize, &str) -> Result<Vec<std::ffi::OsString>> + Send + 'static,
    ) {
        let mut requested = None;
        let mut receipt = device.map(|(job, receipt)| {
            match job {
                DeviceJob::Task(file, item) => requested = Some((file, item)),
                DeviceJob::Resume(file, entry) => resume = Some((file, entry)),
            }
            receipt
        });
        let Some(b) = &self.dashboard else { return };
        let t = &b.tools;
        if t.busy || t.tasks.drafting || t.memory.editor.is_some() || t.memory.preview.is_some() || t.memory.stale.is_some() {
            return;
        }
        if self.command_launching
            || self.automation_available(cx).is_err()
            || self.workspace_state.entries.len() >= 64
        {
            self.tool().message = "Window busy or workspace limit reached.".into();
            return;
        }
        let only = t.page == Page::Create;
        let (dir, base, branch, isolate, split, provider, task, name) =
            if let Some((_, item)) = &requested {
                let s = &item.spec;
                (s.directory.clone(), s.base.clone(), s.branch.clone(), s.isolated, s.split,
                 s.provider, s.task.clone(), s.workspace.clone())
            } else if let Some((path, entry)) = &resume {
                if !crate::agent_resume::enabled(cx)
                    || crate::agent_history::active_path(cx).as_ref() != Some(path)
                {
                    return;
                }
                let Some(target) = entry.resume.as_ref() else {
                    return;
                };
                let provider = match target.provider.as_str() {
                    "codex" => 0,
                    "claude" => 1,
                    _ => return,
                };
                let dir = PathBuf::from(&entry.directory);
                let name = dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .and_then(normalized_workspace_name)
                    .unwrap_or_else(|| "Resumed agent".into());
                (
                    dir,
                    String::new(),
                    String::new(),
                    false,
                    false,
                    provider,
                    entry.task.clone(),
                    name,
                )
            } else {
                let dir = t.repo(cx);
                let base = t.value(1, cx);
                let branch = t.value(2, cx);
                let isolate = t.isolated;
                let split = t.split && !only;
                let provider = t.provider;
                let task = if only { String::new() } else { t.value(3, cx) };
                let Some(name) =
                    normalized_workspace_name(&if only { branch.clone() } else { t.value(4, cx) })
                else {
                    self.tool().message = "Enter a valid workspace or branch name.".into();
                    return;
                };
                if !dir.is_absolute()
                    || (!only && (task.is_empty() || task.starts_with('-') || task.len() > 8192))
                    || (isolate && branch.is_empty())
                {
                    self.tool().message = if !dir.is_absolute() {
                        "Choose an absolute folder path."
                    } else if isolate && branch.is_empty() {
                        "Enter a new branch name."
                    } else {
                        "Enter a task up to 8192 bytes without a leading dash."
                    }
                    .into();
                    return;
                }
                (dir, base, branch, isolate, split, provider, task, name)
            };
        let prefs = cx.global::<Preferences>();
        let (scroll, colors, palette) = (
            prefs.scrollback_bytes(),
            prefs.terminal_colors(),
            prefs.effective_palette(),
        );
        let queued = if let Some((file, item)) = requested {
            let spec = item.spec.clone();
            Some((file, item, spec))
        } else if t.page == Page::Launch
            && let Some(item) = t.tasks.launch.clone()
        {
            let Some(path) =
                agent_tasks::path(cx).filter(|path| t.tasks.source.as_ref() == Some(path))
            else {
                self.tool().message =
                    "Task board unavailable. Check privacy and profile settings.".into();
                return;
            };
            Some((path, item, t.spec(cx)))
        } else {
            None
        };
        let attachment = match t.attachment(cx) {
            Ok(value) => value,
            Err(e) => {
                self.tool().message = e.to_string();
                return;
            }
        };
        if let Some(note) = &attachment
            && let Err(e) = note.check_size(&task)
        {
            self.tool().message = e.to_string();
            return;
        }
        let usage = (t.page == Page::Launch && t.usage && crate::agent_usage::allowed(cx))
            .then(|| cx.background_executor().clone());
        let focus = b.focus.clone();
        self.command_launching = true;
        let attachment = attachment.map(|note| {
            let permission = self.tool().memory.begin_share(&note);
            (note, permission)
        });
        self.tool().busy = true;
        focus.focus(w);
        self.tool().message = "Preparing workspace…".into();
        // A queued resume belongs to this window and the consenting profile.
        // Once revoked, re-enabling recovery cannot authorize the old request.
        let recovery = resume.as_ref().map(|(file, _)| self.begin_recovery(file));
        let remember = !only && crate::agent_resume::enabled(cx);
        let executor = cx.background_executor().clone();
        let summary = task.chars().take(160).collect::<String>();
        let resuming = resume.is_some();
        let job = cx.background_executor().spawn(async move {
            ensure!(dir.is_dir(), "Folder does not exist");
            let mut environment = if only {
                Vec::new()
            } else {
                provider_environment()
            };
            let usage = usage
                .map(|executor| {
                    crate::agent_usage::Monitor::bind(provider, &mut environment, &executor)
                })
                .transpose()?;
            let mut capture = if remember {
                Some(crate::agent_resume::Capture::bind(
                    provider,
                    &mut environment,
                )?)
            } else {
                None
            };
            let cmd = if let Some((archive, entry)) = &resume {
                let target = entry.checked_target(archive)?;
                capture
                    .as_mut()
                    .context("Provider recovery disabled")?
                    .reserve(target)?;
                target.argv(command(provider, &target.id)?)?
            } else if only {
                vec![]
            } else {
                let prompt = match &attachment {
                    Some((note, permission)) => {
                        note.check_permission(permission)?;
                        note.prompt(&dir, provider, &task)?
                    }
                    None => task,
                };
                command(provider, &prompt)?
            };
            let mut run = queued
                .map(|(file, item, spec)| {
                    git::verify_handoff(&spec)?;
                    agent_tasks::Run::start(&file, item, spec)
                })
                .transpose()?;
            let attempt = (|| -> Result<_> {
                let tree = match (&run, isolate) {
                    (_, false) => None,
                    (Some(run), true) => Some(git::plan_task(&run.item.spec, &branch)?),
                    (None, true) => Some(git::plan(&dir, &base, &branch)?),
                };
                let path = match &tree {
                    Some(plan) => plan.create()?,
                    None => dir.clone(),
                };
                if let Some(run) = &mut run {
                    match git::task_checkout(&path) {
                        Ok(checkout) => run.bind_checkout(checkout)?,
                        Err(e) if isolate || run.item.spec.review_source.is_some() => return Err(e),
                        Err(_) => {} // Plain folders can still host a terminal.
                    }
                }
                let (first, second) = LaunchSettings {
                    scroll,
                    colors,
                    palette,
                }
                .prepare_checked(&path, &cmd, &environment, split, only, || {
                    #[cfg(unix)]
                    if let Some(plan) = &tree {
                        plan.verify_checkout()?;
                    }
                    if let Some(run) = &run {
                        git::verify_handoff(&run.item.spec)?;
                        if let Some(checkout) = &run.item.checkout {
                            ensure!(&git::task_checkout(&path)? == checkout, "Task checkout changed before launch.");
                        }
                    }
                    let note = attachment.as_ref().map(|(note, permission)| {
                        note.authorize(&dir, provider, permission)
                    }).transpose()?;
                    let board = run.as_mut().map(agent_tasks::Run::finish_setup).transpose()?;
                    // Waiting for the board lock and persisting setup may take
                    // time. A privacy change during that wait revokes sharing.
                    if let Some((attachment, permission)) = &attachment {
                        attachment.check_permission(permission)?;
                    }
                    if let Some((archive, entry)) = &resume {
                        entry.checked_target(archive)?;
                        ensure!(
                            recovery.as_ref().and_then(std::sync::Weak::upgrade).as_deref() == Some(archive),
                            "Check your profile, history and privacy settings."
                        );
                    }
                    Ok((note, board))
                })?;
                if let Some(capture) = &capture {
                    capture.protect_shutdown(&first.session, &executor);
                }
                Ok((path, first, second, capture))
            })();
            if attempt.is_err()
                && let Some(run) = &run
            {
                run.report(agent_tasks::Action::Fail)
                    .context("Launch failed. Refresh Tasks to reconcile this attempt.")?;
            }
            let (path, first, second, capture) = attempt?;
            Ok::<_, anyhow::Error>((path, first, second, capture, run, usage))
        });
        cx.spawn_in(w, async move |root, cx| {
            let result = job.await;
            let _ = cx.update(|w, cx| {
                root.update(cx, |r, cx| {
                    r.command_launching = false;
                    let current = r.dashboard.as_ref().is_some_and(|b| b.focus == focus);
                    if current {
                        r.tool().busy = false;
                        r.tool().recovery = None;
                        r.tool().memory.finish_launch(result.is_err());
                    }
                    let result = (|| -> Result<()> {
                        let (path, first, second, capture, run, usage) = result?;
                        let i = r.attach_launch(
                            PreparedLaunch {
                                membership: None,
                                usage,
                                path,
                                first,
                                second,
                                capture,
                                run,
                                name,
                                only,
                                provider,
                                summary,
                            },
                            w,
                            cx,
                        )?;
                        if let Some(receipt) = &mut receipt {
                            receipt.started = true;
                            if current {
                                r.tool().message = "Device request started in a background workspace.".into();
                            }
                        } else if current && r.automation_available(cx).is_ok() {
                            r.select(i, w, cx);
                        } else if current {
                            r.tool().message = "Workspace started in the background.".into();
                        }
                        Ok(())
                    })();
                    if let Err(e) = result {
                        if current && r.dashboard.is_some() {
                            r.tool().message = if resuming {
                                // The outer launch context includes the project path.
                                format!("Resume cancelled. {}", e.root_cause())
                            } else if r.tool().memory.stale.is_some() {
                                let mut reason = e.root_cause().to_string();
                                if isolate {
                                    reason.push_str(" Check Worktrees for any checkout created during setup.");
                                }
                                if r.tool().tasks.launch.is_some() {
                                    reason.push_str(" Refresh Tasks to check the attempt.");
                                }
                                reason
                            } else {
                                format!("{e:#}")
                            };
                        } else if resuming {
                            r.notice = Some("Could not resume. Check History and recovery settings.".into());
                        } else {
                            r.notice = Some(format!("Agent launch: {e:#}"));
                        }
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }
    fn attach_launch(
        &mut self,
        launch: PreparedLaunch,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Result<usize> {
        let PreparedLaunch {
            usage,
            membership,
            path,
            first,
            second,
            capture,
            run,
            name,
            only,
            provider,
            summary,
        } = launch;
        ensure!(
            !cx.global::<Shutdowns>().quitting && self.workspace_state.entries.len() < 64,
            "Window unavailable. Any created worktree is retained."
        );
        let prefs = cx.global::<Preferences>();
        let size = CellMetrics::new(prefs.font_size);
        let family: SharedString = prefs.font_family.clone().into();
        let label = (!only).then(|| {
            if provider == 0 {
                "Codex".to_owned()
            } else {
                "Claude Code".to_owned()
            }
        });
        let seed = TerminalSeed::Ready(first, size, family.clone());
        let i = self
            .add_configured(
                1,
                false,
                None,
                Some(path.clone()),
                false,
                Some((seed, label)),
                w,
                cx,
            )
            .context("Could not add workspace")?;
        let entry = &mut self.workspace_state.entries[i];
        entry.name = name;
        entry.project_directory = Some(path.clone());
        let tab = entry
            .workspace
            .read(cx)
            .active_tab()
            .cloned()
            .context("Workspace has no tab")?;
        if let Some(term) = tab.read(cx).active_terminal().cloned() {
            term.update(cx, |v, cx| {
                if !only {
                    if let Some(run) = run {
                        v.track_task(run, cx);
                    }
                    v.agent_capture = capture;
                    if v.process_exit.is_none() {
                        v.team_membership = membership;
                        if crate::agent_usage::allowed(cx) {
                            v.agent_usage = usage;
                        }
                    }
                    v.agent_directory = Some(path.clone());
                    v.agent_task = Some(summary);
                }
            });
        }
        if let Some(second) = second {
            let seed = TerminalSeed::Ready(second, size, family);
            tab.update(cx, |tab, cx| {
                tab.add_seed_at(
                    None,
                    SplitAxis::Columns,
                    false,
                    Some(path),
                    false,
                    Some((seed, None)),
                    w,
                    cx,
                )
            });
        }
        Ok(i)
    }
}
impl Tools {
    fn task_list(&self) -> Option<(&ScrollHandle, usize)> {
        match self.page {
            Page::Tasks if !self.busy => self.tasks.list_selection(),
            Page::Inbox if self.bucket == 4 => {
                Some((&self.list_scroll, self.scheduled.selected_row()?))
            }
            _ => None,
        }
    }

    pub(super) fn layout_tasks(&mut self, width: f32, window: &Window, cx: &mut Cx) {
        let Some((_, selected)) = self.task_list() else {
            self.task_list_layout = None;
            return;
        };
        let layout = (self.page, width, window.viewport_size().height);
        if self.task_list_layout.replace(layout) == Some(layout) {
            return;
        }
        // GPUI uses the previous viewport during prepaint. Reveal the selection
        // once the new list has bounds, without fighting subsequent wheel scroll.
        cx.defer_in(window, move |root, _, cx| {
            let Some(board) = &root.dashboard else { return };
            if board.tools.task_list_layout == Some(layout)
                && let Some((scroll, index)) = board.tools.task_list()
                && index == selected
            {
                scroll.scroll_to_item(index);
                cx.notify();
            }
        });
    }
}
impl Root {
    pub(super) fn agent_tool_view(&self, w: &Window, cx: &mut Cx) -> AnyElement {
        let b = self.dashboard.as_ref().unwrap();
        let t = &b.tools;
        let available =
            f32::from(w.viewport_size().width) - if self.sidebar { self.sidebar_width } else { 0. };
        let width = b.feed.width(available);
        let heading = match t.page {
            Page::Devices => "Devices",
            Page::Inbox => "Inbox",
            Page::History => "History",
            Page::Tasks => "Task board",
            Page::Trees if t.github.is_some() => "GitHub",
            Page::Trees if t.patch.is_some() => "Review",
            Page::Trees => "Worktrees",
            Page::Launch => "New agent",
            _ => "New worktree",
        };
        let split_trees = t.page == Page::Trees && t.github.is_none() && t.patch.is_none();
        let mut content = div()
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .when(split_trees, |d| d.h_full().min_h_0());
        if !t.message.is_empty() && (t.memory.stale.is_none() || t.busy) {
            content = content.child(
                div()
                    .text_sm()
                    .text_color(color::warning())
                    .child(t.message.clone()),
            );
        }
        if t.busy {
            content = content.child(muted("Please wait…"));
        } else {
            content = content.child(match t.page {
                Page::Devices => devices::view(self, t, cx),
                Page::Inbox => inbox_view(b, width, cx),
                Page::Tasks => task_view::view(t, width, cx),
                Page::History => history::view(self, w, t, width, cx),
                Page::Trees => match (&t.github, &t.patch) {
                    (Some(p), _) => github::view(p, cx),
                    (_, Some(patch)) => review::view(patch, &t.trees[t.index], b, width, w, cx),
                    _ => tree_view(t, width, cx),
                },
                _ => launch_view(t, cx),
            });
        }
        if t.dialog() {
            return div()
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x00000099))
                .flex()
                .items_center()
                .justify_center()
                .p_3()
                .child(
                    div()
                        .id("agent-dialog")
                        .debug_selector(|| "agent-dialog".into())
                        .overflow_y_scroll()
                        .max_h(relative(1.))
                        .w(px(600.))
                        .max_w(relative(1.))
                        .rounded_lg()
                        .shadow_lg()
                        .bg(color::elevated())
                        .child(content),
                )
                .into_any_element();
        }
        div()
            .size_full()
            .bg(color::background())
            .flex()
            .flex_col()
            .key_context("Agents")
            .track_focus(&b.focus)
            .on_key_down(cx.listener(Self::dashboard_key))
            .child(
                row()
                    .px_4()
                    .py_3()
                    .flex_shrink_0()
                    .when(!self.sidebar && cfg!(target_os = "macos"), |d| {
                        d.pl(px(80.))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .flex_shrink_0()
                            .child(
                                button(
                                    "agents-back",
                                    if t.github.is_some() {
                                        "‹ Worktrees"
                                    } else if let Some(back) = &t.task_return {
                                        if t.patch.is_some() {
                                            "‹ Worktrees"
                                        } else {
                                            back.label()
                                        }
                                    } else if t.page == Page::Tasks && t.inbox_return.as_ref().is_some_and(|back| back.current(cx)) {
                                        if t.tasks.drafting || t.tasks.launch.is_some() {
                                            "‹ Tasks"
                                        } else {
                                            "‹ Scheduled"
                                        }
                                    } else if split_trees && !t.sources.picking {
                                        "‹ Sources"
                                    } else {
                                        "‹ Agents"
                                    },
                                    false,
                                    cx,
                                    |r, w, cx| {
                                        if r.tool().github.is_some() {
                                            r.github_key("escape", w, cx)
                                        } else if r.tool().task_return.is_some()
                                            && !r.tool().handing_off()
                                        {
                                            if r.tool().patch.is_some() {
                                                let t = r.tool();
                                                t._scan = None;
                                                t.patch = None;
                                                t.message.clear();
                                            } else {
                                                r.show_agent_tools("b", None, w, cx);
                                            }
                                        } else if r.tool().page == Page::Trees
                                            && !r.tool().sources.picking
                                            && r.tool().patch.is_none()
                                        {
                                            r.switch_source(w, cx)
                                        } else {
                                            r.back_to_cards(w, cx)
                                        }
                                    },
                                )
                                .when(
                                    !t.busy
                                        && !b.feed.open()
                                        && t.patch.is_none()
                                        && !t.tasks.nested(),
                                    |d| d.child(crate::keycap::cap("Esc")),
                                ),
                            )
                            .child(title(heading)),
                    )
                    .when(!t.busy, |d| d.child(feed::toggle(b, cx).ml_3()))
                    .when(t.patch.is_some() && !t.handing_off() && !t.testing() && !t.busy, |d| {
                        d.child(
                            button("review-refresh", "Refresh", false, cx, |r, w, cx| {
                                r.review_key("r", w, cx);
                            })
                            .child(crate::keycap::cap("R"))
                            .ml_auto(),
                        )
                    })
                    .when(t.inbox() && t.bucket != 4, |d| {
                        d.child(
                            button(
                                "inbox-scope",
                                if b.local {
                                    "This window ⇄"
                                } else {
                                    "All windows ⇄"
                                },
                                false,
                                cx,
                                |r, _, cx| {
                                    let b = r.dashboard.as_mut().unwrap();
                                    b.toggle_scope(cx);
                                    let i = b.tools.bucket;
                                    r.change_bucket(i);
                                },
                            )
                            .ml_auto(),
                        )
                    }),
            )
            .child(feed::body(
                b,
                available,
                div()
                    .id("tool-body")
                    .flex_1()
                    .min_h_0()
                    .when(!split_trees, |d| d.overflow_y_scroll())
                    .when_some(t.test_scroll(), |d, page| d.track_scroll(page))
                    .when(t.page == Page::Tasks, |d| {
                        d.when_some(t.tasks.review_scroll(), |d, handle| d.track_scroll(handle))
                    })
                    .when(split_trees, |d| d.overflow_hidden())
                    .px_4()
                    .pb_4()
                    .child(
                        div()
                            .mx_auto()
                            .when(split_trees, |d| d.h_full())
                            .child(content),
                    ),
                cx,
            ))
            .child(
                div()
                    .border_t_1()
                    .border_color(color::border())
                    .px_4()
                    .py_2()
                    .child(crate::keycap::guide(if b.feed.open() {
                        &[
                            ("↑↓", "Activity"),
                            ("Enter", "Open terminal"),
                            ("Esc", "Close feed"),
                        ]
                    } else if t.page == Page::Devices && self.remote.is_none() && cfg!(unix) {
                        &[("T", "Tailscale"), ("P", "SSH"), ("Esc", "Back")]
                    } else if t.page == Page::Devices {
                        &[
                            ("P", "Pair"),
                            ("↑↓", "Device"),
                            ("Delete", "Revoke"),
                            ("X", "Stop"),
                            ("Esc", "Back"),
                        ]
                    } else if t.inbox() && t.bucket == 4 && t.scheduled.confirming() {
                        &[("↑↓", "Task"), ("Tab", "Filter"), ("Enter", "Confirm"), ("R", "Refresh"), ("Esc", "Back")]
                    } else if t.inbox() && t.bucket == 4 {
                        &[
                            ("↑↓", "Task"),
                            ("Tab", "Filter"),
                            ("Enter", "Open"),
                            ("R", "Refresh"),
                            ("Esc", "Back"),
                        ]
                    } else if t.inbox() && t.request.is_none() {
                        &[("Tab", "Filter"), ("Esc", "Back")]
                    } else if t.inbox() && t.changed {
                        &[("↑↓", "Select"), ("Tab", "Filter"), ("Enter", "Confirm"), ("Esc", "Back")]
                    } else if t.inbox() && matches!(t.bucket, 1 | 3) {
                        &[("↑↓", "Select"), ("Tab", "Filter"), ("R", "Review"), ("Enter", "Open"), ("Esc", "Back")]
                    } else if t.inbox() {
                        &[
                            ("↑↓", "Select"),
                            ("Tab", "Filter"),
                            ("S", "Snooze / restore"),
                            ("Enter", "Open"),
                            ("Esc", "Back"),
                        ]
                    } else if t.testing() {
                        t.test_guide()
                    } else if t.handing_off() {
                        &[
                            ("Tab", "Switch focus"),
                            ("Enter", "Save task"),
                            ("Esc", "Review"),
                        ]
                    } else if t.patch.is_some() {
                        &[
                            ("↑↓", "File"),
                            ("←→", "Diff page"),
                            ("R", "Refresh"),
                            ("Esc", "Worktrees"),
                        ]
                    } else if let Some(guide) = t.tasks.workflow_guide(cx) {
                        guide
                    } else if let Some(guide) = t.tasks.channel_guide() {
                        guide
                    } else if t.tasks.reviewing_team() {
                        &[("Enter", "Confirm team"), ("Esc", "Back")]
                    } else if t.page == Page::Tasks {
                        t.tasks.board_guide(cx)
                    } else if t.page == Page::History {
                        if crate::agent_history::active_path(cx).is_none() {
                            &[("Esc", "Back")]
                        } else if b.focus.is_focused(w) {
                            &[
                                ("↑↓", "Session"),
                                ("Space", "Details"),
                                ("R", "Refresh"),
                                ("Tab", "Search"),
                                ("Esc", "Back"),
                            ]
                        } else {
                            &[("Enter", "Focus results"), ("Esc", "Back")]
                        }
                    } else if let Some(panel) = &t.github {
                        panel.guide()
                    } else if t.page == Page::Trees && t.sources.picking {
                        &[
                            ("↑↓", "Source"),
                            ("Enter", "Open"),
                            ("Tab", "Folder"),
                            ("Esc", "Agents"),
                        ]
                    } else if t.page == Page::Trees && agent_tasks::path(cx).is_none() {
                        &[
                            ("↑↓", "Worktree"),
                            ("Enter", "Review"),
                            ("R", "Refresh"),
                            ("Esc", "Sources"),
                        ]
                    } else if t.page == Page::Trees {
                        &[
                            ("↑↓", "Worktree"),
                            ("Enter", "Review"),
                            ("G", "GitHub"),
                            ("R", "Refresh"),
                            ("Esc", "Sources"),
                        ]
                    } else {
                        &[("Tab", "Next field"), ("Esc", "Back")]
                    })),
            )
            .into_any_element()
    }
}
fn usage_control(
    enabled: bool,
    claude: bool,
    codex: bool,
    cx: &Cx,
    toggle: impl Fn(&mut Root, &mut Window, &mut Cx) + 'static,
) -> Div {
    let label = if enabled {
        "✓  Usage on"
    } else {
        "+  Show usage"
    };
    let mut notes = vec![];
    if claude {
        notes.push(
            "Replaces Claude Code’s status line for this launch with context and estimated cost.",
        );
    }
    if codex {
        notes.push("Codex needs the optional PostModelRequest hook for token counts.");
    }
    row()
        .child(button("agent-usage", label, enabled, cx, toggle).child(crate::keycap::cap("U")))
        .child(muted(notes.join(" ")).text_xs().flex_1().min_w(px(180.)))
}

fn launch_view(t: &Tools, cx: &Cx) -> Div {
    let agent = t.page == Page::Launch;
    if (t.tasks.drafting || t.tasks.launch.is_some())
        && (t.tasks.source.is_none() || t.tasks.source != agent_tasks::path(cx))
    {
        return panel()
            .child(muted("Tasks are hidden by privacy or profile settings."))
            .child(button("close-task", "Back", false, cx, Root::back_to_cards));
    }
    if agent && let Some(preview) = memory::preview(t, cx) {
        return preview;
    }
    if agent && t.memory.editor.is_some() {
        return memory::view(t, cx);
    }
    let mut form = panel().px_5().py_4().gap_3().child(
        row()
            .justify_between()
            .child(
                title(if t.tasks.drafting {
                    "New task"
                } else if t.tasks.launch.is_some() {
                    "Review task launch"
                } else if agent {
                    "New agent"
                } else {
                    "New worktree"
                })
                .text_size(px(23.)),
            )
            .child(button("close-agent-dialog", "×", false, cx, |r, w, cx| {
                r.back_to_cards(w, cx)
            })),
    );
    if agent && t.review_source().is_none() {
        let mut presets = row();
        for (i, p) in t.presets.iter().enumerate() {
            let p = p.clone();
            presets = presets.child(button(
                ("preset", i),
                p.name.clone(),
                false,
                cx,
                move |r, _, cx| {
                    let t = r.tool();
                    t.memory = Default::default();
                    t.provider = p.provider;
                    t.split = p.split;
                    t.isolated = p.isolated;
                    for (i, s) in [
                        (0, p.repo.to_string_lossy().to_string()),
                        (1, p.base.clone()),
                        (2, String::new()),
                        (4, p.workspace.clone()),
                        (5, p.name.clone()),
                    ] {
                        t.fields[i].update(cx, |f, cx| f.replace_draft(&s, cx));
                    }
                },
            ));
        }
        if !t.presets.is_empty() {
            form = form.child(muted("Presets")).child(presets);
        }
    }
    let mut source = row().items_end();
    if agent {
        source = source.child(
            div().flex().flex_col().gap_1()
                .when(t.review_source().is_some(), |d| d.flex_row().items_center().gap_3())
                .child(muted("Agent")).child(
                row()
                    .gap_1()
                    .child(
                        button("codex", "Codex", t.provider == 0, cx, |r, _, _| {
                            if r.tool().provider != 0 {
                                r.tool().memory = Default::default();
                            }
                            r.tool().provider = 0
                        })
                        .h(px(34.)),
                    )
                    .child(
                        button("claude", "Claude Code", t.provider == 1, cx, |r, _, _| {
                            if r.tool().provider != 1 {
                                r.tool().memory = Default::default();
                            }
                            r.tool().provider = 1
                        })
                        .h(px(34.)),
                    ),
            ),
        );
    }
    if let Some((spec, review)) = t.tasks.launch.as_ref().and_then(|item| {
        Some((&item.spec, item.spec.review_source.as_ref()?))
    }) {
        form = form.gap_2()
            .child(
                div().flex().flex_col().gap_1().rounded_md().bg(color::background()).p_3()
                    .child(muted(format!("Review handoff · {}", review.branch)).text_color(color::accent()))
                    .child(div().text_sm().child(review.root.display().to_string()))
                    .child(if t.isolated {
                        let message = match spec.isolation_base() {
                            Ok(_) => format!("Starts at reviewed commit {}. Uncommitted edits stay here.", spec.base_label()),
                            Err(e) => e.to_string(),
                        };
                        muted(message).text_color(color::warning())
                    } else {
                        muted("Launch checks this branch and checkout. The agent sees live edits.")
                    }),
            )
            .child(source);
    } else {
        form = form.child(
            source
                .child(field(t, 0, "Repository"))
                .child(button("choose-folder", "Browse…", false, cx, Root::choose_repo).h(px(34.))),
        );
    }
    if agent {
        form = form.child(field(t, 3, "Task")).child(
            row()
                .gap_3()
                .child(button(
                    "isolate",
                    if t.isolated {
                        "✓  Isolate in a Git worktree"
                    } else {
                        "+  Isolate in a Git worktree"
                    },
                    t.isolated,
                    cx,
                    |r, _, _| {
                        let t = r.tool();
                        t.isolated = !t.isolated;
                    },
                ))
                .child(button(
                    "split",
                    if t.split {
                        "✓  Add shell split"
                    } else {
                        "+  Add shell split"
                    },
                    t.split,
                    cx,
                    |r, _, _| {
                        let t = r.tool();
                        t.split = !t.split;
                    },
                )),
        );
    }
    if agent && !t.tasks.drafting && memory::profile(cx).is_some() {
        form = form.child(memory::control(t, cx));
    }
    if agent && !t.tasks.drafting && crate::agent_usage::allowed(cx) {
        form = form.child(usage_control(
            t.usage,
            t.provider == 1,
            t.provider == 0,
            cx,
            |r, _, _| {
                let t = r.tool();
                t.usage = !t.usage;
            },
        ));
    }
    let isolated_review = t.isolated && t.review_source().is_some();
    if t.isolated {
        form = form.child(
            row()
                .when(!isolated_review, |d| d.child(field(t, 1, "Start from")))
                .child(field(t, 2, "New branch"))
                .when(isolated_review, |d| d.child(field(t, 4, "Workspace"))),
        );
        if !t.value(2, cx).is_empty()
            && let Ok(path) = git::destination(&t.repo(cx), &t.value(2, cx))
        {
            form = form.child(muted(format!("Proposed folder · {}", path.display())));
        }
    }
    if agent {
        form = form
            .when(!isolated_review, |d| d.child(
                row()
                    .items_end()
                    .child(field(t, 4, "Workspace"))
                    .when(t.review_source().is_none(), |d| {
                        d.child(field(t, 5, "Preset name"))
                            .child(button("save-preset", "Save preset", false, cx, |r, _, cx| {
                                r.save_preset(cx)
                            }).h(px(34.)))
                    }),
            ))
            .child(
                div()
                    .rounded_md()
                    .bg(color::background())
                    .p_3()
                    .child(
                        muted(if t.tasks.drafting {"Save stores the full task locally for later review. Nothing runs yet."} else if t.tasks.launch.is_some() {"Launch saves settings and passes the prompt as a CLI argument."}else{"Launch sends the prompt as a command argument. Save task stores it locally."})
                            .text_size(px(13.)),
                    )
                    .child(
                        muted(if t.provider == 0 {
                            "Review permissions in the terminal. Codex status requires hooks."
                        } else {
                            "Review permissions in the terminal."
                        })
                            .text_size(px(13.)),
                    ),
            );
    }
    form.child(
        row()
            .justify_end()
            .child(
                button("cancel-launch", "Cancel", false, cx, |r, w, cx| {
                    r.back_to_cards(w, cx)
                })
                .py_2()
                .px_3(),
            )
            .when(
                agent
                    && !t.tasks.drafting
                    && t.tasks.launch.is_none()
                    && agent_tasks::path(cx).is_some(),
                |d| d.child(button("save-task", "Save task", false, cx, Root::save_task).py_2()),
            )
            .when(t.tasks.drafting, |d| {
                d.child(primary(button(
                    "save-task",
                    "Save task",
                    true,
                    cx,
                    Root::save_task,
                )))
            })
            .when(!t.tasks.drafting, |d| {
                d.child(primary(button(
                    "launch",
                    if t.tasks.launch.is_some() {
                        "Launch task"
                    } else if agent {
                        "Launch agent"
                    } else {
                        "Create and open workspace"
                    },
                    true,
                    cx,
                    |r, w, cx| r.launch_agent(w, cx),
                )))
            }),
    )
}
fn inbox_view(b: &Dashboard, width: f32, cx: &Cx) -> Div {
    let t = &b.tools;
    let prefs = cx.global::<Preferences>();
    let previews = prefs.agents_previews && !prefs.agents_privacy;
    let compact = width < 680.;
    let mut filters = row().when(compact, |d| d.gap_1()).border_b_1().border_color(color::border());
    for (i, name) in ["Needs attention", "Completed", "Snoozed", "Review"]
        .into_iter()
        .enumerate()
    {
        if matches!(i, 1 | 3) && !prefs.agents_completed {
            continue;
        }
        let n = b
            .cards
            .iter()
            .filter(|c| {
                (!b.local || c.window.is_none())
                    && match i {
                        0 => c.attention() && c.snooze_minutes.is_none(),
                        1 => c.state == State::Done && !c.review,
                        3 => c.state == State::Done && c.review,
                        _ => c.attention() && c.snooze_minutes.is_some(),
                    }
            })
            .count();
        let name = match (compact, i) {
            (true, 0) => "Attention",
            (true, 1) => "Done",
            _ => name,
        };
        filters = filters.child(tab(
            button(
                ("inbox-bucket", i),
                format!("{name} ({n})"),
                t.bucket == i,
                cx,
                move |r, _, _| r.change_bucket(i),
            )
            .when(compact, |d| d.px_1().text_size(px(13.)))
            .child(crate::keycap::cap((i + 1).to_string())),
            t.bucket == i,
        ));
    }
    if agent_tasks::path(cx).is_some() {
        filters = filters.child(tab(
            button(
                "inbox-scheduled",
                format!("Scheduled ({})", t.scheduled.count(cx)),
                t.bucket == 4,
                cx,
                |r, _, _| r.change_bucket(4),
            )
            .when(compact, |d| d.px_1().text_size(px(13.)))
            .child(crate::keycap::cap("5")),
            t.bucket == 4,
        ));
    }
    if t.bucket == 4 {
        return div()
            .flex()
            .flex_col()
            .gap_3()
            .child(filters)
            .child(schedule_inbox::view(t, width, cx));
    }
    let mut list = div()
        .id("inbox-list")
        .track_scroll(&t.list_scroll)
        .flex()
        .flex_col()
        .gap_2()
        .max_h(px(if width < 650. { 160. } else { 450. }))
        .overflow_y_scroll();
    let mut detail = panel()
        .when(width >= 650., |d| d.flex_1())
        .when(width < 650., |d| d.w_full().flex_shrink_0());
    for c in b.cards.iter().filter(|c| t.accepts(c, b.local)) {
        let target = (c.id, c.revision);
        let selected = t.request == Some(target);
        let tint = match c.state {
            State::Error => color::danger(),
            State::Done => color::success(),
            _ => color::warning(),
        };
        let task = if previews && !c.task.is_empty() {
            &c.task
        } else {
            &c.name
        };
        list = list.child(
            button(("request", c.id), "", selected, cx, move |r, _, _| {
                let t = r.tool();
                t.request = Some(target);
                t.changed = false;
            })
            .flex_shrink_0()
            .flex_col()
            .items_start()
            .gap_1()
            .overflow_hidden()
            .p_3()
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(badge(c.badge, tint))
                    .child(muted(c.snooze_minutes.map_or_else(|| duration(c.elapsed), |m| format!("Snoozed · {m}m left"))).text_xs()),
            )
            .child(
                div()
                    .w_full()
                    .truncate()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color::foreground())
                    .child(task.clone()),
            )
            .child(
                muted(format!("{} · {}", c.app, c.name))
                    .truncate()
                    .w_full()
                    .text_xs(),
            ),
        );
        if !selected {
            continue;
        }
        detail = detail
            .p_5()
            .gap_3()
            .child(
                row()
                    .justify_between()
                    .child(badge(c.badge, tint))
                    .child(muted(format!("Elapsed · {}", duration(c.elapsed)))),
            )
            .child(
                div()
                    .w_full()
                    .child(title(task.clone()).text_size(px(21.)).w_full()
                        .debug_selector(|| "inbox-heading".into()))
                    .child(muted(format!("{} · {} / {}", c.app, c.name, c.location))),
            )
            .when(previews && !c.message.is_empty(), |d| {
                d.child(div().text_sm().child(c.message.clone()))
            });
        if previews && !c.lines.is_empty() {
            let mut log = div()
                .bg(color::background())
                .p_4()
                .rounded_md()
                .font_family(FONT_FAMILY)
                .text_size(px(13.))
                .line_height(px(21.));
            for l in &c.lines {
                log = log.child(
                    div()
                        .truncate()
                        .when(l.starts_with("$ "), |d| d.text_color(color::warning()))
                        .child(l.clone()),
                );
            }
            detail =
                detail.child(log.child(muted("Terminal preview · Read only").mt_3().text_xs()));
        } else if !previews {
            detail = detail.child(muted("Terminal previews are hidden."));
        }
        if let Some(branch) = &c.branch {
            detail = detail.child(
                row()
                    .child(
                        row()
                            .child(icons::icon("branch"))
                            .child(div().text_sm().child(branch.clone())),
                    )
                    .when_some(
                        c.directory.as_ref().and_then(|p| t.stats.get(p)),
                        |d, stats| d.child(counts(*stats).ml_auto()),
                    ),
            );
        }
        if c.attention() {
            detail = detail.child(
                muted(if let Some(minutes) = c.snooze_minutes {
                    format!("Returns to Needs attention in {minutes} min if the request is still active.")
                } else if let Some(minutes) = c.quiet_minutes {
                    format!("No progress update for {minutes} min. The agent still reports working. Check the terminal before taking action.")
                } else {
                    "Check the current prompt in the terminal. Snoozing only pauses this reminder.".into()
                })
                .text_size(px(13.)),
            );
        }
        if t.changed {
            detail = detail.child(
                muted("Selection changed. Press Enter to confirm the highlighted request.")
                    .text_color(color::warning()),
            );
        }
        detail = detail.child(
            row()
                .when(c.state == State::Done, |d| {
                    d.child(button(
                        "review-inbox",
                        if c.review {
                            "Mark reviewed"
                        } else {
                            "Queue review"
                        },
                        false,
                        cx,
                        move |r, w, cx| r.request_action(target, InboxAction::Review, w, cx),
                    ).child(crate::keycap::cap("R")).debug_selector(|| "inbox-review".into()))
                })
                .when(matches!(t.bucket, 0 | 2), |d| {
                    d.child(
                        button(
                            "snooze",
                            if c.snooze_minutes.is_some() { "Restore" } else { "Snooze 15m" },
                            false,
                            cx,
                            move |r, w, cx| r.request_action(target, InboxAction::Snooze, w, cx),
                        )
                        .child(crate::keycap::cap("S")),
                    )
                })
                .child(
                    primary(button(
                        "request-open",
                        "Open terminal",
                        true,
                        cx,
                        move |r, w, cx| r.request_action(target, InboxAction::Open, w, cx),
                    ))
                    .py_1()
                    .ml_auto()
                    .debug_selector(|| "inbox-open".into())
                    .child(crate::keycap::cap("↵")),
                ),
        );
    }
    let body = div()
        .flex()
        .gap_4()
        .when(width < 650., |d| d.flex_col())
        .child(list.when(width >= 650., |d| d.w(px(275.))))
        .child(detail);
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(filters)
        .when(t.request.is_none(), |d| {
            d.child(muted("No requests in this filter."))
        })
        .when(t.request.is_some(), |d| d.child(body))
}
fn tree_view(t: &Tools, width: f32, cx: &Cx) -> Div {
    if t.sources.picking {
        return sources::picker(t, cx);
    }
    let control = |d: Stateful<Div>, name: &'static str| {
        d.h(px(34.))
            .py_1()
            .flex_shrink_0()
            .debug_selector(move || name.into())
    };
    let root = t
        .trees
        .first()
        .map(|tree| tree.path.as_path())
        .or(t.tree_source.as_deref());
    let name = if t.sources.grouped {
        "All repositories"
    } else {
        root.and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .unwrap_or("Repository")
    };
    let mut view = div().flex().flex_col().flex_1().min_h_0().gap_3().child(
        row()
            .flex_shrink_0()
            .when(width < 560., |d| d.flex_col().items_start())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(width < 560., |d| d.flex_none().w_full())
                    .child(
                        title(name.to_owned())
                            .truncate()
                            .debug_selector(|| "tree-repository".into()),
                    )
                    .when_some(root.filter(|_| !t.sources.grouped), |d, path| {
                        d.child(muted(path.display().to_string()).truncate())
                    }),
            )
            .child(
                row()
                    .child(control(
                        button("refresh-trees", "Refresh", false, cx, Root::scan_trees)
                            .child(crate::keycap::cap("R")),
                        "tree-refresh",
                    ))
                    .when(!t.sources.grouped || t.index < t.trees.len(), |d| {
                        d.child(control(
                            primary(button(
                                "new-tree",
                                "+ New worktree",
                                true,
                                cx,
                                |r, w, cx| {
                                    let t = r.tool();
                                    let path = if t.sources.grouped {
                                        t.trees[t.index].path.clone()
                                    } else {
                                        t.repo(cx)
                                    };
                                    r.show_agent_tools("create", Some(path), w, cx);
                                },
                            )),
                            "tree-new",
                        ))
                    }),
            ),
    );
    if let Some(label) = &t.sources.origin {
        view = view.child(
            muted(format!("Opened from {label}"))
                .truncate()
                .flex_shrink_0(),
        );
    }
    if t.trees.is_empty() {
        return view;
    }
    let mut filters = row().border_b_1().border_color(color::border());
    for (i, label) in ["All worktrees", "Clean & merged"].into_iter().enumerate() {
        filters = filters.child(tab(
            button(
                ("tree-filter", i),
                label,
                t.clean_only == (i == 1),
                cx,
                move |r, w, _| {
                    r.dashboard.as_ref().unwrap().focus.focus(w);
                    r.tool().filter_trees(i == 1);
                },
            ),
            t.clean_only == (i == 1),
        ));
    }
    view = view.child(
        filters
            .flex_shrink_0()
            .when_some(t.trees.get(t.index), |d, tree| {
                d.child(muted(format!("Base · {}", t.trees[tree.base_index].branch)).ml_auto())
            }),
    );
    let mut list = div()
        .id("worktree-list")
        .track_scroll(&t.tree_scroll)
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .flex_none()
        .min_h_0()
        .gap_2()
        .when(width < 650., |d| d.w_full().h(relative(0.4)))
        .when(width >= 650., |d| d.w(px(260.)).h_full());
    let mut detail = panel().child(muted(
        "Select a worktree. Clean & merged excludes the primary and locked trees.",
    ));
    let mut group = None;
    for (i, tree) in t
        .trees
        .iter()
        .enumerate()
        .filter(|(i, tree)| t.tree_visible(*i, tree))
    {
        let base = &t.trees[tree.base_index];
        let heading = t.sources.grouped && group != Some(tree.base_index);
        group = Some(tree.base_index);
        list = list.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .flex_shrink_0()
                .when(heading, |d| {
                    d.child(
                        title(
                            base.path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                        )
                        .text_base()
                        .truncate(),
                    )
                })
                .child(
                    button(("tree", i), "", i == t.index, cx, move |r, w, _| {
                        r.dashboard.as_ref().unwrap().focus.focus(w);
                        r.tool().select_tree(i);
                    })
                    .when(i == t.index, |d| {
                        d.debug_selector(|| "selected-tree".into())
                    })
                    .flex_shrink_0()
                    .flex_col()
                    .items_start()
                    .p_3()
                    .overflow_hidden()
                    .child(
                        row().child(icons::icon("branch")).child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_base()
                                .child(tree.branch.clone()),
                        ),
                    )
                    .when_some(tree.changes, |d, c| d.child(counts(c)))
                    .when(tree.changes.is_none(), |d| {
                        d.child(muted("Unavailable · refresh to retry"))
                    })
                    .when_some(t.sources.agents(t, tree), |d, label| {
                        d.child(muted(label).w_full().truncate().text_xs())
                    }),
                ),
        );
        if i != t.index {
            continue;
        }
        let path = tree.path.clone();
        detail = panel()
            .gap_3()
            .p_5()
            .child(
                row()
                    .child(
                        row()
                            .child(icons::icon("branch"))
                            .child(title(tree.branch.clone())),
                    )
                    .when_some(tree.changes, |d, c| d.child(counts(c).ml_auto())),
            )
            .child(
                muted(path.display().to_string())
                    .text_size(px(13.))
                    .truncate(),
            )
            .child(
                row()
                    .pb_3()
                    .border_b_1()
                    .border_color(color::border())
                    .child(muted(tree.comparison.clone()))
                    .child(muted(format!("vs {}", base.branch)).ml_auto()),
            );
        let mut shared = false;
        for other in t
            .trees
            .iter()
            .filter(|other| other.base_index == tree.base_index && other.path != tree.path)
        {
            let files: Vec<_> = tree.files.intersection(&other.files).collect();
            if files.is_empty() {
                continue;
            }
            shared = true;
            let n = files.len();
            let mut overlap = div()
                .flex()
                .flex_col()
                .gap_2()
                .bg(color::background())
                .rounded_md()
                .p_3();
            for f in files.iter().take(12) {
                overlap = overlap.child(
                    div()
                        .font_family(FONT_FAMILY)
                        .text_sm()
                        .truncate()
                        .child((*f).clone()),
                );
            }
            for branch in [tree, other] {
                overlap = overlap
                    .child(
                        row()
                            .justify_between()
                            .child(muted(branch.branch.clone()))
                            .child(
                                muted(format!("{n} of {} shared", branch.files.len())).text_xs(),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(6.))
                            .bg(color::border())
                            .rounded_full()
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .bg(if branch.path == tree.path {
                                        color::accent()
                                    } else {
                                        color::warning()
                                    })
                                    .w(relative(n as f32 / branch.files.len() as f32)),
                            ),
                    );
            }
            detail = detail
                .child(badge(
                    format!(
                        "{n} shared {} with {}",
                        if n == 1 { "file" } else { "files" },
                        other.branch
                    ),
                    color::warning(),
                ))
                .child(overlap);
        }
        if !shared {
            detail = detail.child(muted("No shared paths found in the available changes."));
        }
        detail = detail.child(
            muted(if shared {
                "Shared paths may contain independent edits. Compare the changes before merging."
            } else {
                "File counts include untracked files. Line totals cover tracked changes only."
            })
            .text_size(px(13.)),
        );
        detail = detail.child(
            row()
                .justify_between()
                .mt_2()
                .child(
                    button(
                        "reveal-tree",
                        "Reveal folder",
                        false,
                        cx,
                        move |_, _, cx| cx.reveal_path(&path),
                    )
                    .debug_selector(|| "tree-reveal".into()),
                )
                .when(agent_tasks::path(cx).is_some(), |d| {
                    d.child(
                        button("github-preview", "GitHub", false, cx, |r, w, cx| {
                            r.github_key("g", w, cx)
                        })
                        .child(crate::keycap::cap("G")),
                    )
                })
                .child(
                    primary(button(
                        "compare",
                        "Compare changes",
                        true,
                        cx,
                        |r, w, cx| {
                            r.dashboard.as_ref().unwrap().focus.focus(w);
                            r.inspect_patch(git::ReviewScope::Branch, None, cx)
                        },
                    ))
                    .py_1()
                    .child(crate::keycap::cap("↵"))
                    .debug_selector(|| "tree-compare".into()),
                ),
        );
    }
    view.child(
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .gap_3()
            .when(width < 650., |d| d.flex_col())
            .child(list)
            .child(
                div()
                    .id("worktree-detail")
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&t.detail_scroll)
                    .child(detail.w_full()),
            ),
    )
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Preset {
    name: String,
    repo: PathBuf,
    base: String,
    workspace: String,
    provider: usize,
    isolated: bool,
    split: bool,
}
fn read_presets(path: &Path) -> Result<Vec<Preset>> {
    if !path.try_exists()? {
        return Ok(vec![]);
    }
    ensure!(path.metadata()?.len() <= 131072, "Preset file too large");
    let p: Vec<Preset> = serde_json::from_slice(&std::fs::read(path)?)?;
    ensure!(
        p.len() <= 24 && p.iter().all(|p| p.provider < 2),
        "Invalid presets"
    );
    Ok(p)
}
fn write_preset(path: &Path, preset: Preset) -> Result<Vec<Preset>> {
    use std::io::Write;
    let parent = path.parent().context("Missing settings folder")?;
    std::fs::create_dir_all(parent)?;
    let mut presets = read_presets(path)?;
    presets.retain(|p| p.name != preset.name);
    ensure!(presets.len() < 24, "At most 24 presets");
    presets.push(preset);
    let data = serde_json::to_vec_pretty(&presets)?;
    ensure!(data.len() <= 131072, "Preset file too large");
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(&data)?;
    temp.persist(path)?;
    Ok(presets)
}
// Finder does not inherit an interactive shell's PATH. Extend only the child
// process and keep existing paths first. Never interpolate the task into a shell.
fn provider_environment() -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        let mut dirs: Vec<_> = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .filter(|p| p.is_absolute())
            .collect();
        for extra in [
            home.join(".local/bin"),
            home.join(".local/share/mise/shims"),
            PathBuf::from("/usr/local/bin"),
        ] {
            if !dirs.contains(&extra) {
                dirs.push(extra);
            }
        }
        if let Ok(path) = std::env::join_paths(dirs) {
            return vec![("PATH".into(), path)];
        }
    }
    Vec::new()
}
#[cfg(unix)]
fn executable(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(name) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // Check this user's access, including ACLs, without starting the program.
    path.is_file() && unsafe { libc::access(name.as_ptr(), libc::X_OK) == 0 }
}

fn agent_command(provider: usize, task: &str) -> Result<Vec<std::ffi::OsString>> {
    ensure!(
        !task.trim().is_empty() && !task.trim_start().starts_with('-') && !task.contains('\0'),
        "Invalid task"
    );
    let client = std::env::current_exe()?.with_file_name(if cfg!(windows) {
        "rmuxctl.exe"
    } else {
        "rmuxctl"
    });
    let argv = client_command(client, provider, task)?;
    #[cfg(unix)]
    {
        let paths = provider_environment()
            .into_iter()
            .next()
            .map(|(_, v)| v)
            .or_else(|| std::env::var_os("PATH"))
            .unwrap_or_default();
        let program = &argv[1];
        ensure!(
            std::env::split_paths(&paths)
                .filter(|p| p.is_absolute())
                .any(|p| executable(&p.join(program))),
            "{} is unavailable on the app's PATH. Check your CLI setup before launching.",
            program.to_string_lossy()
        );
    }
    Ok(argv)
}
fn client_command(client: PathBuf, provider: usize, task: &str) -> Result<Vec<std::ffi::OsString>> {
    let [client, name] = client_prefix(client, provider)?;
    // Both CLIs also accept subcommands such as "resume". A task is
    // always one positional prompt, including when it names a command.
    Ok(vec![client, name, "--".into(), task.into()])
}
fn client_prefix(client: PathBuf, provider: usize) -> Result<[std::ffi::OsString; 2]> {
    ensure!(
        client.is_file(),
        "Install rmuxctl beside rmux to launch agents"
    );
    #[cfg(unix)]
    ensure!(executable(&client), "rmuxctl is not executable. Check its permissions.");
    let name = match provider {
        0 => "codex",
        1 => "claude",
        _ => anyhow::bail!("Unknown provider"),
    };
    Ok([client.into_os_string(), name.into()])
}

#[cfg(test)]
mod tests {
    use super::{Preset, agent_command, read_presets, write_preset};
    #[test]
    fn agent_tools_presets_replace_by_name_and_reject_malformed_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agents.json");
        for provider in [0, 1] {
            let p = Preset {
                name: "Feature".into(),
                repo: dir.path().to_owned(),
                base: "main".into(),
                workspace: "Shop".into(),
                provider,
                isolated: true,
                split: true,
            };
            assert_eq!(write_preset(&path, p).unwrap().len(), 1);
        }
        assert_eq!(read_presets(&path).unwrap()[0].provider, 1);
        let data = std::fs::read_to_string(&path).unwrap();
        assert!(!data.contains("task"));
        std::fs::write(&path, "{").unwrap();
        assert!(read_presets(&path).is_err());
        assert!(agent_command(0, "--version").is_err());
    }

    #[cfg(all(test, unix, feature = "ui-tests"))]
    #[gpui::test]
    fn agent_tools_launcher_runs_literal_task_in_named_workspace(cx: &mut gpui::TestAppContext) {
        use super::{Duration, client_command};
        use crate::window_view::agent_ui_tests::{setup, workspace};
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let client = dir.path().join("fixture client");
        std::fs::write(
            &client,
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > received\nexec /bin/cat\n",
        )
        .unwrap();
        std::fs::set_permissions(&client, std::fs::Permissions::from_mode(0o700)).unwrap();
        setup(cx);
        let h = cx.add_window(workspace);
        cx.run_until_parked();
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a n");
        cx.simulate_keystrokes(h.into(), "shift-enter");
        h.update(cx, |root, _, cx| {
            assert_eq!(root.tool().fields[3].read(cx).value(), "\n");
        })
        .unwrap();
        let task = "Check $HOME; $(false) and 'quotes'\nThen test café ☕";
        h.update(cx, |root, w, cx| {
            let t = root.tool();
            assert!(t.dialog());
            assert!(!t.usage);
            t.usage = true;
            for (i, val) in [
                (0, dir.path().to_str().unwrap()),
                (3, task),
                (4, "Checkout"),
            ] {
                t.fields[i].update(cx, |f, cx| f.replace_draft(val, cx));
            }
            root.launch_with(w, cx, None, move |provider, task| {
                client_command(client, provider, task)
            });
        })
        .unwrap();
        cx.run_until_parked();
        h.update(cx, |root, _, _| {
            assert_eq!(root.workspace_state.entries.len(), 3);
            assert_eq!(
                root.workspace_state.entries[root.workspace_state.active].name,
                "Checkout"
            );
            assert!(root.dashboard.is_none());
        })
        .unwrap();
        let terminal = h
            .update(cx, |root, _, cx| {
                use crate::window_view::agent_ui_tests::{pane, report};
                let terminal = pane(root, root.workspace_state.active, cx);
                assert!(terminal.read(cx).agent_usage.is_some());
                report(
                    terminal.clone(),
                    "Codex",
                    rmux_terminal::program_status::State::Working,
                    cx,
                );
                terminal.update(cx, |v, _| {
                    v.program_status.as_mut().unwrap().record.id = "rmux-codex".into();
                });
                terminal
            })
            .unwrap();
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a space");
        cx.run_until_parked();
        h.update(cx, |root, _, cx| {
            let board = root.dashboard.as_ref().unwrap();
            assert!(board.expanded);
            assert!(board.cards.iter().any(|c| c.usage.is_some()));
            let mut prefs = cx.global::<crate::Preferences>().clone();
            prefs.agents_privacy = true;
            cx.set_global(prefs);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| assert!(terminal.read(cx).agent_usage.is_none()));
        for _ in 0..100 {
            if std::fs::read_to_string(dir.path().join("received")).ok()
                == Some(format!("codex\n--\n{task}\n"))
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("The fixture did not receive the literal prompt");
    }
}

#[cfg(all(test, unix, feature = "ui-tests"))]
mod review_tests {
    use crate::window_view::agent_ui_tests::{pane, report, setup, workspace};
    use rmux_terminal::program_status::State;
    #[gpui::test]
    fn agent_dashboard_focus_review(cx: &mut gpui::TestAppContext) {
        use crate::{Preferences, preferences::AppearanceBaseline};
        let (dir, repo) = super::git::fixture().unwrap();
        std::fs::write(repo.join("shared file"), "new text\n").unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("profile.json"));
        prefs.agents_enabled = true;
        cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
        });
        let h = cx.add_window(workspace);
        cx.run_until_parked();
        h.update(cx, |r, _, cx| {
            let term = pane(r, 0, cx);
            report(term.clone(), "Codex", State::Working, cx);
            term.update(cx, |t, _| t.agent_directory = Some(repo.clone()));
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a t e");
        cx.run_until_parked();
        h.update(cx, |r, _, _| {
            let t = r.tool();
            assert_eq!(t.trees[t.index].path, repo);
            assert!(t.patch.is_some(), "{}", t.message);
        })
        .unwrap();
    }
    #[gpui::test]
    fn agent_worktree_independent_scrolling(cx: &mut gpui::TestAppContext) {
        use gpui::{px, size};
        setup(cx);
        let (root, cx) = cx.add_window_view(workspace);
        cx.simulate_resize(size(px(1200.), px(620.)));
        cx.simulate_keystrokes("ctrl-alt-a g");
        cx.run_until_parked();
        cx.update(|w, cx| {
            root.update(cx, |r, cx| {
                r.dashboard.as_ref().unwrap().focus.focus(w);
                let t = r.tool();
                t.sources.picking = false;
                t.trees = (0..30)
                    .map(|i| super::git::Tree {
                        path: format!("/demo/tree-{i}").into(),
                        branch: format!("branch-{i}"),
                        clean: i % 2 == 0,
                        merged: true,
                        files: ["shared".to_owned()].into_iter().collect(),
                        ..Default::default()
                    })
                    .collect();
                t.filter_trees(false);
                cx.notify();
            })
        });
        cx.run_until_parked();
        let reveal = cx.debug_bounds("tree-reveal").unwrap();
        let compare = cx.debug_bounds("tree-compare").unwrap();
        assert!((reveal.size.height - compare.size.height).abs() <= px(0.5));
        let refresh = cx.debug_bounds("tree-refresh").unwrap();
        let new = cx.debug_bounds("tree-new").unwrap();
        assert_eq!(refresh.size.height, new.size.height);
        assert_eq!(refresh.top(), new.top());
        assert!(cx.debug_bounds("tree-repository").is_some());
        let check = |cx: &mut gpui::VisualTestContext, index| {
            cx.run_until_parked();
            let row = cx.debug_bounds("selected-tree").unwrap();
            cx.update(|_, cx| {
                let t = &root.read(cx).dashboard.as_ref().unwrap().tools;
                assert_eq!(t.index, index);
                let list = t.tree_scroll.bounds();
                assert!(
                    row.top() >= list.top() - px(1.) && row.bottom() <= list.bottom() + px(1.),
                    "{row:?} {list:?}"
                );
                assert_eq!(t.detail_scroll.offset().y, px(0.));
                t.tree_scroll.offset()
            })
        };
        cx.simulate_keystrokes("down ".repeat(16).trim());
        let position = check(cx, 16);
        assert!(position.y < px(0.));
        cx.simulate_keystrokes("pagedown");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let t = &root.read(cx).dashboard.as_ref().unwrap().tools;
            assert_eq!(t.tree_scroll.offset(), position);
            assert!(t.detail_scroll.offset().y < px(0.));
        });
        cx.simulate_keystrokes("down");
        check(cx, 17);
        cx.simulate_keystrokes("up ".repeat(18).trim());
        check(cx, 29);
        cx.simulate_keystrokes("down");
        check(cx, 0);
        cx.simulate_resize(size(px(730.), px(660.)));
        cx.update(|_, cx| {
            root.update(cx, |r, cx| {
                r.tool().filter_trees(true);
                cx.notify();
            })
        });
        cx.simulate_keystrokes("down ".repeat(12).trim());
        check(cx, 26);
    }
    #[gpui::test]
    fn agent_tools_review_queue(cx: &mut gpui::TestAppContext) {
        setup(cx);
        let h = cx.add_window(workspace);
        cx.run_until_parked();
        h.update(cx, |r, _, cx| {
            report(pane(r, 1, cx), "Codex", State::Done, cx)
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a i 2");
        h.update(cx, |r, w, cx| {
            let target = r.tool().request.unwrap();
            r.mark_review(target, w, cx);
            assert!(r.tool().request.is_none());
            r.change_bucket(3);
            assert_eq!(r.tool().request, Some(target));
            r.mark_review(target, w, cx);
            assert!(r.tool().request.is_none());
        })
        .unwrap();
    }
}
