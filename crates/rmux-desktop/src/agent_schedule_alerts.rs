//! One watcher per app, independent of the number of windows and terminals.
//! Never retain prompts, workspace names, checkout paths or provider output.
use super::{Board, Phase};
use crate::{Preferences, preferences::AppearanceBaseline};
use gpui::{App, Global};
use std::{path::PathBuf, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Decision {
    schedule: u64,
    task: u64,
    attempt: Option<u64>,
    phase: Phase,
}
pub(super) fn snapshot(board: &Board) -> Vec<Decision> {
    board
        .items
        .iter()
        .filter(|item| board.scheduled_decision(item))
        .map(|item| Decision {
            schedule: item.schedule.unwrap(),
            task: item.id,
            attempt: item.attempt_id,
            phase: item.phase,
        })
        .collect()
}

#[derive(Default)]
struct Tracker {
    previous: Option<Vec<Decision>>,
    pending: Vec<Decision>,
}
impl Tracker {
    fn update(&mut self, current: &[Decision]) -> Vec<Decision> {
        let Some(previous) = self.previous.replace(current.to_vec()) else {
            return vec![];
        };
        // Give automatic launches one polling interval to claim their step.
        let mut batch: Vec<_> = self
            .pending
            .drain(..)
            .filter(|d| current.contains(d))
            .collect();
        for &d in current.iter().filter(|d| !previous.contains(d)) {
            if d.phase == Phase::Queued {
                self.pending.push(d);
            } else {
                batch.push(d);
            }
        }
        batch
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Counts {
    pub failed: usize,
    pub review: usize,
    pub ready: usize,
}
impl Counts {
    fn from_batch(batch: &[Decision]) -> Self {
        let count = |phase| batch.iter().filter(|d| d.phase == phase).count();
        Self {
            failed: count(Phase::Failed),
            review: count(Phase::Review),
            ready: count(Phase::Queued),
        }
    }
    pub fn message(self) -> String {
        [
            (self.failed, "failed"),
            (self.review, "awaiting review"),
            (self.ready, "ready to launch"),
        ]
        .into_iter()
        .filter(|(n, _)| *n != 0)
        .map(|(n, label)| format!("{n} {label}"))
        .collect::<Vec<_>>()
        .join(" · ")
    }
}

#[derive(Default)]
struct State {
    profile: Option<PathBuf>,
    tracker: Tracker,
    generation: u64,
    open: Vec<Decision>,
    visible: bool,
}
impl Global for State {}
fn enabled(cx: &App) -> Option<PathBuf> {
    let saved = &cx.try_global::<AppearanceBaseline>()?.0;
    [cx.global::<Preferences>(), saved]
        .into_iter()
        .all(|p| p.agents_notifications && p.agents_schedule_alerts)
        .then(|| super::super::path(cx))
        .flatten()
}

pub(super) fn recheck(cx: &mut App) {
    let profile = enabled(cx);
    let state = cx.default_global::<State>();
    if state.profile != profile {
        *state = State {
            profile,
            generation: state.generation.wrapping_add(1),
            ..Default::default()
        };
        cx.refresh_windows();
    }
}
pub(crate) fn current(cx: &App) -> Option<(u64, Counts)> {
    let state = cx.try_global::<State>()?;
    if state.open.is_empty() || state.profile.as_ref() != Some(&enabled(cx)?) {
        return None;
    }
    Some((state.generation, Counts::from_batch(&state.open)))
}
pub(crate) fn popup(cx: &App) -> Option<(u64, Counts)> {
    cx.try_global::<State>()?
        .visible
        .then(|| current(cx))
        .flatten()
}
pub(crate) fn dismiss(id: u64, cx: &mut App) {
    let state = cx.default_global::<State>();
    if state.generation == id {
        state.visible = false;
        state.open.clear();
        cx.refresh_windows();
    }
}
pub(crate) fn native_message(id: u64, cx: &App) -> Option<String> {
    let (current, counts) = current(cx)?;
    (id == current
        && cx.global::<Preferences>().native_notifications
        && cx.global::<AppearanceBaseline>().0.native_notifications)
        .then(|| counts.message())
}

pub(super) fn prime(before: Vec<Decision>, cx: &mut App) {
    recheck(cx);
    let state = cx.global_mut::<State>();
    if state.profile.is_some() {
        state.tracker.previous.get_or_insert(before);
    }
}

pub(super) fn observe(sample: &[Decision], cx: &mut App) {
    recheck(cx);
    let state = cx.global_mut::<State>();
    if state.profile.is_none() {
        return;
    }
    let batch = state.tracker.update(sample);
    let old = state.open.len();
    state.open.retain(|d| sample.contains(d));
    if batch.is_empty() {
        if old != state.open.len() {
            cx.refresh_windows();
        }
        return;
    }
    state.generation = state.generation.wrapping_add(1);
    let id = state.generation;
    state.open = batch;
    state.visible = true;
    cx.refresh_windows();
    if native_message(id, cx).is_some() {
        crate::native_notifications::enqueue_schedule(id, cx);
    }
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_secs(12))
            .await;
        let _ = cx.update(|cx| {
            let state = cx.global_mut::<State>();
            if state.generation == id && state.visible {
                state.visible = false;
                cx.refresh_windows();
            }
        });
    })
    .detach();
}

#[cfg(all(test, feature = "ui-tests"))]
pub(crate) fn sample_fixture(board: Option<&Board>, cx: &mut App) {
    observe(&board.map(snapshot).unwrap_or_default(), cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn job(task: u64, phase: Phase) -> Decision {
        Decision {
            schedule: 9827,
            task,
            attempt: Some(9842),
            phase,
        }
    }
    #[test]
    fn agent_schedule_alert_baseline_coalesces_and_tracks_attempts() {
        let mut t = Tracker::default();
        let old = job(1, Phase::Failed);
        let mut current = vec![old, job(2, Phase::Queued)];
        assert!(t.update(&current).is_empty());
        current.push(job(3, Phase::Queued));
        assert!(t.update(&current).is_empty());
        current.extend([job(4, Phase::Review), job(5, Phase::Failed)]);
        assert_eq!(
            Counts::from_batch(&t.update(&current)).message(),
            "1 failed · 1 awaiting review · 1 ready to launch"
        );
        assert!(t.update(&current).is_empty());
        current[0].attempt = Some(9843);
        assert_eq!(t.update(&current), [current[0]]);
    }
    #[test]
    fn agent_schedule_alert_skips_immediately_claimed_steps() {
        let mut t = Tracker::default();
        t.update(&[]);
        assert!(t.update(&[job(1, Phase::Queued)]).is_empty());
        assert!(t.update(&[]).is_empty());
        assert!(t.update(&[]).is_empty());
    }
}
