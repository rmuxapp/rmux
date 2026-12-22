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

impl Tasks {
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
    }
    pub(super) fn reading_channel(&self) -> bool {
        self.channel.is_some()
    }
    pub(super) fn review_scroll(&self) -> Option<&ScrollHandle> {
        let panel = self.schedules.as_ref()?;
        Some(panel.review_scroll.as_ref().unwrap_or(&panel.page_scroll))
    }
    pub(super) fn workflow_guide(&self) -> Option<&'static [(&'static str, &'static str)]> {
        self.schedules
            .as_ref()
            .map(|s| s.guide())
            .or_else(|| self.library.as_ref().map(|lib| lib.guide()))
    }
    pub(super) fn reviewing_team(&self) -> bool {
        !self.team.review.is_empty()
    }
}
impl Tools {
    pub(super) fn spec(&self, cx: &App) -> Spec {
        Spec {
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
        let adding = matches!(change, Some(Change::Add(_)));
        let workflow = matches!(change, Some(Change::Workflow(_)));
        let saved = matches!(change, Some(Change::Workflow(Operation::Save(_))));
        let queued = matches!(change, Some(Change::Workflow(Operation::Queue { .. })));
        let selected = if let Some(Change::Workflow(Operation::Queue { first, .. })) = &change {
            Some(*first)
        } else {
            back_id.or_else(|| t.tasks.board.items.get(t.tasks.selected).map(|x| x.id))
        };
        t.busy = true;
        t.message.clear();
        let focus = self.dashboard.as_ref().unwrap().focus.clone();
        let file = path.clone();
        let job = cx.background_executor().spawn(async move {
            match change {
                Some(change) => tasks::change(&file, change).map(|b| b.check_ownership(&file)),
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
                            let library = if workflow && !queued {
                                Some(workflows::Library::at(if saved {
                                    board.workflows.len().saturating_sub(1)
                                } else {
                                    0
                                }))
                            } else {
                                None
                            };
                            t.tasks = Tasks {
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
                        Err(e) => t.message = format!("{e:#}"),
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
                    self.task_edit(item, Action::Toggle(id), w, cx);
                }
                _ => return false,
            }
            return true;
        }
        use Phase::*;
        match key {
            "up" | "down" => {
                state.selected = if key == "up" {
                    state.selected.saturating_sub(1)
                } else {
                    (state.selected + 1).min(state.board.items.len() - 1)
                };
                state.scroll.scroll_to_item(state.selected);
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
                self.task_edit(item, Action::Delete, w, cx)
            }
            _ => return false,
        }
        true
    }
}

fn phase_label(board: &Board, x: &Item) -> (&'static str, Rgba) {
    use Phase::*;
    match x.phase {
        Queued if !board.host_allows(x) => ("Host locked", color::warning()),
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
fn result_notice() -> Div {
    scheduled_notice(
        "Agent result unknown",
        "rmux lost track of this run. Check the agent and worktree before sending it to review or marking it failed. It won’t retry automatically.",
    )
}
fn task_preview(text: &str) -> String {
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
            .child(primary(action("task-new", "+ New task", "n")).py_1())
            .when(s.source.as_ref() == Some(&path), |d| {
                d.child(action("task-workflows", "Workflows", "w"))
                    .child(action("task-schedules", "Schedules", "l"))
            })
            .when(!crate::agent_channel::active(cx).is_empty(), |d| {
                d.child(action("task-channels", "Channels", "c"))
            })
            .child(action("task-refresh", "Refresh", "r"))
            .when(s.team.selected.len() >= 2, |d| {
                d.child(action("task-team", "Review team", "p"))
            })
            .child(muted(if s.team.selected.is_empty() {
                "Local tasks".to_owned()
            } else {
                format!("{} selected for team", s.team.selected.len())
            })),
    );
    if s.source.as_ref() != Some(&path) {
        return body;
    }
    body = schedule_notice(body, s, cx);
    let Some(item) = s.board.items.get(s.selected) else {
        return body.child(panel().child(title("Plan your next task")).child(muted("Choose New task, write a prompt and select Save task. Review saved tasks here before launching.")));
    };
    use Phase::*;
    let phase = |x: &Item| phase_label(&s.board, x);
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
            t.tasks.selected = i;
            t.tasks.dependency = None;
            t.message.clear();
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
    let mut detail = panel()
        .flex_1()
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
        .when(s.board.needs_result_check(item), |d| d.child(result_notice()))
        .when_some(item.stop_reason(), |d, reason| {
            d.child(scheduled_stop_notice(reason, item.phase != Failed))
        })
        .when(!s.board.host_allows(item) && matches!(item.phase,Queued|Failed|Cancelled), |d| d.child(
            muted("Launch requires the original host assignment. Released steps cannot be reassigned.").text_color(color::warning())
        ))
        .child(muted(spec.directory.display().to_string()))
        .when(spec.isolated, |d| {
            let label = if item.phase == Queued && item.attempts > 0 { "Next worktree" } else { "Worktree" };
            d.child(muted(format!("{label} · {} → {}", spec.base, spec.branch)))
        })
        .child(
            div()
                .text_sm()
                .text_color(color::foreground())
                .child(spec.task.clone()),
        );
    for id in &item.requires {
        if let Some(x) = s.board.get(*id) {
            detail = detail.child(muted(format!(
                "Requires #{} · {} · {}",
                id,
                x.spec.workspace,
                phase(x).0
            )));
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
            detail = detail
                .child(title("Choose prerequisite"))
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
                        .child(action(
                            "toggle-dep",
                            if item.requires.contains(&dep.id) {
                                "Remove"
                            } else {
                                "Require"
                            },
                            "enter",
                        ))
                        .child(action("back-dep", "Back", "escape")),
                );
        }
    } else {
        let mut buttons = row();
        let primary_label = match item.phase {
            Queued if s.board.ready(item) => Some("Review launch"),
            Running if !item.setup_pending => Some("Send to review"),
            Review => Some("Approve"),
            Cancelled | Failed if s.board.host_allows(item) => Some("Requeue"),
            _ => None,
        };
        if let Some(text) = primary_label {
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
        } else {
            buttons = buttons.child(action("task-delete", "Delete", "delete"));
        }
        if item.setup_pending && item.phase == Failed && item.schedule.is_none() {
            detail = detail.child(muted("Setup stopped before the agent started. Check for a partial worktree before requeuing.").text_color(color::warning()));
        } else if spec.isolated
            && item.attempts > 0
            && matches!(item.phase, Failed | Cancelled)
            && s.board.host_allows(item)
        {
            detail = detail.child(muted("Requeue suggests a new branch and keeps existing files. Nothing starts until you launch."));
        }
        detail = links::actions(
            detail.child(buttons),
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
        let expected = format!("codex\n{task}\n\nProject notes supplied by the user:\nx\ny\n");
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
        assert_eq!(b.items[0].spec.task, task);
        h.update(cx, |r, _, cx| {
            let terminal =
                crate::window_view::agent_ui_tests::pane(r, r.workspace_state.active, cx);
            terminal
                .read(cx)
                .session
                .input(b"\x1b]7501;state=done:id=rmux-codex:app=Codex\x07\n")
                .unwrap();
        })
        .unwrap();
        for _ in 0..200 {
            cx.run_until_parked();
            if tasks::load(&path).unwrap().items[0].phase == Phase::Review {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let reviewed = tasks::load(&path).unwrap().items[0].clone();
        assert_eq!(reviewed.phase, Phase::Review);
        let terminal = cx.update(|cx| tasks::live_terminal(&reviewed, cx).unwrap());
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a b");
        cx.run_until_parked();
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
