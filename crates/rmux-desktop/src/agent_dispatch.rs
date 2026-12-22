//! Offer one saved target to one peer. Only the desktop can admit the
//! request. The device never supplies a command, path or provider ID.
use super::*;
use crate::{agent_history::Entry, agent_tasks::Item};

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Target {
    Task(PathBuf, Item),
    Resume(PathBuf, Entry),
}
impl Target {
    pub fn valid(&self, cx: &gpui::App) -> bool {
        match self {
            Self::Task(file, _) => crate::agent_tasks::path(cx).as_ref() == Some(file),
            Self::Resume(file, entry) => {
                crate::agent_resume::enabled(cx)
                    && crate::agent_history::active_path(cx).as_ref() == Some(file)
                    && entry
                        .resume
                        .as_ref()
                        .is_some_and(|t| t.pinned() && !t.live())
            }
        }
    }
    pub fn action(&self) -> &'static str {
        match self {
            Self::Task(..) => "Launch",
            Self::Resume(..) => "Resume",
        }
    }
    pub fn label(&self) -> String {
        match self {
            Self::Task(_, t) => format!(
                "{} · Task #{} · {}",
                if t.spec.provider == 0 {
                    "Codex"
                } else {
                    "Claude"
                },
                t.id,
                t.spec.workspace
            ),
            Self::Resume(_, e) => {
                let folder = std::path::Path::new(&e.directory)
                    .file_name()
                    .and_then(|p| p.to_str())
                    .unwrap_or("Project");
                format!(
                    "{} · {} · {}",
                    e.provider,
                    folder,
                    e.resume
                        .as_ref()
                        .map(|t| t.id.chars().take(8).collect::<String>())
                        .unwrap_or_default()
                )
            }
        }
    }
    pub fn detail(&self) -> String {
        match self {
            Self::Task(_, t) => {
                let s = &t.spec;
                let checkout = if s.isolated {
                    format!("New worktree  {} from {}", s.branch, s.base)
                } else {
                    "Use existing folder".into()
                };
                format!(
                    "{}\nFolder  {}\n{}\nShell split  {}\n\nPrompt\n{}",
                    self.label(),
                    s.directory.display(),
                    checkout,
                    if s.split { "Yes" } else { "No" },
                    s.task
                )
            }
            Self::Resume(_, e) => format!(
                "{}\nFolder  {}\nBranch  {}\nSession  {}\n\nCheck that the conversation is closed in other apps. No prompt will be submitted.",
                e.provider,
                e.directory,
                e.branch_label(),
                e.resume.as_ref().map_or("", |t| t.id.as_str())
            ),
        }
    }
}
#[derive(Clone)]
pub(crate) struct Offer {
    pub id: String,
    pub number: u32,
    pub target: Target,
    pub pending: bool,
    until: DeviceTime,
}
#[derive(Default)]
pub(super) struct Dispatch {
    number: u32,
    action: &'static str,
    phase: Phase,
    latest: Option<Outcome>,
}
// A grant holds just the last submitted outcome. Never retain a ticket or target here.
#[derive(serde::Serialize)]
struct Outcome {
    number: u32,
    action: &'static str,
    state: &'static str,
}
#[derive(Default)]
enum Phase {
    #[default]
    Empty,
    Open(Box<Offer>),
    Starting(String),
    Finished(&'static str),
}
impl Dispatch {
    fn finish(&mut self, state: &'static str) {
        if matches!(&self.phase, Phase::Starting(_))
            || matches!(&self.phase, Phase::Open(o) if o.pending)
        {
            self.latest = Some(Outcome {
                number: self.number,
                action: self.action,
                state,
            });
        }
        self.phase = Phase::Finished(state);
    }

    pub(super) fn status(&self, now: DeviceTime) -> serde_json::Value {
        let mut data = match &self.phase {
            Phase::Empty => return serde_json::Value::Null,
            Phase::Starting(_) => serde_json::json!({"state":"starting"}),
            Phase::Finished(state) => serde_json::json!({"state":state}),
            Phase::Open(o) => serde_json::json!({
                "state": if o.pending {"pending"} else {"open"},
                "label":o.target.label(),"id":o.id,
                "seconds":o.until.saturating_sub(now).as_secs()
            }),
        };
        data["number"] = self.number.into();
        data["action"] = self.action.into();
        if let Some(previous) = &self.latest
            && previous.number != self.number
        {
            data["previous"] = serde_json::json!(previous);
        }
        data
    }
}
impl State {
    pub(super) fn expire_dispatch(&mut self, now: DeviceTime) {
        for g in &mut self.devices {
            if let Phase::Open(o) = &g.dispatch.phase
                && (now >= o.until
                    || now.saturating_sub(g.last) >= Duration::from_secs(10)
                    || now.saturating_sub(self.updated) > Duration::from_secs(6))
            {
                g.dispatch.finish("expired");
            }
        }
    }
    pub(super) fn request_dispatch(
        &mut self,
        key: &str,
        id: &str,
        withdraw: bool,
        now: DeviceTime,
    ) -> bool {
        self.prune(now);
        let Some(g) = self.devices.iter_mut().find(|g| g.matches(key)) else {
            return false;
        };
        let Phase::Open(o) = &mut g.dispatch.phase else {
            return false;
        };
        if o.id != id || o.pending != withdraw {
            return false;
        }
        if withdraw {
            g.dispatch.finish("cancelled");
        } else {
            o.pending = true;
        }
        true
    }
}
// Early return or dropped async work must never reopen a consumed offer.
pub(crate) struct Receipt {
    shared: Shared,
    id: String,
    pub started: bool,
}
impl Drop for Receipt {
    fn drop(&mut self) {
        if let Ok(mut s) = self.shared.lock()
            && let Some(g) = s
                .devices
                .iter_mut()
                .find(|g| matches!(&g.dispatch.phase, Phase::Starting(id) if id == &self.id))
        {
            g.dispatch
                .finish(if self.started { "started" } else { "failed" });
        }
    }
}
impl Host {
    pub fn request_pending(&self) -> bool {
        self.lock()
            .devices
            .iter()
            .any(|g| matches!(&g.dispatch.phase, Phase::Open(o) if o.pending))
    }
    pub fn request_changed(&self) -> bool {
        let pending = self.request_pending();
        self.last_request.replace(pending) != pending
    }
    pub fn offer(&self, code: &str, target: Target) -> Result<()> {
        let mut s = self.lock();
        let now = device_time();
        s.prune(now);
        ensure!(
            now.saturating_sub(s.updated) <= Duration::from_secs(6),
            "Host unavailable."
        );
        ensure!(
            !s.devices
                .iter()
                .any(|g| matches!(&g.dispatch.phase,Phase::Open(o) if o.target == target)),
            "Already offered to a device."
        );
        let g = s
            .devices
            .iter_mut()
            .find(|g| g.code == code)
            .context("Device removed.")?;
        ensure!(
            now.saturating_sub(g.last) < Duration::from_secs(10),
            "Device offline."
        );
        ensure!(
            matches!(g.dispatch.phase, Phase::Empty | Phase::Finished(_)),
            "Device busy."
        );
        let id = random::<16>()?;
        let number = g
            .dispatch
            .number
            .checked_add(1)
            .context("Pair again to reset request numbers.")?;
        g.dispatch.number = number;
        g.dispatch.action = target.action();
        g.dispatch.phase = Phase::Open(Box::new(Offer {
            id,
            number,
            target,
            pending: false,
            until: g.expires.min(now + Duration::from_secs(300)),
        }));
        Ok(())
    }
    pub fn offered(&self, code: &str) -> Option<Offer> {
        let mut s = self.lock();
        s.prune(device_time());
        match &s.devices.iter().find(|g| g.code == code)?.dispatch.phase {
            Phase::Open(o) => Some(*o.clone()),
            _ => None,
        }
    }
    pub fn clear_invalid(&self, cx: &gpui::App) {
        for g in &mut self.lock().devices {
            if matches!(&g.dispatch.phase,Phase::Open(o) if !o.target.valid(cx)) {
                g.dispatch.finish("cancelled");
            }
        }
    }
    pub fn decide(&self, code: &str, id: &str, approve: bool) -> Option<Receipt> {
        let mut s = self.lock();
        s.prune(device_time());
        let g = s.devices.iter_mut().find(|g| g.code == code)?;
        let Phase::Open(o) = &g.dispatch.phase else {
            return None;
        };
        if o.id != id {
            return None;
        }
        if !approve {
            g.dispatch.finish("cancelled");
            return None;
        }
        if !o.pending {
            return None;
        }
        g.dispatch.phase = Phase::Starting(id.into());
        Some(Receipt {
            shared: self.state.clone(),
            id: id.into(),
            started: false,
        })
    }
}

#[cfg(test)]
impl Host {
    pub(crate) fn request_fixture(&self, code: &str, id: &str, withdraw: bool) -> u16 {
        let key = self
            .lock()
            .devices
            .iter()
            .find(|g| g.code == code)
            .unwrap()
            .key
            .clone();
        let mut req = super::tests::post(if withdraw { "/withdraw" } else { "/request" }, &key);
        req.headers_mut()
            .insert("x-rmux-ticket", id.parse().unwrap());
        route(req, 4593, &self.state).status().as_u16()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agent_remote_dispatch_is_bound_to_peer_and_single_use() {
        let host = Host::start(PathBuf::new()).unwrap();
        let a = host.paired_fixture();
        host.invite();
        let b = host.paired_fixture();
        let target = Target::Resume(
            PathBuf::new(),
            Entry {
                id: "private-session".into(),
                updated: 0,
                provider: "Codex".into(),
                task: "secret prompt".into(),
                branch: "secret branch".into(),
                directory: "/private/folder".into(),
                status: "Done".into(),
                elapsed: 0,
                resume: None,
            },
        );
        let offer = || {
            host.offer(&a, target.clone()).unwrap();
            assert!(host.offer(&b, target.clone()).is_err());
            host.offered(&a).unwrap().id
        };
        let status = |code: &str| {
            let mut h = host.lock();
            let key = h
                .devices
                .iter()
                .find(|d| d.code == code)
                .unwrap()
                .key
                .clone();
            h.status(&key, device_time()).1
        };
        let dispatch = |code: &str| {
            serde_json::from_str::<serde_json::Value>(&status(code)).unwrap()["dispatch"].clone()
        };
        let first = offer();
        assert_eq!(dispatch(&a)["number"], 1);
        assert!(status(&a).contains("folder"));
        assert!(!status(&a).contains("secret"));
        assert!(!status(&a).contains("private"));
        assert!(!status(&b).contains("folder"));
        assert!(host.decide(&a, &first, true).is_none());
        assert_eq!(host.request_fixture(&b, &first, false), 403);
        assert_eq!(host.request_fixture(&a, &first, false), 204);
        assert_eq!(host.request_fixture(&a, &first, false), 403);
        assert_eq!(host.request_fixture(&a, &first, true), 204);
        assert!(host.decide(&a, &first, true).is_none());
        let second = offer();
        assert_eq!(
            dispatch(&a)["previous"],
            serde_json::json!({"number":1,"action":"Resume","state":"cancelled"})
        );
        assert_eq!(host.request_fixture(&a, &first, false), 403);
        assert_eq!(host.request_fixture(&a, &second, false), 204);
        let receipt = host.decide(&a, &second, true).unwrap();
        assert!(host.decide(&a, &second, true).is_none());
        assert_eq!(host.request_fixture(&a, &second, true), 403);
        assert!(status(&a).contains("starting"));
        drop(receipt);
        let failed = serde_json::json!({"number":2,"action":"Resume","state":"failed"});
        assert_eq!(dispatch(&a), failed);
        assert!(dispatch(&b).is_null());
        let expired = offer();
        host.lock()
            .expire_dispatch(device_time() + Duration::from_secs(11));
        assert_eq!(host.request_fixture(&a, &expired, false), 403);
        let success = offer();
        assert_eq!(dispatch(&a)["previous"], failed);
        assert_eq!(dispatch(&a)["number"], 4);
        assert_eq!(host.request_fixture(&a, &success, false), 204);
        let mut receipt = host.decide(&a, &success, true).unwrap();
        receipt.started = true;
        drop(receipt);
        let revoked = offer();
        assert_eq!(
            dispatch(&a)["previous"],
            serde_json::json!({"number":4,"action":"Resume","state":"started"})
        );
        assert!(dispatch(&b).is_null());
        assert_eq!(host.request_fixture(&a, &revoked, false), 204);
        host.revoke(&a);
        assert!(host.decide(&a, &revoked, true).is_none());
    }
}
