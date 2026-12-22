//! Bounded authority lives only in the approving window's async job.
//! No saved schedule, timestamp or task file can authorize a process by itself.
#[path = "agent_schedule_chain.rs"]
mod chain;
#[path = "agent_schedule_policy.rs"]
mod policy;
#[path = "agent_schedule_runtime.rs"]
mod runtime_limit;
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
use tasks::schedules::{self as scheduler, Schedule, WorkflowGate};

#[derive(Clone, PartialEq, Eq)]
struct Runtime {
    client: PathBuf,
    program: PathBuf,
    identity: String,
    resolved: PathBuf,
    search: OsString,
    fingerprint: [u8; 32],
    local: Vec<PathBuf>,
    git_config: policy::GitConfig,
    project: policy::Project,
}

fn fingerprint(files: &[PathBuf]) -> Result<[u8; 32]> {
    fingerprint_with_profiles(files, &[])
}

fn fingerprint_with_profiles(files: &[PathBuf], profiles: &[PathBuf]) -> Result<[u8; 32]> {
    use ring::digest::{Context, SHA256};
    let mut digest = Context::new(&SHA256);
    let mut buf = vec![0; 64 * 1024];
    for path in files {
        let name = path.as_os_str().as_encoded_bytes();
        digest.update(&(name.len() as u64).to_le_bytes());
        digest.update(name);
        if !path.try_exists()? {
            digest.update(&[0]);
            continue;
        }
        let resolved = path.canonicalize()?;
        let dest = resolved.as_os_str().as_encoded_bytes();
        digest.update(&(dest.len() as u64).to_le_bytes());
        digest.update(dest);
        let meta = path.metadata()?;
        ensure!(
            meta.is_file() && meta.len() <= 1024 * 1024 * 1024,
            "Unsupported file for launch review."
        );
        digest.update(&meta.permissions().mode().to_le_bytes());
        let mut file = std::fs::File::open(path)?;
        if profiles.contains(path) {
            let policy = policy::claude_profile(file)?;
            digest.update(&[2]);
            digest.update(&(policy.len() as u64).to_le_bytes());
            digest.update(&policy);
            continue;
        }
        digest.update(&[1]);
        digest.update(&meta.len().to_le_bytes());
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
        .find(|p| executable(p))
        .context("Missing provider")?;
    let resolved = program.canonicalize()?;
    let identity = rmux_protocol::scheduled_identity(&program.metadata()?);
    let home = PathBuf::from(std::env::var_os("HOME").context("Missing home directory")?);
    let mut files = vec![client.clone(), program.clone()];
    let (var, dir, system) = if spec.provider == 0 {
        ("CODEX_HOME", ".codex", "/etc/codex")
    } else {
        (
            "CLAUDE_CONFIG_DIR",
            ".claude",
            if cfg!(target_os = "macos") {
                "/Library/Application Support/ClaudeCode"
            } else {
                "/etc/claude-code"
            },
        )
    };
    let config = std::env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(dir));
    files.extend(policy::local(
        spec.provider,
        &config,
        Path::new(system),
        &home,
        tree.path.parent().context("No worktree parent")?,
    )?);
    let local = files.iter().filter(|p| p.is_file()).cloned().collect();
    let project = policy::Project::read(tree, spec.provider)?;
    let profiles = if spec.provider == 1 {
        vec![home.join(".claude.json"), config.join(".claude.json")]
    } else {
        vec![]
    };
    let fingerprint = fingerprint_with_profiles(&files, &profiles)
        .context("Cannot verify provider files.")?;
    Ok(Runtime {
        client,
        program,
        identity,
        resolved,
        search,
        fingerprint,
        local,
        git_config: policy::GitConfig::read(&tree.source)?,
        project,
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
    queued: Option<Schedule>,
    targets: std::collections::VecDeque<chain::Target>,
    prior: Vec<(usize, tasks::Item)>,
    deadline: Option<i64>,
}
type Resolve = fn(&Spec, &git::WorktreePlan) -> Result<Runtime>;
impl Review {
    fn build(schedule: Schedule, resolve: Resolve) -> Result<Self> {
        ensure!(
            schedule.on_host(),
            "Review this schedule on its assigned host."
        );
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
        let tree = git::plan_task(spec, &branch)?;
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
            queued: None,
            targets: Default::default(),
            prior: vec![],
            deadline: None,
            schedule,
            step,
            tree,
            runtime,
            minutes: 30,
        })
    }
    fn remaining(&self) -> usize {
        1 + self.targets.len() + if self.repeat { self.upcoming.len() } else { 0 }
    }
    fn following(&self, claimed: Schedule, item: &tasks::Item) -> Option<Self> {
        if self.deadline.is_some() {
            let mut next = self.advance_chain(item)?;
            next.queued = Some(claimed);
            return Some(next);
        }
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
        git::verify_handoff(self.spec())?;
        self.tree.check()?;
        ensure!(
            self.spec().directory.canonicalize()? == self.tree.source
                && resolve(self.spec(), &self.tree)? == self.runtime,
            "Provider, permissions or folder changed. Review again."
        );
        Ok(())
    }
    fn check_model(model: &str) -> Result<()> {
        ensure!(
            model.is_empty() || rmux_protocol::valid_scheduled_model(model),
            "Use a model ID or leave it blank."
        );
        Ok(())
    }
    fn launch_window(&self) -> Result<std::ops::Range<i64>> {
        let at = self.schedule.next.context("No upcoming run.")?;
        let end = if self.prior.is_empty() {
            at + 60
        } else {
            self.deadline.context("Missing workflow deadline")?
        };
        Ok(at..end)
    }
    fn command(&self, model: &str) -> Result<Vec<OsString>> {
        scheduled_command(
            &self.runtime.client,
            self.spec().provider,
            &self.spec().task,
            &self.runtime.program,
            &self.runtime.identity,
            self.launch_window()?,
            model,
        )
    }
}

fn scheduled_command(
    client: &Path,
    provider: usize,
    task: &str,
    program: &Path,
    identity: &str,
    window: std::ops::Range<i64>,
    model: &str,
) -> Result<Vec<OsString>> {
    Review::check_model(model)?;
    let [client, name] = client_prefix(client.to_owned(), provider)?;
    let mut args = vec![
        client,
        rmux_protocol::SCHEDULED_LAUNCH.into(),
        name,
        program.as_os_str().to_owned(),
        identity.into(),
        window.start.to_string().into(),
        window.end.to_string().into(),
    ];
    if !model.is_empty() {
        args.extend([OsString::from("--model"), model.into()]);
    }
    args.push(task.into());
    Ok(args)
}

// This check only retires pending permission. Claim and provider start
// still revalidate the full board under the lease, even on a cache hit.
fn check_pending(path: &Path, expected: &Schedule) -> Result<()> {
    let board = tasks::load(path).map_err(|_| anyhow::anyhow!("Cannot verify the task board."))?;
    let saved = board
        .schedules
        .iter()
        .find(|s| s.id == expected.id)
        .context("Schedule removed.")?;
    ensure!(
        saved.owner == expected.owner && saved.on_host(),
        "Host assignment changed."
    );
    ensure!(!saved.paused, "Schedule paused.");
    ensure!(saved == expected, "Schedule changed.");
    Ok(())
}

struct Approval {
    path: PathBuf,
    id: u64,
    steps: Vec<ApprovedStep>,
    expected: Option<Schedule>,
    invalidated_at: Option<u64>,
    deadline: Option<i64>,
    gate: Option<WorkflowGate>,
    at: i64,
    dates: Vec<i64>,
    remaining: usize,
    valid: Arc<AtomicBool>,
    note: String,
}
impl gpui::Global for Approval {}
fn active(cx: &App) -> Option<&Approval> {
    cx.try_global::<Approval>()
        .filter(|a| a.valid.load(Ordering::Acquire))
}
fn approval_for<'a>(current: &Schedule, cx: &'a App) -> Option<&'a Approval> {
    active(cx).filter(|a| a.id == current.id && Some(&a.path) == tasks::path(cx).as_ref())
}
pub(super) fn stale_notice(seen: u64, cx: &App) -> Option<(u64, &str)> {
    let a = cx.try_global::<Approval>()?;
    (seen < a.invalidated_at? && tasks::path(cx).as_ref() == Some(&a.path))
        .then_some((a.id, a.note.as_str()))
}
pub(super) fn has_approval(current: &Schedule, cx: &App) -> bool {
    approval_for(current, cx).is_some()
}
pub(super) fn outdated(current: &Schedule, cx: &App) -> bool {
    approval_for(current, cx).is_some_and(|a| a.expected.as_ref() != Some(current))
}
pub(super) fn approved_steps<'a>(current: &Schedule, cx: &'a App) -> &'a [ApprovedStep] {
    approval_for(current, cx)
        .filter(|a| a.expected.as_ref() == Some(current))
        .map_or(&[], |a| a.steps.as_slice())
}
pub(super) fn approved_dates<'a>(current: &Schedule, cx: &'a App) -> &'a [i64] {
    approval_for(current, cx)
        .filter(|a| a.expected.as_ref() == Some(current))
        .map_or(&[], |a| a.dates.as_slice())
}
pub(super) fn pending_task(current: &Schedule, cx: &App) -> Option<u64> {
    let approval = approval_for(current, cx)?;
    if approval.expected.as_ref() != Some(current) {
        return None;
    }
    match approval.gate? {
        WorkflowGate::Result(id) | WorkflowGate::Review(id) | WorkflowGate::Terminal(id) => {
            Some(id)
        }
        _ => None,
    }
}

fn gate_message(gate: WorkflowGate) -> String {
    match gate {
        WorkflowGate::Result(id) => format!("Waiting for task #{id} to report a result."),
        WorkflowGate::Review(id) => {
            format!("Review task #{id} in Tasks and approve it to continue.")
        }
        WorkflowGate::Terminal(id) => {
            format!("Task #{id} approved. Close its terminal to continue.")
        }
        WorkflowGate::Slot => "Waiting for the scheduled terminal slot to become available.".into(),
        WorkflowGate::Ready => "Checking the next launch…".into(),
    }
}

pub(super) fn controls(mut detail: Div, current: &Schedule, cx: &Cx) -> Div {
    let status = cx
        .try_global::<Approval>()
        .filter(|a| a.id == current.id && Some(&a.path) == tasks::path(cx).as_ref());
    if let Some(a) = status.filter(|a| a.valid.load(Ordering::Acquire)) {
        if a.expected.as_ref() != Some(current) {
            return detail.child(
                panel()
                    .child(
                        muted(
                            "This view differs from the approval. Refresh to check the schedule.",
                        )
                        .text_color(color::warning()),
                    )
                    .child(row().child(action("a", "Revoke", cx))),
            );
        }
        return detail.child(
            panel()
                .child(
                    row()
                        .child(badge(
                            if a.deadline.is_some() {
                                format!(
                                    "Workflow · {} {} remaining",
                                    a.remaining,
                                    if a.remaining == 1 { "step" } else { "steps" }
                                )
                            } else if a.remaining == 1 {
                                "One launch approved".to_string()
                            } else {
                                format!("{} launches approved", a.remaining)
                            },
                            color::accent(),
                        ))
                        .child(action("a", "Revoke", cx).ml_auto()),
                )
                .when_some(a.gate, |d, gate| {
                    d.child(
                        title(gate_message(gate))
                            .text_base()
                            .debug_selector(|| "workflow-gate".into()),
                    )
                })
                .child(muted(a.note.clone()))
                .when(a.gate.is_none(), |d| {
                    d.child(muted(format!(
                        "Start · {} · {}",
                        time::display(&current.zone, a.at),
                        current.zone
                    )))
                })
                .when_some(a.deadline, |d, deadline| {
                    d.child(muted(format!(
                        "Launch by · {} · {}",
                        time::display(&current.zone, deadline),
                        current.zone
                    )))
                }),
        );
    }
    if let Some(a) = status {
        detail = detail.child(
            panel()
                .child(
                    row()
                        .child(title("Auto-start").text_base())
                        .child(muted(time::display(&current.zone, a.at))),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(color::foreground())
                        .child(a.note.clone()),
                ),
        );
    }
    if current.on_host()
        && !current.paused
        && !current.needs_review
        && current.next.is_some_and(|at| at > time::now())
    {
        if status.is_some() {
            detail = detail.child(title("Next run").text_base());
        }
        detail = detail.child(if current.flow.steps.len() > 1 {
            row()
                .child(action("a", "First step", cx))
                .child(action("w", "Review workflow", cx))
        } else {
            row()
                .child(action("a", "Review auto-start", cx))
                .child(muted("Manual launch by default").ml_2())
        });
    }
    detail
}
fn model_field(t: &Tools, index: usize, cx: &Cx) -> Div {
    let input = &t.fields[index];
    let value = input.read(cx).value().trim();
    let error = if Review::check_model(value).is_ok() {
        None
    } else if value.starts_with('-') {
        Some("A model ID cannot start with a dash.")
    } else if value.len() > 128 {
        Some("Use a model ID of at most 128 ASCII characters.")
    } else {
        Some("Use letters, numbers, dots, dashes, underscores or slashes.")
    };
    let anchor = t
        .tasks
        .schedules
        .as_ref()
        .and_then(|p| p.anchors.get(index).cloned());
    div()
        .relative()
        .flex()
        .flex_col()
        .gap_1()
        .min_w_0()
        .child(muted("Model ID").text_size(px(13.)))
        .child(
            div()
                .bg(color::elevated())
                .border_1()
                .border_color(if error.is_some() {
                    color::warning()
                } else {
                    color::border()
                })
                .rounded_md()
                .px_2()
                .py_1()
                .debug_selector(move || format!("schedule-model-{index}"))
                .child(input.clone()),
        )
        .child(
            muted(error.unwrap_or("Leave blank for the provider default."))
                .text_size(px(13.))
                .when(error.is_some(), |d| {
                    d.text_color(color::warning())
                        .debug_selector(move || format!("schedule-model-error-{index}"))
                }),
        )
        .when_some(anchor, |d, y| {
            // Capture actual layout after wrapped prompts and provider paths.
            d.child(
                gpui::canvas(move |bounds, _, _| y.set(bounds.origin.y), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size(px(1.)),
            )
        })
}

fn reveal_model(scroll: Option<&ScrollHandle>, y: Option<gpui::Pixels>) {
    if let (Some(scroll), Some(y)) = (scroll, y) {
        let bounds = scroll.bounds();
        let mut offset = scroll.offset();
        let top = y - bounds.origin.y;
        if top < px(0.) || top + px(104.) > bounds.size.height {
            offset.y = (offset.y + bounds.size.height * 0.35 - top)
                .clamp(-scroll.max_offset().height, px(0.));
            scroll.set_offset(offset);
        }
    }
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
    let limits = limits.child(muted("Includes sleep"));
    if r.deadline.is_some() {
        return r.chain_editor(t, limits, cx);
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
    let labels = time::PreviewLabels::new(&r.schedule.expression, &r.schedule.zone);
    let mut dates = calendar_note(panel().child(scope), &labels);
    let instants =
        std::iter::once(r.schedule.next.unwrap()).chain(r.upcoming.iter().map(|(at, _)| *at));
    for (i, at) in instants.take(r.remaining()).enumerate() {
        dates = dates.child(
            row()
                .child(muted(format!("Run {}", i + 1)).mr_2())
                .child(run_date(&r.schedule.zone, at, &labels, true)),
        );
    }
    dates = dates.child(muted(
        "Auto-start expires at the end of each scheduled minute.",
    ));
    if r.repeat {
        dates = dates.child(muted(
            "Approve each result and close its terminal before the next run. A missed or blocked launch ends approval."
        ));
    }
    let task = panel()
        .child(
            row()
                .child(title(spec.workspace.clone()))
                .child(muted(provider).mx_2())
                .child(action("i", "Checked files", cx).ml_auto()),
        )
        .child(div().text_sm().child(spec.task.clone()))
        .child(muted(format!("Provider · {}", r.runtime.program.display())))
        .when(r.runtime.resolved != r.runtime.program, |d| {
            d.child(muted(format!(
                "Resolves to · {}",
                r.runtime.resolved.display()
            )))
        })
        .child(model_field(t, 0, cx));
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
            if spec.review_source.is_some() {
                "Reviewed commit"
            } else {
                &r.tree.base
            }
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
        .child(muted(if spec.provider == 1 {
            "Claude may ask you to trust the folder in its terminal. No cost cap."
        } else {
            "CLI permissions and hooks apply. No cost cap or extra shell."
        }))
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
        let a = cx.global_mut::<Approval>();
        a.note = note;
        a.steps.clear();
        a.dates.clear();
        a.expected = None;
        a.gate = None;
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
            if let Some(page) = s.inputs {
                match key {
                    "i" | "escape" => s.inputs = None,
                    "left" | "up" => s.inputs = Some(page.saturating_sub(1)),
                    "right" | "down" => s.inputs = Some((page + 1).min(review.pages() - 1)),
                    _ => return true,
                }
                if let Some(scroll) = &s.review_scroll {
                    scroll.set_offset(Default::default());
                }
                return true;
            }
            match key {
                "i" => {
                    b.focus.focus(w);
                    s.inputs = Some(0);
                    if let Some(scroll) = &s.review_scroll {
                        scroll.set_offset(Default::default());
                    }
                }
                "escape" => {
                    s.launch = None;
                    s.review_scroll = None;
                    s.anchors.clear();
                    t.fields.clear();
                    b.focus.focus(w);
                }
                "r" if !review.upcoming.is_empty() => review.repeat = !review.repeat,
                "1" | "2" | "3" => {
                    review.minutes = [15, 30, 60][(key.as_bytes()[0] - b'1') as usize]
                }
                "tab" => {
                    let next = t
                        .fields
                        .iter()
                        .position(|f| f.read(cx).focus.is_focused(w))
                        .map_or(0, |n| n + 1);
                    if let Some(f) = t.fields.get(next) {
                        reveal_model(
                            s.review_scroll.as_ref(),
                            s.anchors.get(next).map(|y| y.get()),
                        );
                        f.read(cx).focus.focus(w)
                    } else {
                        if let Some(scroll) = &s.review_scroll {
                            scroll.set_offset(Default::default());
                        }
                        b.focus.focus(w)
                    }
                }
                "enter" => {
                    let review = review.clone();
                    let models: Vec<_> = t
                        .fields
                        .iter()
                        .map(|f| f.read(cx).value().trim().to_string())
                        .collect();
                    let model = &models[0];
                    if let Some(i) = models.iter().position(|v| Review::check_model(v).is_err()) {
                        reveal_model(s.review_scroll.as_ref(), s.anchors.get(i).map(|y| y.get()));
                        t.fields[i].read(cx).focus.focus(w);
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
                        "Send this prompt to {} {scope}. Stop each terminal after {} minutes, including sleep and time waiting for input. CLI permissions and charges apply. Later runs require fresh approval.",
                        if model.is_empty() {
                            "the provider default"
                        } else {
                            &model
                        },
                        review.minutes
                    );
                    let (question, label, note) = if let Some(end) = review.deadline {
                        (
                            "Approve this workflow once?",
                            "Approve workflow",
                            format!(
                                "Start {} reviewed steps in order. Approve each result and close the terminal before continuing. Launches expire {}. Each terminal stops after {} minutes, including sleep. CLI permissions and charges apply.",
                                review.remaining(),
                                time::display(&review.schedule.zone, end),
                                review.minutes
                            ),
                        )
                    } else {
                        (question, label, note)
                    };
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
                                    || t.fields.len() != models.len()
                                    || models.iter().enumerate().any(|(i, v)| t.value(i, cx) != *v)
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
                                let panel = t.tasks.schedules.as_mut().unwrap();
                                panel.launch = None;
                                panel.review_scroll = None;
                                panel.anchors.clear();
                                t.message.clear();
                                t.fields.clear();
                                b.focus.focus(w);
                                r.arm_next(review, models, path, w, cx, runtime, time::now);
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
        if key == "w" && (schedule.flow.steps.len() < 2 || active(cx).is_some()) {
            return false;
        }
        if let Some(a) = active(cx) {
            if a.id == schedule.id && a.path == path {
                revoke(cx, schedule.id);
            } else {
                t.message =
                    "Another schedule already has pending approval. Revoke it first.".into();
            }
            return true;
        }
        self.preview_next(schedule, path, w, cx, runtime, key == "w");
        true
    }
    fn preview_next(
        &mut self,
        schedule: Schedule,
        path: PathBuf,
        w: &mut Window,
        cx: &mut Cx,
        resolve: Resolve,
        whole: bool,
    ) {
        let focus = self.dashboard.as_ref().unwrap().focus.clone();
        self.tool().busy = true;
        self.tool().message = "Checking provider and Git revision…".into();
        let file = path.clone();
        let job = cx.background_executor().spawn(async move {
            check_pending(&file, &schedule)
                .context("Refresh Schedules before reviewing auto-start.")?;
            let review = Review::build(schedule, resolve)?;
            if whole {
                review.plan_chain(resolve)
            } else {
                Ok(review)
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
                    t.fields.clear();
                    for _ in 0..=review.targets.len() {
                        let f = cx.new(|cx| TextField::new("", cx));
                        cx.subscribe_in(&f, w, |r, f, event: &EditEvent, w, cx| {
                            if let Some(b) = &r.dashboard
                                && b.tools.fields.contains(f)
                            {
                                if matches!(
                                    event,
                                    EditEvent::Submitted { .. } | EditEvent::Cancelled
                                ) {
                                    b.focus.focus(w);
                                }
                                cx.notify();
                            }
                        })
                        .detach();
                        t.fields.push(f);
                    }
                    s.anchors = t.fields.iter().map(|_| Default::default()).collect();
                    s.review_scroll = Some(ScrollHandle::new());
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
        models: Vec<String>,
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
            steps: review.approved_targets(&models),
            expected: Some(review.schedule.clone()),
            invalidated_at: None,
            deadline: review.deadline,
            gate: None,
            at,
            dates: std::iter::once(at)
                .chain(
                    review
                        .upcoming
                        .iter()
                        .filter(|_| review.repeat)
                        .map(|(time, _)| *time),
                )
                .collect(),
            remaining: review.remaining(),
            valid: valid.clone(),
            note: format!(
                "{} · {} min limit · New worktree · {}",
                if models[0].is_empty() {
                    "Provider default"
                } else {
                    &models[0]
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
                let mut stamp = None;
                let expected = Arc::new(review.queued.as_ref().unwrap_or(&review.schedule).clone());
                while valid.load(Ordering::Acquire) && now() < at {
                    let file = path.clone();
                    let saved = expected.clone();
                    let checked = cx.background_executor().spawn(async move {
                        let current = crate::snapshot::file_stamp(&file);
                        if current.is_none() || current != stamp {
                            check_pending(&file, &saved)?;
                        }
                        Ok::<_, anyhow::Error>(current)
                    }).await;
                    // The normal scheduler may have queued this occurrence
                    // during the read. Let the locked claim adjudicate it.
                    if now() >= at || !valid.load(Ordering::Acquire) {
                        break;
                    }
                    match checked {
                        Ok(current) => stamp = current,
                        Err(error) => {
                            let _ = cx.update(|_, cx| {
                                if valid.load(Ordering::Acquire) {
                                    finish(cx, &valid, format!("{error} Auto-start stopped."));
                                    scheduler::changed(cx);
                                    let generation = scheduler::generation(cx);
                                    cx.global_mut::<Approval>().invalidated_at = Some(generation);
                                }
                            });
                            return;
                        }
                    }
                    let wait = (at - now()).clamp(1, 15);
                    cx.background_executor()
                        .timer(Duration::from_secs(wait as u64))
                        .await;
                }
                if !valid.load(Ordering::Acquire) {
                    return;
                }
                if !review.prior.is_empty() {
                    let check = {
                        let path = path.clone();
                        let review = review.clone();
                        let current = now();
                        async move {
                            scheduler::workflow_gate(&path, &review.schedule, &review.prior, current)
                        }
                    };
                    match cx.background_executor().spawn(check).await {
                        Ok(gate) => {
                            let _ = cx.update(|_, cx| {
                                if active(cx).is_some_and(|a| Arc::ptr_eq(&a.valid, &valid) && a.gate != Some(gate)) {
                                    cx.global_mut::<Approval>().gate = Some(gate);
                                    cx.refresh_windows();
                                }
                            });
                            if gate != WorkflowGate::Ready {
                                cx.background_executor().timer(Duration::from_secs(5)).await;
                                continue;
                            }
                        }
                        Err(e) => {
                            let _ = cx.update(|_, cx| finish(cx, &valid, format!("Workflow stopped. {e}")));
                            return;
                        }
                    }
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
                    let model = models[review.prior.len()].clone();
                    let now = now.clone();
                    async move { review.launch(&path, &model, settings, resolve, &flag, executor, || now()) }
                };
                let result = cx.background_executor().spawn(job).await;
                let next = cx.update(|w, cx| {
                    scheduler::changed(cx);
                    let note = match result {
                        Ok((launch, following)) => {
                            let id = launch.run.as_ref().unwrap().item.id;
                            let claude = launch.provider == 1;
                            match root
                                .update(cx, |r, cx| r.attach_launch(launch, w, cx))
                                .and_then(|x| x)
                            {
                                Ok(_) => {
                                    if let Some(next) = following && valid.load(Ordering::Acquire) {
                                        let a = cx.global_mut::<Approval>();
                                        a.at = next.schedule.next.unwrap();
                                        a.dates.retain(|time| *time >= a.at);
                                        a.remaining = next.remaining();
                                        a.steps = next.approved_targets(&models);
                                        a.expected = Some(next.queued.as_ref().unwrap_or(&next.schedule).clone());
                                        if a.deadline.is_some() {
                                            a.gate = Some(WorkflowGate::Result(id));
                                            a.note = format!("Next · {} · {} min limit", next.spec().workspace, next.minutes);
                                        }
                                        cx.refresh_windows();
                                        return Some(next);
                                    }
                                    if claude {
                                        format!("Started task #{id}. Press J on the task to check Claude’s folder trust prompt.")
                                    } else {
                                        format!("Started task #{id} in a background workspace. Refresh for history.")
                                    }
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
        let window = self.launch_window()?;
        let allowed = || valid.load(Ordering::Acquire) && window.contains(&now());
        ensure!(allowed(), "Approval expired.");
        if self.prior.is_empty() {
            scheduler::ensure_queued(path, now(), allowed)?;
        }
        let slot = crate::recovery::Lease::acquire(path.with_extension("scheduled-slot"))
            .context("Scheduled terminal already active. Launch manually.")?;
        self.verify(resolve)?;
        let args = self.command(model)?;
        let (mut run, claimed_schedule, siblings) = scheduler::claim_next(
            path,
            &self.schedule,
            self.step,
            &self.tree.branch,
            self.previous.as_ref(),
            &self.prior,
            now(),
            allowed,
        )?;
        let mut prepare = || -> Result<_> {
            ensure!(allowed(), "Approval expired.");
            self.tree.create()?;
            self.tree.verify_checkout()?;
            git::verify_handoff(self.spec())?;
            run.bind_checkout(git::task_checkout(&self.tree.path)?)?;
            ensure!(
                resolve(self.spec(), &self.tree)? == self.runtime,
                "Provider settings changed."
            );
            ensure!(
                policy::GitConfig::read(&self.tree.path)? == self.runtime.git_config,
                "Git configuration differs in the new worktree. Inspect the worktree and launch manually."
            );
            self.runtime
                .project
                .verify(&self.tree.path, self.spec().provider)?;
            let _lock = run.finish_setup_if(|board| {
                siblings.iter().all(|i| board.get(i.id) == Some(i))
                    && board.schedules.contains(&claimed_schedule)
                    && allowed()
            })?;
            ensure!(allowed(), "Approval expired.");
            let env = [("PATH".into(), self.runtime.search.clone())];
            let timer = runtime_limit::timer(&executor, self.minutes);
            let first = settings
                .prepare(&self.tree.path, &args, &env, false, false)?
                .0;
            Ok((first, timer))
        };
        let (first, timer) = match prepare() {
            Ok(first) => first,
            Err(e) => {
                tasks::scheduled_stop(&run.path, &run.item, tasks::ScheduledStop::Setup)
                    .context("Could not save the launch failure. Refresh Tasks.")?;
                return Err(e.context("Check task status and any retained worktree."));
            }
        };
        let shutdown = first.session.shutdown_handle();
        let minutes = self.minutes;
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
                let reason = if expired && !shutdown.is_finished() {
                    if shutdown.request().is_err() {
                        eprintln!("rmux: could not request shutdown of a scheduled terminal");
                    }
                    shutdown.wait().await;
                    tasks::ScheduledStop::RuntimeLimit(minutes)
                } else {
                    tasks::ScheduledStop::Exited
                };
                // Give the terminal a chance to apply the final provider report.
                // Only an unchanged Running attempt can transition here.
                worker.timer(Duration::from_secs(2)).await;
                if tasks::scheduled_stop(&file, &item, reason).is_err() {
                    eprintln!("rmux: could not save the scheduled terminal outcome");
                }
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

    fn fake(spec: &Spec, tree: &git::WorktreePlan) -> Result<Runtime> {
        let client = spec.directory.parent().unwrap().join("client");
        Ok(Runtime {
            fingerprint: fingerprint(std::slice::from_ref(&client))?,
            local: vec![client.clone()],
            git_config: policy::GitConfig::read(&tree.source)?,
            project: policy::Project::read(tree, spec.provider)?,
            client,
            program: "/bin/cat".into(),
            resolved: "/bin/cat".into(),
            identity: rmux_protocol::scheduled_identity(&fs::metadata("/bin/cat")?),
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
            r#"#!/bin/sh
[ "$1" = "__scheduled-v2" ] && [ "$3" = "/bin/cat" ] && [ -n "$4" ] || exit 2
provider=$2
[ "$6" -gt "$5" ] || exit 3
printf '%s\n' "$5" "$6" > window
shift 6
printf '%s\n' "$provider" "$@" > received
exec /bin/cat
"#,
        )?;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o700))?;
        let b = tasks::change(
            &path,
            Change::Add(Spec {
                review_source: None,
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

    fn workflow_fixture(
        cx: &mut gpui::TestAppContext,
    ) -> Result<(tempfile::TempDir, PathBuf, Schedule)> {
        let (dir, path, old) = fixture(cx)?;
        let b = tasks::change(&path, Change::Schedule(Box::new(Op::Remove(old.clone()))))?;
        let mut setup = b.get(1).unwrap().spec.clone();
        setup.workspace = "Prepare".into();
        setup.task = "Check the build".into();
        let b = tasks::change(&path, Change::Add(setup))?;
        let b = tasks::change(
            &path,
            Change::Edit(b.get(1).unwrap().clone(), Action::Toggle(2)),
        )?;
        let source = Source::Task(1);
        let b = tasks::change(
            &path,
            Change::Schedule(Box::new(Op::Create {
                flow: source.snapshot(&b)?,
                source,
                expression: old.expression,
                zone: old.zone,
                first: old.next.unwrap(),
            })),
        )?;
        Ok((dir, path, b.schedules[0].clone()))
    }
    #[gpui::test]
    fn agent_schedule_workflow_reviewed_commit(cx: &mut gpui::TestAppContext) {
        let (_dir, _path, mut schedule) = workflow_fixture(cx).unwrap();
        let repo = schedule.flow.steps[0].spec.directory.clone();
        let base = git::git(&repo, &["rev-parse", "HEAD"])
            .unwrap()
            .trim()
            .to_owned();
        for step in &mut schedule.flow.steps {
            step.spec.review_source = Some(git::task_checkout(&repo).unwrap());
            step.spec.base = base.clone();
        }
        git::git(
            &repo,
            &[
                "-c",
                "user.name=Example",
                "-c",
                "user.email=test@example.org",
                "commit",
                "--no-gpg-sign",
                "--allow-empty",
                "-m",
                "After review",
            ],
        )
        .unwrap();
        let review = Review::build(schedule.clone(), fake)
            .unwrap()
            .plan_chain(fake)
            .unwrap();
        let targets = review.approved_targets(&[String::new(), String::new()]);
        assert_eq!(targets.len(), 2);
        assert!(targets.iter().all(|t| t.commit == base && t.base == base));
        // The dependent step must be checked before the first approval too.
        schedule.flow.steps[0].spec.base = "HEAD".into();
        assert!(
            Review::build(schedule, fake)
                .unwrap()
                .plan_chain(fake)
                .is_err()
        );
    }

    #[gpui::test]
    fn agent_schedule_workflow_scope_and_revocation(cx: &mut gpui::TestAppContext) {
        let (_dir, path, schedule) = workflow_fixture(cx).unwrap();
        let h = cx.add_window(workspace);
        let keys = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        keys(cx, "ctrl-alt-a b");
        keys(cx, "l");
        h.update(cx, |r, w, cx| {
            r.preview_next(schedule, path.clone(), w, cx, fake, true)
        })
        .unwrap();
        cx.run_until_parked();
        cx.simulate_window_resize(h.into(), gpui::size(px(720.), px(640.)));
        cx.run_until_parked();
        {
            let mut visual = gpui::VisualTestContext::from_window(h.into(), cx);
            let first = visual.debug_bounds("schedule-run-date").unwrap();
            let cutoff = visual.debug_bounds("workflow-cutoff").unwrap();
            assert_eq!(first.left(), cutoff.left());
            assert!(first.bottom() <= cutoff.top() && cutoff.size.width > px(200.));
        }
        keys(cx, "tab");
        keys(cx, "tab");
        h.update(cx, |r, w, cx| {
            let t = r.tool();
            assert!(t.fields[1].read(cx).focus.is_focused(w));
            assert!(t.tasks.review_scroll().unwrap().offset().y < px(0.));
        })
        .unwrap();
        keys(cx, "tab");
        h.update(cx, |r, _, cx| {
            let t = r.tool();
            assert_eq!(t.fields.len(), 2);
            t.fields[1].update(cx, |f, cx| f.replace_draft("--bad", cx));
        })
        .unwrap();
        keys(cx, "enter");
        assert!(cx.pending_prompt().is_none());
        let mut visual = gpui::VisualTestContext::from_window(h.into(), cx);
        let error = visual.debug_bounds("schedule-model-error-1").unwrap();
        let input = visual.debug_bounds("schedule-model-1").unwrap();
        h.update(cx, |r, w, cx| {
            let t = r.tool();
            let bounds = t.tasks.review_scroll().unwrap().bounds();
            assert!(t.fields[1].read(cx).focus.is_focused(w));
            assert!(input.top() >= bounds.top() && error.bottom() <= bounds.bottom());
            t.fields[1].update(cx, |f, cx| f.replace_draft("test-model", cx));
        })
        .unwrap();
        keys(cx, "tab");
        keys(cx, "enter");
        cx.simulate_prompt_answer("Approve workflow");
        cx.run_until_parked();
        let mut snapshot = tasks::load(&path).unwrap().schedules[0].clone();
        cx.update(|cx| {
            assert_eq!(active(cx).unwrap().remaining, 2);
            let plans = approved_steps(&snapshot, cx);
            assert_eq!(plans.len(), 2);
            assert_eq!(plans[0].index, 1);
            assert!(plans[0].model.is_empty());
            assert_eq!(plans[1].index, 0);
            assert_eq!(plans[1].model, "test-model");
            assert_ne!(plans[0].destination, plans[1].destination);
            assert_eq!(plans[0].commit, plans[1].commit);
            snapshot.flow.steps[0].spec.task = "Replaced".into();
            assert!(outdated(&snapshot, cx));
            assert!(approved_dates(&snapshot, cx).is_empty());
            assert!(approved_steps(&snapshot, cx).is_empty());
        });
        keys(cx, "a");
        cx.update(|cx| {
            let a = cx.global::<Approval>();
            assert!(a.expected.is_none() && a.steps.is_empty());
        });
        cx.update(|cx| assert!(active(cx).is_none()));
        assert_eq!(tasks::load(&path).unwrap().items.len(), 2);
    }

    #[gpui::test]
    fn agent_schedule_workflow_timer_waits_for_exit_and_uses_step_model(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::window_view::agent_ui_tests::pane;
        use std::sync::atomic::AtomicI64;
        let (_dir, path, schedule) = workflow_fixture(cx).unwrap();
        let at = schedule.next.unwrap();
        let clock = Arc::new(AtomicI64::new(at));
        let now = clock.clone();
        let deadline = scheduler::workflow_deadline(&schedule).unwrap();
        let review = Review::build(schedule, fake)
            .unwrap()
            .plan_chain(fake)
            .unwrap();
        let h = cx.add_window(workspace);
        h.update(cx, |r, w, cx| {
            r.arm_next(
                review,
                vec!["first".into(), "second".into()],
                path.clone(),
                w,
                cx,
                fake,
                move || now.load(Ordering::Acquire),
            )
        })
        .unwrap();
        cx.run_until_parked();
        let terminal = |cx: &mut gpui::TestAppContext, name: &str| {
            h.update(cx, |r, _, cx| {
                let i = r
                    .workspace_state
                    .entries
                    .iter()
                    .position(|e| e.name == name)
                    .unwrap();
                pane(r, i, cx).read(cx).session.shutdown_handle()
            })
            .unwrap()
        };
        let first = terminal(cx, "Prepare");
        cx.update(|cx| assert_eq!(active(cx).unwrap().gate, Some(WorkflowGate::Result(4))));
        let snapshot = tasks::load(&path).unwrap().schedules[0].clone();
        cx.update(|cx| {
            let plans = approved_steps(&snapshot, cx);
            assert_eq!(plans.len(), 1);
            assert_eq!(plans[0].index, 0);
            assert_eq!(plans[0].model, "second");
        });
        let item = tasks::load(&path).unwrap().get(4).unwrap().clone();
        tasks::change(&path, Change::Edit(item, Action::Submit)).unwrap();
        cx.background_executor.advance_clock(Duration::from_secs(5));
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(active(cx).unwrap().gate, Some(WorkflowGate::Review(4))));
        let keys = |cx: &mut gpui::TestAppContext, keys: &str| {
            cx.simulate_keystrokes(h.into(), keys);
            cx.run_until_parked();
        };
        keys(cx, "ctrl-alt-a b");
        keys(cx, "l");
        keys(cx, "enter");
        keys(cx, "enter");
        let (title, detail) = cx.pending_prompt().unwrap();
        assert!(title.contains("#4"));
        assert!(detail.contains("can start automatically"));
        assert!(detail.contains("revoke approval"));
        cx.simulate_prompt_answer("Back");
        cx.run_until_parked();
        assert_eq!(
            tasks::load(&path).unwrap().get(4).unwrap().phase,
            Phase::Review
        );
        keys(cx, "enter");
        cx.simulate_prompt_answer("Approve");
        cx.run_until_parked();
        assert_eq!(
            tasks::load(&path).unwrap().get(4).unwrap().phase,
            Phase::Done
        );
        clock.store(at + 120, Ordering::Release);
        cx.background_executor.advance_clock(Duration::from_secs(5));
        cx.run_until_parked();
        assert_eq!(
            tasks::load(&path).unwrap().get(3).unwrap().phase,
            Phase::Queued
        );
        cx.update(|cx| assert_eq!(active(cx).unwrap().gate, Some(WorkflowGate::Terminal(4))));
        first.request().unwrap();
        for _ in 0..200 {
            cx.run_until_parked();
            if first.is_finished() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        for _ in 0..10 {
            cx.background_executor.advance_clock(Duration::from_secs(5));
            cx.run_until_parked();
            if cx.update(|cx| active(cx).is_none()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        cx.update(|cx| assert!(active(cx).is_none(), "{}", cx.global::<Approval>().note));
        let second = terminal(cx, "Review");
        let item = tasks::load(&path).unwrap().get(3).unwrap().clone();
        let received = item.checkout.unwrap().root.join("received");
        for _ in 0..100 {
            if fs::read_to_string(&received).is_ok_and(|s| s.lines().count() == 4) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            fs::read_to_string(&received).unwrap(),
            "codex\n--model\nsecond\nInspect $(false)\n"
        );
        assert_eq!(
            fs::read_to_string(received.with_file_name("window")).unwrap(),
            format!("{at}\n{deadline}\n")
        );
        second.request().unwrap();
    }

    #[gpui::test]
    fn agent_schedule_workflow_inspect_and_edit_pending_step(cx: &mut gpui::TestAppContext) {
        use crate::window_view::agent_ui_tests::pane;
        let (_dir, path, old) = fixture(cx).unwrap();
        let b = tasks::change(&path, Change::Schedule(Box::new(Op::Remove(old.clone())))).unwrap();
        let mut spec = b.get(1).unwrap().spec.clone();
        spec.workspace = "Release notes".into();
        spec.task = "Summarize the verified checkout changes.".into();
        let b = tasks::change(&path, Change::Add(spec)).unwrap();
        let b = tasks::change(
            &path,
            Change::Edit(b.get(2).unwrap().clone(), Action::Toggle(1)),
        )
        .unwrap();
        let source = Source::Task(2);
        let at = old.next.unwrap();
        let b = tasks::change(
            &path,
            Change::Schedule(Box::new(Op::Create {
                flow: source.snapshot(&b).unwrap(),
                source,
                expression: old.expression,
                zone: old.zone,
                first: at,
            })),
        )
        .unwrap();
        let old_snapshot = b.schedules[0].clone();
        let review = Review::build(b.schedules[0].clone(), fake)
            .unwrap()
            .plan_chain(fake)
            .unwrap();
        let last_tree = review.approved_targets(&[String::new(), String::new()])[1]
            .destination
            .clone();
        let h = cx.add_window(workspace);
        h.update(cx, |r, w, cx| {
            r.arm_next(
                review,
                vec![String::new(); 2],
                path.clone(),
                w,
                cx,
                fake,
                move || at,
            )
        })
        .unwrap();
        cx.run_until_parked();
        let terminal = h
            .update(cx, |r, _, cx| {
                let i = r
                    .workspace_state
                    .entries
                    .iter()
                    .position(|e| e.name == "Review")
                    .unwrap();
                pane(r, i, cx).read(cx).session.shutdown_handle()
            })
            .unwrap();
        let b = tasks::load(&path).unwrap();
        let task = b.get(3).unwrap();
        assert_eq!(task.phase, Phase::Running);
        tasks::change(&path, Change::Edit(task.clone(), Action::Submit)).unwrap();
        cx.background_executor.advance_clock(Duration::from_secs(5));
        cx.run_until_parked();
        let keys = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        keys(cx, "ctrl-alt-a b");
        keys(cx, "l");
        cx.update(|cx| {
            assert_eq!(active(cx).unwrap().gate, Some(WorkflowGate::Review(3)));
            assert_eq!(pending_task(&b.schedules[0], cx), Some(3));
            assert_eq!(pending_task(&old_snapshot, cx), None);
        });
        keys(cx, "enter");
        h.update(cx, |r, _, _| {
            let state = &r.tool().tasks;
            assert!(state.schedules.is_none());
            assert_eq!(state.board.items[state.selected].id, 3);
            assert_eq!(state.board.items[state.selected].phase, Phase::Review);
        })
        .unwrap();

        // Even restoring the original prerequisite leaves a changed revision.
        let b = tasks::change(
            &path,
            Change::Edit(b.get(4).unwrap().clone(), Action::Toggle(3)),
        )
        .unwrap();
        tasks::change(
            &path,
            Change::Edit(b.get(4).unwrap().clone(), Action::Toggle(3)),
        )
        .unwrap();
        cx.background_executor.advance_clock(Duration::from_secs(5));
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(active(cx).is_none());
            assert!(cx.global::<Approval>().note.contains("queued task changed"));
        });
        assert!(!last_tree.exists());
        assert_eq!(
            tasks::load(&path).unwrap().get(4).unwrap().phase,
            Phase::Queued
        );
        terminal.request().unwrap();
    }

    #[gpui::test]
    fn agent_schedule_workflow_reverse_order_and_gates(cx: &mut gpui::TestAppContext) {
        let (_dir, path, schedule) = workflow_fixture(cx).unwrap();
        let at = schedule.next.unwrap();
        let review = Review::build(schedule.clone(), fake)
            .unwrap()
            .plan_chain(fake)
            .unwrap();
        assert_eq!(review.step, 1);
        let settings = LaunchSettings {
            scroll: 4096,
            colors: [None; 3],
            palette: None,
        };
        let executor = cx.background_executor.clone();
        let start = |r: &Review, at: i64, allowed: bool| {
            r.launch(
                &path,
                "demo",
                settings,
                fake,
                &AtomicBool::new(allowed),
                executor.clone(),
                || at,
            )
        };
        let (launch, next) = start(&review, at, true).unwrap();
        let next = next.unwrap();
        assert_eq!(next.step, 0);
        let gate = || scheduler::workflow_gate(&path, &schedule, &next.prior, at + 120).unwrap();
        assert_eq!(gate(), WorkflowGate::Result(4));
        let run = launch.run.as_ref().unwrap();
        assert_eq!(run.item.id, 4);
        run.report(Action::Submit).unwrap();
        assert_eq!(gate(), WorkflowGate::Review(4));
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
        assert_eq!(gate(), WorkflowGate::Review(4));
        assert!(start(&next, at + 120, true).is_err());
        let item = tasks::load(&path).unwrap().get(4).unwrap().clone();
        tasks::change(&path, Change::Edit(item, Action::Approve)).unwrap();
        assert_eq!(gate(), WorkflowGate::Ready);
        assert!(start(&next, at + 120, false).is_err());
        assert!(start(&next, next.deadline.unwrap(), true).is_err());
        let mut stale = next.clone();
        stale.prior[0].0 = 0;
        assert!(start(&stale, at + 120, true).is_err());
        let mut stale = next.clone();
        stale.prior[0].1.attempt_id = Some(0);
        assert!(start(&stale, at + 120, true).is_err());
        assert!(!next.tree.path.exists());
        let (second, remaining) = start(&next, at + 120, true).unwrap();
        assert!(remaining.is_none());
        assert_ne!(review.tree.path, next.tree.path);
        assert_eq!(second.run.as_ref().unwrap().item.id, 3);
        assert!(start(&next, at + 121, true).is_err());
        let b = tasks::load(&path).unwrap();
        assert_eq!(b.schedules[0].history.len(), 1);
        assert_eq!(b.get(4).unwrap().phase, Phase::Done);
        assert_eq!(b.get(3).unwrap().phase, Phase::Running);
        second.first.session.shutdown_handle().request().unwrap();
    }
    #[gpui::test]
    fn agent_schedule_approval_cancel_revoke_and_privacy(cx: &mut gpui::TestAppContext) {
        let (_dir, path, schedule) = fixture(cx).unwrap();
        // Ensure a second page even on hosts with no user or system config.
        let repo = &schedule.flow.steps[0].spec.directory;
        for index in 0..5 {
            let name = format!("settings {index}");
            fs::write(repo.join(".git").join(&name), "[team]\n  policy = local\n").unwrap();
            git::git(repo, &["config", "--local", "--add", "include.path", &name]).unwrap();
        }
        let h = cx.add_window(workspace);
        let keys = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        keys(cx, "ctrl-alt-a b");
        keys(cx, "l");
        for privacy in [false, true] {
            h.update(cx, |r, w, cx| {
                r.preview_next(schedule.clone(), path.clone(), w, cx, fake, false)
            })
            .unwrap();
            cx.run_until_parked();
            let date = gpui::VisualTestContext::from_window(h.into(), cx)
                .debug_bounds("schedule-run-date")
                .unwrap();
            assert!(date.size.width > gpui::px(200.), "{date:?}");
            keys(cx, "i right enter");
            h.update(cx, |r, _, _| {
                assert_eq!(r.tool().tasks.schedules.as_ref().unwrap().inputs, Some(1))
            })
            .unwrap();
            keys(cx, "left");
            assert!(cx.pending_prompt().is_none());
            h.update(cx, |r, _, _| {
                assert_eq!(r.tool().tasks.schedules.as_ref().unwrap().inputs, Some(0))
            })
            .unwrap();
            keys(cx, "escape");
            if !privacy {
                cx.simulate_window_resize(h.into(), gpui::size(px(740.), px(560.)));
                h.update(cx, |r, _, cx| {
                    r.tool().fields[0].update(cx, |f, cx| f.replace_draft("bad model", cx));
                    cx.notify();
                })
                .unwrap();
                cx.run_until_parked();
                keys(cx, "enter");
                assert!(cx.pending_prompt().is_none());
                let mut visual = gpui::VisualTestContext::from_window(h.into(), cx);
                let error = visual.debug_bounds("schedule-model-error-0").unwrap();
                h.update(cx, |r, w, cx| {
                    let t = r.tool();
                    let bounds = t.tasks.review_scroll().unwrap().bounds();
                    assert!(t.fields[0].read(cx).focus.is_focused(w));
                    assert!(error.top() >= bounds.top() && error.bottom() <= bounds.bottom());
                    t.fields[0].update(cx, |f, cx| f.replace_draft("", cx));
                })
                .unwrap();
                keys(cx, "tab");
            }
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
                let dates = approved_dates(&schedule, cx);
                assert_eq!(dates.len(), a.remaining);
                assert_eq!(dates.first().copied(), schedule.next);
                assert!(dates.windows(2).all(|pair| pair[0] < pair[1]));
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
    fn agent_schedule_recurring_deletion_during_checkout_stops_launch(
        cx: &mut gpui::TestAppContext,
    ) {
        fn delete_result(spec: &Spec, tree: &git::WorktreePlan) -> Result<Runtime> {
            if tree.path.exists() {
                let file = spec
                    .directory
                    .parent()
                    .unwrap()
                    .join("config.agents.tasks.json");
                let previous = tasks::load(&file)?.get(2).unwrap().clone();
                tasks::change(&file, Change::Edit(previous, Action::Delete))?;
            }
            fake(spec, tree)
        }

        let (_dir, path, schedule) = fixture(cx).unwrap();
        let mut review = Review::build(schedule.clone(), fake).unwrap();
        review.repeat = true;
        scheduler::ensure_queued(&path, schedule.next.unwrap(), || true).unwrap();
        let board = tasks::load(&path).unwrap();
        let task = board.get(2).unwrap();
        let mut run = tasks::Run::start(&path, task.clone(), task.spec.clone()).unwrap();
        drop(run.finish_setup().unwrap());
        let next = review
            .following(board.schedules[0].clone(), &run.item)
            .unwrap();
        run.report(Action::Submit).unwrap();
        drop(run);
        let item = tasks::load(&path).unwrap().get(2).unwrap().clone();
        tasks::change(&path, Change::Edit(item, Action::Approve)).unwrap();
        let result = next.launch(
            &path,
            "",
            LaunchSettings {
                scroll: 4096,
                colors: [None; 3],
                palette: None,
            },
            delete_result,
            &AtomicBool::new(true),
            cx.background_executor.clone(),
            || next.schedule.next.unwrap(),
        );
        assert!(result.is_err());
        let board = tasks::load(&path).unwrap();
        assert!(board.get(2).is_none());
        let stopped = board.get(3).unwrap();
        assert_eq!(stopped.phase, Phase::Failed);
        assert_eq!(stopped.stop_reason(), Some(tasks::ScheduledStop::Setup));
        assert!(next.tree.path.is_dir());
        assert!(!next.tree.path.join("received").exists());
    }

    #[gpui::test]
    fn agent_schedule_full_board_manual_recovery(cx: &mut gpui::TestAppContext) {
        let (_dir, path, schedule) = workflow_fixture(cx).unwrap();
        let at = schedule.next.unwrap();
        let mut board = tasks::load(&path).unwrap();
        let mut spec = board.get(1).unwrap().spec.clone();
        spec.workspace = "Previous review".into();
        while board.free_task_slots() > 1 {
            board = tasks::change(&path, Change::Add(spec.clone())).unwrap();
        }
        tasks::change(
            &path,
            Change::Edit(board.get(3).unwrap().clone(), Action::Cancel),
        )
        .unwrap();
        scheduler::ensure_queued(&path, at, || true).unwrap();
        let blocked = tasks::load(&path).unwrap();
        let skipped = &blocked.schedules[0];
        assert_eq!(skipped.missed, Some(at));
        assert!(skipped.missed_for_space(at));
        assert_eq!(blocked.free_task_slots(), 1);
        let h = cx.add_window(workspace);
        let keys = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        keys(cx, "ctrl-alt-a b");
        keys(cx, "l h");
        assert!(
            gpui::VisualTestContext::from_window(h.into(), cx)
                .debug_bounds("schedule-capacity")
                .is_some()
        );
        keys(cx, "c");
        assert!(cx.pending_prompt().is_none());
        keys(cx, "b");
        h.update(cx, |r, _, _| {
            let state = &r.tool().tasks;
            assert!(state.schedules.is_none());
            assert_eq!(state.board.items[state.selected].id, 3);
        })
        .unwrap();
        keys(cx, "delete");
        assert!(cx.pending_prompt().unwrap().0.contains("Delete task"));
        cx.simulate_prompt_answer("Delete task");
        cx.run_until_parked();
        keys(cx, "l h c");
        assert!(cx.pending_prompt().unwrap().1.contains("manual launch"));
        // A peer fills the last free slot during the confirmation.
        let changed = tasks::change(&path, Change::Add(spec)).unwrap();
        cx.simulate_prompt_answer("Queue once");
        cx.run_until_parked();
        let saved = tasks::load(&path).unwrap();
        assert_eq!(saved.schedules[0], *skipped);
        assert_eq!(saved.items, changed.items);
        let extra = saved.items.last().unwrap().clone();
        let b = tasks::change(&path, Change::Edit(extra.clone(), Action::Cancel)).unwrap();
        tasks::change(
            &path,
            Change::Edit(b.get(extra.id).unwrap().clone(), Action::Delete),
        )
        .unwrap();
        keys(cx, "r");
        keys(cx, "c");
        cx.simulate_prompt_answer("Queue once");
        cx.run_until_parked();
        let done = tasks::load(&path).unwrap();
        assert_eq!(done.free_task_slots(), 0);
        assert_eq!(done.schedules[0].missed, None);
        assert_eq!(done.schedules[0].next, skipped.next);
        let Outcome::CaughtUp(id) = done.schedules[0].history[0].outcome else {
            panic!()
        };
        assert_eq!(done.get(id).unwrap().requires, [id + 1]);
        assert!(done.get(id + 1).unwrap().phase == Phase::Queued);
        assert!(
            tasks::change(
                &path,
                Change::Schedule(Box::new(Op::CatchUp(skipped.clone())))
            )
            .is_err()
        );
    }

    #[gpui::test]
    fn agent_schedule_review_older_miss(cx: &mut gpui::TestAppContext) {
        let (_dir, path, schedule) = workflow_fixture(cx).unwrap();
        let at = schedule.next.unwrap();
        scheduler::ensure_queued(&path, at + 61, || true).unwrap();
        // A queued workflow blocks later dates, but review must remain available.
        for day in 1..=26 {
            scheduler::ensure_queued(&path, at + day * 86400, || true).unwrap();
        }
        let before = tasks::load(&path).unwrap();
        assert_eq!(before.schedules[0].missed_index(), Some(23));
        let h = cx.add_window(workspace);
        let keys = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        cx.simulate_window_resize(h.into(), gpui::size(px(740.), px(860.)));
        keys(cx, "ctrl-alt-a b");
        keys(cx, "l");
        let mut visual = gpui::VisualTestContext::from_window(h.into(), cx);
        assert!(visual.debug_bounds("review-missed").is_some());
        assert!(visual.debug_bounds("missed-blocker").is_some());
        keys(cx, "c");
        assert!(cx.pending_prompt().is_none());
        keys(cx, "b");
        h.update(cx, |r, _, _| {
            let state = &r.tool().tasks;
            assert!(state.schedules.is_none());
            assert_eq!(state.board.items[state.selected].id, 4);
        })
        .unwrap();
        let selected = |cx: &mut gpui::TestAppContext| {
            h.update(cx, |r, _, _| {
                let schedules = r.tool().tasks.schedules.as_ref().unwrap();
                schedules.runs.as_ref().unwrap().event
            })
            .unwrap()
        };
        keys(cx, "l h");
        assert_eq!(selected(cx), 0);
        keys(cx, "escape m");
        assert_eq!(selected(cx), 23);
        assert!(visual.debug_bounds("missed-run-steps").is_some());
        keys(cx, "left");
        assert_eq!(selected(cx), 22);
        keys(cx, "m");
        assert_eq!(selected(cx), 23);
        keys(cx, "d");
        cx.simulate_prompt_answer("Dismiss");
        cx.run_until_parked();
        let after = tasks::load(&path).unwrap();
        assert_eq!(after.schedules[0].missed, None);
        assert_eq!(before.items, after.items);
        assert_eq!(before.schedules[0].history, after.schedules[0].history);
    }

    #[gpui::test]
    fn agent_schedule_missed_workflow_review(cx: &mut gpui::TestAppContext) {
        let (_dir, path, schedule) = workflow_fixture(cx).unwrap();
        let at = schedule.next.unwrap();
        for days in [2, 4] {
            scheduler::ensure_queued(&path, at + days * 86400 + 61, || true).unwrap();
        }
        let h = cx.add_window(workspace);
        let keys = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        let offset = |cx: &mut gpui::TestAppContext| {
            h.update(cx, |r, _, _| {
                r.tool().tasks.review_scroll().unwrap().offset().y
            })
            .unwrap()
        };
        cx.simulate_window_resize(h.into(), gpui::size(px(740.), px(620.)));
        keys(cx, "ctrl-alt-a b");
        keys(cx, "l end");
        let previous = offset(cx);
        assert!(previous < px(0.));
        keys(cx, "h");
        assert_eq!(offset(cx), px(0.));
        let mut visual = gpui::VisualTestContext::from_window(h.into(), cx);
        assert!(visual.debug_bounds("missed-run-steps").is_some());
        keys(cx, "end");
        assert!(offset(cx) < px(0.));
        keys(cx, "right");
        assert_eq!(offset(cx), px(0.));
        keys(cx, "escape");
        assert_eq!(offset(cx), previous);
        keys(cx, "h c");
        let (_, detail) = cx.pending_prompt().unwrap();
        assert!(detail.contains("Ready first · #2 Prepare"));
        assert!(detail.contains("2 saved steps") && detail.contains("manual launch"));
        cx.simulate_prompt_answer("Queue once");
        cx.run_until_parked();
        let b = tasks::load(&path).unwrap();
        assert_eq!(b.items.len(), 4);
        assert_eq!(b.items[2].requires, [4]);
        assert_eq!(b.items[3].spec.task, "Check the build");
        assert!(b.items[2..].iter().all(|item| item.phase == Phase::Queued));
        assert!(b.schedules[0].missed.is_none());
    }

    #[gpui::test]
    fn agent_schedule_missed_keyboard_resolution(cx: &mut gpui::TestAppContext) {
        let (_dir, path, schedule) = fixture(cx).unwrap();
        let at = schedule.next.unwrap();
        let wake =
            |days: i64| scheduler::ensure_queued(&path, at + days * 86400 + 61, || true).unwrap();
        wake(2);
        let before = tasks::load(&path).unwrap();
        let h = cx.add_window(workspace);
        let keys = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        let confirm = |cx: &mut gpui::TestAppContext, answer: &str| {
            cx.simulate_prompt_answer(answer);
            cx.run_until_parked();
        };
        keys(cx, "ctrl-alt-a b");
        keys(cx, "l");
        keys(cx, "d");
        let (title, detail) = cx.pending_prompt().unwrap();
        assert!(title.contains("Dismiss"));
        assert!(detail.contains(&time::display("UTC", at)) && detail.contains("UTC"));
        confirm(cx, "Cancel");
        assert_eq!(tasks::load(&path).unwrap().schedules, before.schedules);
        keys(cx, "h d");
        confirm(cx, "Dismiss");
        let dismissed = tasks::load(&path).unwrap();
        assert_eq!(dismissed.items, before.items);
        let s = &dismissed.schedules[0];
        assert_eq!(s.missed, None);
        assert_eq!(s.history, before.schedules[0].history);
        assert_eq!(s.next, before.schedules[0].next);
        keys(cx, "c d");
        assert!(cx.pending_prompt().is_none());
        keys(cx, "escape");
        wake(4);
        keys(cx, "r");
        keys(cx, "h right c d");
        assert!(cx.pending_prompt().is_none());
        keys(cx, "left c");
        let (_, detail) = cx.pending_prompt().unwrap();
        assert!(detail.contains(&time::display("UTC", at + 3 * 86400)));
        confirm(cx, "Queue once");
        let queued = tasks::load(&path).unwrap();
        assert_eq!(queued.items.len(), 2);
        assert_eq!(queued.items[1].phase, Phase::Queued);
        assert_eq!(queued.schedules[0].missed, None);
        keys(cx, "c d");
        assert!(cx.pending_prompt().is_none());
    }

    #[gpui::test]
    fn agent_schedule_missed_approval_stays_expired_after_clock_rollback(
        cx: &mut gpui::TestAppContext,
    ) {
        use std::sync::atomic::AtomicI64;
        let (_dir, path, schedule) = fixture(cx).unwrap();
        let at = schedule.next.unwrap();
        let clock = Arc::new(AtomicI64::new(at - 5));
        let now = clock.clone();
        let mut review = Review::build(schedule.clone(), fake).unwrap();
        review.repeat = true;
        let tree = review.tree.path.clone();
        let h = cx.add_window(workspace);
        h.update(cx, |r, w, cx| {
            r.arm_next(
                review,
                vec![String::new()],
                path.clone(),
                w,
                cx,
                fake,
                move || now.load(Ordering::Acquire),
            );
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(active(cx).unwrap().remaining, 3));

        // The ordinary scheduler observes a multi-day sleep before the
        // approving window resumes. Even later reviewed dates are expired.
        let wake = at + 2 * 86400 + 61;
        clock.store(wake, Ordering::Release);
        scheduler::ensure_queued(&path, wake, || true).unwrap();
        cx.background_executor.advance_clock(Duration::from_secs(5));
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(active(cx).is_none());
            assert!(cx.global::<Approval>().note.contains("expired"));
        });
        clock.store(at, Ordering::Release);
        cx.background_executor
            .advance_clock(Duration::from_secs(15));
        cx.run_until_parked();
        scheduler::ensure_queued(&path, at, || true).unwrap();
        let b = tasks::load(&path).unwrap();
        assert_eq!(b.items.len(), 1);
        let s = &b.schedules[0];
        assert_eq!(s.missed, Some(at));
        assert_eq!(s.history.len(), 1);
        assert_eq!(s.history[0].outcome, scheduler::Outcome::Missed);
        assert_eq!(s.next, Some(at + 3 * 86400));
        let catch = || Change::Schedule(Box::new(Op::CatchUp(s.clone())));
        let queued = tasks::change(&path, catch()).unwrap();
        assert!(tasks::change(&path, catch()).is_err());
        assert_eq!(queued.items.len(), 2);
        assert_eq!(queued.items[1].phase, Phase::Queued);
        assert!(queued.schedules[0].missed.is_none());
        assert!(!tree.exists());
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[gpui::test]
    fn agent_schedule_peer_releases_pending_approval(cx: &mut gpui::TestAppContext) {
        const PEER: &str = "RMUX_TEST_RELEASE_PENDING_BOARD";
        if let Some(path) = std::env::var_os(PEER) {
            let file = PathBuf::from(path);
            let saved = tasks::load(&file).unwrap().schedules.remove(0);
            assert!(saved.owner.pinned());
            tasks::change(&file, Change::Schedule(Box::new(Op::Host(saved)))).unwrap();
            return;
        }
        let (_dir, path, schedule) = fixture(cx).unwrap();
        let schedule = tasks::change(&path, Change::Schedule(Box::new(Op::Host(schedule))))
            .unwrap()
            .schedules
            .remove(0);
        let at = schedule.next.unwrap();
        let review = Review::build(schedule.clone(), fake).unwrap();
        let tree = review.tree.path.clone();
        let h = cx.add_window(workspace);
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a b");
        cx.run_until_parked();
        cx.simulate_keystrokes(h.into(), "l");
        cx.run_until_parked();
        h.update(cx, |r, w, cx| {
            r.arm_next(
                review,
                vec![String::new()],
                path.clone(),
                w,
                cx,
                fake,
                move || at - 90,
            )
        })
        .unwrap();
        cx.run_until_parked();
        let advance = |cx: &mut gpui::TestAppContext| {
            cx.background_executor
                .advance_clock(Duration::from_secs(15));
            cx.run_until_parked();
        };
        // Unrelated board activity must not withdraw the grant.
        let task = tasks::load(&path).unwrap().items.remove(0);
        tasks::change(&path, Change::Edit(task, Action::Cancel)).unwrap();
        advance(cx);
        cx.update(|cx| assert!(active(cx).is_some()));
        let peer = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "agent_schedule_peer_releases_pending_approval",
                "--test-threads=1",
            ])
            .env(PEER, &path)
            .output()
            .unwrap();
        assert!(peer.status.success(), "{peer:?}");
        assert!(tasks::load(&path).unwrap().schedules[0].owner.released());
        advance(cx);
        cx.update(|cx| {
            assert!(active(cx).is_none());
            let a = cx.global::<Approval>();
            assert!(a.note.contains("Host assignment changed"));
            assert!(a.expected.is_none() && a.steps.is_empty() && a.dates.is_empty());
        });
        assert!(
            gpui::VisualTestContext::from_window(h.into(), cx)
                .debug_bounds("schedule-approval-ended")
                .is_some()
        );
        cx.simulate_keystrokes(h.into(), "a o p delete");
        cx.run_until_parked();
        assert!(cx.pending_prompt().is_none());
        h.update(cx, |r, w, cx| {
            r.preview_next(schedule, path.clone(), w, cx, fake, false)
        })
        .unwrap();
        cx.run_until_parked();
        h.update(cx, |r, _, _| {
            assert!(r.tool().message.contains("Refresh Schedules"));
            assert!(r.tool().tasks.schedules.as_ref().unwrap().launch.is_none());
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "r");
        cx.run_until_parked();
        h.update(cx, |r, _, _| {
            assert!(r.tool().tasks.board.schedules[0].owner.released())
        })
        .unwrap();
        scheduler::ensure_queued(&path, at, || true).unwrap();
        assert_eq!(tasks::load(&path).unwrap().items.len(), 1);
        assert!(!tree.exists());
    }

    #[gpui::test]
    fn agent_schedule_removed_approval_cannot_block_new_review(cx: &mut gpui::TestAppContext) {
        let (_dir, path, schedule) = fixture(cx).unwrap();
        let at = schedule.next.unwrap();
        let review = Review::build(schedule.clone(), fake).unwrap();
        let h = cx.add_window(workspace);
        h.update(cx, |r, w, cx| {
            r.arm_next(
                review,
                vec![String::new()],
                path.clone(),
                w,
                cx,
                fake,
                move || at - 90,
            )
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| assert!(active(cx).is_some()));
        tasks::change(
            &path,
            Change::Schedule(Box::new(Op::Remove(schedule.clone()))),
        )
        .unwrap();
        cx.background_executor
            .advance_clock(Duration::from_secs(15));
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(active(cx).is_none());
            assert!(cx.global::<Approval>().note.contains("Schedule removed"));
        });
        assert!(tasks::load(&path).unwrap().schedules.is_empty());
        fs::write(&path, "incomplete board").unwrap();
        assert!(
            check_pending(&path, &schedule)
                .unwrap_err()
                .to_string()
                .contains("Cannot verify")
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "incomplete board");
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
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let schedule = if repeat {
            schedule
        } else {
            tasks::change(&path, Change::Schedule(Box::new(Op::Host(schedule))))
                .unwrap()
                .schedules
                .remove(0)
        };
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
                    vec![String::new()],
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
            assert_eq!(
                board.schedules[0].history[0].outcome,
                Outcome::BlockedBy(2, Phase::Running)
            );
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
    fn agent_schedule_git_includes_and_branch_change(cx: &mut gpui::TestAppContext) {
        let (_dir, path, schedule) = fixture(cx).unwrap();
        let repo = &schedule.flow.steps[0].spec.directory;
        let at = schedule.next.unwrap();
        let config = repo.join(".git");
        let included = config.join("team settings");
        fs::write(&included, "[team]\n  policy = alpha\n").unwrap();
        fs::write(config.join("other"), "[team]\n  policy = override\n").unwrap();
        git::git(
            repo,
            &["config", "--local", "include.path", "team settings"],
        )
        .unwrap();
        let branch = Review::build(schedule.clone(), fake).unwrap().tree.branch;
        let key = format!("includeIf.onbranch:{branch}.path");
        git::git(repo, &["config", "--local", &key, "other"]).unwrap();
        let review = Review::build(schedule.clone(), fake).unwrap();
        let files = &review.runtime.git_config.files;
        assert!(files.contains(&included), "{files:?}");
        assert!(!files.contains(&config.join("other")));
        review.verify(fake).unwrap();
        fs::write(&included, "[team]\n  policy = bravo\n").unwrap();
        assert!(review.verify(fake).is_err());
        assert!(!review.tree.path.exists());
        fs::write(&included, "[team]\n  policy = alpha\n").unwrap();
        review.verify(fake).unwrap();

        // The new branch activates a different include after worktree creation.
        let result = review.launch(
            &path,
            "",
            LaunchSettings {
                scroll: 4096,
                colors: [None; 3],
                palette: None,
            },
            fake,
            &AtomicBool::new(true),
            cx.background_executor.clone(),
            || at,
        );
        assert!(format!("{:#}", result.err().unwrap()).contains("Git configuration differs"));
        assert!(review.tree.path.is_dir());
        assert!(!review.tree.path.join("received").exists());
        let board = tasks::load(&path).unwrap();
        assert_eq!(board.items[1].phase, Phase::Failed);
        assert_eq!(
            board.items[1].scheduled_stop,
            Some(tasks::ScheduledStop::Setup)
        );
    }

    #[gpui::test]
    fn agent_schedule_policy_drift_stops_before_provider(cx: &mut gpui::TestAppContext) {
        fn changed(spec: &Spec, tree: &git::WorktreePlan) -> Result<Runtime> {
            let rt = fake(spec, tree)?;
            if tree.path.is_dir() {
                fs::create_dir_all(tree.path.join(".codex"))?;
                fs::write(tree.path.join(".codex/config.toml"), "example = true")?;
            }
            Ok(rt)
        }
        let (_dir, path, schedule) = fixture(cx).unwrap();
        let at = schedule.next.unwrap();
        let review = Review::build(schedule, changed).unwrap();
        let settings = LaunchSettings {
            scroll: 4096,
            colors: [None; 3],
            palette: None,
        };
        let result = review.launch(
            &path,
            "",
            settings,
            changed,
            &AtomicBool::new(true),
            cx.background_executor.clone(),
            || at,
        );
        assert!(format!("{:#}", result.err().unwrap()).contains("Project policy"));
        assert!(!review.tree.path.join("received").exists());
        let board = tasks::load(&path).unwrap();
        assert_eq!(board.items[1].phase, Phase::Failed);
        assert_eq!(
            board.items[1].scheduled_stop,
            Some(tasks::ScheduledStop::Setup)
        );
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
        assert_eq!(
            fs::read_to_string(review.tree.path.join("window")).unwrap(),
            format!("{at}\n{}\n", at + 60)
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
        let board = tasks::load(&path).unwrap();
        let failed = &board.items[1];
        assert_eq!(failed.phase, Phase::Failed);
        assert_eq!(
            failed.scheduled_stop,
            Some(tasks::ScheduledStop::RuntimeLimit(30))
        );
        assert!(failed.checkout.is_some());
    }

    const CRASH_BOARD: &str = "RMUX_TEST_CRASH_BOARD";

    // The pipe also closes if the parent test fails, so the helper cannot hang.
    fn await_interrupt(path: &Path) -> Result<()> {
        fs::write(path.with_extension("ready"), [])?;
        std::io::stdin().read_line(&mut String::new())?;
        anyhow::bail!("Test parent exited before interruption")
    }

    fn interrupt_setup(spec: &Spec, tree: &git::WorktreePlan) -> Result<Runtime> {
        let runtime = fake(spec, tree)?;
        if tree.path.is_dir() {
            await_interrupt(&PathBuf::from(std::env::var_os(CRASH_BOARD).unwrap()))?;
        }
        Ok(runtime)
    }

    fn crash_worker(cx: &mut gpui::TestAppContext, path: &Path, dispatched: bool) -> Result<()> {
        let schedule: Schedule =
            serde_json::from_slice(&fs::read(path.with_extension("original"))?)?;
        let at = schedule.next.unwrap();
        if std::env::var_os("RMUX_TEST_CRASH_RESTART").is_some() {
            let board = tasks::refresh(path)?;
            let item = &board.items[1];
            assert_eq!(board.needs_result_check(item), dispatched);
            assert_eq!(
                item.phase,
                if dispatched {
                    Phase::Running
                } else {
                    Phase::Failed
                }
            );
            let root = &item.checkout.as_ref().unwrap().root;
            assert!(root.is_dir());
            let received = root.join("received");
            assert_eq!(received.exists(), dispatched);
            scheduler::ensure_queued(path, at + 1, || true)?;
            assert!(
                scheduler::claim_next(path, &schedule, 0, "rmux/replay", None, &[], at + 1, || {
                    true
                })
                .is_err()
            );
            let reread = tasks::load(path)?;
            assert_eq!(reread.items, board.items);
            assert_eq!(reread.schedules[0].history.len(), 1);
            assert!(!reread.needs_result_check(item));
            if schedule.owner.pinned() {
                assert!(reread.assignment_retired(item));
                assert!(!reread.host_allows(item));
                assert!(reread.schedules[0].paused);
                scheduler::ensure_queued(path, reread.schedules[0].next.unwrap(), || true)?;
                assert_eq!(tasks::refresh(path)?.items, board.items);
                if dispatched {
                    assert_eq!(fs::read_to_string(received)?, "started\n");
                } else {
                    assert!(
                        tasks::change(path, Change::Edit(item.clone(), Action::Retry)).is_err()
                    );
                }
            } else if dispatched {
                scheduler::ensure_queued(path, reread.schedules[0].next.unwrap(), || true)?;
                let later = tasks::refresh(path)?;
                assert_eq!(later.items, board.items);
                assert!(
                    later.schedules[0]
                        .history
                        .iter()
                        .any(|e| matches!(e.outcome, scheduler::Outcome::BlockedBy(_, _)))
                );
                assert_eq!(fs::read_to_string(received)?, "started\n");
            }
            fs::write(path.with_extension("recovered"), [])?;
            return Ok(());
        }
        let review = Review::build(schedule, fake)?;
        let settings = LaunchSettings {
            scroll: 4096,
            colors: [None; 3],
            palette: None,
        };
        let _launch = review.launch(
            path,
            "test-model",
            settings,
            if dispatched { fake } else { interrupt_setup },
            &AtomicBool::new(true),
            cx.background_executor.clone(),
            || at,
        )?;
        assert!(dispatched);
        let received = review.tree.path.join("received");
        for _ in 0..500 {
            if fs::read_to_string(&received).is_ok_and(|s| s == "started\n") {
                return await_interrupt(path);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        anyhow::bail!("Fixture client never started")
    }

    fn crash_recovery(
        cx: &mut gpui::TestAppContext,
        name: &str,
        dispatched: bool,
        release: bool,
    ) -> Result<()> {
        use std::{
            os::unix::process::ExitStatusExt,
            process::{Command, Stdio},
        };
        if let Some(path) = std::env::var_os(CRASH_BOARD) {
            return crash_worker(cx, &PathBuf::from(path), dispatched);
        }
        let (dir, path, schedule) = fixture(cx)?;
        let schedule = if release {
            tasks::change(&path, Change::Schedule(Box::new(Op::Host(schedule))))?
                .schedules
                .remove(0)
        } else {
            schedule
        };
        fs::write(
            dir.path().join("client"),
            "#!/bin/sh\necho started >> received\n",
        )?;
        fs::write(
            path.with_extension("original"),
            serde_json::to_vec(&schedule)?,
        )?;
        let mut command = Command::new(std::env::current_exe()?);
        command
            .args([name, "--test-threads=1", "--nocapture"])
            .env(CRASH_BOARD, &path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn()?;
        let marker = path.with_extension("ready");
        for _ in 0..1000 {
            if marker.exists() || child.try_wait()?.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if !marker.exists() {
            let _ = child.kill();
            anyhow::bail!(
                "Worker did not reach interruption point: {:?}",
                child.wait_with_output()?
            );
        }
        let live = tasks::refresh(&path)?;
        assert_eq!(live.items.len(), 2);
        let item = &live.items[1];
        assert!(item.checkout.is_some());
        assert_eq!(item.phase, Phase::Running);
        assert_eq!(item.setup_pending, !dispatched);
        assert!(!live.needs_result_check(item));
        if release {
            let released = tasks::change(
                &path,
                Change::Schedule(Box::new(Op::Host(live.schedules[0].clone()))),
            )?;
            assert!(released.assignment_retired(item));
            let held = tasks::refresh(&path)?;
            assert_eq!(&held.items[1], item);
            assert!(!held.needs_result_check(item));
        }
        child.kill()?;
        assert_eq!(child.wait()?.signal(), Some(libc::SIGKILL));
        let restart = command.env("RMUX_TEST_CRASH_RESTART", "1").output()?;
        assert!(
            restart.status.success() && path.with_extension("recovered").exists(),
            "{restart:?}"
        );
        Ok(())
    }

    #[gpui::test]
    fn agent_schedule_crash_during_setup(cx: &mut gpui::TestAppContext) {
        crash_recovery(cx, "agent_schedule_crash_during_setup", false, false).unwrap();
    }

    #[gpui::test]
    fn agent_schedule_crash_after_dispatch(cx: &mut gpui::TestAppContext) {
        crash_recovery(cx, "agent_schedule_crash_after_dispatch", true, false).unwrap();
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[gpui::test]
    fn agent_schedule_released_setup_crash(cx: &mut gpui::TestAppContext) {
        crash_recovery(cx, "agent_schedule_released_setup_crash", false, true).unwrap();
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[gpui::test]
    fn agent_schedule_released_dispatch_crash(cx: &mut gpui::TestAppContext) {
        crash_recovery(cx, "agent_schedule_released_dispatch_crash", true, true).unwrap();
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[gpui::test]
    fn agent_schedule_peer_release_during_setup(cx: &mut gpui::TestAppContext) {
        fn release(spec: &Spec, tree: &git::WorktreePlan) -> Result<Runtime> {
            if tree.path.exists() {
                let file = spec
                    .directory
                    .parent()
                    .unwrap()
                    .join("config.agents.tasks.json");
                let current = tasks::refresh(&file)?;
                let step = &current.items[1];
                assert!(step.setup_pending && step.checkout.is_some());
                let peer = std::process::Command::new(std::env::current_exe()?)
                    .args([
                        "agent_schedule_peer_releases_pending_approval",
                        "--test-threads=1",
                    ])
                    .env("RMUX_TEST_RELEASE_PENDING_BOARD", &file)
                    .output()?;
                assert!(peer.status.success(), "{peer:?}");
                let released = tasks::refresh(&file)?;
                assert!(released.assignment_retired(step));
                assert_eq!(released.get(step.id), Some(step));
            }
            fake(spec, tree)
        }
        let (_dir, path, schedule) = fixture(cx).unwrap();
        let pinned = tasks::change(&path, Change::Schedule(Box::new(Op::Host(schedule)))).unwrap();
        let review = Review::build(pinned.schedules[0].clone(), fake).unwrap();
        let at = review.schedule.next.unwrap();
        let launch = review.launch(
            &path,
            "",
            LaunchSettings {
                scroll: 4096,
                colors: [None; 3],
                palette: None,
            },
            release,
            &AtomicBool::new(true),
            cx.background_executor.clone(),
            || at,
        );
        assert!(launch.is_err());
        let board = tasks::refresh(&path).unwrap();
        let item = &board.items[1];
        assert!(board.assignment_retired(item));
        assert_eq!(item.phase, Phase::Failed);
        assert!(item.setup_incomplete() && !item.setup_pending);
        assert!(review.tree.path.is_dir());
        assert!(!review.tree.path.join("received").exists());
        assert!(tasks::change(&path, Change::Edit(item.clone(), Action::Retry)).is_err());
        scheduler::ensure_queued(&path, at + 1, || true).unwrap();
        assert_eq!(tasks::load(&path).unwrap().items, board.items);
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[gpui::test]
    fn agent_schedule_released_task_recovery(cx: &mut gpui::TestAppContext) {
        let (_dir, path, schedule) = fixture(cx).unwrap();
        let pinned = tasks::change(&path, Change::Schedule(Box::new(Op::Host(schedule)))).unwrap();
        let at = pinned.schedules[0].next.unwrap();
        scheduler::ensure_queued(&path, at, || true).unwrap();
        let board = tasks::load(&path).unwrap();
        let item = board.items[1].clone();
        let mut run = tasks::Run::start(&path, item.clone(), item.spec).unwrap();
        let released = tasks::change(
            &path,
            Change::Schedule(Box::new(Op::Host(board.schedules[0].clone()))),
        )
        .unwrap();
        assert!(run.finish_setup().is_err());
        drop(run);
        let h = cx.add_window(workspace);
        let keys = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        cx.simulate_window_resize(h.into(), gpui::size(gpui::px(1220.), gpui::px(830.)));
        keys(cx, "ctrl-alt-a b");
        keys(cx, "l h");
        keys(cx, "q");
        assert!(cx.pending_prompt().is_none());
        let mut visual = gpui::VisualTestContext::from_window(h.into(), cx);
        assert!(visual.debug_bounds("scheduled-retired").is_some());
        keys(cx, "enter");
        keys(cx, "enter");
        assert!(cx.pending_prompt().is_none());
        assert!(visual.debug_bounds("scheduled-retired").is_some());
        let board = tasks::load(&path).unwrap();
        let task = &board.items[1];
        assert_eq!(task.phase, Phase::Failed);
        assert!(task.setup_pending);
        assert!(!board.host_allows(task));
        let removed = tasks::change(
            &path,
            Change::Schedule(Box::new(Op::Remove(released.schedules[0].clone()))),
        )
        .unwrap();
        assert!(removed.assignment_retired(task));
        assert!(!removed.host_allows(task));
        assert!(tasks::change(&path, Change::Edit(task.clone(), Action::Retry)).is_err());
    }

    #[gpui::test]
    fn agent_schedule_interrupted_setup_is_recoverable(cx: &mut gpui::TestAppContext) {
        let (_dir, path, schedule) = fixture(cx).unwrap();
        let at = schedule.next.unwrap();
        scheduler::ensure_queued(&path, at, || true).unwrap();
        let (mut run, _, _) =
            scheduler::claim_next(&path, &schedule, 0, "rmux/prepare", None, &[], at, || true)
                .unwrap();
        assert!(run.item.setup_pending);
        assert!(run.report(Action::Submit).is_err());
        let checkout = git::create(&run.item.spec.directory, "HEAD", "rmux/prepare").unwrap();
        run.bind_checkout(git::task_checkout(&checkout).unwrap())
            .unwrap();
        assert!(run.finish_setup_if(|_| false).is_err());
        assert_eq!(
            tasks::refresh(&path).unwrap().get(run.item.id),
            Some(&run.item)
        );
        let id = run.item.id;
        drop(run);
        let board = tasks::refresh(&path).unwrap();
        let failed = board.get(id).unwrap();
        assert_eq!(failed.phase, Phase::Failed);
        assert!(failed.setup_pending);
        assert_eq!(failed.checkout.as_ref().unwrap().root, checkout);
        let retried = tasks::change(&path, Change::Edit(failed.clone(), Action::Retry)).unwrap();
        let queued = retried.get(id).unwrap();
        assert_eq!(queued.phase, Phase::Queued);
        assert!(!queued.setup_pending);
        assert_eq!(queued.scheduled_stop, Some(tasks::ScheduledStop::Setup));
        assert_ne!(queued.spec.branch, "rmux/prepare");
        assert!(checkout.exists());
    }

    #[gpui::test]
    fn agent_schedule_stop_cannot_replace_review_or_retry(cx: &mut gpui::TestAppContext) {
        use tasks::{Run, ScheduledStop as Stop, scheduled_stop};
        let (_dir, path, schedule) = fixture(cx).unwrap();
        scheduler::ensure_queued(&path, schedule.next.unwrap(), || true).unwrap();
        let read = || tasks::load(&path).unwrap().items[1].clone();
        let item = read();
        let mut run = Run::start(&path, item.clone(), item.spec).unwrap();
        drop(run.finish_setup().unwrap());
        let old = run.item.clone();
        scheduled_stop(&path, &old, Stop::Exited).unwrap();
        drop(run);
        assert_eq!(read().scheduled_stop, Some(Stop::Exited));
        tasks::change(&path, Change::Edit(read(), Action::Retry)).unwrap();
        let item = read();
        assert_eq!(item.scheduled_stop, Some(Stop::Exited));
        let mut run = Run::start(&path, item.clone(), item.spec).unwrap();
        drop(run.finish_setup().unwrap());
        scheduled_stop(&path, &old, Stop::RuntimeLimit(30)).unwrap();
        assert_eq!(read(), run.item);
        assert!(read().scheduled_stop.is_none());
        run.report(Action::Submit).unwrap();
        scheduled_stop(&path, &run.item, Stop::Exited).unwrap();
        assert_eq!(read().phase, Phase::Review);
        assert!(read().scheduled_stop.is_none());
    }
    #[test]
    #[ignore = "requires a built rmuxctl and RMUX_TEST_SCHEDULE_CLIENT"]
    fn agent_schedule_real_launcher_pty() -> Result<()> {
        use std::os::unix::fs::symlink;
        let client =
            PathBuf::from(std::env::var_os("RMUX_TEST_SCHEDULE_CLIENT").unwrap()).canonicalize()?;
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let bin = root.join("reviewed folder");
        fs::create_dir(&bin)?;
        for (provider, name) in ["codex", "claude"].into_iter().enumerate() {
            let alias = bin.join(name);
            let target = bin.join(format!("{name}-fixture"));
            let other = root.join(name);
            fs::write(&other, "#!/bin/sh\necho wrong > fallback\n")?;
            fs::write(
                &target,
                r#"#!/bin/sh
if [ "$1" = "--settings" ]; then
    [ -d "$RMUX_CLAUDE_EVENTS" ] || exit 3
    shift 2
else
    [ -d "$RMUX_CODEX_EVENTS" ] || exit 4
fi
printf '%s\n' "$0" "$@" > received
"#,
            )?;
            for p in [&target, &other] {
                fs::set_permissions(p, fs::Permissions::from_mode(0o700))?;
            }
            symlink(&target, &alias)?;
            let args = scheduled_command(
                &client,
                provider,
                "Review $(false)",
                &alias,
                &rmux_protocol::scheduled_identity(&alias.metadata()?),
                time::now()..time::now() + 60,
                "test-1",
            )?;
            let run = |args: &[OsString]| -> Result<String> {
                let s = Session::command_in_with_environment(
                    args,
                    120,
                    24,
                    Some(root),
                    4096,
                    &[
                        ("PATH".into(), root.as_os_str().to_owned()),
                        ("RMUX_CLAUDE_INTEGRATION".into(), "1".into()),
                        ("RMUX_CODEX_INTEGRATION".into(), "1".into()),
                    ],
                )?;
                for _ in 0..500 {
                    if s.process_exited() && s.shutdown_handle().is_output_drained() {
                        return Ok(s.frame()?.text());
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                anyhow::bail!("Provider fixture timed out")
            };
            // A delayed PTY can reach rmuxctl after the desktop's last check.
            let mut delayed = args.clone();
            let end = time::now();
            delayed[5] = (end - 60).to_string().into();
            delayed[6] = end.to_string().into();
            let error = run(&delayed)?;
            ensure!(
                error.contains("Outside the approved launch window"),
                "{error}"
            );
            ensure!(!root.join("received").exists());
            let log = run(&args)?;
            assert_eq!(
                fs::read_to_string(root.join("received")).unwrap_or_default(),
                format!(
                    "{}\n--model\ntest-1\n--\nReview $(false)\n",
                    alias.display()
                ),
                "{log}"
            );
            fs::remove_file(root.join("received"))?;
            fs::remove_file(&alias)?;
            symlink(&other, &alias)?;
            let msg = run(&args)?;
            assert!(msg.contains("Scheduled provider changed"), "{msg}");
            assert!(!root.join("fallback").exists());
        }
        Ok(())
    }
}
