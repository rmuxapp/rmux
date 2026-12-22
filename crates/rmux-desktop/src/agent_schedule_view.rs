//! Keyboard-first scheduling for the local Tasks board.
#[cfg(unix)]
#[path = "agent_schedule_launch.rs"]
mod launch;
#[path = "agent_schedule_runs.rs"]
mod runs;
#[path = "agent_schedule_test.rs"]
mod trial;
use super::*;
pub(super) use runs::Bookmark;
use tasks::schedules::{Operation as Op, Outcome, Source, time};
use tasks::workflows::Workflow;

pub(super) fn awaiting_review(board: &Board, item: &Item, cx: &App) -> bool {
    #[cfg(unix)]
    {
        board.schedules.iter().any(|schedule| {
            Some(schedule.id) == item.schedule
                && launch::pending_task(schedule, cx) == Some(item.id)
        })
    }
    #[cfg(not(unix))]
    {
        let _ = (board, item, cx);
        false
    }
}

#[derive(Default)]
pub(super) struct Panel {
    pub index: usize,
    scroll: ScrollHandle,
    pub(super) page_scroll: ScrollHandle,
    draft: Option<Draft>,
    runs: Option<runs::Cursor>,
    trial: Option<trial::Test>,
    #[cfg(unix)]
    launch: Option<launch::Review>,
    #[cfg(unix)]
    inputs: Option<usize>,
    pub(super) review_scroll: Option<ScrollHandle>,
    #[cfg(unix)]
    anchors: Vec<std::rc::Rc<std::cell::Cell<gpui::Pixels>>>,
}
struct Draft {
    source: usize,
    preview: Vec<i64>,
    existing: Option<u64>,
}
const PRESETS: [(&str, &str); 3] = [
    ("Weekdays", "0 9 * * 1-5"),
    ("Daily", "0 9 * * *"),
    ("Hourly", "0 * * * *"),
];
impl Panel {
    pub(super) fn active_scroll(&self) -> &ScrollHandle {
        if let Some(test) = &self.trial {
            return &test.scroll;
        }
        self.review_scroll.as_ref().unwrap_or_else(|| {
            self.runs
                .as_ref()
                .map_or(&self.page_scroll, |run| &run.page)
        })
    }
    pub fn at(index: usize) -> Self {
        let panel = Self {
            index,
            ..Self::default()
        };
        panel.scroll.scroll_to_item(index);
        panel
    }
    pub fn guide(&self, board: &Board, cx: &App) -> &'static [(&'static str, &'static str)] {
        #[cfg(unix)]
        if self.inputs.is_some() {
            if self
                .launch
                .as_ref()
                .is_some_and(|review| review.pages() > 1)
            {
                return &[("←→", "Page"), ("PgUp/PgDn", "Scroll"), ("Esc", "Review")];
            }
            return &[("PgUp/PgDn", "Scroll"), ("Esc", "Review")];
        }
        #[cfg(unix)]
        if self.launch.is_some() {
            return &[
                ("Tab", "Model"),
                ("1–3", "Limit"),
                ("PgUp/PgDn", "Scroll"),
                ("Enter", "Approve"),
                ("Esc", "Back"),
            ];
        }
        if self.trial.is_some() {
            return &[
                ("PgUp/PgDn", "Scroll"),
                ("T", "Test again"),
                ("Esc", "Schedules"),
            ];
        }
        if let Some(cursor) = &self.runs {
            if let Some(current) = board.schedules.get(self.index) {
                if self.selected_miss(current, cx) {
                    if board.free_task_slots() < current.flow.steps.len()
                        || catch_up_blocker(board, current.id, cx).is_some()
                    {
                        return &[
                            ("←→", "Run"),
                            ("B", "Tasks"),
                            ("R", "Refresh"),
                            ("D", "Dismiss"),
                            ("Esc", "Schedules"),
                        ];
                    }
                    return &[
                        ("←→", "Run"),
                        ("C", "Catch up"),
                        ("D", "Dismiss"),
                        ("Esc", "Schedules"),
                    ];
                }
                if runs::blocker(board, current, cursor.event).is_some() {
                    return &[
                        ("←→", "Run"),
                        ("Enter", "Task"),
                        ("R", "Refresh"),
                        ("Esc", "Schedules"),
                    ];
                }
                if current
                    .history
                    .get(cursor.event)
                    .and_then(runs::first)
                    .is_none()
                {
                    return &[("←→", "Run"), ("R", "Refresh"), ("Esc", "Schedules")];
                }
                let Some(item) = cursor.selected(board, current) else {
                    return &[
                        ("←→", "Run"),
                        ("↑↓", "Step"),
                        ("R", "Refresh"),
                        ("Esc", "Schedules"),
                    ];
                };
                if held_by_terminal(item, cx) || board.attempt_locked(item) {
                    return &[
                        ("←→", "Run"),
                        ("↑↓", "Step"),
                        ("R", "Refresh"),
                        ("Enter", "Task"),
                        ("Esc", "Schedules"),
                    ];
                }
                if runs::can_requeue(board, item, cx) {
                    return &[
                        ("←→", "Run"),
                        ("↑↓", "Step"),
                        ("Q", "Requeue"),
                        ("Enter", "Task"),
                        ("Esc", "Schedules"),
                    ];
                }
            }
            return &[
                ("←→", "Run"),
                ("↑↓", "Step"),
                ("Enter", "Task"),
                ("Esc", "Schedules"),
            ];
        }
        match &self.draft {
            None => &[
                ("↑↓", "Schedule"),
                ("PgUp/PgDn", "Scroll"),
                ("N", "New"),
                ("R", "Refresh"),
                ("Esc", "Tasks"),
            ],
            Some(d) if d.existing.is_some() => &[("Enter", "View schedule"), ("Esc", "Edit")],
            Some(d) if d.preview.is_empty() => &[
                ("↑↓", "Source"),
                ("Tab", "Edit"),
                ("Enter", "Preview"),
                ("Esc", "Back"),
            ],
            Some(_) => &[
                ("PgUp/PgDn", "Scroll"),
                ("Enter", "Confirm"),
                ("Esc", "Edit"),
            ],
        }
    }
}
fn source(board: &Board, index: usize) -> Source {
    if let Some(item) = board.items.get(index) {
        Source::Task(item.id)
    } else {
        Source::Workflow(index - board.items.len())
    }
}
impl Tools {
    fn create_schedule(&self, cx: &App) -> Result<Op> {
        let draft = self
            .tasks
            .schedules
            .as_ref()
            .and_then(|s| s.draft.as_ref())
            .context("Choose a source.")?;
        let source = source(&self.tasks.board, draft.source);
        let flow = source.snapshot(&self.tasks.board)?;
        Ok(Op::Create {
            source,
            flow,
            expression: self.value(0, cx),
            zone: self.value(1, cx),
            first: *draft.preview.first().context("Preview first.")?,
        })
    }
}
impl Root {
    fn begin_schedule(&mut self, w: &mut Window, cx: &mut Cx) {
        let t = self.tool();
        let selected = t
            .tasks
            .selected
            .min(t.tasks.board.items.len().saturating_sub(1));
        let Some(s) = &mut t.tasks.schedules else {
            return;
        };
        s.page_scroll.set_offset(Default::default());
        s.draft = Some(Draft {
            source: selected,
            preview: vec![],
            existing: None,
        });
        t.fields.clear();
        for text in [PRESETS[0].1.to_string(), time::local()] {
            let field = cx.new(|cx| TextField::new(&text, cx));
            cx.subscribe_in(&field, w, |r, f, e: &EditEvent, w, cx| {
                let Some(b) = &mut r.dashboard else { return };
                if b.tools.tasks.schedules.is_none() || !b.tools.fields.contains(f) {
                    return;
                }
                match e {
                    EditEvent::Changed(_) => {
                        b.tools.message.clear();
                    }
                    EditEvent::Submitted { .. } | EditEvent::Cancelled => b.focus.focus(w),
                }
                cx.notify();
            })
            .detach();
            t.fields.push(field);
        }
    }
    pub(super) fn schedule_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) -> bool {
        let b = self.dashboard.as_mut().unwrap();
        let t = &mut b.tools;
        let Some(s) = &mut t.tasks.schedules else {
            return false;
        };
        if scroll_page(s.active_scroll(), key) {
            return true;
        }
        let board = &t.tasks.board;
        let count = board.items.len() + board.workflows.len();
        t.message.clear();
        if let Some(draft) = &mut s.draft {
            if key == "escape" {
                b.focus.focus(w);
                s.page_scroll.set_offset(Default::default());
                if draft.preview.is_empty() {
                    s.draft = None;
                    t.fields.clear();
                } else {
                    draft.preview.clear();
                    draft.existing = None;
                }
                return true;
            }
            if !draft.preview.is_empty() {
                if key != "enter" {
                    return false;
                }
                if let Some(id) = draft.existing {
                    if let Some(index) = board.schedules.iter().position(|v| v.id == id) {
                        *s = Panel::at(index);
                        t.fields.clear();
                        b.focus.focus(w);
                    } else {
                        t.message = "Schedule removed. Go back and preview again.".into();
                    }
                    return true;
                }
                match t.create_schedule(cx) {
                    Ok(op) => self.confirm_schedule(op, w, cx),
                    Err(e) => t.message = e.to_string(),
                }
                return true;
            }
            match key {
                "tab" => match t.fields.iter().position(|f| f.read(cx).focus.is_focused(w)) {
                    None => t.fields[0].read(cx).focus.focus(w),
                    Some(0) => t.fields[1].read(cx).focus.focus(w),
                    _ => b.focus.focus(w),
                },
                "up" => draft.source = draft.source.checked_sub(1).unwrap_or(count - 1),
                "down" => draft.source = (draft.source + 1) % count,
                "1" | "2" | "3" => {
                    let preset = PRESETS[(key.as_bytes()[0] - b'1') as usize].1;
                    t.fields[0].update(cx, |f, cx| f.replace_draft(preset, cx));
                }
                "enter" => {
                    b.focus.focus(w);
                    let flow = source(board, draft.source).snapshot(board);
                    let value = |i: usize| t.fields[i].read(cx).value().trim();
                    match flow.and_then(|flow| {
                        let timing = time::Timing::parse(value(0), value(1))?;
                        let dates = timing.preview(time::now())?;
                        Ok((dates, board.matching_schedule(&flow, &timing).map(|v| v.id)))
                    }) {
                        Ok((preview, existing)) => {
                            s.page_scroll.set_offset(Default::default());
                            draft.preview = preview;
                            draft.existing = existing;
                        }
                        Err(e) => t.message = format!("{e:#}"),
                    }
                }
                _ => return false,
            }
            return true;
        }
        #[cfg(unix)]
        if s.launch.is_none()
            && s.trial.is_none()
            && s.runs.is_none()
            && !matches!(key, "escape" | "r" | "up" | "down" | "n")
            && let Some((id, _)) = launch::stale_notice(t.tasks.schedule_generation, cx)
            && board.schedules.get(s.index).is_some_and(|v| v.id == id)
        {
            return true;
        }
        #[cfg(unix)]
        if s.launch.is_some() || (s.runs.is_none() && s.trial.is_none() && matches!(key, "a" | "w"))
        {
            return self.scheduled_launch_key(key, w, cx);
        }
        if s.trial.is_some() {
            match key {
                "escape" => s.trial = None,
                "t" => self.test_schedule(w, cx),
                _ => {}
            }
            return true;
        }
        if matches!(key, "b" | "c" | "d") {
            let Some(current) = board.schedules.get(s.index) else {
                return false;
            };
            if !s.selected_miss(current, cx) {
                return false;
            }
            let blocker = catch_up_blocker(board, current.id, cx);
            if key == "c"
                && let Some(i) = blocker
            {
                t.message = format!(
                    "Task #{} is still open. Press B to inspect it.",
                    board.items[i].id
                );
                return true;
            }
            if key == "b" {
                if let Some(i) = blocker.or_else(|| {
                    board.items.iter().position(|item| {
                        matches!(item.phase, Phase::Done | Phase::Cancelled | Phase::Failed)
                            && !board.attempt_locked(item)
                            && tasks::live_terminal(item, cx).is_none()
                            && !board
                                .items
                                .iter()
                                .any(|other| other.requires.contains(&item.id))
                    })
                }) {
                    t.tasks.selected = i;
                    t.tasks.scroll.scroll_to_item(i);
                }
                t.tasks.schedules = None;
                b.focus.focus(w);
                return true;
            }
            if key == "c" && board.free_task_slots() < current.flow.steps.len() {
                t.message = "Make room in Tasks and refresh before catching up.".into();
                return true;
            }
            let op = if key == "c" {
                Op::CatchUp(current.clone())
            } else {
                Op::DismissMissed(current.clone())
            };
            self.confirm_schedule(op, w, cx);
            return true;
        }
        if s.runs.is_some() || matches!(key, "h" | "m") {
            return self.run_key(key, w, cx);
        }
        let current = board.schedules.get(s.index);
        match key {
            "escape" => {
                t.tasks.schedules = None;
                b.focus.focus(w);
            }
            "n" if count > 0 => self.begin_schedule(w, cx),
            "t" if current.is_some_and(trial::available) => self.test_schedule(w, cx),
            "r" => self.task_request(None, w, cx),
            "up" | "down" => {
                s.index = if key == "up" {
                    s.index.saturating_sub(1)
                } else {
                    (s.index + 1).min(board.schedules.len().saturating_sub(1))
                };
                s.scroll.scroll_to_item(s.index);
                s.page_scroll.set_offset(Default::default());
            }
            "o" if current.is_some_and(can_assign) => {
                let op = Op::Host(current.unwrap().clone());
                self.confirm_schedule(op, w, cx);
            }
            "p" if current.is_some_and(|v| v.on_host() && !v.needs_review && v.next.is_some()) => {
                let schedule = current.unwrap();
                let op = if schedule.paused {
                    match schedule.resume_at(time::now()) {
                        Ok(at) => Op::Resume(schedule.clone(), at),
                        Err(e) => {
                            t.message = e.to_string();
                            return true;
                        }
                    }
                } else {
                    Op::Pause(schedule.clone())
                };
                self.confirm_schedule(op, w, cx)
            }
            "delete" | "backspace" if current.is_some() => {
                let op = Op::Remove(current.unwrap().clone());
                self.confirm_schedule(op, w, cx)
            }
            "enter" if current.is_some() => {
                #[cfg(unix)]
                if launch::outdated(current.unwrap(), cx) {
                    t.message = "Refresh before opening the active task.".into();
                    return true;
                }
                #[cfg(unix)]
                if let Some(task) = launch::pending_task(current.unwrap(), cx) {
                    let Some(path) = tasks::path(cx) else {
                        return false;
                    };
                    t.task_return = Some(ReturnTo::task(path, task));
                    t.tasks.trail.clear();
                    t.tasks.schedules = None;
                    self.task_request(None, w, cx);
                    return true;
                }
                let id = current.unwrap().id;
                if let Some(pos) = board
                    .items
                    .iter()
                    .rposition(|item| item.schedule == Some(id))
                {
                    t.tasks.selected = pos;
                    t.tasks.scroll.scroll_to_item(pos);
                    t.tasks.schedules = None;
                } else {
                    t.message = "No queued tasks from this schedule.".into();
                }
            }
            _ => return false,
        }
        true
    }
    fn confirm_schedule(&mut self, op: Op, w: &mut Window, cx: &mut Cx) {
        let Some(path) = tasks::path(cx) else { return };
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        let recovery_note;
        let (verb, name, note) = match &op {
            Op::Create { flow, .. } => (
                "Save schedule",
                &flow.name,
                "Save a plain-text copy of the reviewed steps and prompts on this device. While rmux is running, scheduled tasks will enter the board for manual launch. Edits to the source will not change this copy.",
            ),
            Op::Host(s) if s.owner.pinned() => (
                "Release host",
                &s.flow.name,
                "Pause scheduling and revoke this assignment. Unclaimed steps and retries from this assignment will stay locked, even after reassignment. The missed run option will clear. Agents already started can continue. Steps still preparing cannot start.",
            ),
            Op::Host(s) => (
                "Assign this computer",
                &s.flow.name,
                "Only this computer will queue and launch new runs. rmux saves a schedule-specific fingerprint of the system ID in this board. This clears missed runs and automatic approvals. Paused schedules stay paused. Use one authoritative board. Independent copies cannot coordinate.",
            ),
            Op::Resume(s, at) => {
                let local = schedule_local(s, *at)
                    .map(|date| format!("\n{date}"))
                    .unwrap_or_default();
                recovery_note = format!(
                    "Next run · {} · {}{local}\n\nRuns skipped during the pause won’t be queued. New tasks will wait for manual launch.",
                    time::display(&s.zone, *at),
                    s.zone
                );
                ("Resume", &s.flow.name, recovery_note.as_str())
            }
            Op::Pause(s) => (
                "Pause",
                &s.flow.name,
                "Stop future runs. Existing tasks and terminals stay open.",
            ),
            Op::Remove(s) if !s.owner.local() => (
                "Delete schedule",
                &s.flow.name,
                "Delete the schedule, host assignment and run history. Existing tasks and terminals stay open. Steps tied to this assignment can no longer launch or retry.",
            ),
            Op::Remove(s) => (
                "Delete schedule",
                &s.flow.name,
                "Delete this schedule, its copy of the prompts and its history. Existing tasks and terminals stay open.",
            ),
            Op::CatchUp(s) | Op::DismissMissed(s) => {
                let Some(at) = s.missed else { return };
                let mut queue = format!(
                    "Queue {} for manual launch using the saved prompts and dependencies. Other missed times stay skipped.",
                    step_count(s)
                );
                if let Some(first) = starting_steps(s) {
                    queue.push_str("\n\n");
                    queue.push_str(&first);
                }
                let (verb, detail) = if matches!(&op, Op::CatchUp(_)) {
                    ("Queue once", queue.as_str())
                } else {
                    (
                        "Dismiss",
                        "Clear this catch-up option without queuing work. Run history and future dates stay unchanged.",
                    )
                };
                let local = schedule_local(s, at)
                    .map(|date| format!("\n{date}"))
                    .unwrap_or_default();
                recovery_note = format!(
                    "{} · {}{local}\n\n{detail}",
                    time::display(&s.zone, at),
                    s.zone
                );
                (verb, &s.flow.name, recovery_note.as_str())
            }
        };
        let answer = w.prompt(
            PromptLevel::Warning,
            &format!("{verb} · {name}?"),
            Some(note),
            &["Cancel", verb],
            cx,
        );
        let focus = self.dashboard.as_ref().unwrap().focus.clone();
        cx.spawn_in(w, async move |root, cx| {
            let confirmed = matches!(answer.await, Ok(1));
            drop(permit);
            if !confirmed {
                return;
            }
            let _ = cx.update(|w, cx| {
                root.update(cx, |r, cx| {
                    let Some(b) = &r.dashboard else { return };
                    if b.focus != focus
                        || tasks::path(cx) != Some(path)
                        || b.tools.page != Page::Tasks
                    {
                        return;
                    }
                    let Some(s) = &b.tools.tasks.schedules else {
                        return;
                    };
                    let same = match &op {
                        Op::Create { .. } => b.tools.create_schedule(cx).ok().as_ref() == Some(&op),
                        Op::CatchUp(v) | Op::DismissMissed(v) => {
                            s.draft.is_none()
                                && b.tools.tasks.board.schedules.get(s.index) == Some(v)
                                && s.selected_miss(v, cx)
                        }
                        Op::Host(v) | Op::Pause(v) | Op::Resume(v, _) | Op::Remove(v) => {
                            s.draft.is_none()
                                && b.tools.tasks.board.schedules.get(s.index) == Some(v)
                        }
                    };
                    if same {
                        #[cfg(unix)]
                        if let Op::Host(v) | Op::Pause(v) | Op::Resume(v, _) | Op::Remove(v) = &op {
                            launch::revoke(cx, v.id);
                        }
                        r.task_request(Some(Change::Schedule(Box::new(op))), w, cx);
                    }
                })
            });
        })
        .detach();
    }
}
fn can_resolve_missed(schedule: &tasks::schedules::Schedule, cx: &App) -> bool {
    #[cfg(unix)]
    if launch::has_approval(schedule, cx) {
        return false;
    }
    #[cfg(not(unix))]
    let _ = cx;
    schedule.on_host() && !schedule.needs_review && schedule.missed.is_some()
}

fn step_count(schedule: &tasks::schedules::Schedule) -> String {
    match schedule.flow.steps.len() {
        1 => "1 saved step".into(),
        n => format!("{n} saved steps"),
    }
}
fn starting_steps(schedule: &tasks::schedules::Schedule) -> Option<String> {
    let steps = &schedule.flow.steps;
    if steps.len() < 2 {
        return None;
    }
    let mut roots = steps.iter().filter(|step| step.requires.is_empty());
    let mut ready = roots
        .by_ref()
        .take(2)
        .map(|step| format!("#{} {}", step.id, step.spec.workspace))
        .collect::<Vec<_>>();
    let remaining = roots.count();
    if remaining > 0 {
        ready.push(format!("+{remaining} more"));
    }
    Some(format!("Ready first · {}", ready.join(", ")))
}
fn schedule_local(schedule: &tasks::schedules::Schedule, at: i64) -> Option<String> {
    time::PreviewLabels::new(&schedule.expression, &schedule.zone)?.local_date(at)
}
// Use the last board refresh for hints. Queueing still checks the live
// lease under the board lock. Prefer an actionable step over its dependents.
fn catch_up_blocker(board: &Board, schedule: u64, cx: &App) -> Option<usize> {
    board
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.schedule == Some(schedule))
        .filter_map(|(i, item)| {
            let rank = match item.phase {
                Phase::Review => 0,
                Phase::Running => 1,
                Phase::Queued if board.ready(item) => 2,
                Phase::Queued => 4,
                _ if board.attempt_locked(item) || held_by_terminal(item, cx) => 3,
                _ => return None,
            };
            Some((rank, i))
        })
        .min()
        .map(|(_, i)| i)
}

fn missed_panel(
    board: &Board,
    schedule: &tasks::schedules::Schedule,
    at: i64,
    show_review: bool,
    cx: &Cx,
) -> Div {
    let full = schedule.missed_for_space(at);
    let mut card = panel()
        .p_4()
        .gap_2()
        .child(
            row()
                .child(
                    badge(
                        if full {
                            "Skipped · Board full"
                        } else {
                            "Missed run"
                        },
                        color::warning(),
                    )
                    .mr_2(),
                )
                .child(muted(schedule.zone.clone()))
                .child(muted(step_count(schedule)).ml_auto()),
        )
        .child(
            row()
                .child(title(time::display(&schedule.zone, at)).text_base())
                .when(show_review, |r| {
                    r.child(
                        action("m", "Review steps", cx)
                            .ml_auto()
                            .debug_selector(|| "review-missed".into()),
                    )
                }),
        )
        .when_some(schedule_local(schedule, at), |d, date| d.child(muted(date)));
    let needed = schedule.flow.steps.len();
    let available = board.free_task_slots();
    if full || available < needed {
        let missing = needed.saturating_sub(available);
        let instruction = match missing {
            0 => "Enough task slots are open. Queueing also checks storage and previous runs."
                .to_owned(),
            1 => "Free one more slot in Tasks, then refresh. No steps were queued.".to_owned(),
            n => format!("Free {n} more slots in Tasks, then refresh. No steps were queued."),
        };
        card = card.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .p_3()
                .rounded_md()
                .bg(color::background())
                .debug_selector(|| "schedule-capacity".into())
                .child(
                    title(format!(
                        "Task slots · {available} available · {needed} needed"
                    ))
                    .text_sm(),
                )
                .child(muted(instruction)),
        );
    }
    if !can_resolve_missed(schedule, cx) {
        return card.child(muted("Wait for automatic approval to end or revoke it in Schedules before resolving this run."));
    }
    if let Some(index) = catch_up_blocker(board, schedule.id, cx) {
        let item = &board.items[index];
        let reason = match item.phase {
            Phase::Review => "needs review",
            Phase::Running => "is still in progress",
            Phase::Queued => "is still queued",
            _ => "still has an open terminal or locked attempt",
        };
        return card
            .child(muted(format!(
                "Task #{} {reason}. Finish the run, then refresh.",
                item.id
            )))
            .child(
                row()
                    .mt_1()
                    .child(
                        action("b", format!("Open task #{}", item.id), cx)
                            .mr_2()
                            .debug_selector(|| "missed-blocker".into()),
                    )
                    .child(action("d", "Dismiss", cx)),
            );
    }
    if available < needed {
        return card.child(
            row()
                .mt_1()
                .child(action("b", "View tasks", cx).mr_2())
                .child(action("d", "Dismiss", cx)),
        );
    }
    card.when_some(starting_steps(schedule), |d, first| {
        d.child(div().text_sm().text_color(color::foreground()).child(first))
    })
    .child(muted(
        "Queue one copy for manual launch. Other missed times stay skipped.",
    ))
    .child(
        row()
            .mt_1()
            .child(primary(action("c", "Catch up", cx)).py_1().mr_2())
            .child(action("d", "Dismiss", cx)),
    )
}

fn can_assign(s: &tasks::schedules::Schedule) -> bool {
    s.owner.pinned()
        || (cfg!(any(target_os = "macos", target_os = "linux"))
            && !s.needs_review
            && s.next.is_some())
}
fn action(key: &'static str, label: impl Into<SharedString>, cx: &Cx) -> Stateful<Div> {
    button(
        SharedString::from(format!("schedule-{key}")),
        label,
        false,
        cx,
        move |r, w, cx| {
            r.task_key(key, w, cx);
        },
    )
    .child(
        crate::keycap::cap(match key {
            "escape" => "Esc".into(),
            "enter" => "Enter".into(),
            "delete" => "Del".into(),
            "up" => "↑".into(),
            "left" => "←".into(),
            "right" => "→".into(),
            "down" => "↓".into(),
            _ => key.to_uppercase(),
        })
        .when(matches!(key, "n" | "r"), |cap| {
            cap.debug_selector(move || format!("schedule-cap-{key}"))
        }),
    )
}
fn calendar_note(panel: Div, labels: &Option<time::PreviewLabels>) -> Div {
    panel.when(labels.as_ref().is_some_and(|l| l.either_day), |d| {
        d.child(muted("A match on either the day of the month or the weekday queues a run. Matching both queues it once.").text_color(color::warning()))
    })
}
fn run_date(zone: &str, at: i64, labels: &Option<time::PreviewLabels>, first: bool) -> Div {
    let mut d = div().flex().flex_col().flex_1().min_w_0().child(
        div()
            .text_sm()
            .text_color(if first {
                color::foreground()
            } else {
                color::muted()
            })
            .child(time::display(zone, at)),
    );
    if first {
        d = d.debug_selector(|| "schedule-run-date".into());
    }
    if let Some(labels) = labels {
        if let Some(local) = labels.local_date(at) {
            d = d.child(muted(local).text_xs());
        }
        if labels.repeated(at) {
            d = d.child(
                muted("Repeated minute · Runs only the first time")
                    .text_xs()
                    .text_color(color::warning()),
            );
        }
    }
    d
}
fn times(expr: &str, zone: &str, runs: &[i64], automatic: &[i64]) -> Div {
    let mut d = panel()
        .gap_2()
        .child(title("Upcoming runs").text_base())
        .child(muted(zone.to_string()));
    let labels = time::PreviewLabels::new(expr, zone);
    d = calendar_note(d, &labels);
    for (i, at) in runs.iter().enumerate() {
        let auto = automatic.contains(at);
        d = d.child(
            row().child(run_date(zone, *at, &labels, i == 0)).child(
                badge(
                    if auto { "Auto-start" } else { "Queue only" },
                    if auto {
                        color::accent()
                    } else {
                        color::muted()
                    },
                )
                .ml_auto(),
            ),
        );
    }
    d
}
struct ApprovedStep {
    index: usize,
    model: String,
    base: String,
    commit: String,
    destination: PathBuf,
}
fn steps(flow: &Workflow, approved: &[ApprovedStep]) -> Div {
    let mut d = div().flex().flex_col().gap_2();
    for (index, step) in flow.steps.iter().enumerate() {
        let spec = &step.spec;
        let plan = approved.iter().find(|p| p.index == index);
        let checkout = if plan.is_some() {
            "Auto-start · New worktree".into()
        } else if spec.isolated {
            format!("New worktree from {} at launch", spec.base_label())
        } else {
            "Existing checkout at launch".into()
        };
        let model = plan
            .map(|p| p.model.as_str())
            .filter(|m| !m.is_empty())
            .unwrap_or("Provider default");
        d = d.child(
            panel()
                .child(
                    row()
                        .child(title(spec.workspace.clone()).text_base().mr_2())
                        .child(badge(
                            if spec.provider == 0 {
                                "Codex"
                            } else {
                                "Claude Code"
                            },
                            color::accent(),
                        )),
                )
                .child(muted(format!(
                    "Step #{} · {checkout}{}",
                    step.id,
                    if spec.split && plan.is_none() {
                        " · Shell split"
                    } else {
                        ""
                    }
                )))
                .child(muted(format!("Model · {model}")))
                .child(muted(spec.directory.display().to_string()).font_family(FONT_FAMILY))
                .when_some(plan, |d, target| {
                    d.child(
                        muted(format!(
                            "{} · {}",
                            if spec.review_source.is_some() {
                                "Reviewed commit"
                            } else {
                                &target.base
                            },
                            target.commit
                        ))
                        .font_family(FONT_FAMILY),
                    )
                    .child(muted(format!(
                        "Worktree · {}",
                        target.destination.display()
                    )))
                })
                .when(!step.requires.is_empty(), |d| {
                    d.child(muted(format!(
                        "Requires {}",
                        step.requires
                            .iter()
                            .map(|id| format!("step #{id}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )))
                })
                .child(
                    div()
                        .text_sm()
                        .pt_2()
                        .border_t_1()
                        .border_color(color::border())
                        .child(spec.task.clone()),
                ),
        );
    }
    d
}
fn schedule_status(entry: &tasks::schedules::Schedule) -> (&'static str, Rgba) {
    if entry.needs_review {
        ("Check timing", color::warning())
    } else if !entry.on_host() {
        (entry.host_label(), color::warning())
    } else if let Some(at) = entry.missed.filter(|_| !entry.paused) {
        (
            if entry.missed_for_space(at) {
                "Board full"
            } else {
                "Missed run"
            },
            color::warning(),
        )
    } else if entry.paused {
        ("Paused", color::muted())
    } else if entry.next.is_none() {
        ("Finished", color::muted())
    } else {
        ("Scheduled", color::success())
    }
}
pub(super) fn view(t: &Tools, s: &Panel, width: f32, cx: &Cx) -> Div {
    let board = &t.tasks.board;
    let mut body = div()
        .debug_selector(|| "agent-schedules-panel".into())
        .w_full()
        .max_w(px(920.))
        .mx_auto()
        .flex()
        .flex_col()
        .gap_3();
    #[cfg(unix)]
    if let Some(review) = &s.launch {
        if let Some(page) = s.inputs {
            return body.child(review.checked_files(page, cx));
        }
        return body.child(launch::editor(t, review, cx));
    }
    if let Some(test) = &s.trial {
        return trial::view(body, t, &board.schedules[s.index], test, cx);
    }
    if let Some(c) = s.runs.as_ref() {
        return body.child(runs::view(t, s, c, width, cx));
    }
    let bar = row().child(
        action(
            "escape",
            if s.draft.as_ref().is_some_and(|d| d.existing.is_some()) {
                "‹ Edit timing"
            } else if s.draft.is_some() {
                "‹ Back"
            } else {
                "‹ Tasks"
            },
            cx,
        )
        .mr_2(),
    );
    if let Some(d) = &s.draft {
        let count = board.items.len() + board.workflows.len();
        let src = source(board, d.source);
        let Ok(flow) = src.snapshot(board) else {
            return body
                .child(bar)
                .child(muted("Cannot load this task. Refresh Tasks."));
        };
        let kind = match src {
            Source::Task(id) => format!("Task #{id}"),
            Source::Workflow(_) => "Workflow".into(),
        };
        if let Some(id) = d.existing {
            let Some(saved) = board.schedules.iter().find(|v| v.id == id) else {
                return body
                    .child(bar)
                    .child(muted("Schedule removed. Go back and preview again."));
            };
            let (state, tint) = schedule_status(saved);
            let mut card = panel()
                .p_4()
                .gap_3()
                .child(
                    row()
                        .child(title(saved.flow.name.clone()).text_base().mr_2())
                        .child(badge(state, tint)),
                )
                .child(muted(
                    "The saved steps, prompts and timing match. No second schedule was created.",
                ))
                .child(
                    row()
                        .child(muted("Saved timing").w(px(104.)).flex_none())
                        .child(
                            div()
                                .font_family(FONT_FAMILY)
                                .text_sm()
                                .child(saved.expression.clone()),
                        )
                        .child(muted(saved.zone.clone()).ml_2()),
                );
            if !saved.paused
                && !saved.needs_review
                && let Some(at) = saved.next
            {
                let labels = time::PreviewLabels::new(&saved.expression, &saved.zone);
                card = card.child(
                    row()
                        .child(muted("Next run").w(px(104.)).flex_none())
                        .child(run_date(&saved.zone, at, &labels, true)),
                );
            }
            return body
                .max_w(px(680.))
                .child(bar.child(title("Already scheduled")))
                .child(
                    card.child(
                        row()
                            .pt_3()
                            .border_t_1()
                            .border_color(color::border())
                            .child(
                                primary(action("enter", "View schedule", cx))
                                    .py_1()
                                    .ml_auto(),
                            ),
                    ),
                );
        }
        if !d.preview.is_empty() {
            return body
                .child(
                    bar.child(title("Review schedule")).child(
                        primary(action("enter", "Save schedule", cx))
                            .py_1()
                            .ml_auto(),
                    ),
                )
                .child(muted(format!(
                    "{} · {} · Queue for manual launch",
                    flow.name,
                    t.value(0, cx)
                )))
                .child(times(&t.value(0,cx), &t.value(1, cx), &d.preview, &[]))
                .child(muted("Saving queues work only. Manual launches use the checkout or Git reference at launch time. Auto-start requires separate approval."))
                .child(steps(&flow, &[]));
        }
        let expr = t.value(0, cx);
        let mut presets = row();
        for (i, (label, value)) in PRESETS.iter().enumerate() {
            presets = presets.child(
                button(
                    ("schedule-preset", i),
                    *label,
                    expr == *value,
                    cx,
                    move |r, w, cx| {
                        r.task_key(&format!("{}", i + 1), w, cx);
                    },
                )
                .child(crate::keycap::cap((i + 1).to_string())),
            );
        }
        let source_controls = row()
            .child(title("Source").text_base())
            .child(muted(format!("{} of {count}", d.source + 1)).ml_2())
            .when(count > 1, |r| {
                r.child(action("up", "Previous", cx).ml_auto().mr_2())
                    .child(action("down", "Next", cx))
            });
        let source_card = panel()
            .p_4()
            .gap_3()
            .child(source_controls)
            .child(
                row()
                    .child(badge(kind, color::accent()).mr_2())
                    .child(title(flow.name.clone()).text_base()),
            )
            .child(muted(match flow.steps.len() {
                1 => "1 step".to_owned(),
                n => format!("{n} steps including prerequisites"),
            }));
        let inputs = row()
            .child(field(t, 0, "Cron or YYYY-MM-DD HH:MM").min_w(px(200.)))
            .child(field(t, 1, "Time zone").min_w(px(170.)));
        let timing = panel().p_4().gap_3()
            .child(title("When to queue").text_base())
            .child(presets)
            .child(inputs)
            .child(muted("Cron fields · Minute, hour, day, month, weekday. Use an IANA zone such as America/Chicago."));
        let preview = primary(action("enter", "Preview", cx)).py_1().ml_auto();
        return body
            .child(bar.child(title("New schedule")).child(preview))
            .child(source_card)
            .child(timing)
            .child(muted(
                "Keep rmux running to queue tasks locally. Each run waits for you to launch it.",
            ));
    }
    body = body.child(
        bar.child(title("Schedules")).child(
            row()
                .ml_auto()
                .when(
                    !board.items.is_empty() || !board.workflows.is_empty(),
                    |r| {
                        r.child(
                            primary(action("n", "+ New schedule", cx))
                                .debug_selector(|| "schedule-new".into()),
                        )
                    },
                )
                .child(action("r", "Refresh", cx).debug_selector(|| "schedule-refresh".into())),
        ),
    );
    #[cfg(unix)]
    let invalidated = launch::stale_notice(t.tasks.schedule_generation, cx);
    #[cfg(not(unix))]
    let invalidated: Option<(u64, &str)> = None;
    let stale =
        invalidated.filter(|(id, _)| board.schedules.get(s.index).is_some_and(|v| v.id == *id));
    if stale.is_none() {
        body = super::schedule_notice(body, &t.tasks, cx);
    }
    if board.schedules.is_empty() {
        return body.child(panel().p_5().child(title("Queue work on a schedule")).child(muted("Choose a saved task or workflow. Review each run in Tasks before launching it.")).when(board.items.is_empty()&&board.workflows.is_empty(),|d|d.child(muted("Save a task on the board first."))));
    }
    let mut list = div()
        .id("schedule-list")
        .track_scroll(&s.scroll)
        .overflow_y_scroll()
        .max_h(px(if width < 670. { 168. } else { 480. }))
        .flex()
        .flex_col()
        .gap_2()
        .when(width >= 670., |d| d.w(px(242.)).flex_none());
    for (i, entry) in board.schedules.iter().enumerate() {
        let (label, tint) = if invalidated.is_some_and(|(id, _)| id == entry.id) {
            ("Refresh needed", color::warning())
        } else {
            schedule_status(entry)
        };
        list = list.child(
            button(("schedule-row", i), "", i == s.index, cx, move |r, _, _| {
                if let Some(v) = &mut r.tool().tasks.schedules {
                    v.index = i;
                    v.page_scroll.set_offset(Default::default());
                }
            })
            .flex_col()
            .items_start()
            .flex_none()
            .p_3()
            .child(badge(label, tint))
            .child(
                title(entry.flow.name.clone())
                    .w_full()
                    .truncate()
                    .text_base(),
            )
            .child(muted(entry.expression.clone()).font_family(FONT_FAMILY)),
        );
    }
    let current = &board.schedules[s.index];
    let layout = |detail: Div| {
        body.child(
            div()
                .flex()
                .items_start()
                .gap_3()
                .when(width < 670., |d| d.flex_col())
                .child(list.when(width < 670., |d| d.w_full()))
                .child(detail.when(width < 670., |d| d.w_full().flex_none())),
        )
    };
    if let Some((_, note)) = stale {
        return layout(
            panel()
                .flex_1()
                .p_4()
                .gap_3()
                .debug_selector(|| "schedule-approval-ended".into())
                .child(title(current.flow.name.clone()).text_base())
                .child(
                    div()
                        .text_sm()
                        .text_color(color::warning())
                        .child(note.to_owned()),
                )
                .child(
                    row()
                        .child(crate::keycap::cap("R"))
                        .child(muted("Refresh to check the latest schedule and host.")),
                ),
        );
    }
    #[cfg(unix)]
    let outdated = launch::outdated(current, cx);
    #[cfg(not(unix))]
    let outdated = false;
    #[cfg(unix)]
    let pending = launch::pending_task(current, cx);
    #[cfg(not(unix))]
    let pending: Option<u64> = None;
    let resume = (current.paused && current.on_host() && !current.needs_review)
        .then(|| current.resume_at(time::now()));
    let mut detail = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap_3()
        .child(
            row()
                .child(title(current.flow.name.clone()))
                .child(muted(current.host_label()).ml_2())
                .when(can_assign(current), |d| {
                    d.child(
                        action(
                            "o",
                            if current.owner.pinned() {
                                "Release host"
                            } else {
                                "Assign host"
                            },
                            cx,
                        )
                        .ml_auto(),
                    )
                }),
        )
        .child(
            row()
                .when(
                    current.on_host()
                        && !current.needs_review
                        && current.next.is_some()
                        && !matches!(resume, Some(Err(_))),
                    |r| {
                        r.child(action(
                            "p",
                            if current.paused { "Resume" } else { "Pause" },
                            cx,
                        ))
                    },
                )
                .when(
                    pending.is_some()
                        || !outdated
                            && board
                                .items
                                .iter()
                                .any(|item| item.schedule == Some(current.id)),
                    |r| {
                        r.child(action(
                            "enter",
                            if pending.is_some() {
                                "View active step"
                            } else {
                                "View task"
                            },
                            cx,
                        ))
                    },
                )
                .when(trial::available(current), |r| {
                    r.child(action("t", "Test schedule", cx))
                })
                .child(action("delete", "Delete", cx)),
        );
    if let Some(at) = current.missed
        && current.on_host()
        && !current.needs_review
    {
        detail = detail.child(missed_panel(
            board,
            current,
            at,
            current.missed_index().is_some(),
            cx,
        ));
    }
    if current.owner.released() {
        detail = detail.child(
            muted("Paused · Assign a computer, then resume to queue future runs.")
                .text_color(color::warning()),
        );
    } else if !current.on_host() {
        detail = detail.child(
            muted("Only the assigned computer can queue or launch this schedule.")
                .text_color(color::warning()),
        );
    }
    #[cfg(unix)]
    {
        detail = launch::controls(detail, current, cx);
    }
    if current.needs_review {
        detail = detail.child(muted("The saved time no longer matches the time zone. Delete and recreate this schedule to review new dates.").text_color(color::warning()));
    } else if let Some(result) = resume {
        let labels = time::PreviewLabels::new(&current.expression, &current.zone);
        let card = panel()
            .gap_2()
            .child(title("Next run if resumed").text_base())
            .child(muted(current.zone.clone()));
        detail = detail.child(match result {
            Ok(at) => card
                .child(
                    row()
                        .child(run_date(&current.zone, at, &labels, true))
                        .child(badge("Queue only", color::muted()).ml_auto()),
                )
                .child(muted("Runs skipped during the pause won’t be queued.").text_xs()),
            Err(e) => card.child(muted(e.to_string()).text_color(color::warning())),
        });
    } else if !outdated
        && !current.paused
        && let Some(next) = current.next
        && let Ok(preview) = time::Timing::parse(&current.expression, &current.zone)
            .and_then(|plan| plan.preview(next - 1))
    {
        #[cfg(unix)]
        let dates = launch::approved_dates(current, cx);
        #[cfg(not(unix))]
        let dates = &[];
        detail = detail.child(times(&current.expression, &current.zone, &preview, dates));
    } else {
        detail = detail.child(muted(current.zone.clone()));
    }
    if !current.history.is_empty() {
        let mut history = panel().child(
            row()
                .child(title("Run history").text_base())
                .child(action("h", "Open history", cx).ml_auto()),
        );
        let tasks = |id: u64| match current.flow.steps.len() {
            1 => format!("Task #{id}"),
            n => format!("Tasks #{id}–#{}", id + n as u64 - 1),
        };
        let progress = |id: u64| {
            let phases = (id..id + current.flow.steps.len() as u64)
                .filter_map(|n| board.get(n))
                .filter(|item| item.schedule == Some(current.id))
                .map(|item| (item.phase, item.setup_pending))
                .collect::<Vec<_>>();
            if phases.is_empty() {
                return "Removed";
            }
            for (phase, label) in [
                (Phase::Failed, "Failed"),
                (Phase::Running, "Dispatched"),
                (Phase::Review, "Review"),
                (Phase::Cancelled, "Cancelled"),
                (Phase::Queued, "Queued"),
            ] {
                if phase == Phase::Running && phases.contains(&(Phase::Running, true)) {
                    return "Preparing";
                }
                if phases.iter().any(|(state, _)| *state == phase) {
                    return label;
                }
            }
            if phases.len() == current.flow.steps.len() {
                "Done"
            } else {
                "Partially removed"
            }
        };
        for (i, event) in current.history.iter().take(3).enumerate() {
            let note = match event.outcome {
                Outcome::Queued(id) => format!("{} · {}", progress(id), tasks(id)),
                Outcome::CaughtUp(id) => format!("Caught up · {} · {}", progress(id), tasks(id)),
                Outcome::BlockedBy(id, _) => format!("Skipped · Blocked by task #{id}"),
                Outcome::Overlap => "Skipped · Previous run still open".into(),
                Outcome::Full => "Skipped · Board full".into(),
                Outcome::Missed => "Missed · Outside run minute".into(),
            };
            history = history.child(
                row()
                    .child(muted(time::display(&current.zone, event.at)).mr_2())
                    .child(div().text_sm().child(note))
                    .child(runs::link(i, current, cx).ml_auto()),
            );
        }
        detail = detail.child(history);
    }
    #[cfg(unix)]
    let approved = launch::approved_steps(current, cx);
    #[cfg(not(unix))]
    let approved = &[];
    if !outdated {
        detail = detail.child(steps(&current.flow, approved));
    }
    layout(detail)
}

#[cfg(all(test, unix, feature = "ui-tests"))]
mod tests {
    use super::{Change, Preferences, Spec, tasks};
    use crate::{
        preferences::AppearanceBaseline,
        window_view::agent_ui_tests::{setup, workspace},
    };
    #[gpui::test]
    fn agent_schedule_keyboard_create_pause_and_delete(cx: &mut gpui::TestAppContext) {
        setup(cx);
        let dir = tempfile::tempdir().unwrap();
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let path = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
            tasks::path(cx).unwrap()
        });
        tasks::change(
            &path,
            Change::Add(Spec {
                review_source: None,
                workspace: "Morning checks".into(),
                directory: dir.path().to_path_buf(),
                provider: 0,
                task: "Check failures\n".repeat(65),
                isolated: false,
                base: "HEAD".into(),
                branch: String::new(),
                split: false,
            }),
        )
        .unwrap();
        let h = cx.add_window(workspace);
        let keys = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        keys(cx, "ctrl-alt-a b");
        keys(cx, "l");
        let mut visual = gpui::VisualTestContext::from_window(h.into(), cx);
        for width in [1150., 740.] {
            cx.simulate_window_resize(h.into(), gpui::size(gpui::px(width), gpui::px(820.)));
            cx.run_until_parked();
            let new = visual.debug_bounds("schedule-new").unwrap();
            let refresh = visual.debug_bounds("schedule-refresh").unwrap();
            let n = visual.debug_bounds("schedule-cap-n").unwrap();
            let r = visual.debug_bounds("schedule-cap-r").unwrap();
            assert_eq!(new.top(), refresh.top());
            assert_eq!(new.bottom(), refresh.bottom());
            assert_eq!(n.top(), r.top());
            assert_eq!(new.right() - n.right(), refresh.right() - r.right());
            assert_eq!(refresh.left() - new.right(), gpui::px(8.));
        }
        keys(cx, "n 2 tab");
        h.update(cx, |r, w, cx| {
            assert!(r.tool().fields[0].read(cx).focus.is_focused(w));
            r.tool().fields[0].update(cx, |f, cx| f.replace_draft("0 9 * * 1-5", cx));
        })
        .unwrap();
        keys(cx, "tab tab enter");
        h.update(cx, |r, _, _| {
            assert_eq!(
                r.tool()
                    .tasks
                    .schedules
                    .as_ref()
                    .unwrap()
                    .draft
                    .as_ref()
                    .unwrap()
                    .preview
                    .len(),
                3
            )
        })
        .unwrap();
        cx.simulate_window_resize(h.into(), gpui::size(gpui::px(720.), gpui::px(640.)));
        cx.run_until_parked();
        let date = gpui::VisualTestContext::from_window(h.into(), cx)
            .debug_bounds("schedule-run-date")
            .unwrap();
        assert!(date.size.width > gpui::px(200.), "{date:?}");
        keys(cx, "pagedown");
        h.update(cx, |r, _, _| {
            assert!(r.tool().tasks.review_scroll().unwrap().offset().y < gpui::px(0.));
        })
        .unwrap();
        keys(cx, "end");
        h.update(cx, |r, _, _| {
            let scroll = r.tool().tasks.review_scroll().unwrap();
            assert_eq!(scroll.offset().y, -scroll.max_offset().height);
        })
        .unwrap();
        keys(cx, "home");
        h.update(cx, |r, _, _| {
            assert_eq!(
                r.tool().tasks.review_scroll().unwrap().offset().y,
                gpui::px(0.)
            );
        })
        .unwrap();
        keys(cx, "enter");
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert!(tasks::load(&path).unwrap().schedules.is_empty());
        for (key, verb) in [
            ("enter", "Save schedule"),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            ("o", "Assign this computer"),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            ("o", "Release host"),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            ("o", "Assign this computer"),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            ("p", "Resume"),
            ("p", "Pause"),
            ("p", "Resume"),
            ("delete", "Delete schedule"),
        ] {
            keys(cx, key);
            if verb == "Resume" {
                let paused = tasks::load(&path).unwrap().schedules.remove(0);
                let at = paused.resume_at(super::time::now()).unwrap();
                let detail = cx.pending_prompt().unwrap().1;
                assert!(detail.contains(&super::time::display(&paused.zone, at)));
                assert!(detail.contains(&paused.zone));
            }
            cx.simulate_prompt_answer(verb);
            cx.run_until_parked();
            let b = tasks::load(&path).unwrap();
            assert_eq!(b.items.len(), 1);
            if verb == "Save schedule" {
                keys(cx, "n tab");
                h.update(cx, |r, _, cx| {
                    r.tool().fields[0]
                        .update(cx, |f, cx| f.replace_draft("00 09 * * 1,2,3,4,5", cx));
                })
                .unwrap();
                keys(cx, "tab tab enter");
                h.update(cx, |r, _, _| {
                    let draft = r
                        .tool()
                        .tasks
                        .schedules
                        .as_ref()
                        .unwrap()
                        .draft
                        .as_ref()
                        .unwrap();
                    assert_eq!(draft.existing, Some(b.schedules[0].id));
                })
                .unwrap();
                keys(cx, "escape 2 enter");
                h.update(cx, |r, _, _| {
                    let draft = r
                        .tool()
                        .tasks
                        .schedules
                        .as_ref()
                        .unwrap()
                        .draft
                        .as_ref()
                        .unwrap();
                    assert!(draft.existing.is_none());
                })
                .unwrap();
                keys(cx, "escape 1 enter enter");
                assert!(cx.pending_prompt().is_none());
                h.update(cx, |r, _, _| {
                    assert!(r.tool().tasks.schedules.as_ref().unwrap().draft.is_none())
                })
                .unwrap();
                assert_eq!(tasks::load(&path).unwrap().schedules, b.schedules);
            }
            if key == "delete" {
                assert!(b.schedules.is_empty());
            } else {
                let schedule = &b.schedules[0];
                match verb {
                    "Assign this computer" => {
                        assert!(schedule.owner.pinned() && schedule.on_host())
                    }
                    "Release host" => assert!(schedule.paused && schedule.owner.released()),
                    _ => assert_eq!(schedule.paused, verb == "Pause"),
                }
            }
        }
        keys(cx, "escape");
        h.update(cx, |r, _, _| assert!(r.tool().tasks.schedules.is_none()))
            .unwrap();
    }
}
