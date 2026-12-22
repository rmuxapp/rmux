//! Durable scheduled work is scoped to the local profile, independent of
//! reporting terminals. Keep prompts, paths and CLI arguments out of the inbox.
use super::*;
use agent_tasks::{self as tasks, Phase};

#[derive(Default)]
pub(super) struct Queue {
    source: Option<PathBuf>,
    revision: u64,
    pending: Option<Task<()>>,
    failed: bool,
    entries: Vec<Entry>,
    selected: usize,
    changed: bool,
}
struct Entry {
    id: u64,
    attempt: Option<u64>,
    stop: Option<tasks::ScheduledStop>,
    phase: Phase,
    name: String,
    provider: usize,
}

impl Queue {
    fn visible(&self, cx: &App) -> bool {
        self.source.is_some() && self.source == tasks::path(cx)
    }
    pub(super) fn count(&self, cx: &App) -> usize {
        if self.visible(cx) {
            self.entries.len()
        } else {
            0
        }
    }
    fn read(file: &Path) -> Result<Vec<Entry>> {
        let board = tasks::load(file)?.check_ownership(file);
        let mut entries = board
            .items
            .iter()
            .rev()
            .filter(|item| {
                board.scheduled_decision(item)
                    || (item.schedule.is_some() && board.needs_result_check(item))
            })
            .map(|item| Entry {
                id: item.id,
                attempt: item.attempt_id,
                stop: item.stop_reason(),
                phase: item.phase,
                name: item.spec.workspace.clone(),
                provider: item.spec.provider,
            })
            .collect::<Vec<_>>();
        entries.sort_by_key(|e| match e.phase {
            Phase::Failed | Phase::Running => 0,
            Phase::Review => 1,
            _ => 2,
        });
        Ok(entries)
    }
}
impl Root {
    pub(in super::super) fn update_schedule_inbox(&mut self, force: bool, cx: &mut Cx) {
        let Some(b) = &mut self.dashboard else { return };
        let t = &mut b.tools;
        if !t.inbox() {
            return;
        }
        if t.bucket == 4
            && let Some((id, _)) = tasks::schedules::alerts::popup(cx)
        {
            tasks::schedules::alerts::dismiss(id, cx);
        }
        let source = tasks::path(cx);
        if t.scheduled.source != source {
            t.scheduled = Queue::default();
            if source.is_none() && t.bucket == 4 {
                self.change_bucket(0);
                cx.notify();
                return;
            }
        }
        let Some(path) = source else { return };
        let revision = tasks::revision();
        let q = &mut t.scheduled;
        if q.pending.is_some() || !force && q.source.is_some() && q.revision == revision {
            return;
        }
        q.source = Some(path.clone());
        q.revision = revision;
        let file = path.clone();
        let job = cx
            .background_executor()
            .spawn(async move { Queue::read(&file) });
        q.pending = Some(cx.spawn(async move |root, cx| {
            let result = job.await;
            let _ = root.update(cx, |r, cx| {
                let Some(b) = &mut r.dashboard else { return };
                let t = &mut b.tools;
                let q = &mut t.scheduled;
                q.pending = None;
                if !t.inbox() || tasks::path(cx) != Some(path) {
                    t.scheduled = Queue::default();
                    return;
                }
                let q = &mut t.scheduled;
                let old = q
                    .entries
                    .get(q.selected)
                    .map(|e| (e.id, e.attempt, e.phase));
                q.failed = result.is_err();
                q.entries = result.unwrap_or_default();
                let selected = q
                    .entries
                    .iter()
                    .position(|e| Some((e.id, e.attempt, e.phase)) == old);
                q.changed |= old.is_some() && selected.is_none() && t.bucket == 4;
                q.selected = selected.unwrap_or(0);
                if t.bucket == 4 {
                    t.list_scroll.scroll_to_item(q.selected);
                }
                cx.notify();
            });
        }));
    }
    pub(super) fn scheduled_inbox_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) -> bool {
        let t = self.tool();
        let q = &mut t.scheduled;
        if !q.visible(cx) {
            return false;
        }
        match key {
            "r" => self.update_schedule_inbox(true, cx),
            "up" | "down" => {
                q.selected = if key == "up" {
                    q.selected.saturating_sub(1)
                } else {
                    (q.selected + 1).min(q.entries.len().saturating_sub(1))
                };
                t.list_scroll.scroll_to_item(q.selected);
                q.changed = false;
            }
            "enter" if q.changed => q.changed = false,
            "enter" if q.pending.is_none() => {
                if let Some(entry) = q.entries.get(q.selected) {
                    t.task_return = Some(task_view::ReturnTo::task(
                        q.source.clone().unwrap(),
                        entry.id,
                    ));
                    self.show_agent_tools("b", None, w, cx);
                }
            }
            _ => return false,
        }
        true
    }
}

fn status(e: &Entry) -> (&'static str, Rgba, &'static str) {
    match e.phase {
        Phase::Running => (
            "Check result",
            color::warning(),
            "rmux lost track of this run. Check the agent and worktree in Tasks before deciding what to do. It won’t retry automatically.",
        ),
        Phase::Failed => (
            "Failed",
            color::danger(),
            "Inspect the last attempt before deciding whether to requeue it.",
        ),
        Phase::Review => (
            "Review",
            color::warning(),
            "Check the changes before approving this step. Dependent work waits for approval.",
        ),
        _ => (
            "Ready",
            color::accent(),
            "Review the prompt and target in Tasks before launching.",
        ),
    }
}
pub(super) fn view(t: &Tools, width: f32, cx: &Cx) -> Div {
    let q = &t.scheduled;
    let mut body = div().flex().flex_col().gap_3();
    if !q.visible(cx) {
        return body.child(muted("Scheduling is unavailable in this profile."));
    }
    let reload = button(
        "schedule-inbox-refresh",
        "Refresh",
        false,
        cx,
        |r, _, cx| r.update_schedule_inbox(true, cx),
    )
    .child(crate::keycap::cap("R"));
    body = body.child(
        row()
            .child(muted("Scheduled tasks · This device"))
            .child(reload.ml_auto()),
    );
    if q.failed {
        return body.child(muted(
            "Could not read the task board. Refresh to try again.",
        ));
    }
    let Some(entry) = q.entries.get(q.selected) else {
        return body.child(muted(if q.pending.is_some() {
            "Checking scheduled tasks…"
        } else {
            "No scheduled tasks need your attention."
        }));
    };
    let narrow = width < 650.;
    let mut list = div()
        .id("scheduled-inbox-list")
        .track_scroll(&t.list_scroll)
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_2()
        .max_h(px(if narrow { 164. } else { 450. }))
        .when(!narrow, |d| d.w(px(248.)).flex_none());
    let previews = cx.global::<Preferences>().agents_previews;
    let name = |e: &Entry| {
        if previews {
            e.name.clone()
        } else {
            format!("Task #{}", e.id)
        }
    };
    for (i, e) in q.entries.iter().enumerate() {
        let (label, tint, _) = status(e);
        let id = e.id;
        list = list.child(
            button(
                ("scheduled-inbox-task", i),
                "",
                i == q.selected,
                cx,
                move |r, _, cx| {
                    let q = &mut r.tool().scheduled;
                    if let Some(pos) = q.entries.iter().position(|e| e.id == id) {
                        q.selected = pos;
                        q.changed = false;
                        cx.notify();
                    }
                },
            )
            .flex_none()
            .when(!narrow, |d| d.flex_col().items_start().p_3())
            .when(narrow, |d| d.px_3().py_2())
            .gap_2()
            .when(!narrow, |d| d.child(badge(label, tint)))
            .child(
                title(name(e))
                    .text_base()
                    .truncate()
                    .min_w_0()
                    .when(!narrow, |d| d.w_full())
                    .when(narrow, |d| d.flex_1()),
            )
            .when(narrow, |d| d.child(badge(label, tint))),
        );
    }
    let (label, tint, note) = status(entry);
    let provider = if entry.provider == 0 {
        "Codex"
    } else {
        "Claude Code"
    };
    let mut detail = panel()
        .gap_3()
        .flex_1()
        .child(
            row()
                .child(badge(label, tint).mr_2())
                .child(muted(format!("{provider} · #{}", entry.id))),
        )
        .child(title(name(entry)))
        .when_some(entry.stop, |d, reason| {
            d.child(scheduled_stop_notice(reason, entry.phase != Phase::Failed))
        })
        .when(entry.stop.is_none() || entry.phase != Phase::Failed, |d| {
            d.child(muted(note))
        });
    if q.changed {
        detail = detail.child(
            muted("Selection changed. Check this task before continuing.")
                .text_color(color::warning()),
        );
    }
    let text = if q.changed {
        "Confirm selection"
    } else {
        "View task"
    };
    let id = entry.id;
    detail = detail.child(
        row().child(
            primary(
                button("scheduled-inbox-open", text, false, cx, move |r, w, cx| {
                    let t = r.tool();
                    if t.scheduled
                        .entries
                        .get(t.scheduled.selected)
                        .is_some_and(|e| e.id == id)
                    {
                        r.scheduled_inbox_key("enter", w, cx);
                        cx.notify();
                    }
                })
                .child(crate::keycap::cap("Enter")),
            )
            .py_1(),
        ),
    );
    body.child(
        div()
            .flex()
            .items_start()
            .gap_3()
            .when(narrow, |d| d.flex_col())
            .child(list.when(narrow, |d| d.w_full()))
            .child(detail.when(narrow, |d| d.w_full().flex_none())),
    )
}

#[cfg(all(test, unix, feature = "ui-tests"))]
mod tests {
    use super::{Page, Phase, Preferences, Queue, status, tasks};
    use crate::{
        preferences::AppearanceBaseline,
        window_view::agent_ui_tests::{setup, workspace},
    };
    use tasks::{
        Action, Change, Run, Spec,
        schedules::{self, Operation, Source, time},
    };
    #[gpui::test]
    fn agent_schedule_inbox_filters_selection_and_privacy(cx: &mut gpui::TestAppContext) {
        setup(cx);
        let dir = tempfile::tempdir().unwrap();
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        prefs.agents_completed = false;
        prefs.agents_notifications = true;
        prefs.native_notifications = false;
        prefs.agents_schedule_alerts = false;
        let path = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
            tasks::path(cx).unwrap()
        });
        for name in ["Failed job", "Review job", "Ready job"] {
            tasks::change(
                &path,
                Change::Add(Spec {
                    review_source: None,
                    workspace: name.into(),
                    task: "private prompt".into(),
                    provider: 0,
                    directory: dir.path().into(),
                    base: "HEAD".into(),
                    isolated: false,
                    branch: String::new(),
                    split: false,
                }),
            )
            .unwrap();
        }
        let expression = "0 9 * * *";
        let first = time::Timing::parse(expression, "UTC")
            .unwrap()
            .next(time::now())
            .unwrap()
            .unwrap();
        for id in 1..=3 {
            let source = Source::Task(id);
            let flow = source.snapshot(&tasks::load(&path).unwrap()).unwrap();
            tasks::change(
                &path,
                Change::Schedule(Box::new(Operation::Create {
                    source,
                    flow,
                    expression: expression.into(),
                    zone: "UTC".into(),
                    first,
                })),
            )
            .unwrap();
        }
        schedules::ensure_queued(&path, first, || true).unwrap();
        for (id, action) in [(4, Action::Fail), (5, Action::Submit)] {
            let item = tasks::load(&path).unwrap().get(id).unwrap().clone();
            let mut run = Run::start(&path, item.clone(), item.spec).unwrap();
            drop(run.finish_setup().unwrap());
            if id == 4 {
                tasks::scheduled_stop(&path, &run.item, tasks::ScheduledStop::RuntimeLimit(30))
                    .unwrap();
            } else {
                run.report(action).unwrap();
            }
        }
        use schedules::alerts;
        let board = tasks::load(&path).unwrap();
        let h = cx.add_window(workspace);
        h.update(cx, |r, w, cx| {
            cx.global_mut::<Preferences>().agents_schedule_alerts = true;
            alerts::sample_fixture(None, cx);
            alerts::sample_fixture(Some(&board), cx);
            assert!(alerts::current(cx).is_none());
            cx.global_mut::<AppearanceBaseline>()
                .0
                .agents_schedule_alerts = true;
            alerts::sample_fixture(None, cx);
            alerts::sample_fixture(Some(&board), cx);
            let (first, counts) = alerts::popup(cx).unwrap();
            assert_eq!(counts.message(), "1 failed · 1 awaiting review");
            assert!(alerts::native_message(first, cx).is_none());
            alerts::sample_fixture(Some(&board), cx);
            let (second, counts) = alerts::popup(cx).unwrap();
            assert_eq!(counts.message(), "1 ready to launch");
            assert!(!r.open_schedule_alert(first, w, cx));
            assert!(r.dashboard.is_none());
            assert!(r.open_schedule_alert(second, w, cx));
            assert!(alerts::current(cx).is_none());
            assert_eq!(r.tool().bucket, 4);
        })
        .unwrap();
        let keys = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        cx.run_until_parked();
        h.update(cx, |r, _, cx| {
            let t = r.tool();
            assert_eq!(t.bucket, 4);
            assert_eq!(t.scheduled.count(cx), 3);
            assert_eq!(
                t.scheduled.entries[0].stop,
                Some(tasks::ScheduledStop::RuntimeLimit(30))
            );
            assert_eq!(
                t.scheduled
                    .entries
                    .iter()
                    .map(|e| e.phase)
                    .collect::<Vec<_>>(),
                [Phase::Failed, Phase::Review, Phase::Queued]
            );
        })
        .unwrap();
        keys(cx, "tab tab tab down");
        let item = tasks::load(&path).unwrap().get(5).unwrap().clone();
        tasks::change(&path, Change::Edit(item, Action::Approve)).unwrap();
        keys(cx, "r");
        h.update(cx, |r, _, cx| {
            let t = r.tool();
            assert_eq!(t.bucket, 4);
            assert!(t.scheduled.changed);
            assert_eq!(t.scheduled.count(cx), 2);
        })
        .unwrap();
        keys(cx, "enter");
        h.update(cx, |r, _, _| assert!(r.tool().inbox())).unwrap();
        keys(cx, "enter");
        h.update(cx, |r, _, _| assert!(r.tool().page == Page::Tasks))
            .unwrap();
        keys(cx, "escape i 5");
        keys(cx, "escape escape");
        let latest = cx.update(|cx| {
            alerts::sample_fixture(None, cx);
            alerts::sample_fixture(Some(&board), cx);
            let (latest, counts) = alerts::popup(cx).unwrap();
            cx.global_mut::<Preferences>().native_notifications = true;
            assert!(alerts::native_message(latest, cx).is_none());
            cx.global_mut::<AppearanceBaseline>().0.native_notifications = true;
            assert_eq!(alerts::native_message(latest, cx), Some(counts.message()));
            latest
        });
        cx.run_until_parked();
        cx.background_executor
            .advance_clock(std::time::Duration::from_secs(13));
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(alerts::popup(cx).is_none());
            assert!(alerts::native_message(latest, cx).is_some());
            cx.global_mut::<Preferences>().agents_privacy = true;
            assert!(alerts::native_message(latest, cx).is_none());
        });
        keys(cx, "ctrl-alt-a i");
        cx.run_until_parked();
        h.update(cx, |r, _, cx| assert_eq!(r.tool().scheduled.count(cx), 0))
            .unwrap();

        let item = tasks::load(&path).unwrap().get(6).unwrap().clone();
        let mut run = Run::start(&path, item.clone(), item.spec).unwrap();
        drop(run.finish_setup().unwrap());
        assert!(Queue::read(&path).unwrap().iter().all(|e| e.id != 6));
        drop(run);
        // Manual tasks can also have an unknown outcome. The Scheduled
        // bucket must never present those as scheduled work.
        let manual = tasks::load(&path).unwrap().get(1).unwrap().clone();
        let mut run = Run::start(&path, manual.clone(), manual.spec).unwrap();
        drop(run.finish_setup().unwrap());
        drop(run);
        let entries = Queue::read(&path).unwrap();
        assert!(entries.iter().all(|e| e.id != 1));
        assert_eq!(entries[0].id, 6);
        assert_eq!(status(&entries[0]).0, "Check result");
        assert_eq!(
            tasks::load(&path).unwrap().get(6).unwrap().phase,
            Phase::Running
        );
    }
}
