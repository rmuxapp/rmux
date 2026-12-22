//! Bounded authority lives only in the approving window's async job.
//! No saved schedule, timestamp or task file can authorize a process by itself.
use super::*;
use std::{
    ffi::OsString,
    io::Read,
    os::unix::fs::PermissionsExt,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tasks::schedules::{self as scheduler, Schedule};

#[derive(Clone, PartialEq, Eq)]
struct Runtime {
    client: PathBuf,
    program: PathBuf,
    search: OsString,
    fingerprint: [u8; 32],
}

fn fingerprint(files: &[PathBuf]) -> Result<[u8; 32]> {
    use ring::digest::{Context, SHA256};
    let mut digest = Context::new(&SHA256);
    let mut buf = vec![0; 64 * 1024];
    for path in files {
        digest.update(path.as_os_str().as_encoded_bytes());
        if !path.try_exists()? {
            digest.update(&[0]);
            continue;
        }
        let meta = path.metadata()?;
        ensure!(
            meta.is_file() && meta.len() <= 1024 * 1024 * 1024,
            "Unsupported file for launch review."
        );
        digest.update(&[1]);
        digest.update(&meta.len().to_le_bytes());
        digest.update(&meta.permissions().mode().to_le_bytes());
        let mut file = std::fs::File::open(path)?;
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            digest.update(&buf[..n]);
        }
    }
    Ok(digest.finish().as_ref().try_into().unwrap())
}

fn runtime(spec: &Spec, tree: &git::WorktreePlan) -> Result<Runtime> {
    let args = agent_command(spec.provider, &spec.task)?;
    let client = PathBuf::from(&args[0]).canonicalize()?;
    let path = provider_environment()
        .into_iter()
        .next()
        .map(|(_, v)| v)
        .or_else(|| std::env::var_os("PATH"))
        .context("Missing PATH")?;
    let dirs: Vec<_> = std::env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .collect();
    let search = std::env::join_paths(&dirs)?;
    let program = dirs
        .iter()
        .map(|p| p.join(&args[1]))
        .find(|p| {
            p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
        .context("Missing provider")?;
    let home = PathBuf::from(std::env::var_os("HOME").context("Missing home directory")?);
    let mut files = vec![
        client.clone(),
        program.clone(),
        tree.common.join("config"),
        home.join(".gitconfig"),
    ];
    let (var, dir, names) = if spec.provider == 0 {
        (
            "CODEX_HOME",
            ".codex",
            &["config.toml", "hooks.json", "rules/default.rules"][..],
        )
    } else {
        (
            "CLAUDE_CONFIG_DIR",
            ".claude",
            &["settings.json", "settings.local.json", ".claude.json"][..],
        )
    };
    let config = std::env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(dir));
    ensure!(
        config.is_absolute(),
        "Provider configuration path must be absolute."
    );
    for name in names {
        files.push(config.join(name));
    }
    if spec.provider == 1 {
        files.push(home.join(".claude.json"));
    }
    if let Some(parent) = tree.path.parent() {
        for folder in parent.ancestors() {
            for name in names {
                files.push(folder.join(dir).join(name));
            }
            files.push(folder.join(".mcp.json"));
        }
    }
    let fingerprint = fingerprint(&files).context("Cannot verify provider files.")?;
    Ok(Runtime {
        client,
        program,
        search,
        fingerprint,
    })
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Review {
    schedule: Schedule,
    step: usize,
    tree: git::WorktreePlan,
    runtime: Runtime,
    minutes: u64,
    upcoming: Vec<(i64, git::WorktreePlan)>,
    repeat: bool,
    previous: Option<tasks::Item>,
}
type Resolve = fn(&Spec, &git::WorktreePlan) -> Result<Runtime>;
impl Review {
    fn build(schedule: Schedule, resolve: Resolve) -> Result<Self> {
        let at = schedule.next.context("No upcoming run.")?;
        ensure!(
            !schedule.paused && !schedule.needs_review && at > time::now(),
            "Refresh and select a future run."
        );
        let step = schedule
            .flow
            .steps
            .iter()
            .position(|s| s.requires.is_empty())
            .context("No ready step.")?;
        let spec = &schedule.flow.steps[step].spec;
        let branch = format!("rmux/scheduled-{:08x}-{at}", schedule.id as u32);
        let tree = git::plan(
            &spec.directory,
            if spec.isolated { &spec.base } else { "HEAD" },
            &branch,
        )?;
        let runtime = resolve(spec, &tree)?;
        // Freeze each destination and instant at review. No rolling extension.
        let mut upcoming = Vec::new();
        if schedule.flow.steps.len() == 1 {
            let times =
                time::Timing::parse(&schedule.expression, &schedule.zone)?.preview(at - 1)?;
            if times.first() == Some(&at) && times.len() == 3 {
                for &next in &times[1..] {
                    let name = format!("rmux/scheduled-{:08x}-{next}", schedule.id as u32);
                    let Ok(plan) = git::plan(&spec.directory, &tree.base, &name) else {
                        upcoming.clear();
                        break;
                    };
                    if plan.commit != tree.commit
                        || plan.common != tree.common
                        || plan.source != tree.source
                        || plan.path.parent() != tree.path.parent()
                    {
                        upcoming.clear();
                        break;
                    }
                    upcoming.push((next, plan));
                }
            }
        }
        Ok(Self {
            upcoming,
            repeat: false,
            previous: None,
            schedule,
            step,
            tree,
            runtime,
            minutes: 30,
        })
    }
    fn remaining(&self) -> usize {
        1 + if self.repeat { self.upcoming.len() } else { 0 }
    }
    fn following(&self, claimed: Schedule, item: &tasks::Item) -> Option<Self> {
        if !self.repeat {
            return None;
        }
        let (at, tree) = self.upcoming.first()?;
        if claimed.next != Some(*at) {
            return None;
        }
        let mut next = self.clone();
        next.schedule = claimed;
        next.tree = tree.clone();
        next.upcoming.remove(0);
        next.previous = Some(scheduler::approved_result(item)?);
        Some(next)
    }
    fn spec(&self) -> &Spec {
        &self.schedule.flow.steps[self.step].spec
    }
    fn verify(&self, resolve: Resolve) -> Result<()> {
        self.tree.check()?;
        ensure!(
            self.spec().directory.canonicalize()? == self.tree.source
                && resolve(self.spec(), &self.tree)? == self.runtime,
            "Provider, permissions or folder changed. Review again."
        );
        Ok(())
    }
    fn command(&self, model: &str) -> Result<Vec<OsString>> {
        ensure!(
            model.len() <= 128
                && !model.starts_with('-')
                && model
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b)),
            "Use a model ID or leave it blank."
        );
        let mut args = client_command(
            self.runtime.client.clone(),
            self.spec().provider,
            &self.spec().task,
        )?;
        if !model.is_empty() {
            args.splice(2..2, ["--model".into(), model.into()]);
        }
        Ok(args)
    }
}

struct Approval {
    path: PathBuf,
    id: u64,
    step: usize,
    at: i64,
    remaining: usize,
    valid: Arc<AtomicBool>,
    note: String,
}
impl gpui::Global for Approval {}
fn active(cx: &App) -> Option<&Approval> {
    cx.try_global::<Approval>()
        .filter(|a| a.valid.load(Ordering::Acquire))
}
pub(super) fn approved_step(current: &Schedule, cx: &App) -> Option<usize> {
    active(cx)
        .filter(|a| {
            a.id == current.id
                && Some(a.at) == current.next
                && Some(&a.path) == tasks::path(cx).as_ref()
        })
        .map(|a| a.step)
}
pub(super) fn controls(mut detail: Div, current: &Schedule, cx: &Cx) -> Div {
    let status = cx
        .try_global::<Approval>()
        .filter(|a| a.id == current.id && Some(&a.path) == tasks::path(cx).as_ref());
    if let Some(a) = status.filter(|a| a.valid.load(Ordering::Acquire)) {
        return detail.child(
            panel()
                .child(
                    row()
                        .child(badge(
                            if a.remaining == 1 {
                                "One launch approved".to_string()
                            } else {
                                format!("{} launches approved", a.remaining)
                            },
                            color::accent(),
                        ))
                        .child(action("a", "Revoke", cx).ml_auto()),
                )
                .child(muted(time::display(&current.zone, a.at)))
                .child(muted(a.note.clone())),
        );
    }
    if let Some(a) = status {
        detail = detail.child(muted(a.note.clone()));
    }
    if !current.paused && !current.needs_review && current.next.is_some_and(|at| at > time::now()) {
        detail = detail.child(
            row()
                .child(action("a", "Review auto-start", cx))
                .child(muted("Manual launch by default").ml_2()),
        );
    }
    detail
}
pub(super) fn editor(t: &Tools, r: &Review, cx: &Cx) -> Div {
    let spec = r.spec();
    let mut limits = row().child(muted("Stop after").mr_2());
    for (i, n) in [15, 30, 60].into_iter().enumerate() {
        limits = limits.child(
            button(
                ("runtime", i),
                format!("{n} min"),
                n == r.minutes,
                cx,
                move |r, w, cx| {
                    r.task_key(&(i + 1).to_string(), w, cx);
                },
            )
            .child(crate::keycap::cap((i + 1).to_string())),
        );
    }
    let provider = if spec.provider == 0 {
        "Codex"
    } else {
        "Claude Code"
    };
    let label = if r.repeat {
        "Approve 3 runs"
    } else {
        "Approve once"
    };
    let bar = row()
        .child(action("escape", "‹ Back", cx).mr_2())
        .child(title("Review auto-start"))
        .child(primary(action("enter", label, cx)).py_1().ml_auto());
    let mut scope = row()
        .child(
            badge(
                if r.repeat {
                    "Next 3 runs"
                } else {
                    "Next run only"
                },
                color::accent(),
            )
            .mr_2(),
        )
        .child(muted(r.schedule.zone.clone()));
    if !r.upcoming.is_empty() {
        scope = scope.child(
            action(
                "r",
                if r.repeat {
                    "Use one run"
                } else {
                    "Use 3 runs"
                },
                cx,
            )
            .ml_auto(),
        );
    }
    let mut dates = panel().child(scope);
    let instants =
        std::iter::once(r.schedule.next.unwrap()).chain(r.upcoming.iter().map(|(at, _)| *at));
    for (i, at) in instants.take(r.remaining()).enumerate() {
        dates = dates.child(
            row().child(muted(format!("Run {}", i + 1)).mr_2()).child(
                div()
                    .text_sm()
                    .text_color(color::foreground())
                    .child(time::display(&r.schedule.zone, at)),
            ),
        );
    }
    if r.repeat {
        dates = dates.child(muted(
            "Approve each result and close its terminal before the next run. A missed or blocked launch ends approval."
        ));
    }
    let task = panel()
        .child(
            row()
                .child(title(spec.workspace.clone()))
                .child(muted(provider).ml_2()),
        )
        .child(div().text_sm().child(spec.task.clone()))
        .child(muted(format!("Provider · {}", r.runtime.program.display())))
        .child(field(t, 0, "Model ID · Leave blank for provider default"));
    let mut tree = panel()
        .child(
            title(if r.repeat {
                "New worktree per run"
            } else {
                "New worktree"
            })
            .text_base(),
        )
        .child(muted(format!(
            "From {} · {}",
            r.tree.source.display(),
            r.tree.base
        )))
        .child(
            div()
                .text_sm()
                .font_family(FONT_FAMILY)
                .child(r.tree.commit.clone()),
        );
    if r.repeat {
        tree = tree.child(muted(format!(
            "Worktrees in {}",
            r.tree.path.parent().unwrap().display()
        )));
        for plan in std::iter::once(&r.tree).chain(r.upcoming.iter().map(|(_, plan)| plan)) {
            tree = tree.child(muted(format!(
                "{}  ·  {}",
                plan.branch,
                plan.path.file_name().unwrap().to_string_lossy()
            )));
        }
    } else {
        tree = tree
            .child(muted(format!("Branch · {}", r.tree.branch)))
            .child(muted(r.tree.path.display().to_string()));
    }

    let policy = panel()
        .child(limits)
        .child(muted(
            "Only this step starts. One scheduled terminal at a time.",
        ))
        .child(muted(
            "CLI permissions and hooks apply. No cost cap or extra shell.",
        ))
        .child(muted(
            "Closing this window or changing settings revokes approval.",
        ));
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(bar)
        .child(dates)
        .child(task)
        .child(tree)
        .child(policy)
}

fn finish(cx: &mut App, flag: &Arc<AtomicBool>, note: String) {
    if cx
        .try_global::<Approval>()
        .is_some_and(|a| Arc::ptr_eq(&a.valid, flag))
        && flag.swap(false, Ordering::AcqRel)
    {
        cx.global_mut::<Approval>().note = note;
        cx.refresh_windows();
    }
}
pub(super) fn revoke(cx: &mut App, id: u64) {
    if let Some(a) = active(cx).filter(|a| a.id == id) {
        let flag = a.valid.clone();
        finish(
            cx,
            &flag,
            "Approval revoked. Future launches require review.".into(),
        );
    }
}

impl Root {
    pub(super) fn scheduled_launch_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) -> bool {
        let Some(path) = tasks::path(cx) else {
            return false;
        };
        let b = self.dashboard.as_mut().unwrap();
        let t = &mut b.tools;
        let s = t.tasks.schedules.as_mut().unwrap();
        if let Some(review) = s.launch.as_mut() {
            match key {
                "escape" => {
                    s.launch = None;
                    t.fields.clear();
                    b.focus.focus(w);
                }
                "r" if !review.upcoming.is_empty() => review.repeat = !review.repeat,
                "1" | "2" | "3" => {
                    review.minutes = [15, 30, 60][(key.as_bytes()[0] - b'1') as usize]
                }
                "tab" => {
                    let f = &t.fields[0].read(cx).focus;
                    if f.is_focused(w) {
                        b.focus.focus(w)
                    } else {
                        f.focus(w)
                    }
                }
                "enter" => {
                    let review = review.clone();
                    let model = t.value(0, cx);
                    if let Err(e) = review.command(&model) {
                        t.message = e.to_string();
                        return true;
                    }
                    let Some(permit) = cx.global::<PromptGate>().acquire() else {
                        return true;
                    };
                    let (question, label, scope) = if review.repeat {
                        (
                            "Approve three automatic launches?",
                            "Approve 3 runs",
                            "at the three listed times, each in a new worktree. Approve and close each attempt before the next launch",
                        )
                    } else {
                        (
                            "Approve one automatic launch?",
                            "Approve once",
                            "in a new worktree at the next scheduled time",
                        )
                    };
                    let note = format!(
                        "Send this prompt to {} {scope}. Stop each terminal after {} minutes, even if waiting for input. CLI permissions and charges apply. Later runs require fresh approval.",
                        if model.is_empty() {
                            "the provider default"
                        } else {
                            &model
                        },
                        review.minutes
                    );
                    let answer = w.prompt(
                        PromptLevel::Warning,
                        question,
                        Some(&note),
                        &["Cancel", label],
                        cx,
                    );
                    cx.spawn_in(w, async move |root, cx| {
                        let yes = matches!(answer.await, Ok(1));
                        drop(permit);
                        if !yes {
                            return;
                        }
                        let _ = cx.update(|w, cx| {
                            root.update(cx, |r, cx| {
                                if tasks::path(cx).as_ref() != Some(&path) {
                                    return;
                                }
                                let Some(b) = &mut r.dashboard else { return };
                                let t = &mut b.tools;
                                if t.page != Page::Tasks
                                    || t.tasks.schedules.as_ref().and_then(|s| s.launch.as_ref())
                                        != Some(&review)
                                    || t.value(0, cx) != model
                                {
                                    return;
                                }
                                if active(cx).is_some()
                                    || review.schedule.next.unwrap() <= time::now()
                                {
                                    t.message =
                                        "Approval unavailable. Refresh and check the next run."
                                            .into();
                                    cx.notify();
                                    return;
                                }
                                t.tasks.schedules.as_mut().unwrap().launch = None;
                                t.fields.clear();
                                b.focus.focus(w);
                                r.arm_next(review, model, path, w, cx, runtime, time::now);
                            })
                        });
                    })
                    .detach();
                }
                _ => return false,
            }
            return true;
        }
        let Some(schedule) = t.tasks.board.schedules.get(s.index).cloned() else {
            return false;
        };
        if let Some(a) = active(cx) {
            if a.id == schedule.id && a.path == path {
                revoke(cx, schedule.id);
            } else {
                t.message =
                    "Another schedule already has pending approval. Revoke it first.".into();
            }
            return true;
        }
        self.preview_next(schedule, path, w, cx, runtime);
        true
    }
    fn preview_next(
        &mut self,
        schedule: Schedule,
        path: PathBuf,
        w: &mut Window,
        cx: &mut Cx,
        resolve: Resolve,
    ) {
        let focus = self.dashboard.as_ref().unwrap().focus.clone();
        self.tool().busy = true;
        self.tool().message = "Checking provider and Git revision…".into();
        let job = cx
            .background_executor()
            .spawn(async move { Review::build(schedule, resolve) });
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
                    t.message.clear();
                    cx.notify();
                    if tasks::path(cx) != Some(path) || t.page != Page::Tasks {
                        return;
                    }
                    let Some(s) = &mut t.tasks.schedules else {
                        return;
                    };
                    let review = match result {
                        Ok(v) => v,
                        Err(e) => {
                            t.message = format!("{e:#}");
                            return;
                        }
                    };
                    if t.tasks.board.schedules.get(s.index) != Some(&review.schedule) {
                        return;
                    }
                    let f = cx.new(|cx| TextField::new("", cx));
                    cx.subscribe_in(&f, w, |r, f, event: &EditEvent, w, cx| {
                        if let Some(b) = &r.dashboard
                            && b.tools.fields.contains(f)
                            && matches!(event, EditEvent::Submitted { .. } | EditEvent::Cancelled)
                        {
                            b.focus.focus(w);
                            cx.notify();
                        }
                    })
                    .detach();
                    t.fields = vec![f];
                    s.launch = Some(review);
                    b.focus.focus(w);
                })
            });
        })
        .detach();
    }

    fn arm_next(
        &mut self,
        review: Review,
        model: String,
        path: PathBuf,
        w: &mut Window,
        cx: &mut Cx,
        resolve: Resolve,
        now: impl Fn() -> i64 + Send + Sync + 'static,
    ) {
        let at = review.schedule.next.unwrap();
        let valid = Arc::new(AtomicBool::new(true));
        cx.set_global(Approval {
            path: path.clone(),
            id: review.schedule.id,
            step: review.step,
            at,
            remaining: review.remaining(),
            valid: valid.clone(),
            note: format!(
                "{} · {} min limit · New worktree · {}",
                if model.is_empty() {
                    "Provider default"
                } else {
                    &model
                },
                review.minutes,
                review.spec().workspace
            ),
        });
        cx.refresh_windows();
        let cancel = || {
            let flag = valid.clone();
            move |_: &mut Root, cx: &mut Cx| {
                finish(cx, &flag, "Settings changed. Review again.".into())
            }
        };
        let prefs = cx.observe_global::<Preferences>(cancel());
        let baseline = cx.observe_global::<crate::preferences::AppearanceBaseline>(cancel());
        let flag = valid.clone();
        let released =
            cx.on_release(move |_, cx| finish(cx, &flag, "Approving window closed.".into()));
        cx.spawn_in(w, async move |root, cx| {
            let _keep = (prefs, baseline, released);
            let mut review = review;
            let now = Arc::new(now);
            loop {
                let at = review.schedule.next.unwrap();
                while valid.load(Ordering::Acquire) && now() < at {
                    let wait = (at - now()).clamp(1, 15);
                    cx.background_executor()
                        .timer(Duration::from_secs(wait as u64))
                        .await;
                }
                if !valid.load(Ordering::Acquire) {
                    return;
                }
                let settings = cx
                    .update(|_, cx| {
                        root.update(cx, |r, cx| {
                            if tasks::path(cx).as_ref() != Some(&path)
                                || r.command_launching
                                || r.workspace_state.entries.len() >= 64
                                || r.automation_available(cx).is_err()
                            {
                                return None;
                            }
                            let prefs = cx.global::<Preferences>();
                            Some(LaunchSettings {
                                scroll: prefs.scrollback_bytes(),
                                colors: prefs.terminal_colors(),
                                palette: prefs.effective_palette(),
                            })
                        })
                    })
                    .ok()
                    .and_then(Result::ok)
                    .flatten();
                let Some(settings) = settings else {
                    let _ = cx.update(|_, cx| {
                        finish(
                            cx,
                            &valid,
                            "Window unavailable. Check the queue for manual launch.".into(),
                        )
                    });
                    return;
                };
                let flag = valid.clone();
                let executor = cx.background_executor().clone();
                let job = {
                    let path = path.clone();
                    let model = model.clone();
                    let now = now.clone();
                    async move { review.launch(&path, &model, settings, resolve, &flag, executor, || now()) }
                };
                let result = cx.background_executor().spawn(job).await;
                let next = cx.update(|w, cx| {
                    scheduler::changed(cx);
                    let note = match result {
                        Ok((launch, following)) => {
                            let id = launch.run.as_ref().unwrap().item.id;
                            match root
                                .update(cx, |r, cx| r.attach_launch(launch, w, cx))
                                .and_then(|x| x)
                            {
                                Ok(_) => {
                                    if let Some(next) = following && valid.load(Ordering::Acquire) {
                                        let a = cx.global_mut::<Approval>();
                                        a.at = next.schedule.next.unwrap();
                                        a.remaining = next.remaining();
                                        cx.refresh_windows();
                                        return Some(next);
                                    }
                                    format!("Started task #{id} in a background workspace. Refresh for history.")
                                },
                                Err(_) => {
                                    format!("Could not attach task #{id}. Check its retained worktree.")
                                }
                            }
                        }
                        Err(e) => format!("Auto-start stopped. {e}"),
                    };
                    finish(cx, &valid, note);
                    None
                });
                let Ok(Some(next)) = next else { break };
                review = next;
            }
        })
        .detach();
    }
}

impl Review {
    fn launch(
        &self,
        path: &Path,
        model: &str,
        settings: LaunchSettings,
        resolve: Resolve,
        valid: &AtomicBool,
        executor: gpui::BackgroundExecutor,
        now: impl Fn() -> i64,
    ) -> Result<(PreparedLaunch, Option<Self>)> {
        let at = self.schedule.next.unwrap();
        let allowed = || valid.load(Ordering::Acquire) && (at..at + 60).contains(&now());
        ensure!(allowed(), "Approval expired.");
        scheduler::ensure_queued(path, now(), allowed)?;
        let slot = crate::recovery::Lease::acquire(path.with_extension("scheduled-slot"))
            .context("Scheduled terminal already active. Launch manually.")?;
        self.verify(resolve)?;
        let args = self.command(model)?;
        let (mut run, claimed_schedule) = scheduler::claim_next(
            path,
            &self.schedule,
            self.step,
            &self.tree.branch,
            self.previous.as_ref(),
            now(),
            allowed,
        )?;
        let mut prepare = || -> Result<_> {
            ensure!(allowed(), "Approval expired.");
            self.tree.create()?;
            self.tree.verify_checkout()?;
            run.bind_checkout(git::task_checkout(&self.tree.path)?)?;
            ensure!(
                resolve(self.spec(), &self.tree)? == self.runtime,
                "Provider settings changed."
            );
            let _lock = crate::recovery::Lease::acquire(path.to_owned()).context("Board busy.")?;
            let board = tasks::load(path)?;
            ensure!(
                board.get(run.item.id) == Some(&run.item)
                    && board.schedules.contains(&claimed_schedule)
                    && allowed(),
                "Approval or task changed."
            );
            let env = [("PATH".into(), self.runtime.search.clone())];
            Ok(settings
                .prepare(&self.tree.path, &args, &env, false, false)?
                .0)
        };
        let first = match prepare() {
            Ok(first) => first,
            Err(e) => {
                let _ = run.report(Action::Fail);
                return Err(e.context("Check task status and any retained worktree."));
            }
        };
        let shutdown = first.session.shutdown_handle();
        let timer = executor.timer(Duration::from_secs(self.minutes * 60));
        let worker = executor.clone();
        let file = run.path.clone();
        let item = run.item.clone();
        executor
            .spawn(async move {
                let _slot = slot;
                let expired = futures_lite::future::race(
                    async {
                        shutdown.wait().await;
                        false
                    },
                    async {
                        timer.await;
                        true
                    },
                )
                .await;
                if expired {
                    let _ = shutdown.request();
                    shutdown.wait().await;
                }
                // Give the terminal a chance to apply the final provider report.
                // Only an unchanged Running attempt can transition here.
                worker.timer(Duration::from_secs(2)).await;
                let _ = tasks::change(&file, Change::Edit(item, Action::Fail));
            })
            .detach();
        let spec = self.spec();
        let following = self.following(claimed_schedule, &run.item);
        Ok((
            PreparedLaunch {
                path: self.tree.path.clone(),
                first,
                second: None,
                capture: None,
                membership: None,
                usage: None,
                run: Some(run),
                name: spec.workspace.clone(),
                only: false,
                provider: spec.provider,
                summary: spec.task.chars().take(160).collect(),
            },
            following,
        ))
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod tests {
    use super::*;
    use crate::{
        preferences::AppearanceBaseline,
        window_view::agent_ui_tests::{setup, workspace},
    };
    use core::prelude::v1::test;
    use std::fs;

    fn fake(spec: &Spec, _: &git::WorktreePlan) -> Result<Runtime> {
        let client = spec.directory.parent().unwrap().join("client");
        Ok(Runtime {
            fingerprint: fingerprint(std::slice::from_ref(&client))?,
            client,
            program: "/bin/cat".into(),
            search: "/bin:/usr/bin".into(),
        })
    }

    fn fixture(cx: &mut gpui::TestAppContext) -> Result<(tempfile::TempDir, PathBuf, Schedule)> {
        let (dir, repo) = git::fixture()?;
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let path = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
            tasks::path(cx).unwrap()
        });
        let file = dir.path().join("client");
        fs::write(
            &file,
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > received\nexec /bin/cat\n",
        )?;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o700))?;
        let b = tasks::change(
            &path,
            Change::Add(Spec {
                workspace: "Review".into(),
                provider: 0,
                directory: repo,
                task: "Inspect $(false)".into(),
                split: true,
                isolated: false,
                branch: "".into(),
                base: "HEAD".into(),
            }),
        )?;
        let source = Source::Task(1);
        let expression = "0 9 * * *";
        let first = time::Timing::parse(expression, "UTC")?
            .next(time::now())?
            .unwrap();
        let b = tasks::change(
            &path,
            Change::Schedule(Box::new(Op::Create {
                flow: source.snapshot(&b)?,
                source,
                expression: expression.into(),
                zone: "UTC".into(),
                first,
            })),
        )?;
        Ok((dir, path, b.schedules[0].clone()))
    }

    #[gpui::test]
    fn agent_schedule_approval_cancel_revoke_and_privacy(cx: &mut gpui::TestAppContext) {
        let (_dir, path, schedule) = fixture(cx).unwrap();
        let h = cx.add_window(workspace);
        let keys = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        keys(cx, "ctrl-alt-a b");
        keys(cx, "l");
        for privacy in [false, true] {
            h.update(cx, |r, w, cx| {
                r.preview_next(schedule.clone(), path.clone(), w, cx, fake)
            })
            .unwrap();
            cx.run_until_parked();
            keys(cx, if privacy { "1 r enter" } else { "1 enter" });
            cx.simulate_prompt_answer("Cancel");
            cx.run_until_parked();
            cx.update(|cx| assert!(active(cx).is_none()));
            keys(cx, "enter");
            cx.simulate_prompt_answer(if privacy {
                "Approve 3 runs"
            } else {
                "Approve once"
            });
            cx.run_until_parked();
            cx.update(|cx| {
                let a = active(cx).unwrap();
                assert!(a.note.contains("15 min"));
                assert_eq!(a.remaining, if privacy { 3 } else { 1 });
            });
            if privacy {
                cx.update(|cx| cx.global_mut::<Preferences>().agents_privacy = true);
                cx.run_until_parked();
            } else {
                keys(cx, "a");
            }
            cx.update(|cx| assert!(active(cx).is_none()));
        }
        assert_eq!(tasks::load(&path).unwrap().items.len(), 1);
    }

    #[gpui::test]
    fn agent_schedule_three_runs_require_exact_previous_attempt(cx: &mut gpui::TestAppContext) {
        let (_dir, path, schedule) = fixture(cx).unwrap();
        let settings = LaunchSettings {
            scroll: 4096,
            colors: [None; 3],
            palette: None,
        };
        let mut review = Review::build(schedule, fake).unwrap();
        assert_eq!(review.remaining(), 1);
        review.repeat = true;
        let exec = cx.background_executor.clone();
        let attempt = |r: &Review| {
            r.launch(
                &path,
                "test-1",
                settings,
                fake,
                &AtomicBool::new(true),
                exec.clone(),
                || r.schedule.next.unwrap(),
            )
        };
        for left in (1..=3).rev() {
            assert_eq!(review.remaining(), left);
            if let Some(done) = &review.previous {
                assert_eq!(tasks::load(&path).unwrap().get(done.id), Some(done));
                let mut stale = review.clone();
                stale.previous.as_mut().unwrap().attempt_id = None;
                assert!(attempt(&stale).is_err());
                assert!(!review.tree.path.exists());
            }
            let (launch, next) = attempt(&review).unwrap();
            let run = launch.run.as_ref().unwrap();
            run.report(Action::Submit).unwrap();
            let id = run.item.id;
            let shutdown = launch.first.session.shutdown_handle();
            shutdown.request().unwrap();
            for _ in 0..200 {
                cx.run_until_parked();
                if shutdown.is_finished() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(shutdown.is_finished());
            drop(launch);
            cx.run_until_parked();
            cx.background_executor.advance_clock(Duration::from_secs(3));
            cx.run_until_parked();
            let item = tasks::load(&path).unwrap().get(id).unwrap().clone();
            assert_eq!(item.phase, Phase::Review);
            tasks::change(&path, Change::Edit(item, Action::Approve)).unwrap();
            if left == 1 {
                assert!(next.is_none());
                break;
            }
            let following = next.unwrap();
            assert_ne!(review.tree.path, following.tree.path);
            assert_eq!(review.tree.commit, following.tree.commit);
            review = following;
        }
        let b = tasks::load(&path).unwrap();
        assert_eq!(b.schedules[0].history.len(), 3);
        assert!(b.schedules[0].next.is_some());
        assert_eq!(b.items.iter().filter(|i| i.phase == Phase::Done).count(), 3);
    }

    #[gpui::test]
    fn agent_schedule_window_timer_dispatches_once(cx: &mut gpui::TestAppContext) {
        check_timer(cx, false)
    }
    #[gpui::test]
    fn agent_schedule_overlap_ends_series(cx: &mut gpui::TestAppContext) {
        check_timer(cx, true)
    }
    fn check_timer(cx: &mut gpui::TestAppContext, repeat: bool) {
        use std::sync::atomic::AtomicI64;
        let (_dir, path, schedule) = fixture(cx).unwrap();
        let at = schedule.next.unwrap();
        let clock = Arc::new(AtomicI64::new(at - 2));
        let now = clock.clone();
        let mut review = Review::build(schedule, fake).unwrap();
        review.repeat = repeat;
        let second = review.upcoming[0].0;
        let h = cx.add_window(workspace);
        cx.run_until_parked();
        let count = h
            .update(cx, |r, w, cx| {
                let count = r.workspace_state.entries.len();
                r.arm_next(
                    review,
                    String::new(),
                    path.clone(),
                    w,
                    cx,
                    fake,
                    move || now.load(Ordering::Acquire),
                );
                count
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(tasks::load(&path).unwrap().items.len(), 1);
        clock.store(at, Ordering::Release);
        cx.background_executor.advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        cx.update(|cx| {
            let a = cx.global::<Approval>();
            if repeat {
                assert_eq!(active(cx).unwrap().at, second);
                assert_eq!(a.remaining, 2);
            } else {
                assert!(a.note.contains("Started task #2"), "{}", a.note);
                assert!(active(cx).is_none());
            }
        });
        assert_eq!(tasks::load(&path).unwrap().items[1].phase, Phase::Running);
        if repeat {
            clock.store(second, Ordering::Release);
        }
        cx.background_executor
            .advance_clock(Duration::from_secs(15));
        cx.run_until_parked();
        if repeat {
            cx.update(|cx| assert!(active(cx).is_none()));
            let board = tasks::load(&path).unwrap();
            assert_eq!(board.schedules[0].history[0].outcome, Outcome::Overlap);
            assert_eq!(board.items.len(), 2);
        }
        h.update(cx, |r, _, cx| {
            assert_eq!(r.workspace_state.entries.len(), count + 1);
            let workspace = r
                .workspace_state
                .entries
                .iter()
                .find(|e| e.name == "Review")
                .unwrap()
                .workspace
                .read(cx);
            let terminal = workspace
                .active_tab()
                .unwrap()
                .read(cx)
                .active_terminal()
                .unwrap()
                .read(cx);
            terminal.session.shutdown_handle().request().unwrap();
        })
        .unwrap();
    }

    #[gpui::test]
    fn agent_schedule_isolated_launch_guard_and_timeout(cx: &mut gpui::TestAppContext) {
        let (_dir, path, schedule) = fixture(cx).unwrap();
        let at = schedule.next.unwrap();
        let review = Review::build(schedule, fake).unwrap();
        let settings = LaunchSettings {
            scroll: 4096,
            colors: [None; 3],
            palette: None,
        };
        let exec = cx.background_executor.clone();
        let attempt = |review: &Review, valid: bool, second: i64| {
            review.launch(
                &path,
                "test-1",
                settings,
                fake,
                &AtomicBool::new(valid),
                exec.clone(),
                || second,
            )
        };
        assert!(review.command("--no-approval").is_err());
        assert!(attempt(&review, false, at).is_err());
        assert!(attempt(&review, true, at + 60).is_err());
        let slot = crate::recovery::Lease::acquire(path.with_extension("scheduled-slot")).unwrap();
        assert!(attempt(&review, true, at).is_err());
        drop(slot);
        let mut changed = review.clone();
        changed.runtime.fingerprint[0] ^= 1;
        assert!(attempt(&changed, true, at).is_err());
        assert!(!review.tree.path.exists());
        let mut edited = review.clone();
        edited.schedule.flow.steps[0].spec.task = "Different prompt".into();
        assert!(attempt(&edited, true, at).is_err());
        assert!(!review.tree.path.exists());
        let mut stale_base = review.clone();
        stale_base.tree.commit = "bad commit".into();
        assert!(attempt(&stale_base, true, at).is_err());
        let (launch, remaining) = attempt(&review, true, at).unwrap();
        assert!(remaining.is_none());
        assert!(attempt(&review, true, at).is_err());
        let shutdown = launch.first.session.shutdown_handle();
        for _ in 0..100 {
            if fs::read_to_string(review.tree.path.join("received"))
                .is_ok_and(|v| v.lines().count() == 4)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            fs::read_to_string(review.tree.path.join("received")).unwrap(),
            "codex\n--model\ntest-1\nInspect $(false)\n"
        );
        let h = cx.add_window(workspace);
        h.update(cx, |r, w, cx| {
            let previous = r.workspace_state.entries[r.workspace_state.active]
                .workspace
                .entity_id();
            let index = r.attach_launch(launch, w, cx).unwrap();
            assert_ne!(index, r.workspace_state.active);
            assert_eq!(
                r.workspace_state.entries[r.workspace_state.active]
                    .workspace
                    .entity_id(),
                previous
            );
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(tasks::load(&path).unwrap().items[1].phase, Phase::Running);
        cx.background_executor
            .advance_clock(Duration::from_secs(1801));
        for _ in 0..150 {
            cx.run_until_parked();
            if shutdown.is_finished() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(shutdown.is_finished());
        cx.run_until_parked();
        cx.background_executor.advance_clock(Duration::from_secs(3));
        cx.run_until_parked();
        assert_eq!(tasks::load(&path).unwrap().items[1].phase, Phase::Failed);
    }
}
