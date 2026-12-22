//! Manually dispatched tasks. Editing a saved assignment never starts a process.
#[path = "agent_channel_view.rs"]
mod channels;
#[path = "agent_task_links.rs"]
mod links;
#[path = "agent_schedule_view.rs"]
mod schedules;
#[path = "agent_team.rs"]
mod team;
#[path = "agent_workflow_view.rs"]
mod workflows;
use super::*;
use crate::agent_tasks::{self as tasks, Action, Board, Change, Item, Phase, Spec};
use tasks::workflows::Operation;

pub(super) struct ReturnTo {
    file: PathBuf,
    id: u64,
    run: Option<schedules::Bookmark>,
}
impl ReturnTo {
    pub(super) fn task(file: PathBuf, id: u64) -> Self {
        Self {
            file,
            id,
            run: None,
        }
    }
    pub(super) fn label(&self) -> &'static str {
        if self.run.is_some() {
            "‹ Run history"
        } else {
            "‹ Tasks"
        }
    }
}

#[derive(Default)]
pub(super) struct Tasks {
    pub source: Option<PathBuf>,
    pub launch: Option<Item>,
    pub drafting: bool,
    board: Board,
    schedule_generation: u64,
    team: team::Team,
    channel: Option<channels::Reader>,
    library: Option<workflows::Library>,
    schedules: Option<schedules::Panel>,
    selected: usize,
    dependency: Option<usize>,
    trail: Vec<u64>,
    scroll: ScrollHandle,
}

fn schedule_notice(body: Div, state: &Tasks, cx: &App) -> Div {
    if let Some(note) = state
        .source
        .as_deref()
        .and_then(|path| tasks::schedules::notice(cx, path, state.schedule_generation))
    {
        body.child(muted(note).text_color(color::warning()))
    } else {
        body
    }
}

// Walk outward once from stopped tasks. Each queued descendant gets the
// next direct prerequisite on a shortest path to a failure or cancellation.
fn blockers(board: &Board) -> std::collections::HashMap<u64, u64> {
    use std::collections::{HashMap, VecDeque, hash_map::Entry};
    let mut children = HashMap::<u64, Vec<u64>>::new();
    let mut queue = VecDeque::new();
    for item in &board.items {
        match item.phase {
            Phase::Failed | Phase::Cancelled => queue.push_back(item.id),
            Phase::Queued => {
                for &parent in &item.requires {
                    children.entry(parent).or_default().push(item.id);
                }
            }
            _ => {}
        }
    }
    let mut next = HashMap::new();
    while let Some(id) = queue.pop_front() {
        for &child in children.get(&id).into_iter().flatten() {
            if let Entry::Vacant(entry) = next.entry(child) {
                entry.insert(id);
                queue.push_back(child);
            }
        }
    }
    next
}

fn prerequisite(board: &Board, item: &Item, blocker: Option<u64>) -> Option<u64> {
    if item.phase != Phase::Queued {
        return None;
    }
    blocker.or_else(|| {
        item.requires
            .iter()
            .copied()
            .find(|&id| board.get(id).is_some_and(|x| x.phase != Phase::Done))
    })
}

fn would_cycle(board: &Board, task: u64, candidate: u64) -> bool {
    let mut stack = vec![candidate];
    let mut visited = std::collections::HashSet::new();
    while let Some(id) = stack.pop() {
        if id == task {
            return true;
        }
        if visited.insert(id)
            && let Some(parent) = board.get(id)
        {
            stack.extend(parent.requires.iter().copied());
        }
    }
    false
}

impl Tasks {
    fn dependent(&self, id: u64) -> Option<&Item> {
        self.board.items.iter().find(|x| x.requires.contains(&id))
    }

    pub(super) fn board_guide(&self, cx: &App) -> &'static [(&'static str, &'static str)] {
        let Some(item) = self.board.items.get(self.selected) else {
            return &[("N", "New task"), ("R", "Refresh"), ("Esc", "Back")];
        };
        if let Some(pos) = self.dependency {
            let dep = self.board.items.iter().filter(|x| x.id != item.id).nth(pos);
            if dep.is_none_or(|x| would_cycle(&self.board, item.id, x.id)) {
                return &[("↑↓", "Prerequisite"), ("Esc", "Back")];
            }
            return &[("↑↓", "Prerequisite"), ("Enter", "Toggle"), ("Esc", "Back")];
        }
        if prerequisite(&self.board, item, None).is_some() {
            return &[
                ("↑↓", "Select"),
                ("B", "Inspect"),
                ("D", "Dependencies"),
                ("R", "Refresh"),
                ("Esc", "Back"),
            ];
        }
        if item.phase == Phase::Queued && self.board.items.len() > 1 && self.board.ready(item) {
            return &[
                ("↑↓", "Select"),
                ("Enter", "Action"),
                ("D", "Dependencies"),
                ("R", "Refresh"),
                ("Esc", "Back"),
            ];
        }
        if held_by_terminal(item, cx) {
            return &[
                ("↑↓", "Select"),
                ("J", "Terminal"),
                ("R", "Refresh"),
                ("Esc", "Back"),
            ];
        }
        if self.board.attempt_locked(item) {
            return &[("↑↓", "Select"), ("R", "Refresh"), ("Esc", "Back")];
        }
        if primary_action(&self.board, item).is_some() {
            return &[
                ("↑↓", "Select"),
                ("Enter", "Action"),
                ("R", "Refresh"),
                ("Esc", "Back"),
            ];
        }
        &[("↑↓", "Select"), ("R", "Refresh"), ("Esc", "Back")]
    }

    pub(super) fn open_schedules(&mut self) {
        self.schedules = Some(schedules::Panel::at(0));
        self.dependency = None;
    }
    pub(super) fn nested(&self) -> bool {
        self.reading_channel()
            || self.reviewing_team()
            || self.schedules.is_some()
            || self.library.is_some()
            || self.dependency.is_some()
            || !self.trail.is_empty()
    }
    pub(super) fn list_selection(&self) -> Option<(&ScrollHandle, usize)> {
        if self.reading_channel()
            || self.reviewing_team()
            || self.schedules.is_some()
            || self.library.is_some()
        {
            return None;
        }
        self.board
            .items
            .get(self.selected)
            .map(|_| (&self.scroll, self.selected))
    }
    pub(super) fn channel_guide(&self) -> Option<&'static [(&'static str, &'static str)]> {
        self.channel.as_ref().map(channels::Reader::guide)
    }
    pub(super) fn reading_channel(&self) -> bool {
        self.channel.is_some()
    }
    pub(super) fn review_scroll(&self) -> Option<&ScrollHandle> {
        if let Some(channel) = &self.channel {
            return Some(channel.scroll());
        }
        if let Some(lib) = &self.library {
            return lib.review_scroll();
        }
        let panel = self.schedules.as_ref()?;
        Some(panel.active_scroll())
    }
    pub(super) fn workflow_guide(&self, cx: &App) -> Option<&'static [(&'static str, &'static str)]> {
        self.schedules
            .as_ref()
            .map(|s| s.guide(&self.board, cx))
            .or_else(|| self.library.as_ref().map(|lib| lib.guide()))
    }
    pub(super) fn reviewing_team(&self) -> bool {
        !self.team.review.is_empty()
    }
}
impl Tools {
    pub(super) fn review_source(&self) -> Option<&tasks::Checkout> {
        self.tasks.launch.as_ref()?.spec.review_source.as_ref()
    }
    pub(super) fn spec(&self, cx: &App) -> Spec {
        Spec {
            review_source: self.review_source().cloned(),
            workspace: self.value(4, cx),
            directory: self.repo(cx),
            provider: self.provider,
            task: self.value(3, cx),
            isolated: self.isolated,
            base: self.value(1, cx),
            branch: self.value(2, cx),
            split: self.split,
        }
    }
}
impl Root {
    pub(super) fn task_request(&mut self, change: Option<Change>, w: &mut Window, cx: &mut Cx) {
        let Some(path) = tasks::path(cx) else { return };
        let t = self.tool();
        if t.busy
            || (change.is_some()
                && t.tasks.source.as_ref() != Some(&path)
                && t.page != Page::Launch)
        {
            return;
        }
        let schedule_generation = tasks::schedules::generation(cx);
        let creating_schedule = matches!(&change, Some(Change::Schedule(op))
            if matches!(op.as_ref(), tasks::schedules::Operation::Create { .. }));
        let back = t
            .task_return
            .take()
            .filter(|b| change.is_none() && b.file == path);
        let back_id = back.as_ref().map(|b| b.id);
        let bookmark = t
            .tasks
            .schedules
            .as_ref()
            .and_then(|s| s.bookmark(&t.tasks.board))
            .or_else(|| back.and_then(|b| b.run));
        let schedule_index = t.tasks.schedules.as_ref().map(|s| {
            if creating_schedule {
                usize::MAX
            } else {
                s.index
            }
        });
        let schedule_index = schedule_index.or_else(|| bookmark.as_ref().map(|_| 0));
        let adding = matches!(change, Some(Change::Add(_) | Change::AddAfter(..)));
        let refresh_library = change.is_none() && t.tasks.library.is_some();
        let workflow = matches!(change, Some(Change::Workflow(_)));
        let saved = matches!(change, Some(Change::Workflow(Operation::Save(_))));
        let queued = matches!(change, Some(Change::Workflow(Operation::Queue { .. })));
        let selected = if let Some(Change::Workflow(Operation::Queue { workflow, first, .. })) = &change {
            workflow.steps.iter().position(|s| s.requires.is_empty())
                .and_then(|offset| first.checked_add(offset as u64))
        } else {
            back_id.or_else(|| t.tasks.board.items.get(t.tasks.selected).map(|x| x.id))
        };
        t.busy = true;
        t.message.clear();
        let focus = self.dashboard.as_ref().unwrap().focus.clone();
        let file = path.clone();
        let job = cx.background_executor().spawn(async move {
            match change {
                Some(change) => tasks::change(&file, change).map(|b| b.check_controls(&file)),
                None => tasks::refresh(&file),
            }
        });
        cx.spawn_in(w, async move |root, cx| {
            let result = job.await;
            let _ = cx.update(|w, cx| {
                root.update(cx, |r, cx| {
                    let Some(b) = &mut r.dashboard else { return };
                    if b.focus != focus {
                        return;
                    }
                    let t = &mut b.tools;
                    t.busy = false;
                    if tasks::path(cx).as_ref() != Some(&path) {
                        t.tasks = Tasks::default();
                        cx.notify();
                        return;
                    }
                    match result {
                        Ok(board) => {
                            if adding || workflow || schedule_index.is_some() {
                                t.memory = Default::default();
                                t.page = Page::Tasks;
                                t.patch = None;
                                t.trees.clear();
                                t.fields.clear();
                                t._scan = None;
                                b.focus.focus(w);
                            }
                            if let Some(id) = back_id
                                && board.get(id).is_none()
                                && bookmark.is_none()
                            {
                                t.message = format!("Task #{id} is no longer on this board.");
                            }
                            let pos = if adding {
                                board.items.len().saturating_sub(1)
                            } else {
                                board
                                    .items
                                    .iter()
                                    .position(|x| Some(x.id) == selected)
                                    .unwrap_or_default()
                            };
                            let library = if refresh_library {
                                let mut library = t.tasks.library.take();
                                if let Some(lib) = &mut library {
                                    if let Some(message) = lib.refresh(&t.tasks.board, &board) {
                                        t.fields.clear();
                                        t.message = message.into();
                                    }
                                    b.focus.focus(w);
                                }
                                library
                            } else if workflow && !queued {
                                Some(workflows::Library::at(if saved {
                                    board.workflows.len().saturating_sub(1)
                                } else {
                                    0
                                }))
                            } else {
                                None
                            };
                            let mut trail = Vec::new();
                            if !adding
                                && !workflow
                                && schedule_index.is_none()
                                && t.tasks.source.as_ref() == Some(&path)
                                && board.items.get(pos).is_some_and(|x| Some(x.id) == selected)
                            {
                                trail = std::mem::take(&mut t.tasks.trail);
                                trail.retain(|&id| board.get(id).is_some());
                            }
                            t.tasks = Tasks {
                                trail,
                                schedule_generation,
                                schedules: schedule_index.map(|i| {
                                    if let Some(bookmark) = bookmark {
                                        if let Some(panel) =
                                            schedules::Panel::restore(&board, bookmark)
                                        {
                                            return panel;
                                        }
                                        t.message = "Run no longer in history.".into();
                                    }
                                    schedules::Panel::at(
                                        i.min(board.schedules.len().saturating_sub(1)),
                                    )
                                }),
                                library,
                                source: Some(path),
                                board,
                                selected: pos,
                                ..Default::default()
                            };
                            t.tasks.scroll.scroll_to_item(pos);
                        }
                        Err(e) => {
                            if let Some(page) = t.tasks.library.as_ref().and_then(workflows::Library::review_scroll) {
                                scroll_page(page, "home");
                            }
                            t.message = format!("{e:#}");
                        }
                    }
                    cx.notify();
                })
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn save_task(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(path) = tasks::path(cx) else { return };
        let spec = self.tool().spec(cx);
        if let Err(e) = spec.check() {
            self.tool().message = e.to_string();
            return;
        }
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        let answer=w.prompt(PromptLevel::Warning,"Save this task locally?",Some("The full prompt, folder, provider and launch settings will be stored in plain text on this device. Review it for secrets. Nothing runs until you launch it."),&["Cancel","Save task"],cx);
        let focus = self.dashboard.as_ref().unwrap().focus.clone();
        cx.spawn_in(w, async move |root, cx| {
            let ok = matches!(answer.await, Ok(1));
            drop(permit);
            if !ok {
                return;
            }
            let _ = cx.update(|w, cx| {
                root.update(cx, |r, cx| {
                    if tasks::path(cx) == Some(path)
                        && r.dashboard.as_ref().is_some_and(|b| {
                            b.focus == focus
                                && b.tools.page == Page::Launch
                                && b.tools.spec(cx) == spec
                        })
                    {
                        r.task_request(Some(Change::Add(spec)), w, cx);
                    }
                })
            });
        })
        .detach();
    }
    fn task_edit(&mut self, item: Item, action: Action, w: &mut Window, cx: &mut Cx) {
        let Some(path) = tasks::path(cx) else { return };
        let info = match action {
            Action::Cancel => Some((
                "Cancel task",
                "Cancels tracking on the board. Any running agent and worktree remain open. Close the terminal separately to stop its process.",
            )),
            Action::Delete => Some((
                "Delete task",
                "Permanently removes this task and prompt from the board. Worktrees and history stay intact.",
            )),
            Action::Approve if item.schedule.is_some() => Some((
                "Approve",
                if schedules::awaiting_review(&self.tool().tasks.board, &item, cx) {
                    AUTO_REVIEW
                } else {
                    "Marks this work done. If auto-start is already approved, the next step or run can start automatically once this terminal closes. Check Schedules before approving if you want to stop it."
                },
            )),
            Action::Approve => Some((
                "Approve",
                "Marks this work done and makes dependent tasks eligible for manual launch.",
            )),
            Action::Fail => Some((
                "Mark failed",
                "Keeps the original terminal and files. Close that terminal before retrying.",
            )),
            _ => None,
        };
        let change = Change::Edit(item.clone(), action);
        let Some((verb, detail)) = info else {
            self.task_request(Some(change), w, cx);
            return;
        };
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        let title = format!("{verb} · #{} {}?", item.id, item.spec.workspace);
        let answer = w.prompt(
            PromptLevel::Warning,
            &title,
            Some(detail),
            &["Back", verb],
            cx,
        );
        let focus = self.dashboard.as_ref().unwrap().focus.clone();
        cx.spawn_in(w, async move |root, cx| {
            let ok = matches!(answer.await, Ok(1));
            drop(permit);
            if ok {
                let _ = cx.update(|w, cx| {
                    root.update(cx, |r, cx| {
                        if tasks::path(cx) == Some(path)
                            && r.dashboard
                                .as_ref()
                                .is_some_and(|b| b.focus == focus && b.tools.page == Page::Tasks)
                        {
                            r.task_request(Some(change), w, cx);
                        }
                    })
                });
            }
        })
        .detach();
    }

    pub(super) fn task_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) -> bool {
        let Some(path) = tasks::path(cx) else {
            return false;
        };
        let t = self.tool();
        if t.busy {
            return false;
        }
        if t.tasks
            .source
            .as_ref()
            .is_some_and(|source| source != &path)
        {
            t.tasks = Tasks::default();
            t.fields.clear();
        }
        if t.tasks.schedules.is_some() {
            return self.schedule_key(key, w, cx);
        }
        if !t.tasks.team.review.is_empty() {
            match key {
                "escape" => t.tasks.team.review.clear(),
                "u" if crate::agent_usage::allowed(cx) => t.tasks.team.usage = !t.tasks.team.usage,
                "c" if cfg!(unix) => t.tasks.team.messaging = !t.tasks.team.messaging,
                "i" if t.tasks.team.messaging => t.tasks.team.instructions = !t.tasks.team.instructions,
                "enter" => self.confirm_team(w, cx, agent_command),
                _ => return false,
            }
            return true;
        }
        if t.tasks.library.is_some() && t.tasks.source.as_ref() == Some(&path) {
            return self.workflow_key(key, w, cx);
        }
        if (key == "c" || t.tasks.channel.is_some()) && cfg!(unix) {
            return self.channel_key(key, w, cx);
        }
        if key == "l" && t.tasks.source.as_ref() == Some(&path) {
            t.tasks.open_schedules();
            t.message.clear();
            return true;
        }
        if key == "w" && t.tasks.source.as_ref() == Some(&path) {
            t.tasks.library = Some(workflows::Library::default());
            t.tasks.dependency = None;
            t.message.clear();
            return true;
        }
        if key == "r" {
            self.task_request(None, w, cx);
            return true;
        }
        if key == "n" {
            self.show_agent_tools("n", None, w, cx);
            self.tool().tasks.drafting = true;
            self.tool().tasks.source = Some(path);
            return true;
        }
        let state = &mut t.tasks;
        if state.source.as_ref() != Some(&path) {
            return false;
        }
        let Some(item) = state.board.items.get(state.selected).cloned() else {
            return false;
        };
        if let Some(pos) = state.dependency {
            let others = state
                .board
                .items
                .iter()
                .filter(|x| x.id != item.id)
                .collect::<Vec<_>>();
            match key {
                "escape" | "d" => state.dependency = None,
                "up" => state.dependency = Some(pos.saturating_sub(1)),
                "down" => state.dependency = Some((pos + 1).min(others.len().saturating_sub(1))),
                "enter" if pos < others.len() => {
                    let id = others[pos].id;
                    if !would_cycle(&state.board, item.id, id) {
                        self.task_edit(item, Action::Toggle(id), w, cx);
                    }
                }
                _ => return false,
            }
            return true;
        }
        use Phase::*;
        match key {
            "up" | "down" => {
                state.trail.clear();
                state.selected = if key == "up" {
                    state.selected.saturating_sub(1)
                } else {
                    (state.selected + 1).min(state.board.items.len() - 1)
                };
                state.scroll.scroll_to_item(state.selected);
            }
            "b" | "escape" => {
                let target = if key == "escape" {
                    state.trail.pop()
                } else {
                    prerequisite(
                        &state.board,
                        &item,
                        blockers(&state.board).get(&item.id).copied(),
                    )
                };
                let Some(index) = state.board.items.iter().position(|x| Some(x.id) == target)
                else {
                    return false;
                };
                if key == "b" {
                    state.trail.push(item.id);
                }
                state.selected = index;
                state.scroll.scroll_to_item(index);
                t.message.clear();
            }
            "enter" | "delete" | "backspace"
                if held_by_terminal(&item, cx) || state.board.attempt_locked(&item) =>
            {
                return true;
            }
            "j" | "g" | "v" => self.open_task_link(&item, key, w, cx),
            "y" if state.board.ready(&item) => {
                self.choose_device(DeviceJob::Task(path, item), w, cx);
            }
            "t" if state.board.ready(&item) => {
                if !state.team.selected.remove(&item.id) {
                    state.team.selected.insert(item.id);
                }
            }
            "p" if state.team.selected.len() >= 2 => self.review_team(cx),
            "d" if item.phase == Queued && state.board.items.len() > 1 => {
                state.dependency = Some(0)
            }
            "enter" if state.board.ready(&item) => {
                let spec = &item.spec;
                self.show_agent_tools("n", Some(spec.directory.clone()), w, cx);
                let t = self.tool();
                t.provider = spec.provider;
                t.split = spec.split;
                t.isolated = spec.isolated;
                for (i, value) in [
                    (1, &spec.base),
                    (2, &spec.branch),
                    (3, &spec.task),
                    (4, &spec.workspace),
                ] {
                    t.fields[i].update(cx, |f, cx| f.replace_draft(value, cx));
                }
                t.tasks.source = Some(path);
                t.tasks.launch = Some(item);
            }
            "enter" if item.phase == Running && !item.setup_pending => {
                self.task_edit(item, Action::Submit, w, cx)
            }
            "enter" if item.phase == Review => self.task_edit(item, Action::Approve, w, cx),
            "enter"
                if state.board.host_allows(&item) && matches!(item.phase, Cancelled | Failed) =>
            {
                self.task_edit(item, Action::Retry, w, cx)
            }
            "x" if matches!(item.phase, Queued | Running | Review) => {
                self.task_edit(item, Action::Cancel, w, cx)
            }
            "m" if matches!(item.phase, Running | Review) => {
                self.task_edit(item, Action::Fail, w, cx)
            }
            "delete" | "backspace" if matches!(item.phase, Done | Cancelled | Failed) => {
                if state.dependent(item.id).is_none() {
                    self.task_edit(item, Action::Delete, w, cx);
                }
            }
            _ => return false,
        }
        true
    }
}

fn held_by_terminal(item: &Item, cx: &App) -> bool {
    matches!(item.phase, Phase::Failed | Phase::Cancelled | Phase::Done)
        && tasks::live_terminal(item, cx).is_some()
}

fn locked_notice() -> Div {
    scheduled_notice(
        "Attempt locked",
        "Check other rmux windows for this task. Close its terminal when ready, then refresh.",
    )
    .debug_selector(|| "attempt-locked".into())
}

fn primary_action(board: &Board, item: &Item) -> Option<&'static str> {
    use Phase::*;
    match item.phase {
        Queued if board.ready(item) => Some("Review launch"),
        Running if !item.setup_pending => Some("Send to review"),
        Review => Some("Approve"),
        Cancelled | Failed if board.host_allows(item) => Some("Requeue"),
        _ => None,
    }
}

fn phase_label(board: &Board, x: &Item, blocked: bool) -> (&'static str, Rgba) {
    use Phase::*;
    match x.phase {
        Queued if !board.host_allows(x) => ("Host locked", color::warning()),
        Queued if blocked => ("Blocked", color::warning()),
        Queued if !board.ready(x) => ("Waiting", color::warning()),
        Queued => ("Ready", color::accent()),
        Running if x.setup_pending => ("Preparing", color::accent()),
        Failed if x.setup_pending => ("Setup failed", color::warning()),
        Running if board.needs_result_check(x) => ("Check result", color::warning()),
        Running => ("Dispatched", color::accent()),
        Review => ("Review", color::warning()),
        Done => ("Done", color::success()),
        Failed => ("Failed", color::warning()),
        Cancelled => ("Cancelled", color::muted()),
    }
}
const AUTO_REVIEW: &str = "Once you approve this result and its terminal has closed, the next step or run can start automatically. To stop auto-start, revoke approval in Schedules first.";

fn result_notice() -> Div {
    scheduled_notice(
        "Agent result unknown",
        "Check the agent and files before sending this task to review or marking it failed. rmux won’t retry automatically.",
    ).debug_selector(|| "task-result-unknown".into())
}
pub(super) fn task_preview(text: &str) -> String {
    use unicode_width::UnicodeWidthStr;
    let mut line = String::new();
    for word in text.split_whitespace() {
        if line.width() + word.width() + usize::from(!line.is_empty()) > 23 {
            if line.is_empty() {
                line.extend(word.chars().take(10));
            }
            line.push('…');
            break;
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    line
}

pub(super) fn view(t: &Tools, width: f32, cx: &Cx) -> Div {
    let mut body = div().flex().flex_col().gap_3();
    let Some(path) = tasks::path(cx) else {
        return body.child(muted(
            "The local board requires saved Agents settings and privacy mode off.",
        ));
    };
    let s = &t.tasks;
    let action = |id: &'static str, label: &'static str, key: &'static str| {
        button(id, label, false, cx, move |r, w, cx| {
            r.task_key(key, w, cx);
        })
        .when(!matches!(key, "up" | "down"), |d| {
            d.child(crate::keycap::cap(match key {
                "enter" => "↵".to_owned(),
                "delete" => "Del".to_owned(),
                "escape" => "Esc".to_owned(),
                _ => key.to_uppercase(),
            }))
        })
    };
    if s.source.as_ref() == Some(&path)
        && let Some(schedules) = &s.schedules
    {
        return schedules::view(t, schedules, width, cx);
    }
    if s.source.as_ref() == Some(&path)
        && let Some(lib) = &s.library
    {
        return workflows::view(t, lib, cx);
    }
    if let Some(reader) = &s.channel {
        return channels::view(reader, cx);
    }
    if s.source.as_ref() == Some(&path) && !s.team.review.is_empty() {
        return team::review(&s.team, cx);
    }
    body = body.child(
        row()
            .child(primary(action("task-new", "+ New task", "n")).debug_selector(|| "task-new".into()))
            .when(s.source.as_ref() == Some(&path), |d| {
                d.child(action("task-workflows", "Workflows", "w").debug_selector(|| "task-workflows".into()))
                    .child(action("task-schedules", "Schedules", "l"))
            })
            .when(!crate::agent_channel::active(cx).is_empty(), |d| {
                d.child(action("task-channels", "Channels", "c"))
            })
            .child(action("task-refresh", "Refresh", "r"))
            .when(s.team.selected.len() >= 2, |d| {
                d.child(action("task-team", "Review team", "p"))
            })
            .when(!s.team.selected.is_empty(), |d| {
                d.child(muted(format!("{} selected for team", s.team.selected.len())))
            }),
    );
    if s.source.as_ref() != Some(&path) {
        return body;
    }
    body = schedule_notice(body, s, cx);
    let Some(item) = s.board.items.get(s.selected) else {
        return body.child(panel().child(title("Plan your next task")).child(muted("Choose New task, write a prompt and select Save task. Review saved tasks here before launching.")));
    };
    use Phase::*;
    let blocked = blockers(&s.board);
    let phase = |x: &Item| phase_label(&s.board, x, blocked.contains_key(&x.id));
    let mut list = div()
        .debug_selector(|| "task-list".into())
        .id("task-list")
        .track_scroll(&s.scroll)
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_2()
        .max_h(px(if width < 670. { 136. } else { 480. }))
        .when(width >= 670., |d| d.w(px(260.)).flex_shrink_0());
    for (i, x) in s.board.items.iter().enumerate() {
        let (label, tint) = phase(x);
        let card = button(("task-item", i), "", i == s.selected, cx, move |r, _, _| {
            let t = r.tool();
            t.tasks.trail.clear();
            t.tasks.selected = i;
            t.tasks.dependency = None;
            t.message.clear();
        })
        .when(i == s.selected, |d| {
            d.debug_selector(|| "task-selected".into())
        })
        .flex_shrink_0();
        let team = s.team.selected.contains(&x.id);
        let name = title(x.spec.workspace.clone()).text_base().truncate();
        list = list.child(if width < 670. {
            card.h(px(40.))
                .w_full()
                .gap_2()
                .child(muted(format!("#{}", x.id)))
                .child(name.min_w_0().flex_1())
                .when(team, |d| d.child(badge("✓ Team", color::accent())))
                .child(badge(label, tint))
        } else {
            card.flex_col()
                .items_start()
                .p_3()
                .child(
                    row()
                        .child(badge(label, tint))
                        .child(muted(format!("#{}", x.id)))
                        .when(x.schedule.is_some(), |d| d.child(muted("Scheduled")))
                        .when(team, |d| d.child(badge("✓ Team", color::accent()))),
                )
                .child(name.w_full())
                .child(muted(task_preview(&x.spec.task)).w_full().truncate())
        });
    }
    let spec = &item.spec;
    let (label, tint) = phase(item);
    let retired = s.board.assignment_retired(item);
    let mut detail = panel()
        .flex_1()
        .when_some(s.trail.last().filter(|_| s.dependency.is_none()), |d, id| {
            d.child(row().child(
                button("task-return", format!("‹ Back to #{id}"), false, cx, |r, w, cx| {
                    r.task_key("escape", w, cx);
                }).child(crate::keycap::cap("Esc")),
            ))
        })
        .child(row().child(badge(label, tint)).child(muted(format!(
            "#{} · {} · Attempts {}",
            item.id,
            if spec.provider == 0 {
                "Codex"
            } else {
                "Claude Code"
            },
            item.attempts
        ))).when(item.schedule.is_some(), |d| d.child(muted("Scheduled"))))
        .child(title(spec.workspace.clone()))
        .when(retired && item.phase != Done, |d| d.child(
            retired_host_notice(item.phase, item.setup_incomplete(), s.board.needs_result_check(item))
        ))
        .when(s.board.needs_result_check(item) && !retired, |d| d.child(result_notice()))
        .when(item.setup_pending && item.phase == Failed && item.schedule.is_none(), |d| {
            let detail = if spec.isolated {
                "Check for a partial worktree before requeuing. Existing files will be kept."
            } else {
                "Check the folder and requeue when ready. You can review the task again before launch."
            };
            d.child(scheduled_notice("Agent did not start", detail))
        })
        .when_some(item.stop_reason().filter(|_| !item.setup_incomplete() || !retired), |d, reason| {
            d.child(scheduled_stop_notice(reason, item.phase != Failed))
        })
        .when(!retired && !s.board.host_allows(item) && matches!(item.phase,Queued|Failed|Cancelled), |d| d.child(
            muted("Launch requires the original host assignment. Released steps cannot be reassigned.").text_color(color::warning())
        ))
        .when_some(spec.review_source.as_ref(), |d, source| {
            d.child(muted(format!("Review handoff · {}", source.branch)).text_color(color::accent()))
        })
        .child(muted(spec.directory.display().to_string()))
        .when(spec.isolated, |d| {
            let label = if item.phase == Queued && item.attempts > 0 { "Next worktree" } else { "Worktree" };
            d.child(muted(format!("{label} · {} → {}", spec.base_label(), spec.branch)))
        })
        .child(
            div()
                .text_sm()
                .text_color(color::foreground())
                .child(spec.task.clone()),
        );
    if !item.requires.is_empty() {
        let next = prerequisite(&s.board, item, blocked.get(&item.id).copied());
        let approved = item
            .requires
            .iter()
            .filter(|&&id| s.board.get(id).is_some_and(|x| x.phase == Done))
            .count();
        let header = row()
            .child(title("Prerequisites").text_base())
            .child(muted(format!(
                "{approved} of {} approved",
                item.requires.len()
            )));
        detail = detail.child(header);
        for &id in &item.requires {
            if let Some(x) = s.board.get(id) {
                let (label, tint) = phase(x);
                detail = detail.child(
                    row()
                        .child(badge(label, tint).min_w(px(104.)))
                        .child(muted(format!("#{id}")))
                        .child(
                            title(x.spec.workspace.clone())
                                .text_sm()
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .when(next == Some(id) && s.dependency.is_none(), |d| {
                            d.child(
                                action("task-blocker", "Inspect", "b")
                                    .debug_selector(|| "task-blocker".into()),
                            )
                        }),
                );
            }
        }
    }
    if let Some(pos) = s.dependency {
        let others = s
            .board
            .items
            .iter()
            .filter(|x| x.id != item.id)
            .collect::<Vec<_>>();
        if let Some(dep) = others.get(pos) {
            let cycle = would_cycle(&s.board, item.id, dep.id);
            let (label, tint) = phase(dep);
            detail = detail
                .child(
                    row()
                        .child(title("Choose prerequisite").text_base())
                        .child(badge(label, tint)),
                )
                .when(cycle, |d| {
                    d.child(
                        muted(format!(
                            "Task #{} already depends on #{}. Requiring it would create a cycle.",
                            dep.id, item.id
                        ))
                        .text_color(color::warning())
                        .debug_selector(|| "task-cycle".into()),
                    )
                })
                .child(muted(format!(
                    "{} of {} · #{} {}",
                    pos + 1,
                    others.len(),
                    dep.id,
                    dep.spec.workspace
                )))
                .child(muted(dep.spec.task.clone()).line_clamp(2))
                .child(
                    row()
                        .child(action("prev-dep", "↑", "up"))
                        .child(action("next-dep", "↓", "down"))
                        .when(!cycle, |d| {
                            d.child(action(
                                "toggle-dep",
                                if item.requires.contains(&dep.id) {
                                    "Remove"
                                } else {
                                    "Require"
                                },
                                "enter",
                            ))
                        })
                        .child(action("back-dep", "Back", "escape")),
                );
        }
    } else {
        if item.phase == Review && schedules::awaiting_review(&s.board, item, cx) {
            detail = detail.child(scheduled_notice("Auto-start is waiting", AUTO_REVIEW));
        }
        let local = held_by_terminal(item, cx);
        let held = local || s.board.attempt_locked(item);
        if local {
            let hint = if item.phase != Done && s.board.host_allows(item) {
                "Check the last attempt, then close its terminal before requeuing or deleting the task."
            } else {
                "Close the terminal before deleting this task."
            };
            detail = detail.child(scheduled_notice("Terminal still open", hint));
        } else if held {
            detail = detail.child(locked_notice());
        }
        let mut buttons = row();
        if !held && let Some(text) = primary_action(&s.board, item) {
            buttons = buttons.child(primary(action("task-act", text, "enter")).py_1());
        }
        if s.board.ready(item) {
            buttons = buttons.child(action("task-device", "Offer to device", "y"));
            buttons = buttons.child(action(
                "task-team-toggle",
                if s.team.selected.contains(&item.id) {
                    "Remove from team"
                } else {
                    "Add to team"
                },
                "t",
            ));
        }
        if item.phase == Queued && s.board.items.len() > 1 {
            buttons = buttons.child(action("task-deps", "Dependencies", "d"));
        }
        if matches!(item.phase, Running | Review) {
            buttons = buttons.child(action("task-fail", "Mark failed", "m"));
        }
        if matches!(item.phase, Queued | Running | Review) {
            buttons = buttons.child(action("task-cancel", "Cancel task", "x"));
        } else if let Some(child) = s.dependent(item.id) {
            detail = detail.child(muted(format!(
                "Required by #{} · {}. Remove dependent tasks or their links before deleting this task.",
                child.id, child.spec.workspace
            )).debug_selector(|| "task-required".into()));
        } else if !held {
            buttons = buttons.child(action("task-delete", "Delete", "delete"));
        }
        if spec.isolated
            && !held
            && !item.setup_pending
            && item.attempts > 0
            && matches!(item.phase, Failed | Cancelled)
            && s.board.host_allows(item)
        {
            detail = detail.child(muted("Requeue suggests a new branch and keeps existing files. Nothing starts until you launch."));
        }
        detail = links::actions(
            detail.when(!held, |d| d.child(buttons)),
            item,
            spec.isolated.then_some(spec.branch.as_str()),
            cx,
        );
    }
    body.child(
        div()
            .flex()
            .gap_3()
            .when(width < 670., |d| d.flex_col())
            .child(list)
            .child(detail),
    )
}

#[cfg(all(test, unix, feature = "ui-tests"))]
mod tests {
    use super::{Duration, Page, Phase, Preferences, client_command, tasks};
    use crate::{
        preferences::AppearanceBaseline,
        window_view::agent_ui_tests::{setup, workspace},
    };
    #[gpui::test]
    fn agent_tasks_save_review_and_launch(cx: &mut gpui::TestAppContext) {
        launch_outcome(cx, Phase::Review);
    }
    #[gpui::test]
    fn agent_tasks_codex_native_error(cx: &mut gpui::TestAppContext) {
        launch_outcome(cx, Phase::Failed);
    }
    fn launch_outcome(cx: &mut gpui::TestAppContext, expected_phase: Phase) {
        use std::{fs, os::unix::fs::PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let path = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs.clone()));
            tasks::path(cx).unwrap()
        });
        let h = cx.add_window(workspace);
        cx.run_until_parked();
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a b");
        cx.run_until_parked();
        h.update(cx, |r, _, _| {
            let t = r.tool();
            assert!(t.page == Page::Tasks);
            assert!(
                !t.busy && t.tasks.source.as_ref() == Some(&path),
                "{}",
                t.message
            );
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "n");
        let task = "Check quotes: 'literal' and $(false)";
        h.update(cx, |r, w, cx| {
            let t = r.tool();
            assert!(t.page == Page::Launch);
            for (i, text) in [(0, dir.path().to_str().unwrap()), (3, task), (4, "Orders")] {
                t.fields[i].update(cx, |f, cx| f.replace_draft(text, cx));
            }
            r.save_task(w, cx);
        })
        .unwrap();
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert!(!path.exists());
        h.update(cx, |r, w, cx| r.save_task(w, cx)).unwrap();
        cx.simulate_prompt_answer("Save task");
        cx.run_until_parked();
        assert_eq!(tasks::load(&path).unwrap().items[0].phase, Phase::Queued);
        cx.simulate_keystrokes(h.into(), "enter");
        cx.simulate_keystrokes(h.into(), "enter m");
        cx.run_until_parked();
        cx.simulate_keystrokes(h.into(), "e x shift-enter y enter s");
        cx.run_until_parked();
        cx.simulate_keystrokes(h.into(), "a");
        let expected = format!("codex\n--\n{task}\n\nProject notes supplied by the user:\nx\ny\n");
        let client = dir.path().join("client");
        fs::write(
            &client,
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > received\nexec /bin/cat\n",
        )
        .unwrap();
        fs::set_permissions(&client, fs::Permissions::from_mode(0o700)).unwrap();
        h.update(cx, |r, w, cx| {
            assert_eq!(r.workspace_state.entries.len(), 2);
            assert_eq!(r.tool().spec(cx).task, task);
            r.launch_with(w, cx, None, move |provider, task| {
                client_command(client, provider, task)
            });
        })
        .unwrap();
        cx.run_until_parked();
        for _ in 0..100 {
            if fs::read_to_string(dir.path().join("received")).ok() == Some(expected.clone()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            fs::read_to_string(dir.path().join("received")).unwrap(),
            expected
        );
        let b = tasks::load(&path).unwrap();
        assert_eq!(b.items[0].phase, Phase::Running);
        assert_eq!(b.items[0].attempts, 1);
        assert!(!b.items[0].setup_pending);
        assert_eq!(b.items[0].spec.task, task);
        h.update(cx, |r, _, cx| {
            let terminal =
                crate::window_view::agent_ui_tests::pane(r, r.workspace_state.active, cx);
            terminal
                .read(cx)
                .session
                .input(if expected_phase == Phase::Failed {
                    concat!(
                        "\x1b]7501;state=working:app=codex\x1b\\",
                        "\x1b]7501;state=error:app=codex\x1b\\",
                        "\x1b]7501;state=idle:id=rmux-codex:app=Codex\x07",
                        "\x1b]7501;state=working:id=rmux-codex:app=Codex\x07\n"
                    )
                    .as_bytes()
                } else {
                    b"\x1b]7501;state=done:id=rmux-codex:app=Codex\x07\n"
                })
                .unwrap();
        })
        .unwrap();
        for _ in 0..200 {
            cx.run_until_parked();
            if tasks::load(&path).unwrap().items[0].phase == expected_phase {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let reviewed = tasks::load(&path).unwrap().items[0].clone();
        assert_eq!(reviewed.phase, expected_phase);
        let terminal = cx.update(|cx| tasks::live_terminal(&reviewed, cx).unwrap());
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a b");
        cx.run_until_parked();
        if expected_phase == Phase::Failed {
            h.update(cx, |r, _, cx| {
                assert!(r.tool().tasks.board_guide(cx).contains(&("J", "Terminal")));
            }).unwrap();
            cx.simulate_keystrokes(h.into(), "enter backspace");
            cx.run_until_parked();
            assert_eq!(tasks::load(&path).unwrap().items[0], reviewed);
        }
        cx.simulate_keystrokes(h.into(), "j");
        cx.run_until_parked();
        h.update(cx, |r, _, cx| {
            assert!(r.dashboard.is_none());
            assert_eq!(
                crate::window_view::agent_ui_tests::pane(r, r.workspace_state.active, cx)
                    .entity_id(),
                terminal
            );
        })
        .unwrap();
        if expected_phase == Phase::Failed {
            h.update(cx, |r, _, cx| {
                crate::window_view::agent_ui_tests::pane(r, r.workspace_state.active, cx)
                    .read(cx).request_process_close();
            }).unwrap();
            for _ in 0..200 {
                cx.run_until_parked();
                if cx.update(|cx| tasks::live_terminal(&reviewed, cx).is_none()) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            cx.simulate_keystrokes(h.into(), "ctrl-alt-a b");
            cx.run_until_parked();
            cx.simulate_keystrokes(h.into(), "enter");
            cx.run_until_parked();
            assert_eq!(tasks::load(&path).unwrap().items[0].phase, Phase::Queued);
            return;
        }
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a b");
        cx.run_until_parked();
        cx.simulate_keystrokes(h.into(), "enter");
        cx.simulate_prompt_answer("Approve");
        cx.run_until_parked();
        assert_eq!(tasks::load(&path).unwrap().items[0].phase, Phase::Done);
        cx.update(|cx| {
            prefs.agents_privacy = true;
            cx.set_global(prefs);
            assert!(tasks::path(cx).is_none());
        });
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod dependency_tests {
    use super::{Action, Change, Phase, Spec, blockers, tasks};
    use crate::{
        Preferences,
        preferences::AppearanceBaseline,
        window_view::agent_ui_tests::{setup, workspace},
    };

    #[gpui::test]
    fn agent_tasks_recover_manual_launch(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let file = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
            tasks::path(cx).unwrap()
        });
        let start = |name: &str, task: &str| {
            let spec = Spec {
                review_source: None,
                workspace: name.into(),
                task: task.into(),
                directory: dir.path().into(),
                provider: 0,
                isolated: false,
                base: "HEAD".into(),
                branch: String::new(),
                split: false,
            };
            let b = tasks::change(&file, Change::Add(spec.clone())).unwrap();
            tasks::Run::start(&file, b.items.last().unwrap().clone(), spec).unwrap()
        };
        let mut active = start("Checkout", "Check that duplicate payment requests reuse the same order ID.");
        let preparing = start("Receipts", "Review the refund email template.");
        let mut cancelled = start("Inventory", "Check stock after an order is cancelled.");
        cancelled.report(Action::Cancel).unwrap();
        assert!(cancelled.finish_setup().is_err());
        drop(cancelled);
        assert!(active.report(Action::Submit).is_err());
        let guard = active.finish_setup().unwrap();
        assert!(crate::recovery::Lease::acquire(file.clone()).is_err());
        drop(guard);
        assert!(active.finish_setup().is_err());
        let h = cx.add_window(workspace);
        let keys = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        keys(cx, "ctrl-alt-a b");
        let board = tasks::refresh(&file).unwrap();
        assert!(!board.needs_result_check(&active.item));
        assert_eq!(board.items[1], preparing.item);
        drop((active, preparing));
        keys(cx, "r");
        let mut visual = gpui::VisualTestContext::from_window(h.into(), cx);
        assert!(visual.debug_bounds("task-result-unknown").is_some());
        let board = tasks::load(&file).unwrap();
        assert_eq!(board.items[0].phase, Phase::Running);
        assert_eq!(board.items[1].phase, Phase::Failed);
        assert!(board.items[1].setup_pending);
        assert_eq!(board.items[2].phase, Phase::Cancelled);
        keys(cx, "enter");
        assert_eq!(tasks::load(&file).unwrap().items[0].phase, Phase::Review);
        keys(cx, "down enter");
        let board = tasks::load(&file).unwrap();
        assert_eq!(board.items[1].phase, Phase::Queued);
        assert_eq!(board.items[1].attempts, 1);
        assert!(!board.items[1].setup_pending);
    }

    #[gpui::test]
    fn agent_tasks_inspect_blocked_chain_and_requeue(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let file = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
            tasks::path(cx).unwrap()
        });
        for name in ["Tests", "Build", "Package", "Publish"] {
            tasks::change(
                &file,
                Change::Add(Spec {
                    review_source: None,
                    workspace: name.into(),
                    task: name.into(),
                    directory: dir.path().into(),
                    provider: 0,
                    isolated: false,
                    base: "HEAD".into(),
                    branch: String::new(),
                    split: false,
                }),
            )
            .unwrap();
        }
        let edit = |id, action| {
            let item = tasks::load(&file).unwrap().get(id).unwrap().clone();
            tasks::change(&file, Change::Edit(item, action)).unwrap()
        };
        edit(3, Action::Toggle(2));
        edit(4, Action::Toggle(1));
        edit(4, Action::Toggle(3));
        let board = edit(2, Action::Cancel);
        assert_eq!(blockers(&board)[&4], 3);
        let (root, cx) = cx.add_window_view(workspace);
        cx.run_until_parked();
        cx.simulate_keystrokes("ctrl-alt-a b");
        cx.run_until_parked();
        cx.simulate_keystrokes("d down down enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds("task-cycle").is_some());
        assert!(
            tasks::load(&file)
                .unwrap()
                .get(1)
                .unwrap()
                .requires
                .is_empty()
        );
        cx.simulate_keystrokes("escape down down down b");
        cx.run_until_parked();
        let inspect = cx.debug_bounds("task-blocker").unwrap();
        cx.simulate_click(inspect.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let state = &root.read(cx).dashboard.as_ref().unwrap().tools.tasks;
            assert_eq!(state.selected, 1);
            assert_eq!(state.trail, [4, 3]);
        });
        assert!(cx.debug_bounds("task-required").is_some());
        cx.simulate_keystrokes("delete");
        cx.run_until_parked();
        assert!(cx.pending_prompt().is_none());
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let board = tasks::load(&file).unwrap();
        assert_eq!(board.get(2).unwrap().phase, Phase::Queued);
        assert!(blockers(&board).is_empty());
        assert!(!board.ready(board.get(4).unwrap()));
        cx.simulate_keystrokes("escape escape");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let state = &root.read(cx).dashboard.as_ref().unwrap().tools.tasks;
            assert_eq!(state.selected, 3);
            assert!(state.trail.is_empty());
        });
    }
}
