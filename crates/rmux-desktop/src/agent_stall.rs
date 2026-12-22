//! Local liveness hints. Never rewrite a provider report or act on its process.
use crate::{Preferences, TabMetadataChanged, TerminalView, preferences::AppearanceBaseline};
use gpui::{App, Context, Task};
use rmux_terminal::program_status::State;
use std::time::{Duration, Instant};

// A reminder is a user deadline. Sleeping should count toward it, even
// though it must not count as a lack of progress by a working provider.
#[derive(Clone, Copy)]
pub(crate) struct Snooze {
    revision: u64,
    awake_until: Instant,
    until: Option<Duration>,
}

impl Snooze {
    const INTERVAL: Duration = Duration::from_secs(15 * 60);

    pub(crate) fn new(revision: u64) -> Self {
        Self {
            revision,
            awake_until: Instant::now() + Self::INTERVAL,
            until: crate::continuous_clock::continuous()
                .and_then(|t| t.checked_add(Self::INTERVAL)),
        }
    }

    fn remaining(self, revision: u64, now: Instant, elapsed: Option<Duration>) -> Option<u64> {
        if revision != self.revision {
            return None;
        }
        let awake = self.awake_until.saturating_duration_since(now);
        let left = self
            .until
            .zip(elapsed)
            .map_or(awake, |(end, t)| awake.min(end.saturating_sub(t)));
        (!left.is_zero()).then(|| left.as_nanos().div_ceil(60_000_000_000) as u64)
    }

    #[cfg(test)]
    pub(crate) fn simulate_sleep(&mut self, seconds: u64) {
        self.until = self
            .until
            .map(|t| t.saturating_sub(Duration::from_secs(seconds)));
    }
}

#[derive(Default)]
pub(super) struct Watch {
    timer: Option<Task<()>>,
    progress: Option<Instant>,
    quiet: Option<Instant>,
    notified: Option<Instant>,
}

impl TerminalView {
    fn quiet_since(&self) -> Option<Instant> {
        let at = self.stall.quiet?;
        let status = self.program_status.as_ref()?;
        if self.session.process_exited()
            || status.count != 1
            || status.record.state != State::Working
        {
            return None;
        }
        // The usage receiver can advance between the ten-second stall checks.
        // Suppress a stale badge whenever we already have newer evidence.
        if self
            .agent_usage
            .as_ref()
            .and_then(|m| m.last_activity(&status.record.id))
            .is_some_and(|activity| activity > at)
        {
            return None;
        }
        Some(at)
    }

    // A queued banner can outlive the quiet period that produced it.
    // Only the original period may deliver the notice or activate its pane.
    pub(super) fn can_deliver_quiet(&self, at: Instant, cx: &App) -> bool {
        self.quiet_since() == Some(at)
            && self.stall_limit(cx).is_some_and(|limit| at.elapsed().as_secs() >= limit * 60)
            && self.agent_snooze_minutes().is_none()
            && cx.global::<Preferences>().agents_notifications
            && cx.global::<AppearanceBaseline>().0.agents_notifications
            && cx.global::<AppearanceBaseline>().0.native_notifications
    }

    pub(crate) fn agent_quiet(&self) -> bool {
        self.quiet_since().is_some()
    }

    pub(crate) fn agent_quiet_minutes(&self) -> Option<u64> {
        self.quiet_since().map(|at| at.elapsed().as_secs() / 60)
    }

    pub(crate) fn agent_needs_attention(&self) -> bool {
        self.agent_quiet()
            || self
                .program_status
                .as_ref()
                .is_some_and(|s| matches!(s.record.state, State::Blocked | State::Error))
    }

    pub(crate) fn agent_snooze_minutes(&self) -> Option<u64> {
        let snooze = self.agent_snooze?;
        if !self.agent_needs_attention() {
            return None;
        }
        snooze.remaining(
            self.program_status_revision,
            Instant::now(),
            crate::continuous_clock::continuous(),
        )
    }

    fn stall_limit(&self, cx: &App) -> Option<u64> {
        let summary = self.program_status.as_ref()?;
        if self.process_exit.is_some()
            || self.session.process_exited()
            || summary.count != 1
            || summary.record.state != State::Working
        {
            return None;
        }
        let prefs = cx.global::<Preferences>();
        let saved = &cx.try_global::<AppearanceBaseline>()?.0;
        if [prefs, saved]
            .iter()
            .any(|p| !p.agents_enabled || p.agents_privacy || p.agents_stall_minutes == 0)
        {
            return None;
        }
        Some(saved.agents_stall_minutes.into())
    }

    pub(super) fn agent_progress(&mut self, cx: &mut Context<Self>) {
        self.stall.progress = Some(Instant::now());
        self.refresh_stall(cx);
    }

    pub(super) fn refresh_stall(&mut self, cx: &mut Context<Self>) {
        let active = self.check_stall(Instant::now(), cx);
        if !active {
            self.stall.timer = None;
        } else if self.stall.timer.is_none() {
            self.stall.timer = Some(cx.spawn(async move |weak, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_secs(10))
                        .await;
                    if !matches!(
                        weak.update(cx, |view, cx| view.check_stall(Instant::now(), cx)),
                        Ok(true)
                    ) {
                        break;
                    }
                }
            }));
        }
    }

    fn check_stall(&mut self, now: Instant, cx: &mut Context<Self>) -> bool {
        let limit = self.stall_limit(cx);
        let mut activity = self
            .agent_last_report
            .map(|t| t.awake)
            .max(self.stall.progress);
        if limit.is_some()
            && let Some(monitor) = &self.agent_usage
            && let Some(summary) = &self.program_status
        {
            activity = activity.max(monitor.last_activity(&summary.record.id));
        }
        let quiet = activity.filter(|at| {
            limit.is_some_and(|minutes| {
                now.saturating_duration_since(*at) >= Duration::from_secs(minutes * 60)
            })
        });
        if self.stall.quiet != quiet {
            if self.stall.quiet.is_some() {
                self.agent_snooze = None;
            }
            self.stall.quiet = quiet;
            cx.emit(TabMetadataChanged);
            cx.notify();
        }
        if let Some(at) = quiet
            && self.stall.notified != Some(at)
        {
            self.stall.notified = Some(at);
            if self.agent_snooze_minutes().is_none()
                && cx.global::<Preferences>().agents_notifications
                && cx.global::<AppearanceBaseline>().0.agents_notifications
            {
                let minutes = now.saturating_duration_since(at).as_secs() / 60;
                self.store_notice(
                    "Agent quiet".into(),
                    format!("No progress update for {minutes} min. Check the terminal."),
                    Some(at),
                    cx,
                );
                cx.emit(TabMetadataChanged);
                cx.notify();
            }
        }
        limit.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_snooze_boundaries_and_clock_loss() {
        let now = Instant::now();
        let start = Duration::from_secs(100);
        let snooze = Snooze {
            revision: 8,
            awake_until: now + Snooze::INTERVAL,
            until: Some(start + Snooze::INTERVAL),
        };
        assert_eq!(snooze.remaining(9, now, Some(start)), None);
        assert_eq!(
            snooze.remaining(8, now, Some(start + Duration::from_secs(899))),
            Some(1)
        );
        assert_eq!(
            snooze.remaining(8, now, Some(start + Snooze::INTERVAL)),
            None
        );
        assert_eq!(
            snooze.remaining(8, now + Duration::from_secs(60), None),
            Some(14)
        );
        assert_eq!(snooze.remaining(8, now + Snooze::INTERVAL, None), None);
        assert_eq!(
            snooze.remaining(8, now + Snooze::INTERVAL, Some(start)),
            None
        );
    }
}
