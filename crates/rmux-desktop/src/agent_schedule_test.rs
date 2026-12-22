//! Read-only rehearsal of the manual queue. No terminal or approval is created.
use super::*;
use std::sync::Arc;
use tasks::schedules::Schedule;

pub(super) struct Test {
    pub(super) scroll: ScrollHandle,
    token: Arc<()>,
    result: Option<Result<Report>>,
}
struct Report {
    at: i64,
    steps: Vec<Check>,
}
struct Check {
    name: String,
    provider: &'static str,
    requires: Vec<String>,
    directory: PathBuf,
    command: Result<()>,
    target: Result<String>,
}

pub(super) fn available(s: &Schedule) -> bool {
    s.on_host() && !s.needs_review && s.next.is_some()
}

fn occurrence(s: &Schedule, now: i64) -> Result<i64> {
    ensure!(available(s), "Check scheduling on the assigned computer.");
    if s.paused {
        return s.resume_at(now);
    }
    s.next
        .filter(|at| *at > now)
        .context("Run due. Refresh Schedules before testing again.")
}

fn checkout(spec: &Spec) -> Result<String> {
    ensure!(
        spec.directory.is_dir(),
        "Folder unavailable. Check the saved path."
    );
    if spec.isolated {
        let tree = git::plan_task(spec, &spec.branch)
            .map_err(|e| anyhow::anyhow!("{} · {e}", spec.branch))?;
        return Ok(format!(
            "{} · {} → {}",
            tree.base,
            tree.commit.chars().take(10).collect::<String>(),
            tree.branch
        ));
    }
    git::verify_handoff(spec)?;
    // Plain folders are valid for manual launches. Do not require Git.
    Ok("Existing folder".into())
}

fn inspect(
    path: &Path,
    s: &Schedule,
    provider: impl Fn(&Spec) -> Result<()>,
    active: impl Fn() -> bool,
) -> Result<Report> {
    let at = occurrence(s, time::now())?;
    let items = tasks::load(path)?.test_queue(path, s)?;
    let order = tasks::workflows::review_order(&s.flow.steps)?;
    let mut steps = Vec::new();
    for &i in &order {
        ensure!(active(), "Test cancelled.");
        let item = &items[i];
        let spec = &item.spec;
        let requires = item
            .requires
            .iter()
            .map(|id| {
                let parent = items
                    .iter()
                    .find(|x| x.id == *id)
                    .context("Missing prerequisite.")?;
                Ok(parent.spec.workspace.clone())
            })
            .collect::<Result<Vec<_>>>()?;
        steps.push(Check {
            name: spec.workspace.clone(),
            directory: spec.directory.clone(),
            provider: if spec.provider == 0 {
                "Codex"
            } else {
                "Claude Code"
            },
            requires,
            command: provider(spec),
            target: checkout(spec),
        });
    }
    ensure!(
        active()
            && occurrence(s, time::now())? == at
            && tasks::load(path)?.test_queue(path, s)? == items,
        "Queue changed. Test again."
    );
    Ok(Report { at, steps })
}

impl Root {
    pub(super) fn test_schedule(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(path) = tasks::path(cx) else { return };
        let state = &mut self.tool().tasks;
        let Some(panel) = &mut state.schedules else {
            return;
        };
        let Some(s) = state
            .board
            .schedules
            .get(panel.index)
            .filter(|s| available(s))
            .cloned()
        else {
            return;
        };
        if panel
            .trial
            .as_ref()
            .is_some_and(|test| test.result.is_none())
        {
            return;
        }
        let token = Arc::new(());
        let weak = Arc::downgrade(&token);
        panel.trial = Some(Test {
            scroll: Default::default(),
            token,
            result: None,
        });
        let file = path.clone();
        let live = weak.clone();
        let job = cx.background_executor().spawn(async move {
            inspect(
                &file,
                &s,
                |spec| agent_command(spec.provider, &spec.task).map(|_| ()),
                || live.upgrade().is_some(),
            )
        });
        cx.spawn_in(w, async move |root, cx| {
            let result = job.await;
            let _ = cx.update(|_, cx| {
                root.update(cx, |r, cx| {
                    if tasks::path(cx).as_ref() != Some(&path) {
                        return;
                    }
                    let Some(b) = &mut r.dashboard else { return };
                    let Some(test) = b
                        .tools
                        .tasks
                        .schedules
                        .as_mut()
                        .and_then(|s| s.trial.as_mut())
                    else {
                        return;
                    };
                    if weak.ptr_eq(&Arc::downgrade(&test.token)) {
                        test.result = Some(result);
                        cx.notify();
                    }
                })
            });
        })
        .detach();
    }
}

pub(super) fn view(body: Div, t: &Tools, s: &Schedule, test: &Test, cx: &Cx) -> Div {
    let mut body = body.child(
        row()
            .child(action("escape", "‹ Schedules", cx).mr_2())
            .child(title("Schedule test"))
            .when(test.result.is_some(), |r| {
                r.child(action("t", "Test again", cx).ml_auto())
            }),
    );
    body = super::super::schedule_notice(body, &t.tasks, cx);
    let Some(result) = &test.result else {
        return body.child(muted("Checking the queue, providers and folders…"));
    };
    let report = match result {
        Ok(report) => report,
        Err(e) => {
            return body.child(
                panel()
                    .child(badge("Cannot simulate run", color::warning()))
                    .child(muted(e.to_string())),
            );
        }
    };
    let passed = report
        .steps
        .iter()
        .all(|c| c.command.is_ok() && c.target.is_ok());
    let status = if passed {
        badge("Checks passed", color::success())
    } else {
        badge("Needs attention", color::warning())
    };
    let timing = if s.paused { "If resumed" } else { "Next run" };
    let header = panel().gap_2()
        .child(row().child(title(s.flow.name.clone())).child(status))
        .child(muted(format!("{timing} · {} · {}", time::display(&s.zone,report.at),s.zone)))
        .when_some(schedule_local(s,report.at),|d,date|d.child(muted(date)))
        .child(muted("Manual queue simulation. Nothing was queued or launched by this test."))
        .child(muted("Branch names are provisional. Auto-start and provider sign-in are outside this check.").text_xs());
    body = body.child(header);
    for step in &report.steps {
        let ok = step.command.is_ok() && step.target.is_ok();
        let dependency = match step.requires.as_slice() {
            [] => "No prerequisites".to_string(),
            [name] => format!("After approval · {name}"),
            names => format!("After approval of {} prerequisites", names.len()),
        };
        let mut card = panel()
            .gap_2()
            .child(
                row()
                    .child(title(step.name.clone()).text_base())
                    .child(if ok {
                        badge("Passed", color::success())
                    } else {
                        badge("Check setup", color::warning())
                    }),
            )
            .child(muted(format!("{} · {dependency}", step.provider)));
        card = card.child(
            muted(step.directory.display().to_string())
                .font_family(FONT_FAMILY)
                .text_xs(),
        );
        if let Err(error) = &step.command {
            card = card.child(muted(error.to_string()).text_color(color::warning()));
        }
        card = card.child(match &step.target {
            Ok(target) => muted(target.clone()),
            Err(error) => muted(error.to_string()).text_color(color::warning()),
        });
        body = body.child(card);
    }
    body
}

#[cfg(all(test, unix, feature = "ui-tests"))]
mod tests {
    use super::*;
    use crate::{
        preferences::AppearanceBaseline,
        window_view::agent_ui_tests::{setup, workspace},
    };
    use core::prelude::v1::test;

    #[gpui::test]
    fn agent_schedule_test_manual_queue(cx: &mut gpui::TestAppContext) {
        let (dir, repo) = git::fixture().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let path = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
            tasks::path(cx).unwrap()
        });
        for (i, name) in ["Review overnight failures", "Check checkout tests"]
            .into_iter()
            .enumerate()
        {
            tasks::change(
                &path,
                Change::Add(Spec {
                    workspace: name.into(),
                    provider: i,
                    directory: repo.clone(),
                    task: "Summarize failed tests".into(),
                    base: "HEAD".into(),
                    branch: format!("step-{i}"),
                    split: false,
                    isolated: true,
                    review_source: None,
                }),
            )
            .unwrap();
        }
        let b = tasks::load(&path).unwrap();
        let b = tasks::change(&path, Change::Edit(b.items[0].clone(), Action::Toggle(2))).unwrap();
        let source = Source::Task(1);
        let expr = "0 9 * * 1-5";
        let zone = "America/New_York";
        let first = time::Timing::parse(expr, zone)
            .unwrap()
            .next(time::now())
            .unwrap()
            .unwrap();
        let b = tasks::change(
            &path,
            Change::Schedule(Box::new(Op::Create {
                flow: source.snapshot(&b).unwrap(),
                source,
                expression: expr.into(),
                zone: zone.into(),
                first,
            })),
        )
        .unwrap();
        let saved = &b.schedules[0];
        let bytes = std::fs::read(&path).unwrap();
        let trees = || git::git(&repo, &["worktree", "list", "--porcelain"]).unwrap();
        let before = trees();
        let report = inspect(
            &path,
            saved,
            |spec| {
                ensure!(spec.provider == 1, "Codex unavailable");
                Ok(())
            },
            || true,
        )
        .unwrap();
        assert_eq!(report.steps[0].name, "Check checkout tests");
        assert_eq!(report.steps[1].requires, ["Check checkout tests"]);
        let mut missing = saved.flow.steps[0].spec.clone();
        missing.directory.push("missing");
        assert!(checkout(&missing).is_err());
        assert!(report.steps[0].command.is_ok() && report.steps[1].command.is_err());
        assert!(report.steps.iter().all(|s| s.target.is_ok()));
        assert!(inspect(&path, saved, |_| panic!(), || false).is_err());
        git::git(&repo, &["branch", "rmux/workflow-3"]).unwrap();
        let conflict = inspect(&path, saved, |_| Ok(()), || true).unwrap();
        assert!(conflict.steps[0].target.is_ok() && conflict.steps[1].target.is_err());
        let h = cx.add_window(workspace);
        let keys = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        keys(cx, "ctrl-alt-a b");
        keys(cx, "l t");
        h.update(cx, |r, _, _| {
            let test = r
                .tool()
                .tasks
                .schedules
                .as_ref()
                .unwrap()
                .trial
                .as_ref()
                .unwrap();
            assert!(
                test.result.as_ref().unwrap().as_ref().unwrap().steps[1]
                    .target
                    .is_err()
            );
        })
        .unwrap();
        git::git(&repo, &["branch", "-D", "rmux/workflow-3"]).unwrap();
        keys(cx, "t");
        h.update(cx, |r, _, _| {
            let test = r
                .tool()
                .tasks
                .schedules
                .as_ref()
                .unwrap()
                .trial
                .as_ref()
                .unwrap();
            assert!(
                test.result.as_ref().unwrap().as_ref().unwrap().steps[1]
                    .target
                    .is_ok()
            );
        })
        .unwrap();
        keys(cx, "escape");
        h.update(cx, |r, _, _| {
            assert!(r.tool().tasks.schedules.as_ref().unwrap().trial.is_none())
        })
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(trees(), before);
        let changed = std::cell::Cell::new(false);
        assert!(
            inspect(
                &path,
                saved,
                |_| {
                    if !changed.replace(true) {
                        tasks::schedules::ensure_queued(&path, first, || true)?;
                    }
                    Ok(())
                },
                || true
            )
            .is_err()
        );
        assert!(changed.get());
        assert!(inspect(&path, saved, |_| panic!(), || true).is_err());
        let updated = tasks::load(&path).unwrap();
        assert!(
            inspect(&path, &updated.schedules[0], |_| panic!(), || true)
                .err()
                .unwrap()
                .to_string()
                .contains("still open")
        );
    }
}
