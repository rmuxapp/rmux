//! A handoff opens the live checkout by default. Save the reviewed commit
//! separately from the editable prompt for any later isolated launch.
use super::*;
use agent_tasks::{Change, Item, Spec};

pub(super) struct Draft {
    profile: PathBuf,
    field: Entity<TextField>,
    provider: usize,
    prerequisite: Option<Item>,
}

fn prerequisite_label(item: &Item) -> String {
    format!(
        "#{} · {}",
        item.id,
        super::super::task_view::task_preview(&item.spec.task)
    )
}

impl Review {
    // Never carry edited instructions to a different target, even when
    // Git shows an identical patch for a replacement checkout.
    fn same_handoff_target(&self, next: &git::Review) -> bool {
        let old = &self.data;
        !next.locked
            && old.checkout == next.checkout
            && old.head == next.head
            && old.scope == next.scope
            && old.file() == next.file()
            && (old.file().is_some() || old.paths == next.paths)
            && next.diff.as_ref().is_ok_and(|diff| !diff.is_empty())
    }

    pub(in crate::window_view::agent_dashboard::tools) fn restore_handoff(
        &mut self,
        old: &mut Self,
    ) {
        if old.paused_handoff.is_some() && old.same_handoff_target(&self.data) {
            self.paused_handoff = old.paused_handoff.take();
        }
    }
}

fn scope(data: &git::Review) -> &'static str {
    match data.scope {
        Branch => "Branch",
        Staged => "Staged",
        Unstaged => "Unstaged",
    }
}
fn short_head(data: &git::Review) -> &str {
    data.head.trim().get(..8).unwrap_or(data.head.trim())
}
fn file_count(data: &git::Review) -> String {
    match data.paths.len() {
        1 => "1 tracked file".into(),
        n => format!("{n} tracked files"),
    }
}
fn prompt(data: &git::Review) -> String {
    let target = data
        .file()
        .map_or_else(|| file_count(data), |name| format!("file {name:?}"));
    format!(
        "Review the {} changes for {target} at HEAD {}. Verify the checkout first, check for regressions and report findings before editing.",
        scope(data).to_lowercase(),
        short_head(data)
    )
}
impl Tools {
    pub(super) fn draft(&self) -> Option<&Draft> {
        self.patch.as_ref()?.draft.as_ref()
    }
    pub(in crate::window_view::agent_dashboard) fn handing_off(&self) -> bool {
        self.draft().is_some()
    }
    pub(in crate::window_view::agent_dashboard) fn clear_private_handoff(&mut self, cx: &App) {
        if let Some(review) = &mut self.patch
            && let Some(draft) = review.draft.as_ref().or(review.paused_handoff.as_ref())
            && agent_tasks::path(cx).as_ref() != Some(&draft.profile)
        {
            review.draft = None;
            review.paused_handoff = None;
            self.message = "Handoff cleared after a privacy or profile change.".into();
        }
    }
    fn handoff_spec(&self, cx: &App) -> Option<Spec> {
        let draft = self.draft()?;
        if agent_tasks::path(cx).as_ref() != Some(&draft.profile) {
            return None;
        }
        let data = &self.patch.as_ref()?.data;
        Some(Spec {
            review_source: Some(data.checkout.clone()),
            workspace: format!("Review {}", short_head(data)),
            directory: data.checkout.root.clone(),
            provider: draft.provider,
            task: draft.field.read(cx).value().to_owned(),
            isolated: false,
            base: data.head.trim().to_owned(),
            branch: String::new(),
            split: false,
        })
    }
}
impl Root {
    pub(super) fn begin_handoff(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(profile) = agent_tasks::path(cx) else {
            return;
        };
        let t = self.tool();
        if t.busy || !t.message.is_empty() || t.trees.get(t.index).is_none_or(|tree| tree.locked) {
            return;
        }
        let Some(review) = &mut t.patch else { return };
        if review.data.locked
            || review.draft.is_some()
            || !review.data.diff.as_ref().is_ok_and(|s| !s.is_empty())
        {
            return;
        }
        if let Some(draft) = review.paused_handoff.take() {
            if draft.profile == profile {
                review.draft = Some(draft);
                self.dashboard.as_ref().unwrap().focus.focus(w);
                cx.notify();
            }
            return;
        }
        let field = cx.new(TextField::task);
        field.update(cx, |f, cx| f.replace_draft(&prompt(&review.data), cx));
        cx.subscribe_in(&field, w, |r, f, event: &EditEvent, w, cx| {
            if !r
                .dashboard
                .as_ref()
                .is_some_and(|b| !b.tools.busy && b.tools.draft().is_some_and(|d| &d.field == f))
            {
                return;
            }
            match event {
                EditEvent::Cancelled => r.cancel_handoff(w, cx),
                EditEvent::Submitted { .. } => r.save_handoff(w, cx),
                EditEvent::Changed(_) => {
                    r.tool().message.clear();
                    cx.notify();
                }
            }
        })
        .detach();
        review.draft = Some(Draft {
            profile,
            field,
            provider: t.provider.min(1),
            prerequisite: None,
        });
        self.dashboard.as_ref().unwrap().focus.focus(w);
        cx.notify();
    }
    fn cancel_handoff(&mut self, w: &mut Window, cx: &mut Cx) {
        let b = self.dashboard.as_mut().unwrap();
        if b.tools.busy {
            return;
        }
        if let Some(review) = &mut b.tools.patch {
            review.draft = None;
        }
        b.tools.message.clear();
        b.focus.focus(w);
        cx.notify();
    }
    fn clear_prerequisite(&mut self, w: &mut Window, cx: &mut Cx) {
        let b = self.dashboard.as_mut().unwrap();
        if !b.tools.busy
            && let Some(d) = b.tools.patch.as_mut().and_then(|r| r.draft.as_mut())
        {
            d.prerequisite = None;
            b.tools.message.clear();
            b.focus.focus(w);
            cx.notify();
        }
    }

    fn next_prerequisite(&mut self, w: &mut Window, cx: &mut Cx) {
        let b = self.dashboard.as_mut().unwrap();
        let t = &mut b.tools;
        let Some(draft) = t.draft() else { return };
        if t.busy || agent_tasks::path(cx).as_ref() != Some(&draft.profile) {
            return;
        }
        let field = draft.field.clone();
        let path = draft.profile.clone();
        let before = draft.prerequisite.as_ref().map(|x| x.id);
        let focus = b.focus.clone();
        focus.focus(w);
        t.busy = true;
        t.message.clear();
        cx.notify();
        let job = cx.background_executor().spawn(async move {
            let board = agent_tasks::load(&path)?;
            let selected = before
                .and_then(|id| board.items.iter().rev().find(|x| x.id < id))
                .or_else(|| board.items.last())
                .context("No tasks yet. Save without a prerequisite.")?;
            Ok::<_, anyhow::Error>(selected.clone())
        });
        cx.spawn(async move |root, cx| {
            let result = job.await;
            let _ = root.update(cx, |r, cx| {
                let Some(b) = &mut r.dashboard else { return };
                if b.focus != focus {
                    return;
                }
                let t = &mut b.tools;
                t.busy = false;
                cx.notify();
                let Some(d) = t.patch.as_mut().and_then(|r| r.draft.as_mut()) else {
                    return;
                };
                if d.field != field || agent_tasks::path(cx).as_ref() != Some(&d.profile) {
                    return;
                }
                match result {
                    Ok(item) => d.prerequisite = Some(item),
                    Err(e) => t.message = format!("{e:#}"),
                }
            });
        })
        .detach();
    }

    fn choose_recipient(&mut self, provider: usize, w: &mut Window, cx: &mut Cx) {
        if let Some(draft) = self.tool().patch.as_mut().and_then(|r| r.draft.as_mut()) {
            draft.provider = provider;
            draft.field.read(cx).focus.focus(w);
        }
    }
    pub(in crate::window_view::agent_dashboard::tools) fn handoff_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Cx,
    ) -> bool {
        let board = self.dashboard.as_ref().unwrap();
        let Some(draft) = board.tools.draft() else {
            return false;
        };
        let editing = draft.field.read(cx).focus.is_focused(w);
        match key {
            "escape" => self.cancel_handoff(w, cx),
            "tab" if editing => board.focus.focus(w),
            "tab" => draft.field.read(cx).focus.focus(w),
            "d" if !editing => self.next_prerequisite(w, cx),
            "x" if !editing => self.clear_prerequisite(w, cx),
            "1" | "2" if !editing => self.choose_recipient(usize::from(key == "2"), w, cx),
            "enter" if !editing => self.save_handoff(w, cx),
            _ => return false,
        }
        true
    }
    fn save_handoff(&mut self, w: &mut Window, cx: &mut Cx) {
        let board = self.dashboard.as_ref().unwrap();
        let t = &board.tools;
        if t.busy {
            return;
        }
        let Some(spec) = t.handoff_spec(cx) else {
            return;
        };
        if let Err(e) = spec.check() {
            self.tool().message = e.to_string();
            cx.notify();
            return;
        }
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        let field = t.draft().unwrap().field.clone();
        let prerequisite = t.draft().unwrap().prerequisite.clone();
        let gate = prerequisite
            .as_ref()
            .map(|item| format!("Wait for approval of {}. ", prerequisite_label(item)))
            .unwrap_or_default();
        let tree = &t.trees[t.index];
        let provider = ["Codex", "Claude Code"][spec.provider];
        let detail = format!(
            "Save the edited prompt and settings in plain text on this device for {provider}.\n\n{} · {}\n\nThe task uses this live checkout. {gate}Launch it separately from Tasks. The original session stays open.",
            tree.branch,
            tree.path.display()
        );
        let answer = w.prompt(
            PromptLevel::Warning,
            "Save handoff to Tasks?",
            Some(&detail),
            &["Cancel", "Save task"],
            cx,
        );
        let focus = board.focus.clone();
        cx.spawn_in(w, async move |root, cx| {
            let ok = matches!(answer.await, Ok(1));
            drop(permit);
            if !ok {
                return;
            }
            let Ok(Some(job)) = root.update(cx, |r, cx| {
                let b = r.dashboard.as_mut()?;
                let t = &mut b.tools;
                if b.focus != focus
                    || t.busy
                    || !t
                        .draft()
                        .is_some_and(|d| d.field == field && d.prerequisite == prerequisite)
                    || t.handoff_spec(cx).as_ref() != Some(&spec)
                {
                    return None;
                }
                let tree = &t.trees[t.index];
                let path = tree.path.clone();
                let main = t.trees[tree.base_index].path.clone();
                let branch = tree.branch.clone();
                let data = &t.patch.as_ref()?.data;
                let scope = data.scope;
                let file = data.file().map(str::to_owned);
                t.busy = true;
                cx.notify();
                Some(cx.background_executor().spawn(async move {
                    let current = git::review(&path, &main, scope, file.as_deref())?;
                    ensure!(
                        !current.locked && git::matches_branch(&path, &branch)?,
                        "The branch changed or the worktree is locked. Reopen Worktrees."
                    );
                    Ok::<_, anyhow::Error>(current)
                }))
            }) else {
                return;
            };
            let result = job.await;
            let _ = cx.update(|w, cx| {
                root.update(cx, |r, cx| {
                    let Some(b) = &mut r.dashboard else { return };
                    if b.focus != focus {
                        return;
                    }
                    let t = &mut b.tools;
                    t.busy = false;
                    cx.notify();
                    // Git can be slow. Recheck consent and the active profile
                    // after it returns, immediately before scheduling storage.
                    if !t
                        .draft()
                        .is_some_and(|d| d.field == field && d.prerequisite == prerequisite)
                        || t.handoff_spec(cx).as_ref() != Some(&spec)
                    {
                        return;
                    }
                    let data = &t.patch.as_ref().unwrap().data;
                    match result {
                        Ok(current)
                            if current.checkout == data.checkout
                                && current.head == data.head
                                && current.paths == data.paths
                                && current
                                    .diff
                                    .as_ref()
                                    .is_ok_and(|diff| Some(diff) == data.diff.as_ref().ok()) =>
                        {
                            t.tasks.source = agent_tasks::path(cx);
                            let change = match prerequisite {
                                Some(parent) => Change::AddAfter(spec, parent),
                                None => Change::Add(spec),
                            };
                            r.task_request(Some(change), w, cx);
                        }
                        Ok(current) if t.patch.as_ref().unwrap().same_handoff_target(&current) => {
                            let old = t.patch.as_mut().unwrap();
                            let mut next = Review::new(current);
                            next.keep_file_scroll(old);
                            next.restore_check(old, None);
                            next.paused_handoff = old.draft.take();
                            *old = next;
                            t.message.clear();
                            b.focus.focus(w);
                        }
                        Ok(_) => {
                            t.message =
                                "The checkout changed. Return to Review and refresh before saving."
                                    .into()
                        }
                        Err(e) => t.message = e.to_string(),
                    }
                })
            });
        })
        .detach();
    }
}

pub(super) fn view(review: &Review, draft: &Draft, tree: &git::Tree, w: &Window, cx: &Cx) -> Div {
    let editing = draft.field.read(cx).focus.is_focused(w);
    let mut recipients = row();
    for (i, name) in ["Codex", "Claude Code"].into_iter().enumerate() {
        recipients = recipients.child(
            button(
                ("recipient", i),
                name,
                draft.provider == i,
                cx,
                move |r, w, cx| r.choose_recipient(i, w, cx),
            )
            .child(crate::keycap::cap((i + 1).to_string()).when(editing, |d| d.opacity(0.45))),
        );
    }
    let data = &review.data;
    let target = data
        .file()
        .map(display_path)
        .unwrap_or_else(|| file_count(data));
    div().w_full().max_w(px(720.)).mx_auto().flex().flex_col().gap_3()
        .child(row().child(button("handoff-back","‹ Review",false,cx,Root::cancel_handoff).child(crate::keycap::cap("Esc")).mr_2()).child(title("Hand off to agent")))
        .child(panel().p_4().gap_3()
            .child(row().child(badge(tree.branch.clone(),color::accent()).mr_2()).child(muted(format!("{} · {}",scope(data),short_head(data)))))
            .child(div().text_sm().child(target))
            .child(muted(tree.path.display().to_string()).font_family(FONT_FAMILY))
            .child(muted("Launch checks this branch and checkout. The agent sees live edits, including uncommitted changes.")))
        .child(panel().p_4().gap_3()
            .child(row().child(title("Next agent").text_base().mr_2()).child(recipients))
            .child(row().child(button("handoff-dependency", "Prerequisite",draft.prerequisite.is_some(),cx,Root::next_prerequisite).child(crate::keycap::cap("D").when(editing, |d| d.opacity(0.45))))
                .when_some(draft.prerequisite.as_ref(), |d, item| d
                    .child(muted(prerequisite_label(item)).ml_2().min_w_0().truncate())
                    .child(button("handoff-clear","Clear",false,cx,Root::clear_prerequisite).child(crate::keycap::cap("X").when(editing, |d| d.opacity(0.45))).ml_auto())))
            .child(row().justify_between().child(title("Task prompt").text_base()).child(crate::keycap::pair("Shift+Enter","New line")))
            .child(div().bg(color::background()).rounded_md().p_2().border_1().border_color(if editing {color::selected_border()}else{color::border()}).child(draft.field.clone()))
            .child(muted("Saves the prompt and launch settings locally. No diff or transcript is attached."))
            .child(row().child(muted("Manual launch from Tasks")).child(primary(button("handoff-save","Save task",false,cx,Root::save_handoff)).py_1().child(crate::keycap::cap("Enter")).ml_auto())))
}

#[cfg(all(test, unix, feature = "ui-tests"))]
mod tests {
    use super::{Page, Preferences, agent_tasks, git};
    use crate::{
        preferences::AppearanceBaseline,
        window_view::agent_ui_tests::{pane, setup, workspace},
    };
    #[gpui::test]
    fn agent_review_handoff_isolated_launch(cx: &mut gpui::TestAppContext) {
        use std::{fs, time::Duration};
        setup(cx);
        let (dir, repo) = git::fixture().unwrap();
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let board = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
            agent_tasks::path(cx).unwrap()
        });
        let base = git::git(&repo, &["rev-parse", "HEAD"])
            .unwrap()
            .trim()
            .to_owned();
        let spec = agent_tasks::Spec {
            review_source: Some(git::task_checkout(&repo).unwrap()),
            workspace: "Retry review".into(),
            directory: repo.clone(),
            provider: 0,
            task: "Inspect retry".into(),
            isolated: false,
            base: base.clone(),
            branch: String::new(),
            split: false,
        };
        agent_tasks::change(&board, agent_tasks::Change::Add(spec)).unwrap();
        fs::write(repo.join("shared file"), "later commit").unwrap();
        git::git(
            &repo,
            &[
                "-c",
                "user.name=Example",
                "-c",
                "user.email=test@example.org",
                "commit",
                "--no-gpg-sign",
                "-am",
                "Advance main",
            ],
        )
        .unwrap();
        fs::write(repo.join("shared file"), "in progress").unwrap();
        let h = cx.add_window(workspace);
        for key in ["ctrl-alt-a", "b", "enter"] {
            cx.simulate_keystrokes(h.into(), key);
            cx.run_until_parked();
        }
        h.update(cx, |r, w, cx| {
            let t = r.tool();
            t.isolated = true;
            t.fields[2].update(cx, |f, cx| f.replace_draft("review/test", cx));
            r.launch_with(w, cx, None, |_, _| {
                Ok(vec![
                    "/bin/sh".into(),
                    "-c".into(),
                    "cat 'shared file' > observed && exec /bin/cat".into(),
                ])
            });
        })
        .unwrap();
        cx.run_until_parked();
        let b = agent_tasks::load(&board).unwrap();
        let launched = b.items[0].checkout.as_ref().unwrap();
        assert_eq!(launched.branch, "review/test");
        assert_eq!(
            git::git(&launched.root, &["rev-parse", "HEAD"])
                .unwrap()
                .trim(),
            base
        );
        let observed = launched.root.join("observed");
        for _ in 0..100 {
            if fs::read_to_string(&observed).as_deref().ok() == Some("base\n") {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(fs::read_to_string(observed).unwrap(), "base\n");
        assert_eq!(
            fs::read_to_string(repo.join("shared file")).unwrap(),
            "in progress"
        );
        assert!(!repo.join("observed").exists());
    }

    #[gpui::test]
    fn agent_review_handoff_edited_consent_stale_and_privacy(cx: &mut gpui::TestAppContext) {
        setup(cx);
        let (dir, path) = git::fixture().unwrap();
        let file = path.join("shared file");
        std::fs::write(&file, "PRIVATE DIFF BYTES\n").unwrap();
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let board = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs.clone()));
            agent_tasks::path(cx).unwrap()
        });
        let h = cx.add_window(workspace);
        let keys = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        keys(cx, "ctrl-alt-a");
        let original = h
            .update(cx, |r, w, cx| {
                r.show_agent_tools("g", Some(path.clone()), w, cx);
                pane(r, 0, cx)
            })
            .unwrap();
        cx.run_until_parked();
        for k in ["enter", "3", "down", "h"] {
            keys(cx, k);
        }
        h.update(cx, |r, _, cx| {
            let spec = r.tool().handoff_spec(cx).unwrap();
            assert!(spec.task.contains("shared file") && !spec.task.contains("PRIVATE"));
            assert_eq!(spec.directory, path);
        })
        .unwrap();
        keys(cx, "2");
        h.update(cx, |r, w, cx| {
            let f = r.tool().draft().unwrap().field.clone();
            assert!(f.read(cx).focus.is_focused(w));
            f.update(cx, |f, cx| f.replace_draft("Check the retry path", cx));
        })
        .unwrap();
        keys(cx, "enter");
        assert!(cx.pending_prompt().unwrap().1.contains("Claude Code"));
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert!(!board.exists());
        keys(cx, "enter");
        // A replacement at the same path can have the same HEAD, branch
        // and patch. Restoring the original should permit a new review.
        let moved = git::replace_fixture(dir.path(), &path).unwrap();
        cx.simulate_prompt_answer("Save task");
        cx.run_until_parked();
        assert!(!board.exists());
        h.update(cx, |r, _, _| {
            assert!(
                r.tool().message.contains("checkout changed"),
                "{}",
                r.tool().message
            )
        })
        .unwrap();
        std::fs::rename(&path, dir.path().join("replacement")).unwrap();
        std::fs::rename(&moved, &path).unwrap();
        for k in ["escape", "r", "h", "2"] {
            keys(cx, k);
        }
        h.update(cx, |r, _, cx| {
            r.tool()
                .draft()
                .unwrap()
                .field
                .update(cx, |f, cx| f.replace_draft("Check the retry path", cx));
        })
        .unwrap();
        keys(cx, "enter");
        std::fs::write(&file, "changed during confirmation\n").unwrap();
        cx.simulate_prompt_answer("Save task");
        cx.run_until_parked();
        assert!(!board.exists());
        let mut visual = gpui::VisualTestContext::from_window(h.into(), cx);
        assert!(visual.debug_bounds("handoff-recheck").is_some());
        h.update(cx, |r, w, _| {
            assert!(r.dashboard.as_ref().unwrap().focus.is_focused(w));
            let patch = r.tool().patch.as_ref().unwrap();
            assert!(patch.draft.is_none() && patch.paused_handoff.is_some());
            assert!(
                patch
                    .data
                    .diff
                    .as_ref()
                    .unwrap()
                    .contains("changed during confirmation")
            );
        })
        .unwrap();
        keys(cx, "r");
        keys(cx, "h");
        h.update(cx, |r, _, cx| {
            let spec = r.tool().handoff_spec(cx).unwrap();
            assert_eq!(spec.task, "Check the retry path");
            assert_eq!(spec.provider, 1);
        })
        .unwrap();
        assert!(cx.pending_prompt().is_none() && !board.exists());
        keys(cx, "enter");
        cx.simulate_prompt_answer("Save task");
        cx.run_until_parked();
        let saved = agent_tasks::load(&board).unwrap();
        assert_eq!(saved.items.len(), 1);
        let spec = &saved.items[0].spec;
        assert_eq!(spec.task, "Check the retry path");
        assert_eq!(spec.provider, 1);
        assert_eq!(spec.directory, path);
        assert!(!spec.isolated);
        assert_eq!(
            spec.base,
            git::git(&path, &["rev-parse", "HEAD"]).unwrap().trim()
        );
        let mut moved_base = spec.clone();
        moved_base.base = "HEAD".into();
        assert!(moved_base.isolation_base().is_err());
        assert!(agent_tasks::Run::start(&board, saved.items[0].clone(), moved_base).is_err());
        assert_eq!(spec.review_source.as_ref().unwrap().branch, "main");
        let mut unbound = spec.clone();
        unbound.review_source = None;
        assert!(agent_tasks::Run::start(&board, saved.items[0].clone(), unbound).is_err());
        let moved = git::replace_fixture(dir.path(), &path).unwrap();
        assert!(git::verify_handoff(spec).is_err());
        std::fs::rename(&path, dir.path().join("second-clone")).unwrap();
        std::fs::rename(moved, &path).unwrap();
        git::git(&path, &["switch", "-c", "another"]).unwrap();
        assert!(git::verify_handoff(spec).is_err());
        git::git(&path, &["switch", "main"]).unwrap();
        let lock = path.join(".git/locked");
        std::fs::write(&lock, "maintenance").unwrap();
        assert!(git::verify_handoff(spec).is_err());
        std::fs::remove_file(lock).unwrap();
        git::git(
            &path,
            &[
                "-c",
                "user.name=Example",
                "-c",
                "user.email=test@example.org",
                "commit",
                "--no-gpg-sign",
                "-am",
                "After review",
            ],
        )
        .unwrap();
        std::fs::write(&file, "new edits since review").unwrap();
        let plan = git::plan_task(spec, "review/retry").unwrap();
        assert_eq!(plan.commit, spec.base);
        let isolated = plan.create().unwrap();
        plan.verify_checkout().unwrap();
        assert_eq!(
            std::fs::read_to_string(isolated.join("shared file")).unwrap(),
            "base\n"
        );
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "new edits since review"
        );
        git::verify_handoff(spec).unwrap();
        assert_eq!(agent_tasks::load(&board).unwrap().items[0].attempts, 0);
        h.update(cx, |r, w, cx| {
            assert!(r.tool().page == Page::Tasks && !r.tool().handing_off());
            assert_eq!(r.workspace_state.entries.len(), 2);
            assert!(!original.read(cx).session.process_exited());
            assert!(r.task_key("enter", w, cx));
            assert_eq!(r.tool().spec(cx).review_source, spec.review_source);
        })
        .unwrap();
        for idx in [4, 3] {
            keys(cx, "tab");
            h.update(cx, |r, w, cx| {
                assert!(r.tool().fields[idx].read(cx).focus.is_focused(w));
            })
            .unwrap();
        }
        h.update(cx, |r, _, _| r.tool().isolated = true).unwrap();
        keys(cx, "tab");
        h.update(cx, |r, w, cx| {
            assert!(r.tool().fields[2].read(cx).focus.is_focused(w));
            assert_eq!(r.tool().spec(cx).base, spec.base);
            r.show_agent_tools("g", Some(path.clone()), w, cx);
        })
        .unwrap();
        cx.run_until_parked();
        for k in ["enter", "3", "h"] {
            keys(cx, k);
        }
        keys(cx, "d");
        keys(cx, "x");
        h.update(cx, |r, _, _| {
            assert!(r.tool().draft().unwrap().prerequisite.is_none())
        })
        .unwrap();
        for k in ["d", "enter"] {
            keys(cx, k);
        }
        assert!(cx.pending_prompt().unwrap().1.contains("approval of #1"));
        cx.simulate_prompt_answer("Save task");
        cx.run_until_parked();
        let queued = agent_tasks::load(&board).unwrap();
        assert_eq!(queued.items[1].requires, [1]);
        assert!(!queued.ready(&queued.items[1]));
        assert_eq!(queued.items[1].attempts, 0);
        h.update(cx, |r, _, _| assert!(r.tool().page == Page::Tasks))
            .unwrap();
        h.update(cx, |r, w, cx| {
            r.show_agent_tools("g", Some(path.clone()), w, cx)
        })
        .unwrap();
        cx.run_until_parked();
        for k in ["enter", "3", "h", "d", "d"] {
            keys(cx, k);
        }
        h.update(cx, |r, _, cx| {
            assert_eq!(
                r.tool().draft().unwrap().prerequisite.as_ref().unwrap().id,
                1
            );
            assert!(r.tool().handing_off());
            prefs.agents_privacy = true;
            cx.set_global(prefs);
            cx.notify();
        })
        .unwrap();
        cx.run_until_parked();
        h.update(cx, |r, _, _| assert!(!r.tool().handing_off()))
            .unwrap();
    }
}
