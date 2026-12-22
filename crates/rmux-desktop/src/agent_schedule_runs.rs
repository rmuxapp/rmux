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
                    event.outcome == Outcome::Missed && Some(event.at) == schedule.missed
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
        if key == "h" && s.runs.is_none() {
            s.runs = Some(Cursor::default());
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
                *c = Cursor::at(event, 0);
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
            "enter" | "j" | "v" | "g" => {
                let Some(item) = step_item(&state.board, current, event, c.step).cloned() else {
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

pub(super) fn link(i: usize, cx: &Cx) -> Stateful<Div> {
    button(
        ("run-details", i),
        "Details",
        false,
        cx,
        move |root, _, cx| {
            if let Some(s) = &mut root.tool().tasks.schedules {
                s.runs = Some(Cursor::at(i, 0));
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
    let recover = event.outcome == Outcome::Missed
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
            .child(missed_panel(current, event.at, cx))
            .child(steps(&current.flow, &[]).debug_selector(|| "missed-run-steps".into()));
    }
    if first(event).is_none() {
        let note = match event.outcome {
            Outcome::Missed
                if current
                    .history
                    .iter()
                    .any(|e| e.at == event.at && matches!(e.outcome, Outcome::CaughtUp(_))) =>
            {
                "Missed the scheduled minute. A catch-up copy was queued for manual launch."
            }
            Outcome::Missed => "Missed the scheduled minute. No catch-up is available here.",
            Outcome::Overlap => {
                "Skipped because a previous run still had an open task or terminal."
            }
            _ => "Skipped because the board had insufficient room for all steps.",
        };
        return body.child(panel().child(muted(note)));
    }
    let blocked = blockers(board);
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
            .p_3()
            .flex_none()
            .flex_col()
            .items_start()
            .gap_2()
            .child(
                row()
                    .child(badge(phase, tint).mr_2())
                    .child(muted(format!("Step {}", i + 1))),
            )
            .child(
                title(item.map_or(&step.spec, |x| &x.spec).workspace.clone())
                    .text_base()
                    .w_full()
                    .truncate(),
            ),
        );
    }
    let mut detail = panel().flex_1().gap_3();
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
        detail = detail
            .child(row().child(badge(phase, tint).mr_2()).child(muted(info)))
            .child(title(item.spec.workspace.clone()))
            .when(board.needs_result_check(item), |d| d.child(result_notice()))
            .when_some(item.stop_reason(), |d, reason| {
                d.child(scheduled_stop_notice(reason, item.phase != Phase::Failed))
            })
            .child(div().text_sm().child(item.spec.task.clone()));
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
        detail = links::actions(detail, item, None, cx)
            .child(row().child(primary(action("enter", "View task", cx)).py_1()));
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
        for name in ["Review", "Update"] {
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
                    branch: name.into(),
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
        keys(cx, "left right up g");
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
    }
}
