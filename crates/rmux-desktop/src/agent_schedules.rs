//! Schedules expand reviewed snapshots under the same lock as the task board.
//! A single atomic replacement commits both the new IDs and the next due time.
#[path = "agent_schedule_alerts.rs"]
pub(crate) mod alerts;
#[path = "agent_schedule_host.rs"]
mod host;
pub use host::Owner;
#[cfg(target_os = "linux")]
pub(super) use host::check_host_storage;
#[path = "agent_schedule_time.rs"]
pub mod time;
use super::{Board, LIMIT, Lease, Phase, load, persist, run_lock, workflows::Workflow};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path};
use time::Timing;

const MAX_SCHEDULES: usize = 32;
const MAX_HISTORY: usize = 24;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Owner::local")]
    pub owner: Owner,
    pub flow: Workflow,
    pub expression: String,
    pub zone: String,
    pub next: Option<i64>,
    pub paused: bool,
    #[serde(skip)]
    pub needs_review: bool,
    pub missed: Option<i64>,
    pub history: Vec<Event>,
    revision: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub at: i64,
    pub outcome: Outcome,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Queued(u64),
    CaughtUp(u64),
    // Older boards recorded only that a run overlapped.
    Overlap,
    // The first blocker found at queue time. A terminal phase means
    // the task lease could not be acquired, even after completion.
    BlockedBy(u64, Phase),
    Full,
    Missed,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Task(u64),
    Workflow(usize),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operation {
    Create {
        source: Source,
        flow: Workflow,
        expression: String,
        zone: String,
        first: i64,
    },
    Host(Schedule),
    Pause(Schedule),
    Resume(Schedule, i64),
    Remove(Schedule),
    CatchUp(Schedule),
    DismissMissed(Schedule),
}
impl Source {
    pub fn snapshot(&self, b: &Board) -> Result<Workflow> {
        match *self {
            Self::Task(id) => {
                let item = b.get(id).context("Task removed. Refresh Tasks.")?;
                b.capture(item.spec.workspace.clone(), &BTreeSet::from([id]))
            }
            Self::Workflow(i) => Ok(b
                .workflows
                .get(i)
                .context("Workflow removed. Refresh Tasks.")?
                .clone()),
        }
    }
}
impl Schedule {
    pub fn missed_index(&self) -> Option<usize> {
        let at = self.missed?;
        self.history.iter().position(|event| {
            event.at == at && matches!(event.outcome, Outcome::Missed | Outcome::Full)
        })
    }

    pub fn missed_for_space(&self, at: i64) -> bool {
        self.history
            .iter()
            .any(|e| e.at == at && e.outcome == Outcome::Full)
    }

    pub fn resume_at(&self, now: i64) -> Result<i64> {
        ensure!(
            self.paused && !self.needs_review,
            "Check schedule timing before resuming."
        );
        let next = self.next.context("Schedule already finished.")?;
        // A prior wake may have skipped a backlog without recording every
        // minute. A clock rollback must not make those minutes eligible again.
        let after = self
            .history
            .iter()
            .fold(now.max(next.saturating_sub(1)), |latest, e| {
                latest.max(e.at)
            });
        Timing::parse(&self.expression, &self.zone)?
            .next(after)?
            .context("This one-time run has passed. Create a new schedule to choose a future time.")
    }
    fn record(&mut self, at: i64, outcome: Outcome) -> Result<()> {
        self.revision = self
            .revision
            .checked_add(1)
            .context("Schedule revision exhausted")?;
        self.history.insert(0, Event { at, outcome });
        // Keep the pending offer's reason and review link even if repeated
        // overlaps push it beyond the rolling history window.
        if self.history.len() > MAX_HISTORY {
            let pinned = self.missed_index() == Some(MAX_HISTORY);
            self.history.remove(MAX_HISTORY - usize::from(pinned));
        }
        Ok(())
    }
}

impl Board {
    pub fn free_task_slots(&self) -> usize {
        LIMIT.saturating_sub(self.items.len())
    }

    fn capacity_error(&self, index: usize) -> String {
        let available = self.free_task_slots();
        let needed = self.schedules[index].flow.steps.len();
        if available < needed {
            format!(
                "Not enough task slots. This run needs {needed} and {available} are available. Remove finished tasks and refresh."
            )
        } else {
            "The saved board would exceed its storage limit. Remove unused tasks or templates and refresh.".into()
        }
    }

    // Leave room for all history slots, next/missed timestamps and revisions.
    // A full board must still be able to record why it skipped a run.
    pub(super) fn fits(&self, mut bytes: usize) -> Result<bool> {
        for s in &self.schedules {
            bytes += MAX_HISTORY * 96 + 64
                - serde_json::to_vec(&s.history)?.len()
                - serde_json::to_vec(&(s.next, s.missed, s.revision))?.len();
        }
        // Leave room to recover interrupted setup or record a final
        // result even when unrelated edits fill the board.
        bytes += 64
            * self
                .items
                .iter()
                .filter(|i| i.phase == Phase::Running)
                .count();
        Ok(bytes <= super::MAX_BYTES as usize)
    }
    // Zone data can change between versions. Keep unrelated tasks available
    // and require a fresh preview instead of silently moving a reviewed run.
    pub(super) fn check_schedule_times(&mut self) {
        for s in &mut self.schedules {
            s.needs_review = s.next.is_some_and(|at| {
                Timing::parse(&s.expression, &s.zone)
                    .and_then(|timing| timing.next(at - 1))
                    .ok()
                    != Some(Some(at))
            });
        }
    }

    pub(super) fn validate_schedules(&self) -> Result<()> {
        ensure!(self.schedules.len() <= MAX_SCHEDULES, "Too many schedules");
        let mut ids = BTreeSet::new();
        for s in &self.schedules {
            ensure!(
                s.id != 0 && ids.insert(s.id) && s.history.len() <= MAX_HISTORY,
                "Invalid schedule record"
            );
            ensure!(
                !s.owner.released() || (s.paused && s.missed.is_none()),
                "Invalid released schedule"
            );
            s.flow.check()?;
            ensure!(
                s.expression.len() <= 128
                    && s.zone.len() <= 96
                    && !s
                        .expression
                        .chars()
                        .chain(s.zone.chars())
                        .any(char::is_control)
                    && s.next
                        .is_none_or(|at| at > 0 && jiff::Timestamp::from_second(at).is_ok()),
                "Invalid schedule timing"
            );
            for event in &s.history {
                if let Outcome::BlockedBy(id, _) = event.outcome {
                    ensure!(
                        id > 0
                            && id < self.next
                            && self.get(id).is_none_or(|task| task.schedule == Some(s.id)),
                        "Invalid schedule blocker"
                    );
                }
                if let Outcome::Queued(first) | Outcome::CaughtUp(first) = event.outcome {
                    ensure!(
                        first > 0
                            && first
                                .checked_add(s.flow.steps.len() as u64)
                                .is_some_and(|end| end <= self.next),
                        "Invalid schedule task IDs"
                    );
                }
            }
        }
        Ok(())
    }
    // Consume a private snapshot. Use exactly the same overlap, host, size,
    // ID and dependency checks as a real tick without advancing the clock.
    pub fn test_queue(mut self, path: &Path, expected: &Schedule) -> Result<Vec<super::Item>> {
        let index = self
            .schedules
            .iter()
            .position(|s| s == expected)
            .context("Schedule changed. Return to Schedules and refresh.")?;
        let start = self.items.len();
        match self.queue_occurrence(path, index)? {
            Outcome::Queued(_) => Ok(self.items.split_off(start)),
            Outcome::BlockedBy(id, _) => anyhow::bail!(
                "Task #{id} or its terminal is still open. A run due now would be skipped."
            ),
            Outcome::Overlap => anyhow::bail!(
                "A previous task or terminal is still open. A run due now would be skipped."
            ),
            Outcome::Full => anyhow::bail!(self.capacity_error(index)),
            _ => anyhow::bail!("Cannot test this occurrence."),
        }
    }
    fn queue_occurrence(&mut self, path: &Path, index: usize) -> Result<Outcome> {
        let s = &self.schedules[index];
        ensure!(s.on_host(), "Schedule requires its assigned host.");
        // Even a terminal marked Done may hold its process lease until exit.
        for item in self.items.iter().filter(|item| item.schedule == Some(s.id)) {
            if matches!(item.phase, Phase::Queued | Phase::Running | Phase::Review)
                || (item.attempts > 0 && run_lock(path, item.id).is_err())
            {
                return Ok(Outcome::BlockedBy(item.id, item.phase));
            }
        }
        if self.items.len() + s.flow.steps.len() > LIMIT {
            return Ok(Outcome::Full);
        }
        let first = self.next;
        let mut batch = s.flow.expand(first, "")?;
        for item in &mut batch {
            item.schedule = Some(s.id);
            item.host_epoch = s.owner.epoch();
        }
        let old = self.items.len();
        self.next += batch.len() as u64;
        self.items.extend(batch);
        if !self.fits(serde_json::to_vec(&self)?.len())? {
            self.items.truncate(old);
            self.next = first;
            return Ok(Outcome::Full);
        }
        Ok(Outcome::Queued(first))
    }
    pub fn matching_schedule(&self, flow: &Workflow, timing: &Timing) -> Option<&Schedule> {
        self.schedules.iter().find(|s| {
            &s.flow == flow
                && Timing::parse(&s.expression, &s.zone).is_ok_and(|saved| saved.same_runs(timing))
        })
    }

    pub(super) fn schedule_op(&mut self, path: &Path, op: Operation, now: i64) -> Result<()> {
        match op {
            Operation::Create {
                source,
                flow,
                expression,
                zone,
                first,
            } => {
                ensure!(
                    self.schedules.len() < MAX_SCHEDULES,
                    "Delete a schedule to make room."
                );
                ensure!(
                    source.snapshot(self)? == flow,
                    "The source changed. Refresh and review the steps again."
                );
                let timing = Timing::parse(&expression, &zone)?;
                ensure!(
                    timing.next(now)? == Some(first),
                    "Time changed. Preview again."
                );
                ensure!(
                    self.matching_schedule(&flow, &timing).is_none(),
                    "This schedule already exists. Refresh Schedules to open it."
                );
                let id =
                    getrandom::u64().map_err(|_| anyhow::anyhow!("Cannot allocate schedule ID"))?;
                self.schedules.push(Schedule {
                    id,
                    owner: Owner::Local,
                    flow,
                    expression,
                    zone,
                    next: Some(first),
                    paused: false,
                    needs_review: false,
                    missed: None,
                    history: vec![],
                    revision: 0,
                });
            }
            Operation::Host(ref expected)
            | Operation::Pause(ref expected)
            | Operation::Resume(ref expected, _)
            | Operation::Remove(ref expected)
            | Operation::DismissMissed(ref expected)
            | Operation::CatchUp(ref expected) => {
                let index = self
                    .schedules
                    .iter()
                    .position(|s| s == expected)
                    .context("Schedule changed. Refresh and review again.")?;
                ensure!(
                    !expected.needs_review
                        || matches!(op, Operation::Remove(_))
                        || (matches!(op, Operation::Host(_)) && expected.owner.pinned()),
                    "Time settings changed. Delete and recreate this schedule."
                );
                match op {
                    Operation::Host(_) => self.change_owner(path, index)?,
                    Operation::Remove(_) => {
                        // Removing the last assignment would hide it from persist().
                        #[cfg(target_os = "linux")]
                        if !self.schedules[index].owner.local() {
                            check_host_storage(path)?;
                        }
                        self.schedules.remove(index);
                    }
                    Operation::Pause(_) | Operation::Resume(_, _) => {
                        let s = &mut self.schedules[index];
                        ensure!(
                            s.on_host(),
                            "Only the assigned host can pause or resume this schedule."
                        );
                        ensure!(s.next.is_some(), "Schedule already finished.");
                        if let Operation::Resume(_, reviewed) = op {
                            ensure!(
                                s.resume_at(now)? == reviewed,
                                "Next run changed. Review the new time before resuming."
                            );
                            s.next = Some(reviewed);
                            s.paused = false;
                        } else {
                            ensure!(!s.paused, "Schedule already paused.");
                            s.paused = true;
                        }
                        s.revision = s
                            .revision
                            .checked_add(1)
                            .context("Schedule revision exhausted")?;
                    }
                    Operation::DismissMissed(_) => {
                        let s = &mut self.schedules[index];
                        ensure!(s.on_host(), "Schedule requires its assigned host.");
                        ensure!(s.missed.is_some(), "No missed run available.");
                        s.revision = s
                            .revision
                            .checked_add(1)
                            .context("Schedule revision exhausted")?;
                        s.missed = None;
                    }
                    Operation::CatchUp(_) => {
                        let at = expected.missed.context("No missed run available.")?;
                        let first = match self.queue_occurrence(path, index)? {
                            Outcome::Queued(id) => id,
                            Outcome::Full => anyhow::bail!(self.capacity_error(index)),
                            Outcome::BlockedBy(id, _) => anyhow::bail!(
                                "Task #{id} or its terminal is still open. Check Tasks before catching up."
                            ),
                            _ => anyhow::bail!("The previous run is still open."),
                        };
                        let s = &mut self.schedules[index];
                        s.missed = None;
                        s.record(at, Outcome::CaughtUp(first))?;
                    }
                    _ => unreachable!(),
                }
            }
        }
        Ok(())
    }

    fn due(&self, now: i64) -> bool {
        self.schedules.iter().any(|s| {
            s.on_host() && !s.needs_review && !s.paused && s.next.is_some_and(|at| at <= now)
        })
    }
    fn advance(&mut self, path: &Path, now: i64) -> Result<()> {
        for i in 0..self.schedules.len() {
            let s = &self.schedules[i];
            let Some(at) = s
                .next
                .filter(|at| s.on_host() && !s.needs_review && !s.paused && *at <= now)
            else {
                continue;
            };
            let next = Timing::parse(&s.expression, &s.zone)?.next(now)?;
            let outcome = if now - at >= 60 {
                Outcome::Missed
            } else {
                self.queue_occurrence(path, i)?
            };
            let s = &mut self.schedules[i];
            if matches!(outcome, Outcome::Missed | Outcome::Full) {
                s.missed = Some(at);
            }
            s.next = next;
            s.record(at, outcome)?;
        }
        Ok(())
    }
}

// Submit and Approve are the only permitted edits between consecutive runs.
// A retry, even if later approved, is a different attempt.
#[cfg(unix)]
pub fn approved_result(running: &super::Item) -> Option<super::Item> {
    if running.phase != Phase::Running || running.attempt_id.is_none() {
        return None;
    }
    let mut done = running.clone();
    done.phase = Phase::Done;
    done.revision = done.revision.checked_add(2)?;
    Some(done)
}

/// Only the reviewed occurrence may advance. Once its next scheduled date
/// arrives, the new occurrence has its own approval boundary.
#[cfg(unix)]
pub fn workflow_deadline(expected: &Schedule) -> Result<i64> {
    let at = expected.next.context("Schedule finished")?;
    let limit = at + 86400;
    Ok(Timing::parse(&expected.expression, &expected.zone)?
        .next(at)?
        .unwrap_or(limit)
        .min(limit))
}

#[cfg(unix)]
fn checked_occurrence(board: &Board, expected: &Schedule) -> Result<(Schedule, Vec<super::Item>)> {
    ensure!(expected.on_host(), "Schedule requires its assigned host.");
    let at = expected.next.context("Schedule finished")?;
    let current = board
        .schedules
        .iter()
        .find(|s| s.id == expected.id)
        .context("Schedule removed.")?;
    let Some(Event {
        at: actual,
        outcome: Outcome::Queued(first),
    }) = current.history.first()
    else {
        anyhow::bail!("Run did not queue. Check schedule history.")
    };
    let mut reviewed = expected.clone();
    reviewed.next = Timing::parse(&reviewed.expression, &reviewed.zone)?.next(at)?;
    reviewed.record(at, Outcome::Queued(*first))?;
    ensure!(
        *actual == at && &reviewed == current,
        "Schedule changed. Launch manually."
    );
    let mut items = reviewed.flow.expand(*first, "")?;
    for item in &mut items {
        item.schedule = Some(expected.id);
        item.host_epoch = expected.owner.epoch();
    }
    Ok((reviewed, items))
}

#[cfg(unix)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkflowGate {
    Result(u64),
    Review(u64),
    Terminal(u64),
    Slot,
    Ready,
}

// Retain the exact launched attempts in memory. A retry, removed task,
// modified prompt or dependency edit invalidates the rest of the chain.
#[cfg(unix)]
fn check_steps(
    path: &Path,
    board: &Board,
    items: &[super::Item],
    prior: &[(usize, super::Item)],
) -> Result<WorkflowGate> {
    for (index, running) in prior {
        ensure!(
            items
                .get(*index)
                .is_some_and(|item| item.id == running.id && item.schedule == running.schedule),
            "Workflow occurrence changed. Review the remaining tasks."
        );
    }
    let mut gate = WorkflowGate::Ready;
    for queued in items {
        let current = board.get(queued.id).context("Workflow task removed.")?;
        if let Some((_, running)) = prior.iter().find(|(_, r)| r.id == queued.id) {
            let done = approved_result(running).context("Unknown workflow attempt.")?;
            if current == &done {
                if run_lock(path, current.id).is_err() {
                    gate = WorkflowGate::Terminal(current.id);
                }
            } else {
                let mut submitted = running.clone();
                submitted.phase = Phase::Review;
                submitted.revision += 1;
                ensure!(
                    current == running || current == &submitted,
                    "A previous step failed, was cancelled or changed. Launch manually."
                );
                gate = if current == running {
                    WorkflowGate::Result(current.id)
                } else {
                    WorkflowGate::Review(current.id)
                };
            }
        } else {
            ensure!(current == queued, "A queued task changed. Launch manually.");
        }
    }
    Ok(gate)
}

#[cfg(unix)]
pub fn workflow_gate(
    path: &Path,
    expected: &Schedule,
    prior: &[(usize, super::Item)],
    now: i64,
) -> Result<WorkflowGate> {
    ensure!(
        now >= expected.next.context("Schedule finished")? && now < workflow_deadline(expected)?,
        "Workflow approval expired. Launch remaining tasks manually."
    );
    let board = load(path)?;
    let (_, items) = checked_occurrence(&board, expected)?;
    let gate = check_steps(path, &board, &items, prior)?;
    if gate == WorkflowGate::Ready && Lease::acquire(path.with_extension("scheduled-slot")).is_err()
    {
        return Ok(WorkflowGate::Slot);
    }
    Ok(gate)
}

/// A window may authorize one imminent occurrence. No authority is stored
/// on disk. Compare the *entire* reviewed copy, fresh task and revision while
/// holding the board lock, including when another instance queued it first.
#[cfg(unix)]
pub fn claim_next(
    path: &Path,
    expected: &Schedule,
    step: usize,
    branch: &str,
    previous: Option<&super::Item>,
    prior: &[(usize, super::Item)],
    now: i64,
    allowed: impl Fn() -> bool,
) -> Result<(super::Run, Schedule, Vec<super::Item>)> {
    let at = expected.next.context("Schedule finished")?;
    let end = if prior.is_empty() {
        at + 60
    } else {
        workflow_deadline(expected)?
    };
    ensure!(
        !expected.needs_review && !expected.paused && (at..end).contains(&now) && allowed(),
        "Approval expired."
    );
    let _guard = super::board_lock(path).context("Board busy. Launch manually.")?;
    let mut board = load(path)?;
    let (reviewed, items) = checked_occurrence(&board, expected)?;
    ensure!(
        check_steps(path, &board, &items, prior)? == WorkflowGate::Ready,
        "Waiting for previous approval and terminal exit."
    );
    if let Some(done) = previous {
        ensure!(
            done.phase == Phase::Done
                && done.schedule == Some(expected.id)
                && board.get(done.id) == Some(done)
                && run_lock(path, done.id).is_ok(),
            "Previous attempt must be approved and closed. Launch manually."
        );
    }
    let item = items.get(step).context("Missing step")?.clone();
    ensure!(board.ready(&item), "Waiting for prerequisites.");
    // Recheck every dependency of this approval at the final spawn boundary,
    // including the preceding occurrence of a recurring single-task launch.
    let siblings = items
        .iter()
        .filter(|i| i.id != item.id)
        .chain(previous)
        .map(|i| board.get(i.id).cloned().context("Missing approved task"))
        .collect::<Result<Vec<_>>>()?;
    let mut spec = item.spec.clone();
    spec.base = spec.isolation_base()?.to_owned();
    spec.isolated = true;
    spec.branch = branch.to_owned();
    spec.split = false;
    let (run, _) = super::mutate(path, &mut board, super::Change::Start(item, spec))?;
    let run = run.context("Could not claim scheduled task")?;
    ensure!(allowed(), "Approval revoked.");
    persist(path, &board)?;
    Ok((run, reviewed, siblings))
}

#[cfg(unix)]
pub fn ensure_queued(path: &Path, now: i64, allowed: impl Fn() -> bool) -> Result<()> {
    // The ordinary scheduler can be committing this very occurrence.
    for _ in 0..3 {
        if !allowed() {
            anyhow::bail!("Approval expired.");
        }
        if tick(path, now, &allowed).is_ok() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    tick(path, now, allowed)?;
    Ok(())
}

#[cfg(unix)]
pub fn changed(cx: &mut gpui::App) {
    if let Some(path) = super::path(cx) {
        cx.set_global(Status {
            path,
            failed: false,
            generation: generation(cx).wrapping_add(1),
        });
        cx.refresh_windows();
    }
}

fn tick(path: &Path, now: i64, allowed: impl Fn() -> bool) -> Result<bool> {
    if !allowed() || !load(path)?.due(now) {
        return Ok(false);
    }
    let _guard = Lease::acquire(path.to_owned()).context("Task board busy")?;
    let mut board = load(path)?;
    if !board.due(now) {
        return Ok(false);
    }
    board.advance(path, now)?;
    if !allowed() {
        return Ok(false);
    }
    persist(path, &board)?;
    Ok(true)
}

#[derive(PartialEq, Eq)]
struct Status {
    path: std::path::PathBuf,
    failed: bool,
    generation: u64,
}
impl gpui::Global for Status {}

pub fn generation(cx: &gpui::App) -> u64 {
    cx.try_global::<Status>()
        .map_or(0, |status| status.generation)
}

pub fn notice(cx: &gpui::App, path: &Path, seen: u64) -> Option<&'static str> {
    let status = cx.try_global::<Status>().filter(|s| s.path == path)?;
    if status.failed {
        Some("Could not check schedules. Retrying automatically.")
    } else if seen != status.generation {
        Some("Scheduled runs changed. Refresh to see the latest tasks and history.")
    } else {
        None
    }
}

// Avoid reading and parsing a potentially large board on every idle timer tick.
// A cache hit never authorizes a write. Always re-read under the lease when due.
#[derive(Default)]
struct Watch {
    before_tick: Option<Vec<alerts::Decision>>,
    sample: Vec<alerts::Decision>,
    revision: u64,
    file: Option<crate::snapshot::FileStamp>,
    next: Option<i64>,
}
impl Watch {
    fn poll(&mut self, path: &Path, now: i64, allowed: impl Fn() -> bool) -> Result<bool> {
        let file = crate::snapshot::file_stamp(path);
        self.before_tick = None;
        let revision = super::revision();
        if file.is_some()
            && self.revision == revision
            && self.file == file
            && self.next.is_none_or(|at| at > now)
        {
            return Ok(false);
        }
        self.file = None;
        let board = load(path)?;
        if board.due(now) {
            self.before_tick = Some(alerts::snapshot(&board));
            let changed = tick(path, now, allowed)?;
            self.sample = alerts::snapshot(&load(path)?);
            return Ok(changed);
        }
        self.revision = revision;
        self.sample = alerts::snapshot(&board);
        self.next = board
            .schedules
            .iter()
            .filter(|s| s.on_host() && !s.needs_review && !s.paused)
            .filter_map(|s| s.next)
            .min();
        self.file = file;
        Ok(false)
    }
}

pub fn install(cx: &mut gpui::App) {
    use std::sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    };
    let revision = Arc::new(AtomicU64::new(0));
    let prefs = revision.clone();
    cx.observe_global::<crate::Preferences>(move |cx| {
        alerts::recheck(cx);
        prefs.fetch_add(1, Ordering::SeqCst);
    })
    .detach();
    let baseline = revision.clone();
    cx.observe_global::<crate::preferences::AppearanceBaseline>(move |cx| {
        alerts::recheck(cx);
        baseline.fetch_add(1, Ordering::SeqCst);
    })
    .detach();
    cx.spawn(async move |cx| {
        let mut watch = Watch::default();
        loop {
            let Ok(profile) = cx.update(|cx| super::path(cx)) else {
                break;
            };
            if let Some(path) = profile {
                let epoch = revision.clone();
                let expected = epoch.load(Ordering::SeqCst);
                let file = path.clone();
                let (updated, result) = cx
                    .background_executor()
                    .spawn(async move {
                        let result = watch.poll(&file, time::now(), || {
                            epoch.load(Ordering::SeqCst) == expected
                        });
                        (watch, result)
                    })
                    .await;
                watch = updated;
                let _ = cx.update(|cx| {
                    if super::path(cx).as_ref() != Some(&path) {
                        return;
                    }
                    if result.is_ok() && revision.load(Ordering::SeqCst) == expected {
                        if let Some(before) = watch.before_tick.take() {
                            alerts::prime(before, cx);
                        }
                        alerts::observe(&watch.sample, cx);
                    }
                    let status = Status {
                        path,
                        failed: result.is_err(),
                        generation: generation(cx)
                            .wrapping_add(u64::from(matches!(result, Ok(true)))),
                    };
                    if cx.try_global::<Status>() != Some(&status) {
                        cx.set_global(status);
                        cx.refresh_windows();
                    }
                });
            } else {
                watch = Watch::default();
            }
            cx.background_executor()
                .timer(std::time::Duration::from_secs(15))
                .await;
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::super::{Action, Change, Spec, change};
    use super::*;
    const AT: i64 = 1_800_000_000;
    fn seed(path: &Path) -> Result<Board> {
        for i in 0..2 {
            change(
                path,
                Change::Add(Spec {
                    review_source: None,
                    workspace: format!("Review {i}"),
                    directory: path.parent().unwrap().to_path_buf(),
                    provider: i,
                    task: "Review changes".into(),
                    isolated: true,
                    base: "HEAD".into(),
                    branch: "test".into(),
                    split: false,
                }),
            )?;
        }
        let mut b = load(path)?;
        b = change(path, Change::Edit(b.items[1].clone(), Action::Toggle(1)))?;
        let source = Source::Task(2);
        let flow = source.snapshot(&b)?;
        b.schedule_op(
            path,
            Operation::Create {
                flow,
                source,
                expression: "* * * * *".into(),
                zone: "UTC".into(),
                first: AT,
            },
            AT - 20,
        )?;
        persist(path, &b)?;
        Ok(b)
    }
    #[test]
    fn agent_schedule_duplicate_after_another_window_saves() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("board");
        let board = seed(&path)?;
        let source = Source::Task(2);
        let flow = source.snapshot(&board)?;
        let first = time::now() + 86400;
        let at = jiff::Timestamp::from_second(first)?;
        let expression = jiff::tz::TimeZone::UTC
            .to_datetime(at)
            .strftime("%Y-%m-%d %H:%M")
            .to_string();
        let other = jiff::tz::TimeZone::get("Asia/Tokyo")?
            .to_datetime(at)
            .strftime("%Y-%m-%d %H:%M")
            .to_string();
        let save = |expression, zone: &str| {
            change(
                &path,
                Change::Schedule(Box::new(Operation::Create {
                    source: source.clone(),
                    flow: flow.clone(),
                    expression,
                    zone: zone.into(),
                    first: first - first % 60,
                })),
            )
        };
        let saved = save(expression, "UTC")?;
        assert!(
            save(other, "Asia/Tokyo")
                .err()
                .unwrap()
                .to_string()
                .contains("already exists")
        );
        assert_eq!(load(&path)?.schedules, saved.schedules);
        Ok(())
    }
    #[test]
    fn agent_schedule_duplicate_checks_saved_snapshot() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("board");
        let mut board = seed(&path)?;
        let source = Source::Task(2);
        let create = |flow| Operation::Create {
            source: source.clone(),
            flow,
            expression: "*/1  * * * *".into(),
            zone: "UTC".into(),
            first: AT,
        };
        let original = source.snapshot(&board)?;
        let paused = Operation::Pause(board.schedules[0].clone());
        board.schedule_op(&path, paused, AT - 1)?;
        let err = board
            .schedule_op(&path, create(original.clone()), AT - 1)
            .unwrap_err();
        assert!(err.to_string().contains("already exists"));
        assert_eq!(board.schedules.len(), 1);
        assert!(board.schedules[0].paused);
        board.items[0].spec.task = "New prompt for prerequisite".into();
        assert!(
            board
                .schedule_op(&path, create(original.clone()), AT - 1)
                .is_err()
        );
        board.schedule_op(&path, create(source.snapshot(&board)?), AT - 1)?;
        assert_eq!(board.schedules[0].flow, original);
        assert_ne!(board.schedules[1].flow, original);
        board.validate()
    }
    #[test]
    fn agent_schedule_stale_dismissal_after_restart() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("board");
        seed(&path)?;
        assert!(tick(&path, AT + 120, || true)?);
        let old = load(&path)?.schedules.remove(0);
        let dismiss = |s| {
            change(
                &path,
                Change::Schedule(Box::new(Operation::DismissMissed(s))),
            )
        };
        assert!(tick(&path, AT + 300, || true)?);
        assert!(dismiss(old).is_err());
        let current = load(&path)?.schedules.remove(0);
        assert_eq!(current.missed, Some(AT + 180));
        dismiss(current.clone())?;
        assert!(dismiss(current.clone()).is_err());
        assert!(
            change(
                &path,
                Change::Schedule(Box::new(Operation::CatchUp(current.clone())))
            )
            .is_err()
        );
        let saved = load(&path)?;
        assert_eq!(saved.schedules[0].history, current.history);
        assert_eq!(saved.schedules[0].missed, None);
        assert!(tick(&path, AT + 360, || true)?);
        assert_eq!(load(&path)?.items.len(), 4);
        Ok(())
    }
    #[test]
    fn agent_schedule_wake_two_watchers_one_persisted_catchup() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("board");
        seed(&path)?;
        let mut first = Watch::default();
        let mut second = Watch::default();
        for watcher in [&mut first, &mut second] {
            assert!(!watcher.poll(&path, AT - 1, || true)?);
        }

        // Wake after a full day of minute intervals, with consent revoked
        // during the first poll. The other watcher can still record the miss.
        let wake = AT + 86_400;
        let allowed = std::cell::Cell::new(true);
        assert!(!first.poll(&path, wake, || allowed.replace(false))?);
        assert_eq!(load(&path)?.schedules[0].next, Some(AT));
        assert!(second.poll(&path, wake, || true)?);
        assert!(!first.poll(&path, wake, || true)?);
        let missed = load(&path)?.schedules.remove(0);
        assert_eq!(missed.missed, Some(AT));
        assert_eq!(missed.next, Some(wake + 60));
        let catch = || change(&path, Change::Schedule(Box::new(Operation::CatchUp(missed.clone()))));
        std::thread::scope(|scope| {
            let peer = scope.spawn(catch);
            let local = catch();
            assert_ne!(peer.join().unwrap().is_ok(), local.is_ok());
        });
        let mut restarted = Watch::default();
        assert!(!restarted.poll(&path, wake + 1, || true)?);
        assert!(catch().is_err());
        let board = load(&path)?;
        assert_eq!(board.items.len(), 4);
        assert_eq!(board.items[3].requires, [3]);
        assert!(board.items[2..].iter().all(|i| i.attempts == 0));
        assert_eq!(board.schedules[0].missed, None);
        assert_eq!(board.schedules[0].history[0].outcome, Outcome::CaughtUp(3));
        Ok(())
    }

    #[test]
    fn agent_schedule_atomic_restart_overlap_and_catchup() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("board");
        let original = seed(&path)?;
        assert!(!tick(&path, AT - 1, || true)?);
        let permission = std::cell::Cell::new(true);
        assert!(!tick(&path, AT, || permission.replace(false))?);
        assert_eq!(load(&path)?.items, original.items);
        let lock = Lease::acquire(path.clone())?;
        assert!(tick(&path, AT, || true).is_err());
        drop(lock);
        std::thread::scope(|s| {
            let jobs: Vec<_> = (0..4)
                .map(|_| s.spawn(|| tick(&path, AT, || true)))
                .collect();
            assert_eq!(
                jobs.into_iter()
                    .map(|j| j.join().unwrap())
                    .filter(|r| matches!(r, Ok(true)))
                    .count(),
                1
            );
        });
        let b = load(&path)?;
        assert_eq!(b.items.len(), 4);
        assert_eq!(b.items[3].requires, [3]);
        assert_eq!(b.items[2].spec.branch, "rmux/workflow-3");
        assert!(b.ready(&b.items[2]) && !b.ready(&b.items[3]));
        assert!(!tick(&path, AT + 20, || true)?);
        assert!(tick(&path, AT + 60, || true)?);
        assert_eq!(
            load(&path)?.schedules[0].history[0].outcome,
            Outcome::BlockedBy(3, Phase::Queued)
        );
        for i in &b.items[2..] {
            change(&path, Change::Edit(i.clone(), Action::Cancel))?;
        }
        assert!(tick(&path, AT + 86400, || true)?);
        let mut b = load(&path)?;
        assert_eq!(b.items.len(), 4);
        assert_eq!(b.schedules[0].missed, Some(AT + 120));
        let catch = Operation::CatchUp(b.schedules[0].clone());
        b.schedule_op(&path, catch.clone(), AT + 86400)?;
        assert!(b.schedule_op(&path, catch, AT + 86400).is_err());
        assert_eq!(b.items.len(), 6);
        assert_eq!(b.items[5].requires, [5]);
        assert_eq!(b.schedules[0].next, Some(AT + 86460));
        Ok(())
    }
    #[test]
    fn agent_schedule_overlap_lease_and_legacy_history() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("board");
        seed(&path)?;
        tick(&path, AT, || true)?;
        let board = load(&path)?;
        let item = board.get(3).unwrap().clone();
        let run = super::super::Run::start(&path, item.clone(), item.spec)?;
        run.report(Action::Fail)?;
        tick(&path, AT + 60, || true)?;
        let blocked = load(&path)?;
        assert_eq!(
            blocked.schedules[0].history[0].outcome,
            Outcome::BlockedBy(3, Phase::Failed)
        );
        drop(run);
        tick(&path, AT + 120, || true)?;
        let mut board = load(&path)?;
        assert_eq!(
            board.schedules[0].history[0].outcome,
            Outcome::BlockedBy(4, Phase::Queued)
        );
        let legacy: Event = serde_json::from_str(r#"{"at":1800000000,"outcome":"Overlap"}"#)?;
        assert_eq!(legacy.outcome, Outcome::Overlap);
        board.schedules[0].history.push(legacy);
        board.validate_schedules()?;
        for id in [0, 1, board.next] {
            board.schedules[0].history[0].outcome = Outcome::BlockedBy(id, Phase::Queued);
            assert!(board.validate_schedules().is_err());
        }
        board.schedules[0].history[0].outcome = Outcome::BlockedBy(4, Phase::Queued);
        board.items.retain(|item| item.id != 4);
        board.validate_schedules()?;
        // The per-event reserve also has to cover the separating comma.
        let largest = Event {
            at: i64::MIN,
            outcome: Outcome::BlockedBy(u64::MAX, Phase::Cancelled),
        };
        assert!(serde_json::to_vec(&largest)?.len() < 96);
        Ok(())
    }
    #[test]
    fn agent_schedule_pending_miss_survives_history_rollover() -> Result<()> {
        for outcome in [Outcome::Full, Outcome::Missed] {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("board");
            let mut board = seed(&path)?;
            let s = &mut board.schedules[0];
            s.missed = Some(AT);
            s.record(AT, outcome)?;
            for i in 1..=30 {
                s.record(AT + i * 60, Outcome::Overlap)?;
            }
            s.next = Some(AT + 31 * 60);
            persist(&path, &board)?;
            let mut saved = load(&path)?;
            let pending = saved.schedules[0].clone();
            assert_eq!(pending.history.len(), MAX_HISTORY);
            assert_eq!(pending.missed_index(), Some(MAX_HISTORY - 1));
            assert_eq!(pending.history[0].at, AT + 30 * 60);
            assert_eq!(pending.history[MAX_HISTORY - 2].at, AT + 8 * 60);
            assert_eq!(pending.missed_for_space(AT), outcome == Outcome::Full);
            saved.schedule_op(&path, Operation::DismissMissed(pending), AT + 30 * 60)?;
            let s = &mut saved.schedules[0];
            assert_eq!(s.missed_index(), None);
            s.record(AT + 31 * 60, Outcome::Overlap)?;
            assert!(s.history.iter().all(|e| e.at > AT));
        }
        Ok(())
    }

    #[test]
    fn agent_schedule_once_storage_limit_recovery() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("board");
        let mut b = seed(&path)?;
        let schedule = &mut b.schedules[0];
        schedule.expression = "2030-01-02 08:30".into();
        let at = Timing::parse(&schedule.expression, "UTC")?
            .next(AT)?
            .unwrap();
        schedule.next = Some(at);
        for step in &mut schedule.flow.steps {
            step.spec.task = "x".repeat(8192);
        }
        // Fill storage with saved templates while leaving task slots free.
        let mut filler = schedule.flow.clone();
        filler.steps.truncate(1);
        let mut bytes = serde_json::to_vec(&b)?.len() + 20;
        loop {
            filler.name = format!("Template {}", b.workflows.len());
            bytes += serde_json::to_vec(&filler)?.len() + 1;
            if !b.fits(bytes)? {
                break;
            }
            b.workflows.push(filler.clone());
        }
        persist(&path, &b)?;
        assert!(tick(&path, at, || true)?);
        let mut skipped = load(&path)?;
        let s = skipped.schedules[0].clone();
        assert!(s.missed_for_space(at));
        assert_eq!(s.missed, Some(at));
        assert_eq!(s.next, None);
        assert_eq!(skipped.items, b.items);
        assert_eq!(skipped.next, b.next);
        let catch = Operation::CatchUp(s.clone());
        let error = skipped
            .schedule_op(&path, catch.clone(), at + 1)
            .unwrap_err();
        assert!(error.to_string().contains("storage limit"));
        assert_eq!(skipped.schedules[0], s);
        assert_eq!(skipped.next, b.next);
        skipped.workflows.clear();
        persist(&path, &skipped)?;
        assert!(!tick(&path, at + 60, || true)?);
        let queued = change(&path, Change::Schedule(Box::new(catch.clone())))?;
        assert_eq!(queued.schedules[0].next, None);
        assert_eq!(queued.schedules[0].missed, None);
        assert_eq!(queued.items.len(), 4);
        assert_eq!(queued.items[3].requires, [3]);
        assert!(change(&path, Change::Schedule(Box::new(catch))).is_err());
        Ok(())
    }

    #[test]
    fn agent_schedule_once_workflow_survives_source_removal() -> Result<()> {
        use super::super::workflows::Operation as WorkflowOp;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("board");
        let mut b = seed(&path)?;
        let flow = b.schedules.remove(0).flow;
        b.apply_workflow(WorkflowOp::Save(flow.clone()))?;
        let expression = "2030-01-02 08:30";
        let first = Timing::parse(expression, "UTC")?.next(AT)?.unwrap();
        let create = Operation::Create {
            source: Source::Workflow(0),
            flow: flow.clone(),
            expression: expression.into(),
            zone: "UTC".into(),
            first,
        };
        b.schedule_op(&path, create.clone(), AT)?;
        assert!(b.schedule_op(&path, create.clone(), AT).is_err());
        b.apply_workflow(WorkflowOp::Remove(flow))?;
        assert!(b.schedule_op(&path, create, AT).is_err());
        persist(&path, &b)?;
        let mut watch = Watch::default();
        assert!(!watch.poll(&path, first - 60, || true)?);
        assert!(!watch.poll(&path, first - 1, || true)?);
        assert!(watch.poll(&path, first, || true)?);
        assert!(!Watch::default().poll(&path, first + 60, || true)?);
        let reopened = load(&path)?;
        assert_eq!(reopened.schedules[0].next, None);
        assert_eq!(reopened.items.len(), 4);
        assert_eq!(reopened.items[3].requires, [3]);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn agent_schedule_watch_reloads_same_size_atomic_replacement() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("board");
        let board = seed(&path)?;
        let mut future = board.clone();
        future.schedules[0].next = Some(AT + 60);
        persist(&path, &future)?;
        let mut watch = Watch::default();
        assert!(!watch.poll(&path, AT - 1, || true)?);
        let meta = std::fs::metadata(&path)?;
        // A peer writes without touching this process's in-memory revision.
        crate::snapshot::atomic_save(&path, &serde_json::to_vec(&board)?)?;
        std::fs::File::options()
            .write(true)
            .open(&path)?
            .set_modified(meta.modified()?)?;
        assert_eq!(meta.len(), std::fs::metadata(&path)?.len());
        assert_eq!(meta.modified()?, std::fs::metadata(&path)?.modified()?);
        watch.revision = super::super::revision();
        assert!(watch.poll(&path, AT, || true)?);
        assert!(!watch.poll(&path, AT, || true)?);
        assert_eq!(load(&path)?.schedules[0].history.len(), 1);
        Ok(())
    }
    #[test]
    fn agent_schedule_changed_zone_rules_leave_board_available() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("board");
        let mut b = seed(&path)?;
        // Simulate a saved timestamp that no longer matches the civil rule.
        b.schedules[0].next = Some(AT + 30);
        persist(&path, &b)?;
        assert!(!tick(&path, AT + 30, || true)?);
        let mut b = load(&path)?;
        assert_eq!(b.items.len(), 2);
        let stale = b.schedules[0].clone();
        assert!(stale.needs_review);
        assert!(
            b.schedule_op(&path, Operation::Pause(stale.clone()), AT)
                .is_err()
        );
        b.schedule_op(&path, Operation::Remove(stale), AT)?;
        persist(&path, &b)?;
        assert!(load(&path)?.schedules.is_empty());
        Ok(())
    }

    #[test]
    fn agent_schedule_resume_after_restart_and_clock_rollback() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("board");
        seed(&path)?;
        assert!(tick(&path, AT + 3600, || true)?);
        let mut b = load(&path)?;
        b.schedule_op(&path, Operation::Pause(b.schedules[0].clone()), AT + 3601)?;
        persist(&path, &b)?;
        let mut b = load(&path)?;
        let paused = b.schedules[0].clone();
        assert_eq!(paused.missed, Some(AT));
        let reviewed = paused.resume_at(AT + 60)?;
        assert_eq!(reviewed, AT + 3660);
        let resume = Operation::Resume(paused.clone(), reviewed);
        assert!(b.schedule_op(&path, resume.clone(), reviewed).is_err());
        assert_eq!(b.schedules[0], paused);
        b.schedule_op(&path, resume, AT + 60)?;
        persist(&path, &b)?;
        assert!(!tick(&path, AT + 3600, || true)?);
        assert!(tick(&path, reviewed, || true)?);
        assert!(!tick(&path, reviewed, || true)?);
        assert_eq!(load(&path)?.items.len(), 4);
        Ok(())
    }
    #[test]
    fn agent_schedule_pause_expired_once() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("board");
        let mut b = seed(&path)?;
        let s = &mut b.schedules[0];
        s.expression = "2030-01-02 08:30".into();
        s.next = Timing::parse(&s.expression, &s.zone)?.next(AT)?;
        s.paused = true;
        let first = s.resume_at(AT)?;
        assert!(s.resume_at(first).is_err());
        let op = Operation::Resume(s.clone(), first);
        assert!(b.schedule_op(&path, op, first).is_err());
        assert!(b.schedules[0].paused);
        Ok(())
    }
    #[test]
    fn agent_schedule_pause_stale_delete_and_limits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("board");
        let mut b = seed(&path)?;
        let toggle = Operation::Pause(b.schedules[0].clone());
        b.schedule_op(&path, toggle.clone(), AT - 1)?;
        assert!(b.schedule_op(&path, toggle, AT - 1).is_err());
        b.advance(&path, AT + 120)?;
        assert!(b.schedules[0].history.is_empty());
        b.schedule_op(
            &path,
            Operation::Resume(b.schedules[0].clone(), AT + 180),
            AT + 120,
        )?;
        assert_eq!(b.schedules[0].next, Some(AT + 180));
        while b.items.len() < LIMIT - 1 {
            let mut extra = b.items[0].clone();
            extra.id = b.next;
            b.next += 1;
            b.items.push(extra);
        }
        b.advance(&path, AT + 180)?;
        assert_eq!(b.items.len(), LIMIT - 1);
        assert_eq!(b.schedules[0].history[0].outcome, Outcome::Full);
        b.schedule_op(&path, Operation::Remove(b.schedules[0].clone()), AT + 181)?;
        assert!(b.schedules.is_empty());
        b.validate()
    }
    struct SimulatedHost;
    impl Drop for SimulatedHost {
        fn drop(&mut self) {
            host::TEST_MACHINE.set(None);
        }
    }
    fn computer(id: Option<u8>) {
        host::TEST_MACHINE.set(Some(id.map(|v| [v; 16])));
    }
    fn owner_op(path: &Path, s: &Schedule) -> Result<Board> {
        change(path, Change::Schedule(Box::new(Operation::Host(s.clone()))))
    }
    #[test]
    fn agent_schedule_only_one_assigned_machine_and_no_replay() -> Result<()> {
        let _reset = SimulatedHost;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("board");
        let local = seed(&path)?;
        assert!(!std::fs::read_to_string(&path)?.contains("owner"));
        computer(None);
        assert!(owner_op(&path, &local.schedules[0]).is_err());
        computer(Some(1));
        let pinned = owner_op(&path, &local.schedules[0])?;
        let first = &pinned.schedules[0];
        assert!(first.on_host());
        assert!(owner_op(&path, &local.schedules[0]).is_err());
        for other in [Some(2), None] {
            computer(other);
            assert!(!load(&path)?.schedules[0].on_host());
            assert!(!tick(&path, AT, || true)?);
            assert!(load(&path)?.schedules[0].history.is_empty());
            assert!(
                change(
                    &path,
                    Change::Schedule(Box::new(Operation::Pause(first.clone())))
                )
                .is_err()
            );
        }
        computer(Some(1));
        assert!(tick(&path, AT, || true)?);
        assert!(!tick(&path, AT, || true)?);
        let b = load(&path)?;
        let item = b.get(3).unwrap().clone();
        assert!(b.ready(&item));
        assert_eq!(b.schedules[0].history.len(), 1);
        computer(Some(2));
        assert!(!b.ready(&item));
        let launch = || super::super::Run::start(&path, item.clone(), item.spec.clone());
        assert!(launch().is_err());
        #[cfg(unix)]
        assert!(claim_next(&path, first, 0, "branch", None, &[], AT, || true).is_err());
        assert!(
            super::super::claim_team(
                &path,
                vec![
                    (b.get(1).unwrap().clone(), b.get(1).unwrap().spec.clone()),
                    (item.clone(), item.spec.clone())
                ]
            )
            .is_err()
        );
        assert_eq!(load(&path)?.get(1).unwrap().attempts, 0);
        let released = owner_op(&path, &b.schedules[0])?;
        let stopped = &released.schedules[0];
        assert!(stopped.paused && stopped.owner.released());
        computer(Some(1));
        assert!(launch().is_err());
        assert!(owner_op(&path, stopped).is_err());
        for step in &b.items[2..] {
            change(&path, Change::Edit(step.clone(), Action::Cancel))?;
        }
        computer(Some(2));
        let new = owner_op(&path, stopped)?;
        let mut moved = load(&path)?;
        assert!(moved.schedules[0].paused);
        assert!(owner_op(&path, stopped).is_err());
        moved.schedule_op(
            &path,
            Operation::Resume(new.schedules[0].clone(), AT + 60),
            AT - 1,
        )?;
        assert_eq!(moved.schedules[0].next, Some(AT + 60));
        persist(&path, &moved)?;
        computer(Some(1));
        assert!(!tick(&path, AT + 60, || true)?);
        assert!(
            change(
                &path,
                Change::Edit(moved.get(3).unwrap().clone(), Action::Retry)
            )
            .is_err()
        );
        computer(Some(2));
        assert!(tick(&path, AT + 60, || true)?);
        assert!(!tick(&path, AT + 60, || true)?);
        let b = load(&path)?;
        assert_eq!(b.items.len(), 6);
        assert!(b.ready(b.get(5).unwrap()));
        assert!(!b.host_allows(b.get(3).unwrap()));
        let deleted = change(
            &path,
            Change::Schedule(Box::new(Operation::Remove(b.schedules[0].clone()))),
        )?;
        assert!(!deleted.ready(deleted.get(5).unwrap()));
        Ok(())
    }
    #[test]
    fn agent_schedule_recover_only_retired_or_owned_setup() -> Result<()> {
        let _reset = SimulatedHost;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("board");
        computer(Some(1));
        owner_op(&path, &seed(&path)?.schedules[0])?;
        assert!(tick(&path, AT, || true)?);
        let board = load(&path)?;
        let item = board.get(3).unwrap().clone();
        let run = super::super::Run::start(&path, item.clone(), item.spec)?;
        let preparing = run.item.clone();
        drop(run);
        for other in [Some(2), None] {
            computer(other);
            let foreign = super::super::refresh(&path)?;
            assert_eq!(foreign.get(3), Some(&preparing));
            assert!(!foreign.assignment_retired(&preparing));
            assert!(!foreign.host_allows(&preparing));
        }
        computer(Some(2));
        change(
            &path,
            Change::Schedule(Box::new(Operation::Remove(board.schedules[0].clone()))),
        )?;
        let recovered = super::super::refresh(&path)?;
        let failed = recovered.get(3).unwrap();
        assert!(recovered.assignment_retired(failed));
        assert!(!recovered.host_allows(failed));
        assert_eq!(failed.phase, Phase::Failed);
        assert!(failed.setup_pending);
        assert!(change(&path, Change::Edit(failed.clone(), Action::Retry)).is_err());
        assert_eq!(super::super::refresh(&path)?.items, recovered.items);
        Ok(())
    }
    #[test]
    fn agent_schedule_offline_owner_and_catch_up() -> Result<()> {
        let _reset = SimulatedHost;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("board");
        computer(Some(1));
        owner_op(&path, &seed(&path)?.schedules[0])?;
        computer(Some(2));
        assert!(!tick(&path, AT + 120, || true)?);
        computer(Some(1));
        assert!(tick(&path, AT + 120, || true)?);
        let s = load(&path)?.schedules.remove(0);
        assert_eq!(s.missed, Some(AT));
        let catch = || {
            change(
                &path,
                Change::Schedule(Box::new(Operation::CatchUp(s.clone()))),
            )
        };
        computer(Some(2));
        assert!(catch().is_err());
        assert!(
            change(
                &path,
                Change::Schedule(Box::new(Operation::DismissMissed(s.clone())))
            )
            .is_err()
        );
        computer(Some(1));
        let b = catch()?;
        assert!(catch().is_err());
        assert!(b.ready(b.get(3).unwrap()));
        let released = owner_op(&path, &b.schedules[0])?;
        assert!(!released.ready(b.get(3).unwrap()));
        Ok(())
    }
}
