//! The task board and schedule history share the same attempt-specific links.
use super::*;

pub(super) fn actions(mut body: Div, item: &Item, displayed_branch: Option<&str>, cx: &Cx) -> Div {
    if item.attempt_id.is_none() || (item.setup_pending && item.checkout.is_none()) {
        return body;
    }
    let button_for = |id: &'static str, label: &'static str, key: &'static str| {
        let expected = item.clone();
        button(id, label, false, cx, move |root, w, cx| {
            root.open_task_link(&expected, key, w, cx);
        })
        .child(crate::keycap::cap(key.to_uppercase()))
    };
    let mut bar = row();
    if tasks::live_terminal(item, cx).is_some() {
        bar = bar.child(button_for("task-terminal", "Terminal", "j"));
    } else if !item.setup_pending {
        bar = bar.child(muted("No local terminal"));
    }
    if let Some(target) = &item.checkout {
        let section = div()
            .flex()
            .flex_col()
            .gap_1()
            .border_t_1()
            .border_color(color::border())
            .pt_2()
            .when(item.phase == Phase::Queued, |d| {
                d.child(title(format!("Previous attempt · {}", target.branch)).text_sm())
            })
            .when(
                item.phase != Phase::Queued && displayed_branch != Some(target.branch.as_str()),
                |d| d.child(title(target.branch.clone()).text_sm()),
            )
            .child(muted(target.root.display().to_string()));
        body = body.child(section);
        bar = bar
            .child(button_for("task-checkout", "Worktree", "g"))
            .child(button_for("task-review", "Changes", "v"));
    }
    body.child(bar)
}

fn checked_root(file: &Path, expected: &Item) -> Result<PathBuf> {
    let target = expected
        .checkout
        .as_ref()
        .context("This attempt has no saved Git checkout.")?;
    let board = tasks::load(file)?;
    let current = board
        .get(expected.id)
        .context("Task removed. Refresh Tasks.")?;
    ensure!(
        current.attempt_id == expected.attempt_id && current.checkout == expected.checkout,
        "Task was relaunched. Refresh before opening its worktree."
    );
    let actual = git::task_checkout(&target.root)
        .context("Worktree unavailable. Check the original folder.")?;
    ensure!(
        actual == *target,
        "The checkout or branch changed. Open Worktrees to select a source."
    );
    Ok(actual.root)
}

impl Root {
    fn reveal_task_terminal(&mut self, id: EntityId, w: &mut Window, cx: &mut Cx) -> Result<()> {
        self.automation_available(cx)
            .map_err(|e| anyhow::anyhow!(e.message))?;
        let (workspace, terminal) = self
            .automation_surface_target(id, cx)
            .context("The terminal moved or closed.")?;
        self.focus_terminal(workspace, terminal, w, cx);
        Ok(())
    }
    fn jump_task(&mut self, item: &Item, w: &mut Window, cx: &mut Cx) -> Result<()> {
        let id = tasks::live_terminal(item, cx).context("This attempt has no live terminal.")?;
        if self.automation_surface_target(id, cx).is_some() {
            return self.reveal_task_terminal(id, w, cx);
        }
        for handle in cx.windows() {
            if handle == w.window_handle() {
                continue;
            }
            let Some(other) = handle.downcast::<Self>() else {
                continue;
            };
            if other
                .read(cx)
                .ok()
                .and_then(|root| root.automation_surface_target(id, cx))
                .is_some()
            {
                return other.update(cx, |root, w, cx| {
                    root.reveal_task_terminal(id, w, cx)?;
                    activate_destination(w, cx);
                    Ok(())
                })?;
            }
        }
        anyhow::bail!("The task terminal is no longer available.")
    }

    pub(super) fn open_task_link(&mut self, item: &Item, key: &str, w: &mut Window, cx: &mut Cx) {
        let Some(file) = tasks::path(cx) else { return };
        let Some(b) = self.dashboard.as_ref() else {
            return;
        };
        if b.tools.busy
            || b.tools.page != Page::Tasks
            || b.tools.tasks.source.as_ref() != Some(&file)
            || b.tools.tasks.board.get(item.id) != Some(item)
        {
            return;
        }
        if key == "j" {
            if let Err(e) = self.jump_task(item, w, cx) {
                self.tool().message = e.to_string();
                cx.notify();
            }
            return;
        }
        let back = ReturnTo {
            file: file.clone(),
            id: item.id,
            run: b
                .tools
                .tasks
                .schedules
                .as_ref()
                .and_then(|s| s.bookmark(&b.tools.tasks.board)),
        };
        let expected = item.clone();
        let focus = b.focus.clone();
        let review = key == "v";
        self.tool().busy = true;
        self.tool().message.clear();
        cx.notify();
        let source = file.clone();
        let job = cx
            .background_executor()
            .spawn(async move { checked_root(&source, &expected) });
        cx.spawn_in(w, async move |root, cx| {
            let result = job.await;
            let _ = cx.update(|w, cx| {
                root.update(cx, |r, cx| {
                    let Some(b) = &mut r.dashboard else { return };
                    if b.focus != focus {
                        return;
                    }
                    b.tools.busy = false;
                    cx.notify();
                    if tasks::path(cx) != Some(file) || b.tools.page != Page::Tasks {
                        return;
                    }
                    match result {
                        Ok(dir) => {
                            r.show_agent_tools(
                                if review { "agent-diff" } else { "g" },
                                Some(dir),
                                w,
                                cx,
                            );
                            r.tool().task_return = Some(back);
                        }
                        Err(e) => b.tools.message = e.to_string(),
                    }
                })
            });
        })
        .detach();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::{Action, Change, Spec, checked_root, git, tasks};
    #[test]
    fn agent_tasks_checkout_identity_and_retry() -> anyhow::Result<()> {
        let (dir, root) = git::fixture()?;
        let file = dir.path().join("board");
        let spec = Spec {
            review_source: None,
            workspace: "Check".into(),
            directory: root.clone(),
            provider: 0,
            task: "Check".into(),
            isolated: false,
            base: "HEAD".into(),
            branch: String::new(),
            split: false,
        };
        let b = tasks::change(&file, Change::Add(spec.clone()))?;
        let mut run = tasks::Run::start(&file, b.items[0].clone(), spec.clone())?;
        run.bind_checkout(git::task_checkout(&root)?)?;
        let old = run.item.clone();
        assert_eq!(checked_root(&file, &old)?, root);
        assert!(
            std::process::Command::new("git")
                .current_dir(&root)
                .args(["branch", "-m", "renamed"])
                .status()?
                .success()
        );
        assert!(checked_root(&file, &old).is_err());
        assert!(
            std::process::Command::new("git")
                .current_dir(&root)
                .args(["branch", "-m", "main"])
                .status()?
                .success()
        );
        let moved = dir.path().join("other");
        std::fs::rename(&root, &moved)?;
        assert!(checked_root(&file, &old).is_err());
        std::fs::rename(moved, &root)?;
        run.report(Action::Fail)?;
        drop(run);
        let b = tasks::load(&file)?;
        let b = tasks::change(&file, Change::Edit(b.items[0].clone(), Action::Retry))?;
        let mut new = tasks::Run::start(&file, b.items[0].clone(), spec)?;
        new.bind_checkout(git::task_checkout(&root)?)?;
        assert!(checked_root(&file, &old).is_err());
        assert_eq!(checked_root(&file, &new.item)?, root);
        Ok(())
    }
}
