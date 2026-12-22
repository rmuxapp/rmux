//! Local, explicitly saved work. Every mutation compares the displayed record
//! under a cross-process lock. A separate lease spans each running process.
use crate::{Preferences, recovery::Lease};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

#[path = "agent_schedules.rs"]
pub mod schedules;
#[path = "agent_workflows.rs"]
pub mod workflows;

static REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn revision() -> u64 {
    REVISION.load(std::sync::atomic::Ordering::Relaxed)
}
const LIMIT: usize = 128;
const MAX_BYTES: u64 = 4 * 1024 * 1024;

pub fn path(cx: &gpui::App) -> Option<PathBuf> {
    let profile = |p: &Preferences| {
        if !p.agents_enabled || p.agents_privacy {
            return None;
        }
        p.agent_presets_path()
            .map(|p| p.with_extension("tasks.json"))
    };
    let current = profile(cx.global::<Preferences>())?;
    (profile(&cx.try_global::<crate::preferences::AppearanceBaseline>()?.0).as_ref()
        == Some(&current))
    .then_some(current)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    /// Original review source, independent of any isolated launch destination.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_source: Option<Checkout>,
    pub workspace: String,
    pub directory: PathBuf,
    pub provider: usize,
    pub task: String,
    pub isolated: bool,
    pub base: String,
    pub branch: String,
    pub split: bool,
}

impl Spec {
    /// Teams and scheduled starts isolate even a normally live task.
    /// Older handoffs with a moving base may still run in the live checkout.
    pub fn isolation_base(&self) -> Result<&str> {
        if self.review_source.is_some() {
            ensure!(
                matches!(self.base.len(), 40 | 64)
                    && self.base.bytes().all(|b| b.is_ascii_hexdigit()),
                "Missing reviewed commit. Save a new handoff before using an isolated worktree."
            );
            return Ok(&self.base);
        }
        Ok(if self.isolated { &self.base } else { "HEAD" })
    }

    pub fn base_label(&self) -> &str {
        if self.review_source.is_some() {
            self.base.get(..10).unwrap_or(&self.base)
        } else {
            &self.base
        }
    }

    pub fn check(&self) -> Result<()> {
        if let Some(source) = &self.review_source {
            ensure!(
                source.root == self.directory && source.git_dir.is_absolute(),
                "Use the reviewed checkout or create a new task."
            );
        }
        ensure!(self.provider <= 1, "Unsupported agent");
        ensure!(
            self.directory.is_absolute()
                && self
                    .directory
                    .to_str()
                    .is_some_and(|s| s.len() <= 4096 && !s.chars().any(char::is_control)),
            "Choose an absolute local folder."
        );
        ensure!(
            crate::window_view::normalized_workspace_name(&self.workspace).as_ref()
                == Some(&self.workspace),
            "Enter a valid workspace name."
        );
        ensure!(
            !self.task.trim().is_empty()
                && !self.task.trim_start().starts_with('-')
                && !self.task.contains('\0')
                && self.task.len() <= 8192,
            "Enter a task up to 8192 bytes without a leading dash."
        );
        ensure!(
            !self.isolated || (!self.branch.is_empty() && !self.base.is_empty()),
            "Enter a base and a new branch."
        );
        ensure!(
            [&self.base, &self.branch]
                .iter()
                .all(|s| s.len() <= 1024 && !s.chars().any(char::is_control)),
            "Invalid Git reference."
        );
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Phase {
    Queued,
    Running,
    Review,
    Done,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Checkout {
    pub root: PathBuf,
    pub git_dir: PathBuf,
    pub branch: String,
    #[serde(default)]
    pub filesystem_id: Option<(u64, u64)>,
}

/// Keep the reason separate from terminal output and provider error text.
/// It describes the last attempt until a new attempt takes ownership.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ScheduledStop {
    Setup,
    RuntimeLimit(u64),
    Exited,
    ProviderError,
}
impl ScheduledStop {
    pub fn label(self) -> &'static str {
        match self {
            Self::Setup => "Launch failed",
            Self::RuntimeLimit(_) => "Time limit",
            Self::Exited => "No result",
            Self::ProviderError => "Agent error",
        }
    }
    pub fn detail(self) -> String {
        match self {
            Self::Setup => "Setup stopped. Check for a partial worktree before trying again.".into(),
            Self::RuntimeLimit(minutes) => format!("The terminal reached its {minutes}-minute limit without a final result. Check the worktree for partial changes."),
            Self::Exited => "The terminal closed without a final result. Check the worktree before trying again.".into(),
            Self::ProviderError => "The agent reported an error. Check its terminal and any saved changes.".into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: u64,
    pub spec: Spec,
    pub phase: Phase,
    pub attempts: u32,
    pub requires: Vec<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    host_epoch: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkout: Option<Checkout>,
    // Set atomically with every task claim. Cleared durably before the first
    // possible provider spawn. Absence on older boards is deliberately unknown.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub setup_pending: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_stop: Option<ScheduledStop>,
    revision: u64,
}

impl Item {
    pub fn stop_reason(&self) -> Option<ScheduledStop> {
        if self.schedule.is_some() && self.setup_pending && self.phase == Phase::Failed {
            Some(ScheduledStop::Setup)
        } else {
            self.scheduled_stop
        }
    }
    pub fn setup_incomplete(&self) -> bool {
        self.setup_pending
            || (self.phase == Phase::Failed && self.scheduled_stop == Some(ScheduledStop::Setup))
    }
    pub fn fresh_branch(&self) -> String {
        let branch = format!("rmux/task-{}-{}", self.id, u64::from(self.attempts) + 1);
        // A user may have chosen the generated name on the previous attempt.
        if self
            .checkout
            .as_ref()
            .map_or(self.spec.branch.as_str(), |tree| tree.branch.as_str())
            .replace('/', "-")
            .eq_ignore_ascii_case(&branch.replace('/', "-"))
        {
            format!("{branch}-retry")
        } else {
            branch
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Board {
    version: u8,
    next: u64,
    pub items: Vec<Item>,
    // Local ownership is a point-in-time observation, never durable task state.
    #[serde(skip)]
    unconfirmed: Vec<u64>,
    #[serde(skip)]
    locked: Vec<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workflows: Vec<workflows::Workflow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub schedules: Vec<schedules::Schedule>,
}
impl Default for Board {
    fn default() -> Self {
        Self {
            version: 1,
            next: 1,
            items: vec![],
            unconfirmed: vec![],
            locked: vec![],
            workflows: vec![],
            schedules: vec![],
        }
    }
}
impl Board {
    pub fn get(&self, id: u64) -> Option<&Item> {
        self.items.iter().find(|x| x.id == id)
    }
    pub fn needs_result_check(&self, item: &Item) -> bool {
        item.phase == Phase::Running && self.unconfirmed.contains(&item.id)
    }

    pub fn attempt_locked(&self, item: &Item) -> bool {
        self.locked.contains(&item.id)
    }

    // Explicit board reads only. Keep the advisory lock probes out of
    // rendering and background Inbox polls. Serialize with claims so a
    // probe cannot cause a competing launch or retry to fail.
    pub fn check_controls(mut self, path: &Path) -> Self {
        if let Ok(_guard) = Lease::acquire(path.to_owned()) {
            self.locked = self
                .items
                .iter()
                .filter(|item| {
                    item.attempts > 0
                        && matches!(item.phase, Phase::Failed | Phase::Cancelled | Phase::Done)
                        && run_lock(path, item.id).is_err()
                })
                .map(|item| item.id)
                .collect();
        }
        self.check_ownership(path)
    }

    pub fn check_ownership(mut self, path: &Path) -> Self {
        self.unconfirmed = self
            .items
            .iter()
            .filter(|item| {
                item.phase == Phase::Running
                    && !item.setup_pending
                    && (self.host_allows(item) || self.assignment_retired(item))
                    && run_lock(path, item.id).is_ok()
            })
            .map(|item| item.id)
            .collect();
        self
    }

    pub fn scheduled_decision(&self, item: &Item) -> bool {
        item.schedule.is_some()
            && (matches!(item.phase, Phase::Failed | Phase::Review) || self.ready(item))
    }
    pub fn ready(&self, item: &Item) -> bool {
        item.phase == Phase::Queued
            && self.host_allows(item)
            && item
                .requires
                .iter()
                .all(|&id| self.get(id).is_some_and(|x| x.phase == Phase::Done))
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1 && self.next > 0 && self.items.len() <= LIMIT,
            "Unsupported or oversized task board"
        );
        for item in &self.items {
            item.spec.check()?;
            if let Some(stop) = item.scheduled_stop {
                ensure!(
                    item.schedule.is_some()
                        && item.attempt_id.is_some()
                        && item.attempts > 0
                        && !item.setup_pending
                        && matches!(item.phase, Phase::Failed | Phase::Queued | Phase::Cancelled)
                        && !matches!(stop, ScheduledStop::RuntimeLimit(n) if !matches!(n, 15 | 30 | 60)),
                    "Invalid scheduled stop"
                );
            }
            if item.setup_pending {
                ensure!(
                    item.attempt_id.is_some()
                        && item.attempts > 0
                        && matches!(
                            item.phase,
                            Phase::Running | Phase::Cancelled | Phase::Failed
                        ),
                    "Invalid task preparation state"
                );
            }
            if let Some(target) = &item.checkout {
                ensure!(
                    item.attempt_id.is_some()
                        && item.attempts > 0
                        && target.root.is_absolute()
                        && target.git_dir.is_absolute()
                        && !target.branch.chars().any(char::is_control),
                    "Invalid task checkout"
                );
            }
        }
        validate_graph(
            self.items.iter().map(|x| (x.id, x.requires.as_slice())),
            self.next,
        )?;
        self.validate_library()?;
        self.validate_schedules()
    }
}

fn validate_graph<'a>(nodes: impl Iterator<Item = (u64, &'a [u64])>, next: u64) -> Result<()> {
    use std::collections::{HashMap, VecDeque};
    let mut incoming = HashMap::new();
    let mut dependents: HashMap<u64, Vec<u64>> = HashMap::new();
    let mut ready = VecDeque::new();
    for (id, requires) in nodes {
        ensure!(
            id > 0 && id < next && incoming.insert(id, requires.len()).is_none(),
            "Invalid task ID"
        );
        ensure!(
            requires.len() < LIMIT && requires.windows(2).all(|w| w[0] < w[1]),
            "Invalid dependencies"
        );
        if requires.is_empty() {
            ready.push_back(id);
        }
        for parent in requires {
            dependents.entry(*parent).or_default().push(id);
        }
    }
    let mut count = 0;
    while let Some(id) = ready.pop_front() {
        count += 1;
        for child in dependents.remove(&id).unwrap_or_default() {
            let remaining = incoming.get_mut(&child).context("Invalid dependency")?;
            *remaining -= 1;
            if *remaining == 0 {
                ready.push_back(child);
            }
        }
    }
    ensure!(
        count == incoming.len(),
        "Dependencies form a cycle or reference a missing task."
    );
    Ok(())
}

#[derive(Clone, Debug)]
pub enum Action {
    Cancel,
    Retry,
    Submit,
    Approve,
    Fail,
    Delete,
    Toggle(u64),
}
#[derive(Clone, Debug)]
pub enum Change {
    Schedule(Box<schedules::Operation>),
    Workflow(workflows::Operation),
    Add(Spec),
    AddAfter(Spec, Item),
    Edit(Item, Action),
    Start(Item, Spec),
}

pub fn load(path: &Path) -> Result<Board> {
    let meta = match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Board::default()),
        other => other?,
    };
    ensure!(
        meta.is_file() && meta.len() <= MAX_BYTES,
        "Invalid task board file."
    );
    let mut data = vec![];
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 <= MAX_BYTES,
        "Task board exceeds size limit."
    );
    let mut board: Board = serde_json::from_slice(&data)
        .context("Cannot read the task board. Existing file preserved.")?;
    board.validate()?;
    board.check_schedule_times();
    Ok(board)
}

fn run_lock(path: &Path, id: u64) -> Result<Arc<Lease>> {
    Lease::acquire(path.with_extension(format!("run-{id}")))
        .context("This task still has a running terminal. Close it before retrying.")
}

// Serialize short writes from simultaneous provider reports before loading
// and comparing the exact task revision. Never retry a mutation or a spawn.
fn board_lock(path: &Path) -> Result<Arc<Lease>> {
    Lease::acquire_with_wait(path.to_owned(), std::time::Duration::from_millis(200))
}

fn apply(path: &Path, change: Change) -> Result<(Board, Option<Run>)> {
    let _lock = board_lock(path).context("Another window is updating tasks. Refresh and retry.")?;
    let mut board = load(path)?;
    let (run, _guard) = mutate(path, &mut board, change)?;
    persist(path, &board)?;
    Ok((board, run))
}
impl Board {
    fn add_task(&mut self, spec: Spec, requires: Vec<u64>) -> Result<()> {
        ensure!(
            self.items.len() < LIMIT,
            "Task board is full. Delete a finished task."
        );
        let id = self.next;
        self.next = id.checked_add(1).context("No free task IDs")?;
        self.items.push(Item {
            id,
            spec,
            phase: Phase::Queued,
            attempts: 0,
            requires,
            schedule: None,
            host_epoch: None,
            attempt_id: None,
            checkout: None,
            setup_pending: false,
            scheduled_stop: None,
            revision: 0,
        });
        Ok(())
    }
}

fn mutate(
    path: &Path,
    board: &mut Board,
    change: Change,
) -> Result<(Option<Run>, Option<Arc<Lease>>)> {
    use Phase::*;
    let mut run = None;
    let mut guard = None;
    match change {
        Change::Schedule(op) => board.schedule_op(path, *op, schedules::time::now())?,
        Change::Workflow(op) => board.apply_workflow(op)?,
        Change::Add(spec) => board.add_task(spec, vec![])?,
        Change::AddAfter(spec, parent) => {
            ensure!(
                board.get(parent.id) == Some(&parent),
                "Prerequisite changed. Choose it again or clear it before saving."
            );
            board.add_task(spec, vec![parent.id])?;
        }
        Change::Edit(ref expected, _) | Change::Start(ref expected, _) => {
            let i = board
                .items
                .iter()
                .position(|x| x == expected)
                .context("Task changed. Refresh before continuing.")?;
            if matches!(change, Change::Start(..) | Change::Edit(_, Action::Retry)) {
                ensure!(
                    board.host_allows(expected),
                    "This task requires its original schedule host assignment."
                );
            }
            let mut next = expected.clone();
            next.revision = next
                .revision
                .checked_add(1)
                .context("Task revision exhausted")?;
            let mut remove = false;
            match change {
                Change::Start(_, spec) if board.ready(&next) => {
                    ensure!(
                        next.spec.review_source == spec.review_source
                            && (spec.review_source.is_none() || next.spec.base == spec.base),
                        "Review source changed. Reopen Tasks."
                    );
                    if spec.isolated {
                        spec.isolation_base()?;
                    }
                    let lease = run_lock(path, next.id)?;
                    next.phase = Running;
                    next.setup_pending = true;
                    next.attempts = next
                        .attempts
                        .checked_add(1)
                        .context("Attempt limit reached")?;
                    next.spec = spec;
                    next.attempt_id = Some(
                        getrandom::u64()
                            .map_err(|_| anyhow::anyhow!("Cannot identify task attempt"))?,
                    );
                    next.checkout = None;
                    next.scheduled_stop = None;
                    run = Some(Run {
                        item: next.clone(),
                        path: path.to_owned(),
                        _lease: lease,
                    });
                }
                Change::Edit(_, a) => match a {
                    Action::Toggle(id) if next.phase == Queued => {
                        match next.requires.binary_search(&id) {
                            Ok(pos) => {
                                next.requires.remove(pos);
                            }
                            Err(pos) => next.requires.insert(pos, id),
                        }
                    }
                    Action::Submit if next.phase == Running && !next.setup_pending => {
                        next.phase = Review
                    }
                    Action::Approve if next.phase == Review => next.phase = Done,
                    Action::Cancel if matches!(next.phase, Queued | Running | Review) => {
                        next.phase = Cancelled
                    }
                    Action::Fail if matches!(next.phase, Running | Review) => next.phase = Failed,
                    Action::Retry if matches!(next.phase, Failed | Cancelled) => {
                        guard = Some(run_lock(path, next.id)?);
                        // Keep the prior attempt's checkout links until launch. Save
                        // the new proposal so device and desktop reviews agree.
                        if next.spec.isolated && next.attempts > 0 {
                            next.spec.branch = next.fresh_branch();
                        }
                        next.scheduled_stop = next.stop_reason();
                        next.setup_pending = false;
                        next.phase = Queued;
                    }
                    Action::Delete if matches!(next.phase, Failed | Cancelled | Done) => {
                        ensure!(
                            !board.items.iter().any(|x| x.requires.contains(&next.id)),
                            "Another task depends on this one."
                        );
                        guard = Some(run_lock(path, next.id)?);
                        remove = true;
                    }
                    _ => anyhow::bail!("Action unavailable for this task."),
                },
                _ => anyhow::bail!("Finish and approve prerequisites before launching."),
            }
            if remove {
                board.items.remove(i);
            } else {
                board.items[i] = next;
            }
        }
    }
    Ok((run, guard))
}
fn persist(path: &Path, board: &Board) -> Result<()> {
    board.validate()?;
    // Reads remain available for inspection. Every claim must persist
    // before a terminal can start, including team and manual launches.
    #[cfg(target_os = "linux")]
    if board.schedules.iter().any(|s| !s.owner.local()) {
        schedules::check_host_storage(path)?;
    }
    let data = serde_json::to_vec(&board)?;
    ensure!(board.fits(data.len())?, "Task board exceeds size limit.");
    crate::snapshot::atomic_save(path, &data)?;
    REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

/// Claim a reviewed set together. An outdated task or busy terminal aborts
/// before any worktree is created, and drops every acquired lease.
pub fn claim_team(path: &Path, members: Vec<(Item, Spec)>) -> Result<Vec<Run>> {
    ensure!(members.len() >= 2, "Choose at least two tasks.");
    let _lock = board_lock(path).context("Board is busy. Refresh and retry.")?;
    let mut board = load(path)?;
    let mut runs = vec![];
    for (item, spec) in members {
        ensure!(
            spec.isolated,
            "Every team member needs its own Git worktree."
        );
        let (run, _) = mutate(path, &mut board, Change::Start(item, spec))?;
        runs.push(run.context("Could not claim team member")?);
    }
    persist(path, &board)?;
    Ok(runs)
}

/// Only explicit board opens and refreshes recover interrupted setup.
/// A process lock is the proof of ownership, not terminal visibility. Never
/// infer failure for an attempt which could have reached the provider.
pub fn refresh(path: &Path) -> Result<Board> {
    Ok(recover_setup(path)?.check_controls(path))
}

fn recover_setup(path: &Path) -> Result<Board> {
    let board = load(path)?;
    let preparing = |item: &Item| item.phase == Phase::Running && item.setup_pending;
    if !board.items.iter().any(preparing) {
        return Ok(board);
    }
    let _lock = board_lock(path).context("Board is busy. Refresh again.")?;
    let mut board = load(path)?;
    let mut guards = Vec::new();
    for index in 0..board.items.len() {
        let item = &board.items[index];
        if preparing(item)
            && (board.host_allows(item) || board.assignment_retired(item))
            && let Ok(guard) = run_lock(path, item.id)
        {
            guards.push(guard);
            let item = &mut board.items[index];
            item.phase = Phase::Failed;
            item.revision = item
                .revision
                .checked_add(1)
                .context("Task revision exhausted")?;
        }
    }
    if !guards.is_empty() {
        persist(path, &board)?;
    }
    Ok(board)
}

pub fn change(path: &Path, change: Change) -> Result<Board> {
    ensure!(
        !matches!(change, Change::Start(..)),
        "Start requires a process lease"
    );
    Ok(apply(path, change)?.0)
}

/// Only finalize the exact running revision. A provider result, manual
/// decision, replacement board or later attempt takes precedence.
pub fn scheduled_stop(path: &Path, expected: &Item, reason: ScheduledStop) -> Result<()> {
    ensure!(
        expected.schedule.is_some()
            && expected.phase == Phase::Running
            && (!expected.setup_pending || reason == ScheduledStop::Setup),
        "Not a scheduled attempt"
    );
    let _lock = Lease::acquire_with_wait(path.to_owned(), std::time::Duration::from_secs(2))?;
    let mut board = load(path)?;
    if board.get(expected.id) != Some(expected) {
        return Ok(());
    }
    mutate(
        path,
        &mut board,
        Change::Edit(expected.clone(), Action::Fail),
    )?;
    let item = board
        .items
        .iter_mut()
        .find(|i| i.id == expected.id)
        .context("Missing scheduled task")?;
    item.setup_pending = false;
    item.scheduled_stop = Some(reason);
    persist(path, &board)
}

pub struct Run {
    pub item: Item,
    pub path: PathBuf,
    _lease: Arc<Lease>,
}
impl Run {
    pub fn start(path: &Path, expected: Item, spec: Spec) -> Result<Self> {
        apply(path, Change::Start(expected, spec))?
            .1
            .context("Could not claim task")
    }
    /// Capture the actual worktree after creation, before starting the PTY.
    /// A stale attempt cannot rebind a retried or cancelled task.
    pub fn bind_checkout(&mut self, checkout: Checkout) -> Result<()> {
        let _lock = board_lock(&self.path).context("Task board busy. Retry the launch.")?;
        let mut board = load(&self.path)?;
        let item = board
            .items
            .iter_mut()
            .find(|item| **item == self.item && item.checkout.is_none())
            .context("Task changed while preparing its worktree.")?;
        item.checkout = Some(checkout);
        let bound = item.clone();
        persist(&self.path, &board)?;
        self.item = bound;
        Ok(())
    }

    pub fn finish_setup(&mut self) -> Result<Arc<Lease>> {
        self.finish_setup_if(|_| true)
    }

    // Keep the board locked through provider startup. Cancellation that
    // wins this lock first must prevent the launch.
    pub fn finish_setup_if(&mut self, allowed: impl FnOnce(&Board) -> bool) -> Result<Arc<Lease>> {
        let lock = board_lock(&self.path).context("Task board busy. Retry the launch.")?;
        let mut board = load(&self.path)?;
        ensure!(allowed(&board), "Approval or task changed.");
        ensure!(
            self.item.setup_pending
                && (self.item.checkout.is_some()
                    || (!self.item.spec.isolated && self.item.spec.review_source.is_none()))
                && self.item.phase == Phase::Running
                && board.host_allows(&self.item),
            "This assignment is no longer eligible to launch."
        );
        let item = board
            .items
            .iter_mut()
            .find(|i| **i == self.item)
            .context("Task changed during checkout.")?;
        item.setup_pending = false;
        let ready = item.clone();
        persist(&self.path, &board)?;
        self.item = ready;
        Ok(lock)
    }

    pub fn report(&self, action: Action) -> Result<()> {
        change(&self.path, Change::Edit(self.item.clone(), action))?;
        Ok(())
    }
}

// Keep a weak link separate from the mutable status reporter. A Done report
// consumes the reporter, but the user can still visit the terminal.
#[derive(Default)]
struct Terminals(Vec<(PathBuf, u64, u64, gpui::WeakEntity<crate::TerminalView>)>);
impl gpui::Global for Terminals {}

pub fn live_terminal(item: &Item, cx: &gpui::App) -> Option<gpui::EntityId> {
    let path = path(cx)?;
    let attempt = item.attempt_id?;
    let terminals = cx.try_global::<Terminals>()?;
    let (_, _, _, link) = terminals
        .0
        .iter()
        .find(|(p, id, a, _)| p == &path && *id == item.id && *a == attempt)?;
    let term = link.upgrade()?;
    (!term.read(cx).session.process_exited()).then(|| term.entity_id())
}

impl crate::TerminalView {
    pub fn track_task(&mut self, run: Run, cx: &mut gpui::Context<Self>) {
        let run = Arc::new(run);
        let shutdown = self.session.shutdown_handle();
        if let Some(attempt) = run.item.attempt_id {
            let link = cx.weak_entity();
            let terminals = &mut cx.default_global::<Terminals>().0;
            terminals.retain(|(_, _, _, link)| link.upgrade().is_some());
            terminals.push((run.path.clone(), run.item.id, attempt, link));
        }
        self.task_run = Some(run.clone());
        // Keep the process lease even after a review, cancellation or pane close.
        cx.spawn(async move |terminal, cx| {
            shutdown.wait().await;
            shutdown.wait_output_drained().await;
            let _ = terminal.update(cx, |v, _| v.task_run = None);
            drop(run);
        })
        .detach();
        self.record_task_result(cx);
    }
    pub fn record_task_result(&mut self, cx: &mut gpui::Context<Self>) {
        use rmux_terminal::program_status::State;
        let Some(run) = &self.task_run else { return };
        if path(cx).as_ref() != Some(&run.path) {
            self.task_run = None;
            return;
        }
        let Some(summary) = &self.program_status else {
            return;
        };
        let provider = if run.item.spec.provider == 0 {
            "codex"
        } else {
            "claude"
        };
        if summary.count != 1
            || summary.record.id != format!("rmux-{provider}")
            || !summary.record.app.eq_ignore_ascii_case(provider)
        {
            return;
        }
        let action = match summary.record.state {
            State::Done => Action::Submit,
            State::Error => Action::Fail,
            _ => return,
        };
        let run = self.task_run.take().unwrap();
        let job = cx.background_executor().spawn(async move {
            if matches!(action, Action::Fail) && run.item.schedule.is_some() {
                return scheduled_stop(&run.path, &run.item, ScheduledStop::ProviderError);
            }
            // Manual decisions and prior attempts always win over a late report.
            if load(&run.path)?.get(run.item.id) != Some(&run.item) {
                return Ok(());
            }
            run.report(action)
        });
        cx.spawn(async move |term, cx| {
            if let Err(e) = job.await {
                let _ = term.update(cx, |v, cx| {
                    v.error = Some(format!("Could not update the task board. {e}"));
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spec(folder: &Path) -> Spec {
        Spec {
            review_source: None,
            workspace: "Checkout".into(),
            directory: folder.into(),
            provider: 0,
            task: "Review inventory".into(),
            isolated: false,
            base: "HEAD".into(),
            branch: String::new(),
            split: false,
        }
    }
    #[test]
    fn agent_tasks_add_after_rejects_stale_or_deleted_prerequisite() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("tasks.json");
        let launch = spec(dir.path());
        let board = change(&file, Change::Add(launch.clone()))?;
        let parent = board.items[0].clone();
        let save = Change::AddAfter(launch, parent.clone());
        let changed = change(&file, Change::Edit(parent, Action::Cancel))?;
        assert!(change(&file, save.clone()).is_err());
        assert_eq!(load(&file)?.items, changed.items);
        change(
            &file,
            Change::Edit(changed.items[0].clone(), Action::Delete),
        )?;
        assert!(change(&file, save).is_err());
        assert!(load(&file)?.items.is_empty());
        Ok(())
    }

    #[test]
    fn agent_tasks_dependencies_require_approval_and_reject_cycles() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("tasks.json");
        let launch = spec(dir.path());
        for _ in 0..3 {
            change(&file, Change::Add(launch.clone()))?;
        }
        let edit = |id, a| {
            let item = load(&file)?.get(id).unwrap().clone();
            change(&file, Change::Edit(item, a))
        };
        edit(2, Action::Toggle(1))?;
        edit(3, Action::Toggle(2))?;
        assert!(edit(1, Action::Toggle(3)).is_err());
        assert!(edit(2, Action::Toggle(2)).is_err());
        let board = load(&file)?;
        assert!(Run::start(&file, board.get(2).unwrap().clone(), launch.clone()).is_err());
        let mut run = Run::start(&file, board.get(1).unwrap().clone(), launch.clone())?;
        drop(run.finish_setup()?);
        assert!(Run::start(&file, board.get(1).unwrap().clone(), launch).is_err());
        run.report(Action::Submit)?;
        let b = load(&file)?;
        assert!(!b.ready(b.get(2).unwrap()));
        let b = edit(1, Action::Approve)?;
        assert!(b.ready(b.get(2).unwrap()));
        assert!(!b.ready(b.get(3).unwrap()));
        assert!(edit(1, Action::Delete).is_err());
        drop(run);
        assert!(edit(1, Action::Delete).is_err());
        edit(2, Action::Toggle(1))?;
        edit(1, Action::Delete)?;
        Ok(())
    }
    #[test]
    fn agent_tasks_requeue_preserves_unstarted_branch_and_avoids_previous_path() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("tasks.json");
        let mut launch = spec(dir.path());
        launch.isolated = true;
        launch.branch = "rmux-task-1-2".into();
        let board = change(&file, Change::Add(launch.clone()))?;
        let edit = |b: Board, action| change(&file, Change::Edit(b.items[0].clone(), action));
        let board = edit(edit(board, Action::Cancel)?, Action::Retry)?;
        assert_eq!(board.items[0].spec, launch);
        let mut run = Run::start(&file, board.items[0].clone(), launch.clone())?;
        run.bind_checkout(Checkout {
            root: dir.path().into(),
            git_dir: dir.path().join(".git"),
            branch: launch.branch.clone(),
            filesystem_id: None,
        })?;
        run.report(Action::Fail)?;
        drop(run);
        let board = edit(load(&file)?, Action::Retry)?;
        assert_eq!(board.items[0].spec.branch, "rmux/task-1-2-retry");
        let board = edit(edit(board, Action::Cancel)?, Action::Retry)?;
        assert_eq!(board.items[0].spec.branch, "rmux/task-1-2-retry");
        assert_eq!(board.items[0].spec.base, launch.base);
        Ok(())
    }

    #[test]
    fn agent_tasks_transient_contention_preserves_manual_decision() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("tasks.json");
        let launch = spec(dir.path());
        let b = change(&file, Change::Add(launch.clone()))?;
        let mut run = Run::start(&file, b.items[0].clone(), launch)?;
        drop(run.finish_setup()?);
        let hold = Lease::acquire(file.clone())?;
        let writer = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(30));
            drop(hold);
        });
        run.report(Action::Submit)?;
        writer.join().unwrap();
        let guard = Lease::acquire(file.clone())?;
        let mut board = load(&file)?;
        let expected = board.items[0].clone();
        let pending = Change::Edit(expected.clone(), Action::Approve);
        let path = file.clone();
        let stale = std::thread::spawn(move || change(&path, pending));
        mutate(&file, &mut board, Change::Edit(expected, Action::Cancel))?;
        persist(&file, &board)?;
        drop(guard);
        assert!(
            stale
                .join()
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("Task changed")
        );
        assert_eq!(load(&file)?.items[0].phase, Phase::Cancelled);
        Ok(())
    }

    #[test]
    fn agent_tasks_retry_lock_and_file_integrity() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("tasks.json");
        let launch = spec(dir.path());
        let b = change(&file, Change::Add(launch.clone()))?;
        let old = b.items[0].clone();
        let run = Run::start(&file, old.clone(), launch.clone())?;
        run.report(Action::Cancel)?;
        let retry = Change::Edit(load(&file)?.items.remove(0), Action::Retry);
        assert!(change(&file, retry.clone()).is_err());
        drop(run);
        let b = change(&file, retry)?;
        assert!(Run::start(&file, old, launch.clone()).is_err());
        let run = Run::start(&file, b.items[0].clone(), launch)?;
        assert_eq!(run.item.attempts, 2);
        run.report(Action::Fail)?;
        assert!(run.report(Action::Submit).is_err());
        assert_eq!(load(&file)?.items[0].phase, Phase::Failed);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&file)?.permissions().mode() & 0o077, 0);
        }
        fs::write(&file, b"broken")?;
        assert!(change(&file, Change::Add(spec(dir.path()))).is_err());
        assert_eq!(fs::read(&file)?, b"broken");
        Ok(())
    }
}
