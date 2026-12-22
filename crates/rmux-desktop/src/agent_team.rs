//! Review every assignment before starting independent worktrees. Preparation
//! is ordered to avoid racing Git locks. Agents run concurrently in separate PTYs.
use super::*;
use crate::agent_channel as channel;
use std::{collections::BTreeSet, ffi::OsString};

#[derive(Default)]
pub(super) struct Team {
    pub selected: BTreeSet<u64>,
    pub review: Vec<Member>,
    pub messaging: bool,
    pub instructions: bool,
    pub usage: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Member {
    original: Item,
    tree: git::WorktreePlan,
}

fn preview(items: Vec<Item>) -> Result<Vec<Member>> {
    ensure!(items.len() >= 2, "Select at least two ready tasks.");
    let mut destinations = BTreeSet::new();
    let mut branches = BTreeSet::new();
    let mut members = vec![];
    for item in items {
        let spec = &item.spec;
        // Older queued retries can still point at their retained checkout.
        let retained = item
            .checkout
            .as_ref()
            .is_some_and(|tree| tree.branch == spec.branch);
        let branch = if spec.isolated && !retained {
            spec.branch.clone()
        } else {
            item.fresh_branch()
        };
        let tree = git::plan_task(spec, &branch)
            .with_context(|| format!("Check task #{} · {}", item.id, spec.workspace))?;
        ensure!(
            destinations.insert(tree.path.to_string_lossy().to_lowercase())
                && branches.insert((tree.common.clone(), tree.branch.to_lowercase())),
            "Two assignments use the same branch or folder. Choose distinct branches."
        );
        members.push(Member {
            original: item,
            tree,
        });
    }
    Ok(members)
}

struct Assignment {
    tree: git::WorktreePlan,
    command: Vec<OsString>,
    run: tasks::Run,
}
fn claim(
    path: &Path,
    members: Vec<Member>,
    command: impl Fn(usize, &str) -> Result<Vec<OsString>>,
) -> Result<Vec<Assignment>> {
    let mut specs = vec![];
    let mut plans = vec![];
    for Member { original, tree } in members {
        let mut spec = original.spec.clone();
        git::verify_handoff(&spec)?;
        ensure!(
            spec.directory.canonicalize()? == tree.source,
            "Task folder changed. Review the team again."
        );
        tree.check()?;
        let argv = command(spec.provider, &spec.task)?;
        spec.isolated = true;
        spec.base = tree.base.clone();
        spec.branch = tree.branch.clone();
        specs.push((original, spec));
        plans.push((tree, argv));
    }
    Ok(tasks::claim_team(path, specs)?
        .into_iter()
        .zip(plans)
        .map(|(run, (tree, command))| Assignment { tree, command, run })
        .collect())
}

impl Assignment {
    fn checkout(mut self) -> Result<Self> {
        let tree = &self.tree;
        let run = &mut self.run;
        let result = (|| -> Result<()> {
            tree.check()?;
            git::verify_handoff(&run.item.spec)?;
            ensure!(
                tasks::load(&run.path)?.get(run.item.id) == Some(&run.item),
                "Task was changed or cancelled."
            );
            tree.create()?;
            run.bind_checkout(git::task_checkout(&tree.path)?)?;
            Ok(())
        })();
        if let Err(e) = result {
            let _ = run.report(Action::Fail);
            anyhow::bail!(
                "{e:#} Check task status. Any worktree at {} was retained.",
                tree.path.display()
            );
        }
        Ok(self)
    }

    fn prepare(
        self,
        settings: LaunchSettings,
        remember: bool,
        membership: Option<channel::Membership>,
        usage: Option<gpui::BackgroundExecutor>,
    ) -> Result<PreparedLaunch> {
        let Self {
            tree,
            command,
            mut run,
        } = self;
        let spec = run.item.spec.clone();
        let provider = spec.provider;
        let start = (|| -> Result<_> {
            let mut env = provider_environment();
            if let Some(member) = &membership {
                member.grant(&mut env)?;
            }
            let usage = usage
                .map(|executor| crate::agent_usage::Monitor::bind(provider, &mut env, &executor))
                .transpose()?;
            let capture = if remember {
                Some(crate::agent_resume::Capture::bind(provider, &mut env)?)
            } else {
                None
            };
            let path = tree.path.clone();
            let (first, second) =
                settings.prepare_checked(&path, &command, &env, spec.split, false, || {
                    #[cfg(unix)]
                    tree.verify_checkout()?;
                    git::verify_handoff(&spec)?;
                    ensure!(
                        Some(git::task_checkout(&path)?) == run.item.checkout,
                        "Worktree changed during checkout."
                    );
                    run.finish_setup()
                })?;
            Ok((path, first, second, capture, usage))
        })();
        match start {
            Ok((path, first, second, capture, usage)) => Ok(PreparedLaunch {
                usage,
                membership,
                path,
                first,
                second,
                capture,
                name: spec.workspace.clone(),
                only: false,
                provider,
                summary: spec.task.chars().take(160).collect(),
                run: Some(run),
            }),
            Err(e) => {
                let status = if run.report(Action::Fail).is_ok() {
                    "Marked failed."
                } else {
                    "Check current task status."
                };
                anyhow::bail!(
                    "{e:#} {status} Any worktree at {} was kept.",
                    tree.path.display()
                )
            }
        }
    }
}

impl Root {
    pub(super) fn review_team(&mut self, cx: &mut Cx) {
        let Some(path) = tasks::path(cx) else { return };
        let t = self.tool();
        let items = t
            .tasks
            .board
            .items
            .iter()
            .filter(|x| t.tasks.team.selected.contains(&x.id) && t.tasks.board.ready(x))
            .cloned()
            .collect::<Vec<_>>();
        if items.len() != t.tasks.team.selected.len() || items.len() < 2 {
            t.message = "Select at least two ready tasks.".into();
            return;
        }
        t.busy = true;
        t.tasks.team.messaging = false;
        t.tasks.team.instructions = false;
        t.tasks.team.usage = false;
        t.message = "Checking repositories…".into();
        let focus = self.dashboard.as_ref().unwrap().focus.clone();
        let job = cx
            .background_executor()
            .spawn(async move { preview(items) });
        cx.spawn(async move |root, cx| {
            let result = job.await;
            let _ = root.update(cx, |r, cx| {
                let Some(b) = &mut r.dashboard else { return };
                if b.focus != focus || b.tools.page != Page::Tasks {
                    return;
                }
                b.tools.busy = false;
                b.tools.message.clear();
                if tasks::path(cx) == Some(path) {
                    match result {
                        Ok(plan) => b.tools.tasks.team.review = plan,
                        Err(e) => b.tools.message = format!("{e:#}"),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn confirm_team(
        &mut self,
        w: &mut Window,
        cx: &mut Cx,
        command: impl Fn(usize, &str) -> Result<Vec<OsString>> + Send + 'static,
    ) {
        let Some(path) = tasks::path(cx) else { return };
        let members = self.tool().tasks.team.review.clone();
        let usage = self.tool().tasks.team.usage;
        let messaging = self.tool().tasks.team.messaging;
        if members.len() < 2 {
            return;
        }
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        let title = format!("Launch {} agents in separate worktrees?", members.len());
        let sharing = if messaging && members.iter().any(|m| m.original.spec.provider == 0) {
            "Messaging is on for these agents and their child processes. Codex gets four local rmux_team MCP tools for this launch. Check the extra instructions in review."
        } else if messaging {
            "Messaging is on. Agents and their child processes can read and post in one shared local channel. They receive the extra instructions shown in review."
        } else {
            "Team messaging is off."
        };
        let usage_note = if usage {
            "Usage reporting is on for this launch."
        } else {
            "Usage reporting is off."
        };
        let detail = format!(
            "Each agent receives its reviewed prompt as a command argument. Git creates a branch and worktree per task. Worktrees share repository settings and permissions. Successful launches stay open if another fails.\n\n{sharing}\n{usage_note}"
        );
        let answer = w.prompt(
            PromptLevel::Warning,
            &title,
            Some(&detail),
            &["Cancel", "Launch team"],
            cx,
        );
        let focus = self.dashboard.as_ref().unwrap().focus.clone();
        cx.spawn_in(w, async move |root, cx| {
            let ok = matches!(answer.await, Ok(1));
            drop(permit);
            if !ok {
                return;
            }
            let _ = cx.update(|w, cx| {
                root.update(cx, |r, cx| {
                    if r.dashboard.as_ref().is_some_and(|b| {
                        b.focus == focus
                            && b.tools.page == Page::Tasks
                            && !b.tools.busy
                            && b.tools.tasks.team.usage == usage
                            && b.tools.tasks.team.messaging == messaging
                            && b.tools.tasks.team.review == members
                    }) && tasks::path(cx).as_ref() == Some(&path)
                    {
                        r.dispatch_team(path, members, command, w, cx);
                    }
                })
            });
        })
        .detach();
    }

    fn can_start_member(&self, focus: &FocusHandle, path: &Path, remember: bool, cx: &App) -> bool {
        tasks::path(cx).as_deref() == Some(path)
            && self.automation_available(cx).is_ok()
            && self
                .dashboard
                .as_ref()
                .is_some_and(|b| b.focus == *focus && b.tools.page == Page::Tasks)
            && self.workspace_state.entries.len() < 64
            && (!remember || crate::agent_resume::enabled(cx))
    }

    fn dispatch_team(
        &mut self,
        path: PathBuf,
        members: Vec<Member>,
        command: impl Fn(usize, &str) -> Result<Vec<OsString>> + Send + 'static,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let count = members.len();
        let usage = self.tool().tasks.team.usage;
        let messaging = self.tool().tasks.team.messaging;
        if self.command_launching
            || self.automation_available(cx).is_err()
            || self.workspace_state.entries.len() + count > 64
        {
            self.tool().message = "Window busy or insufficient workspace slots.".into();
            cx.notify();
            return;
        }
        let prefs = cx.global::<Preferences>();
        let settings = LaunchSettings {
            scroll: prefs.scrollback_bytes(),
            colors: prefs.terminal_colors(),
            palette: prefs.effective_palette(),
        };
        let remember = crate::agent_resume::enabled(cx);
        let focus = self.dashboard.as_ref().unwrap().focus.clone();
        self.command_launching = true;
        self.tool().busy = true;
        self.tool().message = "Validating team assignments…".into();
        cx.notify();
        let file = path.clone();
        let job = cx.background_executor().spawn(async move {
            let grants = if messaging {
                let ids = members.iter().map(|m| m.original.id).collect::<Vec<_>>();
                channel::open(&file, &ids)?
                    .into_iter()
                    .map(Some)
                    .collect::<Vec<_>>()
            } else {
                (0..count).map(|_| None).collect()
            };
            let assignments = claim(&file, members, |provider, task| {
                if messaging {
                    let prompt = format!("{task}\n\n{}", channel::instructions(provider));
                    ensure!(
                        prompt.len() <= 8192,
                        "Shorten the prompt to leave space for channel instructions."
                    );
                    let mut argv = command(provider, &prompt)?;
                    if provider == 0 {
                        ensure!(argv.get(1).is_some_and(|a| a == "codex"), "Expected a Codex team launcher.");
                        argv[1] = "team-codex".into();
                    }
                    Ok(argv)
                } else {
                    command(provider, task)
                }
            })?;
            Ok::<_, anyhow::Error>(assignments.into_iter().zip(grants).collect::<Vec<_>>())
        });
        cx.spawn_in(w, async move |root, cx| {
            let mut errors = vec![];
            let mut launched = 0;
            let mut unsuccessful = Vec::new();
            let assignments = match job.await {
                Ok(assignments) => assignments,
                Err(e) => {
                    errors.push(format!("{e:#}"));
                    vec![]
                }
            };
            if let Some((_, Some(member))) = assignments.first() {
                let _ = cx.update(|_, cx| channel::register(&member.room, cx));
            }
            for (assignment, membership) in assignments {
                let id = assignment.run.item.id;
                let allowed = cx
                    .update(|_, cx| {
                        root.update(cx, |r, cx| {
                            if !r.can_start_member(&focus, &path, remember, cx) {
                                return false;
                            }
                            r.tool().message =
                                format!("Starting task #{id} · {launched} of {count} started");
                            cx.notify();
                            true
                        })
                    })
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or(false);
                let checkout = cx
                    .background_executor()
                    .spawn(async move {
                        if !allowed {
                            assignment.run.report(Action::Fail)?;
                            anyhow::bail!("Skipped because the window or settings changed.");
                        }
                        assignment.checkout()
                    })
                    .await;
                let assignment = match checkout {
                    Err(e) => {
                        unsuccessful.push(id);
                        errors.push(format!("#{id} · {e:#}"));
                        continue;
                    }
                    Ok(value) => value,
                };
                // Checkout can take several seconds. Recheck consent and window
                // ownership before sending this member's prompt to a provider.
                let allowed = cx
                    .update(|_, cx| {
                        root.update(cx, |r, cx| r.can_start_member(&focus, &path, remember, cx))
                    })
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or(false);
                let executor = cx.background_executor().clone();
                let prepared = cx
                    .background_executor()
                    .spawn(async move {
                        if !allowed {
                            assignment.run.report(Action::Fail)?;
                            anyhow::bail!(
                                "Launch skipped. Retained {}.",
                                assignment.tree.path.display()
                            );
                        }
                        let launch = assignment.prepare(
                            settings,
                            remember,
                            membership,
                            usage.then(|| executor.clone()),
                        )?;
                        if let Some(capture) = &launch.capture {
                            capture.protect_shutdown(&launch.first.session, &executor);
                        }
                        Ok::<_, anyhow::Error>(launch)
                    })
                    .await;
                let launch = match prepared {
                    Ok(launch) => launch,
                    Err(e) => {
                        unsuccessful.push(id);
                        errors.push(format!("#{id} · {e:#}"));
                        continue;
                    }
                };
                let attached = cx
                    .update(|w, cx| root.update(cx, |r, cx| r.attach_launch(launch, w, cx)))
                    .and_then(|x| x)
                    .and_then(|x| x);
                match attached {
                    Ok(_) => launched += 1,
                    Err(e) => {
                        unsuccessful.push(id);
                        errors.push(format!(
                            "#{id} · Check the retained worktree and reconcile the task. {e:#}"
                        ));
                    }
                }
            }
            let file = path.clone();
            let board = cx
                .background_executor()
                .spawn(async move { tasks::refresh(&file) })
                .await;
            let _ = cx.update(|_, cx| {
                root.update(cx, |r, cx| {
                    r.command_launching = false;
                    let status = format!("Started {launched} of {count} agents.");
                    if r.dashboard
                        .as_ref()
                        .is_some_and(|b| b.focus == focus && b.tools.page == Page::Tasks)
                    {
                        let t = r.tool();
                        t.busy = false;
                        t.tasks = Tasks::default();
                        t.message.clear();
                        if tasks::path(cx).as_ref() == Some(&path) {
                            match board {
                                Ok(board) => {
                                    if let Some(pos) = board.items.iter().position(|item| {
                                        item.phase == Phase::Failed
                                            && unsuccessful.contains(&item.id)
                                    }) {
                                        t.tasks.selected = pos;
                                        t.tasks.scroll.scroll_to_item(pos);
                                    }
                                    t.tasks.source = Some(path);
                                    t.tasks.board = board;
                                }
                                Err(e) => errors.push(e.to_string()),
                            }
                            t.message = std::iter::once(status)
                                .chain(errors)
                                .collect::<Vec<_>>()
                                .join("\n");
                        }
                    } else {
                        r.notice = Some(status);
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }
}

pub(super) fn review(team: &Team, cx: &Cx) -> Div {
    let mut body=div().flex().flex_col().gap_3()
        .child(title(format!("Review team · {} agents",team.review.len())))
        .child(muted("Each task runs in a new Git worktree. Only committed files from the shown revision are included. Check the prompts and paths before launching."));
    if crate::agent_usage::allowed(cx) {
        body = body.child(usage_control(
            team.usage,
            team.review.iter().any(|m| m.original.spec.provider == 1),
            team.review.iter().any(|m| m.original.spec.provider == 0),
            cx,
            |r, _, _| {
                let team = &mut r.tool().tasks.team;
                team.usage = !team.usage;
            },
        ));
    }
    if cfg!(unix) {
        let label = if team.messaging {
            "✓ Team channel on"
        } else {
            "Enable team channel"
        };
        let toggle = button("team-messages", label, team.messaging, cx, |r, _, _| {
            let team = &mut r.tool().tasks.team;
            team.messaging = !team.messaging;
        })
        .child(crate::keycap::cap("C"));
        let codex = team.review.iter().any(|m| m.original.spec.provider == 0);
        let claude = team.review.iter().any(|m| m.original.spec.provider == 1);
        let controls = row().child(toggle).when(team.messaging, |d| {
            let label = if team.instructions { "Hide instructions" } else { "View instructions" };
            d.child(
                button("team-instructions", label, false, cx, |r, _, _| {
                    let team = &mut r.tool().tasks.team;
                    team.instructions = !team.instructions;
                })
                .child(crate::keycap::cap("I")),
            )
        });
        let info = panel().gap_2().child(controls)
            .child(muted("Agents and their child processes share the last 64 posts in memory. Revoke access from Tasks."))
            .when(team.messaging && codex, |d| d.child(muted(
                "Codex gets four local MCP tools for this launch only. Review tool requests in its terminal.",
            )))
            .when(team.messaging && team.instructions, |d| {
                d.when(codex, |d| d
                    .child(title("Added to Codex prompts").text_sm())
                    .child(muted(channel::CODEX)))
                 .when(claude, |d| d
                    .child(title("Added to Claude Code prompts").text_sm())
                    .child(muted(channel::CLAUDE)))
                 .child(title("Added to every prompt").text_sm())
                 .child(muted(channel::COMMON))
            });
        body = body.child(info);
    }
    for member in &team.review {
        let spec = &member.original.spec;
        let tree = &member.tree;
        body = body.child(
            panel()
                .child(
                    row()
                        .child(badge(
                            if spec.provider == 0 {
                                "Codex"
                            } else {
                                "Claude Code"
                            },
                            color::accent(),
                        ))
                        .child(title(format!(
                            "#{} · {}",
                            member.original.id, spec.workspace
                        ))),
                )
                .child(muted(format!(
                    "{} · {} at {} → {}",
                    tree.source.display(),
                    if spec.review_source.is_some() {
                        "review"
                    } else {
                        &tree.base
                    },
                    tree.commit.chars().take(10).collect::<String>(),
                    tree.branch
                )))
                .child(muted(format!(
                    "{}{}",
                    tree.path.display(),
                    if spec.split { " · Shell split" } else { "" }
                )))
                .child(
                    div()
                        .text_sm()
                        .text_color(color::foreground())
                        .child(spec.task.clone()),
                ),
        );
    }
    body.child(
        row()
            .justify_end()
            .child(button("team-back", "Back", false, cx, |r, _, _| {
                r.tool().tasks.team.review.clear()
            }).debug_selector(|| "team-back".into()))
            .child(primary(button(
                "team-start",
                "Launch team",
                true,
                cx,
                |r, w, cx| r.confirm_team(w, cx, agent_command),
            )).debug_selector(|| "team-start".into())),
    )
}

#[cfg(all(test, unix, feature = "ui-tests"))]
mod tests {
    use super::{Action, Change, Phase, Spec, claim, client_command, git, preview, tasks};
    use crate::{
        Preferences,
        preferences::AppearanceBaseline,
        window_view::agent_ui_tests::{setup, workspace},
    };
    use std::{fs, os::unix::fs::PermissionsExt, path::Path, time::Duration};
    fn spec(repo: &Path, provider: usize) -> Spec {
        Spec {
            review_source: None,
            workspace: format!("Worker {provider}"),
            directory: repo.into(),
            task: format!("Inspect file {provider} · $(false)"),
            provider,
            isolated: false,
            split: false,
            branch: String::new(),
            base: "HEAD".into(),
        }
    }
    #[test]
    fn agent_team_interrupted_checkout_recovery() -> anyhow::Result<()> {
        // Exercise the real board and process locks. Simulate loss of the
        // app while some members have not reached their provider yet.
        if let Some(root) = std::env::var_os("RMUX_TEST_TEAM_DIRECTORY") {
            let root = Path::new(&root);
            let path = root.join("board.json");
            let plans = preview(tasks::load(&path)?.items)?;
            let mut assignments = claim(&path, plans, |p, id| {
                client_command("/bin/cat".into(), p, id)
            })?
            .into_iter();
            let mut dispatched = assignments.next().unwrap().checkout()?;
            drop(dispatched.run.finish_setup()?);
            let preparing = assignments.next().unwrap().checkout()?;
            assert!(preparing.run.report(Action::Submit).is_err());
            let pending = assignments.next().unwrap();
            let mut cancelled = assignments.next().unwrap().checkout()?;
            cancelled.run.report(Action::Cancel)?;
            assert!(cancelled.run.finish_setup().is_err());
            fs::write(root.join("ready"), b"")?;
            let mut line = String::new();
            std::io::stdin().read_line(&mut line)?;
            std::mem::forget((dispatched, preparing, pending, cancelled));
            return Ok(());
        }
        let (dir, repo) = git::fixture()?;
        let path = dir.path().join("board.json");
        for provider in [0, 1, 0, 1] {
            tasks::change(&path, Change::Add(spec(&repo, provider)))?;
        }
        let mut child = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", std::thread::current().name().unwrap()])
            .env("RMUX_TEST_TEAM_DIRECTORY", dir.path())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()?;
        for _ in 0..1000 {
            if dir.path().join("ready").exists() || child.try_wait()?.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let live = tasks::refresh(&path)?;
        let output = child.wait_with_output()?;
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && log.contains("1 passed"), "{log}");
        assert!(!live.items[0].setup_pending);
        assert!(live.items[1].setup_pending && live.items[1].checkout.is_some());
        assert!(live.items[2].setup_pending && live.items[2].checkout.is_none());
        assert!(
            live.items[..3]
                .iter()
                .all(|item| item.phase == Phase::Running)
        );
        assert_eq!(live.items[3].phase, Phase::Cancelled);
        let after = tasks::refresh(&path)?;
        assert_eq!(after.items[0], live.items[0]);
        assert!(!live.needs_result_check(&live.items[0]));
        assert!(after.needs_result_check(&after.items[0]));
        assert_eq!(after.items[3], live.items[3]);
        for i in [1, 2] {
            assert_eq!(after.items[i].phase, Phase::Failed);
            assert_eq!(after.items[i].checkout, live.items[i].checkout);
        }
        assert_eq!(tasks::refresh(&path)?.items, after.items);
        let checkout = after.items[1].checkout.clone().unwrap();
        assert!(checkout.root.join("shared file").is_file());
        let queued = tasks::change(&path, Change::Edit(after.items[1].clone(), Action::Retry))?;
        assert!(!queued.items[1].setup_pending);
        assert_ne!(queued.items[1].spec.branch, checkout.branch);
        assert_eq!(queued.items[1].attempts, 1);
        Ok(())
    }

    #[test]
    fn agent_team_changed_checkout_stops_before_spawn() -> anyhow::Result<()> {
        let (dir, repo) = git::fixture()?;
        let path = dir.path().join("board.json");
        tasks::change(&path, Change::Add(spec(&repo, 0)))?;
        let board = tasks::change(&path, Change::Add(spec(&repo, 1)))?;
        let plans = preview(board.items)?;
        let mut assignments = claim(&path, plans, |_, _| {
            Ok(vec!["/usr/bin/touch".into(), "received".into()])
        })?;
        let member = assignments.remove(0).checkout()?;
        let worktree = member.tree.path.clone();
        git::git(&worktree, &["branch", "-m", "different"])?;
        let settings = super::LaunchSettings {
            scroll: 8192,
            colors: [None; 3],
            palette: None,
        };
        let result = member.prepare(settings, false, None, None);
        assert!(
            result
                .err()
                .unwrap()
                .to_string()
                .contains("reviewed target")
        );
        assert!(!worktree.join("received").exists());
        let b = tasks::refresh(&path)?;
        assert_eq!(b.items[0].phase, Phase::Failed);
        assert!(b.items[0].setup_pending);
        assert_eq!(b.items[1].phase, Phase::Running);
        Ok(())
    }

    #[test]
    fn agent_team_claim_is_atomic_and_rejects_destination_collisions() -> anyhow::Result<()> {
        let (dir, repo) = git::fixture()?;
        let path = dir.path().join("board.json");
        tasks::change(&path, Change::Add(spec(&repo, 0)))?;
        let board = tasks::change(&path, Change::Add(spec(&repo, 1)))?;
        let mut conflict = board.items.clone();
        for (item, branch) in conflict.iter_mut().zip(["test/sub", "test-sub"]) {
            item.spec.isolated = true;
            item.spec.branch = branch.into();
        }
        assert!(preview(conflict).is_err());
        let plans = preview(board.items.clone())?;
        let cmd = |p, id: &str| client_command("/bin/cat".into(), p, id);
        let mut stale = plans.clone();
        stale[0].tree.commit = "bad".into();
        assert!(claim(&path, stale, cmd).is_err());
        let mut moved = plans.clone();
        fs::create_dir(&moved[1].tree.path)?;
        assert!(claim(&path, moved.clone(), cmd).is_err());
        fs::remove_dir(&moved[1].tree.path)?;
        moved[1].original.spec.workspace = "Changed".into();
        assert!(claim(&path, moved, cmd).is_err());
        assert_eq!(tasks::load(&path)?.items, board.items);
        let claims = claim(&path, plans.clone(), cmd)?;
        assert!(claim(&path, plans.clone(), cmd).is_err());
        assert_eq!(claims.len(), 2);
        assert!(plans.iter().all(|m| !m.tree.path.exists()));
        for assignment in claims {
            assignment.run.report(Action::Fail)?;
        }
        Ok(())
    }

    #[gpui::test]
    fn agent_team_review_cancel_and_partial_launch(cx: &mut gpui::TestAppContext) {
        let (dir, repo) = git::fixture().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let path = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
            tasks::path(cx).unwrap()
        });
        for provider in [0, 1, 0] {
            tasks::change(&path, Change::Add(spec(&repo, provider))).unwrap();
        }
        let h = cx.add_window(workspace);
        cx.run_until_parked();
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a b");
        cx.run_until_parked();
        let mut visual = gpui::VisualTestContext::from_window(h.into(), cx);
        let aligned = |visual: &mut gpui::VisualTestContext, first, second| {
            let a = visual.debug_bounds(first).unwrap();
            let b = visual.debug_bounds(second).unwrap();
            assert_eq!(a.top(), b.top());
            assert_eq!(a.bottom(), b.bottom());
        };
        aligned(&mut visual, "task-new", "task-workflows");
        cx.simulate_keystrokes(h.into(), "t down t down t p");
        cx.run_until_parked();
        aligned(&mut visual, "team-back", "team-start");
        let plans = h
            .update(cx, |r, _, _| r.tool().tasks.team.review.clone())
            .unwrap();
        assert_eq!(plans.len(), 3);
        h.update(cx, |r, _, _| assert!(!r.tool().tasks.team.messaging))
            .unwrap();
        cx.simulate_keystrokes(h.into(), "c");
        cx.run_until_parked();
        h.update(cx, |r, _, _| assert!(!r.tool().tasks.team.instructions)).unwrap();
        cx.simulate_keystrokes(h.into(), "i");
        cx.run_until_parked();
        h.update(cx, |r, _, _| assert!(r.tool().tasks.team.instructions)).unwrap();
        cx.simulate_keystrokes(h.into(), "i");
        cx.simulate_keystrokes(h.into(), "enter");
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert!(plans.iter().all(|m| !m.tree.path.exists()));
        cx.update(|cx| assert!(crate::agent_channel::active(cx).is_empty()));
        assert!(
            tasks::load(&path)
                .unwrap()
                .items
                .iter()
                .all(|x| x.phase == Phase::Queued)
        );
        let client = dir.path().join("test client");
        fs::write(
            &client,
            "#!/bin/sh\ntest -S \"$RMUX_TEAM_SOCKET\" && test -n \"$RMUX_TEAM_GRANT\" || exit 1\nprintf '%s\\n' \"$@\" > received\nexec /bin/cat\n",
        )
        .unwrap();
        fs::set_permissions(&client, fs::Permissions::from_mode(0o700)).unwrap();
        h.update(cx, |r, w, cx| {
            r.confirm_team(w, cx, move |provider, id| {
                let mut argv = client_command(client.clone(), provider, id)?;
                if provider == 1 {
                    argv[0] = client.with_file_name("missing-client").into_os_string();
                }
                Ok(argv)
            });
        })
        .unwrap();
        cx.simulate_prompt_answer("Launch team");
        cx.run_until_parked();
        let board = tasks::load(&path).unwrap();
        h.update(cx, |r, _, cx| {
            assert_eq!(r.workspace_state.entries.len(), 4, "{}", r.tool().message);
            assert!(r.tool().message.contains("Started 2 of 3"));
            assert_eq!(r.tool().tasks.selected, 1);
            for index in 2..4 {
                let terminal = crate::window_view::agent_ui_tests::pane(r, index, cx);
                assert!(!terminal.read(cx).session.process_exited());
            }
        })
        .unwrap();
        assert_eq!(
            board.items.iter().map(|x| x.phase).collect::<Vec<_>>(),
            [Phase::Running, Phase::Failed, Phase::Running]
        );
        for (index, m) in plans.iter().enumerate() {
            assert!(m.tree.path.join("shared file").exists());
            let file = m.tree.path.join("received");
            if index == 1 {
                assert!(!file.exists());
                continue;
            }
            for _ in 0..100 {
                if fs::read_to_string(&file).is_ok_and(|s| s.contains("Inspect")) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(
                fs::read_to_string(file).unwrap(),
                format!(
                    "team-codex\n--\n{}\n\n{}\n",
                    m.original.spec.task,
                    crate::agent_channel::instructions(0)
                )
            );
        }
        let room = cx.update(|cx| crate::agent_channel::active(cx).remove(0));
        assert_eq!(room.members(), vec![1, 3]);
        cx.simulate_keystrokes(h.into(), "c down x");
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert_eq!(room.members(), vec![1, 3]);
        cx.simulate_keystrokes(h.into(), "x");
        cx.simulate_prompt_answer("Revoke");
        cx.run_until_parked();
        assert_eq!(room.members(), vec![1]);
        cx.simulate_keystrokes(h.into(), "backspace");
        cx.simulate_prompt_answer("Close channel");
        cx.run_until_parked();
        assert!(room.members().is_empty());
        h.update(cx, |r, _, cx| {
            for i in 2..4 {
                assert!(
                    !crate::window_view::agent_ui_tests::pane(r, i, cx)
                        .read(cx)
                        .session
                        .process_exited()
                );
            }
        })
        .unwrap();
        assert!(!repo.join("received").exists());
        assert_ne!(plans[0].tree.path, plans[2].tree.path);
        cx.simulate_keystrokes(h.into(), "escape enter");
        cx.run_until_parked();
        let queued = tasks::load(&path).unwrap();
        assert_eq!(queued.items[1].phase, Phase::Queued);
        assert_eq!(queued.items[1].checkout, board.items[1].checkout);
        assert_eq!(queued.items[1].spec.branch, "rmux/task-2-2");
        assert_eq!(queued.items[1].attempts, 1);
        let next = tasks::change(&path, Change::Add(spec(&repo, 1))).unwrap();
        let retry = preview(vec![next.items[1].clone(), next.items[3].clone()]).unwrap();
        assert_ne!(retry[0].tree.path, plans[1].tree.path);
        assert!(plans[1].tree.path.is_dir() && !retry[0].tree.path.exists());
        cx.simulate_keystrokes(h.into(), "enter");
        cx.run_until_parked();
        let retry_client = dir.path().join("retry client");
        fs::write(
            &retry_client,
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > received\nexec /bin/cat\n",
        )
        .unwrap();
        fs::set_permissions(&retry_client, fs::Permissions::from_mode(0o700)).unwrap();
        h.update(cx, |r, w, cx| {
            assert_eq!(r.tool().spec(cx), queued.items[1].spec);
            r.launch_with(w, cx, None, move |provider, task| {
                client_command(retry_client, provider, task)
            });
        })
        .unwrap();
        cx.run_until_parked();
        let output = retry[0].tree.path.join("received");
        let expected = format!("claude\n--\n{}\n", board.items[1].spec.task);
        for _ in 0..100 {
            if fs::read_to_string(&output).is_ok_and(|text| text == expected) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(fs::read_to_string(output).unwrap(), expected);
        let after = tasks::load(&path).unwrap();
        assert_eq!(after.items[0], board.items[0]);
        assert_eq!(after.items[2], board.items[2]);
        assert_eq!(after.items[1].phase, Phase::Running);
        assert_eq!(after.items[1].attempts, 2);
        assert_eq!(
            after.items[1].checkout.as_ref().unwrap().root,
            retry[0].tree.path
        );
        assert!(plans[1].tree.path.is_dir() && !plans[1].tree.path.join("received").exists());
        h.update(cx, |r, _, cx| {
            assert_eq!(r.workspace_state.entries.len(), 5);
            for i in 2..5 {
                assert!(
                    !crate::window_view::agent_ui_tests::pane(r, i, cx)
                        .read(cx)
                        .session
                        .process_exited()
                );
            }
        })
        .unwrap();
    }
}
