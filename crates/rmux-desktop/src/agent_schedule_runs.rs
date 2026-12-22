//! Occurrences are identified by the saved event, never by a position alone.
use super::*;
use tasks::schedules::{Event, Schedule};

#[derive(Default)]
pub(super) struct Cursor {
    pub(super) event: usize,
    step: usize,
    scroll: ScrollHandle,
    pub(super) page: ScrollHandle,
}
impl Cursor {
    fn open(board: &Board, schedule: &Schedule, event: usize) -> Self {
        let run = &schedule.history[event];
        let step = (0..schedule.flow.steps.len())
            .filter_map(|i| step_item(board, schedule, run, i).map(|item| (i, item)))
            .min_by_key(|(_, item)| match item.phase {
                Phase::Failed => 0,
                Phase::Running if board.needs_result_check(item) => 1,
                Phase::Review => 2,
                Phase::Queued if board.ready(item) => 3,
                Phase::Running => 4,
                Phase::Cancelled => 5,
                Phase::Queued => 6,
                Phase::Done => 7,
            })
            .map_or(0, |(i, _)| i);
        Self::at(event, step)
    }
    pub(super) fn selected<'a>(&self, board: &'a Board, schedule: &Schedule) -> Option<&'a Item> {
        step_item(
            board,
            schedule,
            schedule.history.get(self.event)?,
            self.step,
        )
    }
    fn at(event: usize, step: usize) -> Self {
        let cursor = Self {
            event,
            step,
            ..Self::default()
        };
        cursor.scroll.scroll_to_item(step);
        cursor
    }
}
pub(crate) struct Bookmark {
    schedule: u64,
    event: Event,
    step: usize,
}
impl Panel {
    pub(super) fn selected_miss(&self, schedule: &Schedule, cx: &App) -> bool {
        can_resolve_missed(schedule, cx)
            && self.runs.as_ref().is_none_or(|cursor| {
                schedule.history.get(cursor.event).is_some_and(|event| {
                    matches!(event.outcome, Outcome::Missed | Outcome::Full)
                        && Some(event.at) == schedule.missed
                })
            })
    }

    pub(in super::super) fn bookmark(&self, board: &Board) -> Option<Bookmark> {
        let cursor = self.runs.as_ref()?;
        let schedule = board.schedules.get(self.index)?;
        Some(Bookmark {
            schedule: schedule.id,
            event: schedule.history.get(cursor.event)?.clone(),
            step: cursor.step,
        })
    }
    pub(in super::super) fn restore(board: &Board, bookmark: Bookmark) -> Option<Self> {
        let index = board
            .schedules
            .iter()
            .position(|s| s.id == bookmark.schedule)?;
        let schedule = &board.schedules[index];
        let event = schedule.history.iter().position(|e| e == &bookmark.event)?;
        let mut panel = Self::at(index);
        panel.runs = Some(Cursor::at(event, bookmark.step));
        Some(panel)
    }
}

pub(super) fn first(event: &Event) -> Option<u64> {
    match event.outcome {
        Outcome::Queued(id) | Outcome::CaughtUp(id) => Some(id),
        _ => None,
    }
}
// A blocker belongs to a different occurrence. Keep it out of step
// selection and retry, even if the original task has since failed.
pub(super) fn blocker<'a>(board: &'a Board, schedule: &Schedule, event: usize) -> Option<&'a Item> {
    let Outcome::BlockedBy(id, _) = schedule.history.get(event)?.outcome else {
        return None;
    };
    board
        .get(id)
        .filter(|item| item.schedule == Some(schedule.id))
}

fn step_item<'a>(
    board: &'a Board,
    schedule: &Schedule,
    event: &Event,
    step: usize,
) -> Option<&'a Item> {
    schedule.flow.steps.get(step)?;
    board
        .get(first(event)?.checked_add(step as u64)?)
        .filter(|x| x.schedule == Some(schedule.id))
}

impl Root {
    pub(super) fn run_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) -> bool {
        let t = self.tool();
        let state = &mut t.tasks;
        let Some(s) = state.schedules.as_mut() else {
            return false;
        };
        let Some(current) = state.board.schedules.get(s.index) else {
            return false;
        };
        if current.history.is_empty() {
            return false;
        }
        if key == "m"
            && current.on_host()
            && !current.needs_review
            && let Some(index) = current.missed_index()
        {
            s.runs = Some(Cursor::open(&state.board, current, index));
            return true;
        }
        if key == "h" && s.runs.is_none() {
            s.runs = Some(Cursor::open(&state.board, current, 0));
            return true;
        }
        let Some(c) = s.runs.as_mut() else {
            return false;
        };
        let event = &current.history[c.event];
        match key {
            "escape" | "h" => s.runs = None,
            "r" => self.task_request(None, w, cx),
            "left" | "right" => {
                let event = if key == "left" {
                    c.event.saturating_sub(1)
                } else {
                    (c.event + 1).min(current.history.len() - 1)
                };
                if event != c.event {
                    *c = Cursor::open(&state.board, current, event);
                }
            }
            "up" | "down" if first(event).is_some() => {
                let old = c.step;
                c.step = if key == "up" {
                    c.step.saturating_sub(1)
                } else {
                    (c.step + 1).min(current.flow.steps.len() - 1)
                };
                if old != c.step {
                    c.page.set_offset(Default::default());
                }
                c.scroll.scroll_to_item(c.step);
            }
            "q" => {
                if let Some(item) = c.selected(&state.board, current)
                    && can_requeue(&state.board, item, cx)
                {
                    let item = item.clone();
                    self.task_edit(item, Action::Retry, w, cx);
                }
            }
            "enter" | "j" | "v" | "g" => {
                let Some(item) = step_item(&state.board, current, event, c.step)
                    .or_else(|| blocker(&state.board, current, c.event))
                    .cloned()
                else {
                    t.message = "No task available for this step.".into();
                    return true;
                };
                if key == "enter" {
                    if let Some(i) = state.board.items.iter().position(|x| x.id == item.id) {
                        state.selected = i;
                        state.scroll.scroll_to_item(i);
                        state.schedules = None;
                    }
                } else {
                    self.open_task_link(&item, key, w, cx);
                }
            }
            _ => return false,
        }
        true
    }
}

pub(super) fn can_requeue(board: &Board, item: &Item, cx: &App) -> bool {
    matches!(item.phase, Phase::Failed | Phase::Cancelled)
        && board.host_allows(item)
        && !board.attempt_locked(item)
        && !held_by_terminal(item, cx)
}
pub(super) fn link(i: usize, schedule: &Schedule, cx: &Cx) -> Stateful<Div> {
    let id = schedule.id;
    let event = schedule.history[i].clone();
    button(
        ("run-details", i),
        "Details",
        false,
        cx,
        move |root, _, cx| {
            let state = &mut root.tool().tasks;
            if let Some(s) = &mut state.schedules
                && let Some(schedule) = state.board.schedules.get(s.index)
                && schedule.id == id
                && let Some(index) = schedule.history.iter().position(|e| e == &event)
            {
                s.runs = Some(Cursor::open(&state.board, schedule, index));
                cx.notify();
            }
        },
    )
}
pub(super) fn view(t: &Tools, s: &Panel, c: &Cursor, width: f32, cx: &Cx) -> Div {
    let board = &t.tasks.board;
    let current = &board.schedules[s.index];
    let event = &current.history[c.event];
    let mut body = div().flex().flex_col().gap_3().w_full().child(
        row()
            .child(action("escape", "‹ Schedules", cx).mr_2())
            .child(title("Run history"))
            .child(action("r", "Refresh", cx).ml_auto()),
    );
    body = super::super::schedule_notice(body, &t.tasks, cx);
    let mut nav = row().child(muted(format!(
        "{} of {}",
        c.event + 1,
        current.history.len()
    )));
    if c.event > 0 {
        nav = nav.child(action("left", "Newer", cx));
    }
    if c.event + 1 < current.history.len() {
        nav = nav.child(action("right", "Older", cx));
    }
    let recover = matches!(event.outcome, Outcome::Missed | Outcome::Full)
        && current.missed == Some(event.at)
        && current.on_host()
        && !current.needs_review;
    body = body.child(
        panel()
            .child(
                row()
                    .child(title(current.flow.name.clone()).mr_2())
                    .when(current.history.len() > 1, |r| r.child(nav.ml_auto())),
            )
            .when(!recover, |d| {
                d.child(muted(format!(
                    "{} · {}",
                    time::display(&current.zone, event.at),
                    current.zone
                )))
            }),
    );
    if recover {
        return body
            .child(missed_panel(board, current, event.at, false, cx))
            .child(steps(&current.flow, &[]).debug_selector(|| "missed-run-steps".into()));
    }
    if let Outcome::BlockedBy(id, phase) = event.outcome {
        let reason = match phase {
            Phase::Queued => format!("Task #{id} was still queued."),
            Phase::Running => format!("Task #{id} was preparing or running."),
            Phase::Review => format!("Task #{id} was awaiting review."),
            _ => format!("rmux could not confirm that the terminal for task #{id} had closed."),
        };
        let notice = panel()
            .p_4()
            .gap_2()
            .debug_selector(|| "schedule-overlap".into())
            .child(badge("Skipped · Previous run still open", color::warning()))
            .child(title(reason).text_base())
            .child(muted("No tasks were created for this occurrence."));
        body = body.child(notice);
        let Some(item) = blocker(board, current, c.event) else {
            return body.child(muted(format!(
                "Task #{id} has been removed from the board."
            )));
        };
        let (label, tint) = phase_label(board, item, blockers(board).contains_key(&id));
        let detail = panel()
            .p_4()
            .gap_3()
            .child(
                row()
                    .child(muted("Current status").mr_2())
                    .child(badge(label, tint))
                    .child(
                        action("enter", "View task", cx)
                            .ml_auto()
                            .debug_selector(|| "schedule-overlap-task".into()),
                    ),
            )
            .child(title(format!("#{} · {}", item.id, item.spec.workspace)));
        return body.child(links::actions(detail, item, None, cx));
    }
    if first(event).is_none() {
        let note = match event.outcome {
            Outcome::Missed | Outcome::Full
                if current
                    .history
                    .iter()
                    .any(|e| e.at == event.at && matches!(e.outcome, Outcome::CaughtUp(_))) =>
            {
                if event.outcome == Outcome::Full {
                    "The board was full. A catch-up copy was queued for manual launch."
                } else {
                    "Missed the scheduled minute. A catch-up copy was queued for manual launch."
                }
            }
            Outcome::Missed => "Missed the scheduled minute. No catch-up is available here.",
            Outcome::Overlap => {
                "Skipped because a previous run still had an open task or terminal."
            }
            Outcome::Full => {
                "The board had insufficient room for all steps. No catch-up is available here."
            }
            _ => unreachable!(),
        };
        return body.child(panel().child(muted(note)));
    }
    let blocked = blockers(board);
    if current.flow.steps.len() > 1 {
        let total = current.flow.steps.len();
        let mut done = 0;
        let mut failed = 0;
        let mut waiting = 0;
        for i in 0..total {
            if let Some(item) = step_item(board, current, event, i) {
                match item.phase {
                    Phase::Done => done += 1,
                    Phase::Failed => failed += 1,
                    Phase::Queued if blocked.contains_key(&item.id) => waiting += 1,
                    _ => {}
                }
            }
        }
        body = body.child(
            row()
                .child(muted(format!("{done} of {total} complete")))
                .when(failed > 0, |r| {
                    r.child(badge(format!("{failed} failed"), color::warning()))
                })
                .when(waiting > 0, |r| {
                    r.child(badge(format!("{waiting} blocked"), color::warning()))
                }),
        );
    }
    let mut list = div()
        .id("schedule-run-steps")
        .track_scroll(&c.scroll)
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_2()
        .max_h(px(if width < 670. { 184. } else { 460. }))
        .when(width >= 670., |d| d.w(px(240.)).flex_none());
    for (i, step) in current.flow.steps.iter().enumerate() {
        let item = step_item(board, current, event, i);
        let (phase, tint) = item
            .map(|item| phase_label(board, item, blocked.contains_key(&item.id)))
            .unwrap_or(("Removed", color::muted()));
        list = list.child(
            button(("run-step", i), "", c.step == i, cx, move |root, _, cx| {
                if let Some(cursor) = root
                    .tool()
                    .tasks
                    .schedules
                    .as_mut()
                    .and_then(|s| s.runs.as_mut())
                {
                    if cursor.step != i {
                        cursor.page.set_offset(Default::default());
                    }
                    cursor.step = i;
                    cx.notify();
                }
            })
            .flex_none()
            .gap_2()
            .when(width >= 670., |d| d.flex_col().items_start().p_3())
            .when(width < 670., |d| d.py_2().px_3())
            .child(
                row()
                    .child(badge(phase, tint).mr_2())
                    .when(width >= 670., |d| d.child(muted(format!("Step {}", i + 1))))
                    .when(width < 670., |d| d.w(px(116.)).flex_none()),
            )
            .child(
                title(item.map_or(&step.spec, |x| &x.spec).workspace.clone())
                    .text_base()
                    .when(width >= 670., |d| d.w_full())
                    .when(width < 670., |d| d.flex_1().min_w_0())
                    .truncate(),
            ),
        );
    }
    let mut detail = panel().flex_1().gap_3().when(width < 670., |d| d.gap_2());
    if let Some(item) = step_item(board, current, event, c.step) {
        let (phase, tint) = phase_label(board, item, blocked.contains_key(&item.id));
        let provider = if item.spec.provider == 0 {
            "Codex"
        } else {
            "Claude Code"
        };
        let info = if item.attempts == 0 {
            format!("{provider} · Task #{}", item.id)
        } else {
            format!("{provider} · Task #{} · Attempt {}", item.id, item.attempts)
        };
        let retired = board.assignment_retired(item);
        detail = detail
            .child(row().child(badge(phase, tint).mr_2()).child(muted(info)))
            .child(title(item.spec.workspace.clone()))
            .when(retired && item.phase != Phase::Done, |d| {
                d.child(retired_host_notice(
                    item.phase,
                    item.setup_incomplete(),
                    board.needs_result_check(item),
                ))
            })
            .when(!retired && board.needs_result_check(item), |d| {
                d.child(result_notice())
            })
            .when_some(
                item.stop_reason()
                    .filter(|_| !retired || !item.setup_incomplete()),
                |d, reason| d.child(scheduled_stop_notice(reason, item.phase != Phase::Failed)),
            );
        let retry = can_requeue(board, item, cx);
        if retry {
            detail = detail.child(muted(
                "Requeue keeps finished work. Launch this step separately from Tasks.",
            ));
        } else if !retired
            && board.host_allows(item)
            && matches!(item.phase, Phase::Failed | Phase::Cancelled)
        {
            detail = detail.child(if held_by_terminal(item, cx) {
                scheduled_notice(
                    "Terminal still open",
                    "Check the last attempt, then close its terminal and refresh before requeuing.",
                )
            } else {
                locked_notice()
            });
        } else if !retired && matches!(item.phase, Phase::Failed | Phase::Cancelled) {
            detail = detail.child(
                muted("Requeue requires the original schedule host assignment.")
                    .text_color(color::warning()),
            );
        }
        detail = detail.child(
            row()
                .flex_wrap()
                .gap_2()
                .child(primary(action("enter", "View task", cx)).py_1())
                .when(retry, |r| {
                    let expected = item.clone();
                    r.child(
                        button("run-requeue", "Requeue", false, cx, move |root, w, cx| {
                            let state = &root.tool().tasks;
                            let selected = state.schedules.as_ref().and_then(|panel| {
                                panel
                                    .runs
                                    .as_ref()?
                                    .selected(&state.board, state.board.schedules.get(panel.index)?)
                            });
                            if selected == Some(&expected) {
                                root.task_key("q", w, cx);
                            }
                        })
                        .debug_selector(|| "run-requeue-ready".into())
                        .child(crate::keycap::cap("Q")),
                    )
                }),
        );
        detail = detail.child(div().text_sm().child(item.spec.task.clone()));
        if item.checkout.is_none() {
            detail = detail.child(muted(item.spec.directory.display().to_string()));
        }
        for id in &item.requires {
            if let Some(dep) = board.get(*id) {
                detail = detail.child(muted(format!(
                    "Requires #{} · {} · {}",
                    id,
                    dep.spec.workspace,
                    phase_label(board, dep, blocked.contains_key(&dep.id)).0
                )));
            }
        }
        detail = links::actions(detail, item, None, cx);
    } else {
        detail = detail.child(muted("This step was removed from Tasks."));
    }
    body.child(
        div()
            .flex()
            .gap_3()
            .items_start()
            .when(width < 670., |d| d.flex_col())
            .child(list.when(width < 670., |d| d.w_full()))
            .child(detail.when(width < 670., |d| d.w_full().flex_none())),
    )
}

#[cfg(all(test, unix, feature = "ui-tests"))]
mod tests {
    use super::{Action, Change, Op, Page, Preferences, Source, Spec, git, tasks, time};
    use crate::{
        preferences::AppearanceBaseline,
        window_view::agent_ui_tests::{setup, workspace},
    };
    #[gpui::test]
    fn agent_schedule_history_retry_one_step(cx: &mut gpui::TestAppContext) {
        use std::{
            fs,
            path::PathBuf,
            process::{Command, Stdio},
            time::Duration,
        };
        use tasks::Run;
        const PEER: &str = "RMUX_TEST_STEP_HOLDER";
        if let Some(file) = std::env::var_os(PEER) {
            let path = PathBuf::from(file);
            let item = tasks::load(&path).unwrap().get(5).unwrap().clone();
            let tree = git::create(&item.spec.directory, "HEAD", &item.spec.branch).unwrap();
            let mut run = Run::start(&path, item.clone(), item.spec).unwrap();
            run.bind_checkout(git::task_checkout(&tree).unwrap())
                .unwrap();
            drop(run.finish_setup().unwrap());
            run.report(Action::Fail).unwrap();
            fs::write(path.with_extension("holding"), []).unwrap();
            // Parent exit also closes this pipe, releasing the attempt.
            std::io::stdin().read_line(&mut String::new()).unwrap();
            return;
        }
        let (dir, repo) = git::fixture().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let path = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
            tasks::path(cx).unwrap()
        });
        for (i, (name, task)) in [
            ("Review checkout", "Find missing checkout coverage."),
            (
                "Add regression tests",
                "Test duplicate submissions after a network timeout. Include the retry path.",
            ),
            (
                "Verify checkout",
                "Run the integration suite and summarize failures.",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let b = tasks::change(
                &path,
                Change::Add(Spec {
                    review_source: None,
                    workspace: name.into(),
                    directory: repo.clone(),
                    provider: i % 2,
                    task: task.into(),
                    isolated: true,
                    base: "HEAD".into(),
                    branch: format!("checkout-{i}"),
                    split: false,
                }),
            )
            .unwrap();
            if i > 0 {
                tasks::change(
                    &path,
                    Change::Edit(b.items[i].clone(), Action::Toggle(i as u64)),
                )
                .unwrap();
            }
        }
        let b = tasks::load(&path).unwrap();
        let source = Source::Task(3);
        let expression = "0 9 * * *";
        let at = time::Timing::parse(expression, "UTC")
            .unwrap()
            .next(time::now())
            .unwrap()
            .unwrap();
        tasks::change(
            &path,
            Change::Schedule(Box::new(Op::Create {
                flow: source.snapshot(&b).unwrap(),
                source,
                expression: expression.into(),
                zone: "UTC".into(),
                first: at,
            })),
        )
        .unwrap();
        tasks::schedules::ensure_queued(&path, at, || true).unwrap();
        let read = || tasks::load(&path).unwrap();
        let start = |id| {
            let item = read().get(id).unwrap().clone();
            let tree = git::create(&repo, "HEAD", &item.spec.branch).unwrap();
            let mut run = Run::start(&path, item.clone(), item.spec).unwrap();
            run.bind_checkout(git::task_checkout(&tree).unwrap())
                .unwrap();
            drop(run.finish_setup().unwrap());
            run
        };
        let approve = |id| {
            tasks::change(
                &path,
                Change::Edit(read().get(id).unwrap().clone(), Action::Approve),
            )
            .unwrap()
        };
        start(4).report(Action::Submit).unwrap();
        let done = approve(4).get(4).unwrap().clone();
        let mut peer = Command::new(std::env::current_exe().unwrap())
            .args(["agent_schedule_history_retry_one_step", "--test-threads=1"])
            .env(PEER, &path)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let marker = path.with_extension("holding");
        for _ in 0..500 {
            if marker.exists() || peer.try_wait().unwrap().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(marker.exists(), "Peer did not hold the failed attempt");
        let before = read();
        let old = before.get(5).unwrap();
        let waiting = before.get(6).unwrap();
        assert!(!before.ready(waiting));
        let h = cx.add_window(workspace);
        let keys = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        keys(cx, "ctrl-alt-a b");
        keys(cx, "l h");
        h.update(cx, |r, _, cx| {
            let t = &r.tool().tasks;
            let panel = t.schedules.as_ref().unwrap();
            assert_eq!(panel.runs.as_ref().unwrap().step, 1);
            assert!(t.board.attempt_locked(old));
            assert!(!panel.guide(&t.board, cx).contains(&("Q", "Requeue")));
            assert!(panel.guide(&t.board, cx).contains(&("R", "Refresh")));
        })
        .unwrap();
        let mut visual = gpui::VisualTestContext::from_window(h.into(), cx);
        assert!(visual.debug_bounds("attempt-locked").is_some());
        keys(cx, "q");
        assert_eq!(read().get(5), Some(old));
        assert!(tasks::change(&path, Change::Edit(old.clone(), Action::Retry)).is_err());
        assert!(
            !read().attempt_locked(old),
            "Lock snapshots must not persist"
        );
        keys(cx, "enter");
        assert!(visual.debug_bounds("attempt-locked").is_some());
        keys(cx, "enter backspace");
        assert!(cx.pending_prompt().is_none());
        assert_eq!(read().get(5), Some(old));
        keys(cx, "l h");
        drop(peer.stdin.take());
        assert!(peer.wait().unwrap().success());
        keys(cx, "r");
        // GPUI retains earlier debug bounds when reusing a frame.
        // Check the newly available action and the current board instead.
        assert!(visual.debug_bounds("run-requeue-ready").is_some());
        h.update(cx, |r, _, cx| {
            let t = &r.tool().tasks;
            let panel = t.schedules.as_ref().unwrap();
            assert!(!t.board.attempt_locked(old));
            assert!(panel.guide(&t.board, cx).contains(&("Q", "Requeue")));
        })
        .unwrap();
        keys(cx, "q");
        let queued = read();
        let retry = queued.get(5).unwrap();
        assert!(queued.ready(retry));
        assert_eq!(retry.checkout, old.checkout);
        assert_ne!(retry.spec.branch, old.spec.branch);
        assert_eq!(queued.get(4), Some(&done));
        assert_eq!(queued.get(6), Some(waiting));
        assert!(Run::start(&path, waiting.clone(), waiting.spec.clone()).is_err());
        h.update(cx, |r, _, cx| {
            let t = &r.tool().tasks;
            let panel = t.schedules.as_ref().unwrap();
            assert_eq!(panel.runs.as_ref().unwrap().step, 1);
            assert!(!panel.guide(&t.board, cx).iter().any(|(k, _)| *k == "Q"));
        })
        .unwrap();
        start(5).report(Action::Submit).unwrap();
        assert!(!read().ready(waiting));
        let completed = approve(5);
        assert!(completed.ready(waiting));
        assert_eq!(completed.get(4), Some(&done));
        assert_eq!(completed.get(5).unwrap().attempts, 2);
        assert_ne!(completed.get(5).unwrap().checkout, old.checkout);
        keys(cx, "q");
        assert_eq!(read().items, completed.items);
    }

    #[gpui::test]
    fn agent_schedule_history_reopen_refresh_and_reconcile(cx: &mut gpui::TestAppContext) {
        let (dir, repo) = git::fixture().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let path = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
            tasks::path(cx).unwrap()
        });
        for name in ["Review checkout retries", "Update checkout tests"] {
            tasks::change(
                &path,
                Change::Add(Spec {
                    review_source: None,
                    workspace: name.into(),
                    directory: repo.clone(),
                    provider: 0,
                    task: name.into(),
                    isolated: true,
                    base: "HEAD".into(),
                    branch: name.replace(' ', "-"),
                    split: false,
                }),
            )
            .unwrap();
        }
        let b = tasks::load(&path).unwrap();
        let b = tasks::change(&path, Change::Edit(b.items[1].clone(), Action::Toggle(1))).unwrap();
        let source = Source::Task(2);
        let expression = "0 9 * * *";
        let at = time::Timing::parse(expression, "UTC")
            .unwrap()
            .next(time::now())
            .unwrap()
            .unwrap();
        tasks::change(
            &path,
            Change::Schedule(Box::new(Op::Create {
                flow: source.snapshot(&b).unwrap(),
                source,
                expression: expression.into(),
                zone: "UTC".into(),
                first: at,
            })),
        )
        .unwrap();
        tasks::schedules::ensure_queued(&path, at, || true).unwrap();
        let b = tasks::load(&path).unwrap();
        let item = b.get(3).unwrap();
        let tree = git::create(&repo, "HEAD", &item.spec.branch).unwrap();
        std::fs::write(tree.join("shared file"), "revised").unwrap();
        let mut run = tasks::Run::start(&path, item.clone(), item.spec.clone()).unwrap();
        run.bind_checkout(git::task_checkout(&tree).unwrap())
            .unwrap();
        drop(run.finish_setup().unwrap());
        run.report(Action::Submit).unwrap();
        drop(run);
        let h = cx.add_window(workspace);
        let keys = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        keys(cx, "ctrl-alt-a b");
        keys(cx, "l h j");
        h.update(cx, |r, _, _| {
            assert!(
                r.tool().message.contains("no live terminal"),
                "{}",
                r.tool().message
            )
        })
        .unwrap();
        keys(cx, "v");
        h.update(cx, |r, _, _| {
            let t = r.tool();
            assert!(t.page == Page::Trees && t.patch.is_some(), "{}", t.message);
            assert_eq!(t.trees[t.index].path, tree);
        })
        .unwrap();
        tasks::schedules::ensure_queued(&path, at + 86400, || true).unwrap();
        keys(cx, "escape escape");
        keys(cx, "down r");
        h.update(cx, |r, _, _| {
            let s = r.tool().tasks.schedules.as_ref().unwrap();
            let c = s.runs.as_ref().unwrap();
            assert_eq!((c.event, c.step), (1, 1));
        })
        .unwrap();
        keys(cx, "left");
        h.update(cx, |r, _, cx| {
            let state = &r.tool().tasks;
            let s = state.schedules.as_ref().unwrap();
            assert_eq!(
                super::blocker(&state.board, &state.board.schedules[s.index], 0)
                    .unwrap()
                    .id,
                3
            );
            assert!(
                s.guide(&state.board, cx)
                    .iter()
                    .any(|(key, _)| *key == "Enter")
            );
        })
        .unwrap();
        keys(cx, "q down v");
        h.update(cx, |r, _, _| {
            let t = r.tool();
            assert!(t.page == Page::Trees && t.patch.is_some());
            assert_eq!(t.trees[t.index].path, tree);
        })
        .unwrap();
        keys(cx, "escape escape");
        keys(cx, "right up g");
        h.update(cx, |r, _, _| {
            let t = r.tool();
            assert!(t.page == Page::Trees && t.patch.is_none(), "{}", t.message);
            assert_eq!(t.trees[t.index].path, tree);
        })
        .unwrap();
        keys(cx, "escape");
        keys(cx, "down enter");
        h.update(cx, |r, _, _| {
            let state = &r.tool().tasks;
            assert_eq!(state.board.items[state.selected].id, 4);
            assert!(state.schedules.is_none());
        })
        .unwrap();
        keys(cx, "l h enter");
        h.update(cx, |r, _, _| {
            let state = &r.tool().tasks;
            assert!(state.schedules.is_none());
            assert_eq!(state.board.items[state.selected].id, 3);
        })
        .unwrap();
    }
}
