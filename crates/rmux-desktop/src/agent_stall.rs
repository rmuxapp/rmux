//! Local liveness hints. Never rewrite a provider report or act on its process.
use crate::{Preferences, TabMetadataChanged, TerminalView, preferences::AppearanceBaseline};
use gpui::{App, Context, Task};
use rmux_terminal::program_status::State;
use std::time::{Duration, Instant};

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
        let mut activity = self.agent_last_report.map(|t| t.awake).max(self.stall.progress);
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
            let snoozed = self
                .agent_snooze
                .is_some_and(|(rev, until)| rev == self.program_status_revision && until > now);
            if !snoozed
                && cx.global::<Preferences>().agents_notifications
                && cx.global::<AppearanceBaseline>().0.agents_notifications
            {
                let minutes = now.saturating_duration_since(at).as_secs() / 60;
                self.store_notification(
                    "Agent quiet".into(),
                    format!("No progress update for {minutes} min. Check the terminal."),
                    cx,
                );
                cx.emit(TabMetadataChanged);
                cx.notify();
            }
        }
        limit.is_some()
    }
}
