//! Startup policy shared by every user-requested termination scope.
/// Keep user/shell titles readable in confirmation dialogs.
pub fn display_name(name: &str) -> String {
    let mut chars = name.chars().map(|ch| if ch.is_control() { ' ' } else { ch });
    let mut label: String = chars.by_ref().take(80).collect();
    if chars.next().is_some() { label.push('…'); }
    let label = label.trim();
    if label.is_empty() { "Untitled".into() } else { label.to_owned() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClosePolicy {
    Active,
    Always,
    Never,
}
impl ClosePolicy {
    pub fn parse(value: Option<&str>) -> Result<Self, &'static str> {
        match value {
            None | Some("active") => Ok(Self::Active),
            Some("always") => Ok(Self::Always),
            Some("never") => Ok(Self::Never),
            _ => Err("RMUX_CONFIRM_CLOSE must be active, always or never"),
        }
    }
    pub fn confirms(self, has_terminals: bool, active_work: impl FnOnce() -> bool) -> bool {
        has_terminals
            && match self {
                Self::Active => active_work(),
                Self::Always => true,
                Self::Never => false,
            }
    }
}
impl gpui::Global for ClosePolicy {}

/// Describe cached status only after the close policy calls for a prompt.
/// The session's nonblocking work check remains authoritative. Count each
/// terminal once, and never show program-provided labels in a warning.
#[derive(Default)]
pub(super) struct ReportedWork {
    approvals: usize,
    input: usize,
    working: usize,
}

impl ReportedWork {
    pub fn include_terminal(&mut self, view: &super::TerminalView) {
        if view.session.process_exited() { return; }
        if let Some(summary) = &view.program_status {
            self.include(summary.record.state, summary.record.kind);
        }
    }

    fn include(&mut self, state: rmux_terminal::program_status::State, kind: rmux_terminal::program_status::Kind) {
        use rmux_terminal::program_status::{Kind, State};
        match state {
            State::Blocked if kind == Kind::Permission => self.approvals += 1,
            State::Blocked => self.input += 1,
            State::Working => self.working += 1,
            State::Idle | State::Done | State::Error => {}
        }
    }

    pub fn include_tab(&mut self, tab: &super::TabView, cx: &gpui::App) {
        for terminal in &tab.terminals { self.include_terminal(terminal.read(cx)); }
    }

    pub fn include_workspace(&mut self, workspace: &super::Workspace, cx: &gpui::App) {
        for tab in workspace.tabs.iter() { self.include_tab(tab.read(cx), cx); }
    }

    pub fn detail(self, consequence: impl Into<String>) -> String {
        let consequence = consequence.into();
        let mut lines = Vec::new();
        for (count, status) in [
            (self.approvals, "waiting for approval"),
            (self.input, "waiting for input"),
            (self.working, "working"),
        ] {
            match count {
                0 => {}
                1 => lines.push(format!("1 terminal is {status}.")),
                n => lines.push(format!("{n} terminals are {status}.")),
            }
        }
        if lines.is_empty() { return consequence; }
        format!("{}\n\n{consequence}", lines.join(" "))
    }
}

/// One termination dialog across all scopes. Dropping its task releases the gate
/// even when a window disappears before the answer can be applied.
#[derive(Default)]
pub struct PromptGate(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl gpui::Global for PromptGate {}
pub struct PromptPermit(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl PromptGate {
    pub fn is_active(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Acquire)
    }
    pub fn acquire(&self) -> Option<PromptPermit> {
        use std::sync::atomic::Ordering;
        self.0
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| PromptPermit(self.0.clone()))
    }
}
impl Drop for PromptPermit {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agent_close_detail_counts_only_live_work_categories() {
        use rmux_terminal::program_status::{State, Kind};
        let mut reports = ReportedWork::default();
        for state in [State::Idle, State::Done, State::Error] {
            reports.include(state, Kind::Permission);
        }
        assert_eq!(reports.detail("Original"), "Original");
        let mut reports = ReportedWork::default();
        reports.include(State::Working, Kind::None);
        reports.include(State::Blocked, Kind::Question);
        reports.include(State::Blocked, Kind::Auth);
        reports.include(State::Blocked, Kind::Permission);
        assert_eq!(reports.detail("Original"),
            "1 terminal is waiting for approval. 2 terminals are waiting for input. 1 terminal is working.\n\nOriginal");
    }

    #[test]
    fn prompt_gate_releases_on_cancellation_and_rejects_overlap() {
        let gate = PromptGate::default();
        let permit = gate.acquire().unwrap();
        assert!(gate.acquire().is_none());
        drop(permit);
        assert!(gate.acquire().is_some());
        assert!(gate.acquire().is_some());
    }
    #[test]
    fn policies_cover_empty_idle_active_and_invalid_configuration() {
        assert_eq!(ClosePolicy::parse(None), Ok(ClosePolicy::Active));
        for (name, idle, active) in [
            ("active", false, true),
            ("always", true, true),
            ("never", false, false),
        ] {
            let policy = ClosePolicy::parse(Some(name)).unwrap();
            assert!(!policy.confirms(false, || panic!("empty scope queried activity")));
            assert_eq!(policy.confirms(true, || false), idle);
            assert_eq!(policy.confirms(true, || true), active);
        }
        assert!(ClosePolicy::parse(Some("")).is_err());
        assert!(ClosePolicy::parse(Some("sometimes")).is_err());
        assert!(ClosePolicy::Always.confirms(true, || panic!("always queried activity")));
        assert!(!ClosePolicy::Never.confirms(true, || panic!("never queried activity")));
    }
}
