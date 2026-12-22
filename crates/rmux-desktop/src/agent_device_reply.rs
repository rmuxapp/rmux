//! A device can propose text only for a desktop-issued, single-use ticket.
//! Only the desktop confirmation handler can consume it and enqueue a paste.
use super::*;
use rmux_terminal::session::{QuestionStamp, valid_answer};

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Ticket {
    pub target: Target,
    // Status exposes only the correlation ID. The submission ticket travels
    // exclusively with this question's live viewport.
    public_id: String,
    pub id: String,
    pub stamp: QuestionStamp,
    pub draft: Option<String>,
    until: DeviceTime,
}
#[derive(Default)]
pub(super) enum Exchange {
    #[default]
    Closed,
    Active(Ticket),
    Finished(&'static str),
}
impl Exchange {
    fn active(&self) -> Option<&Ticket> {
        match self {
            Self::Active(t) => Some(t),
            _ => None,
        }
    }
    pub(super) fn frame_ticket(&self, public_id: &str) -> Option<&str> {
        self.active()
            .filter(|t| t.public_id == public_id)
            .map(|t| t.id.as_str())
    }
    pub(super) fn invalidate(&mut self) {
        if self.active().is_some() {
            *self = Self::Finished("changed");
        }
    }
    pub(super) fn expire(&mut self, now: DeviceTime) {
        if self.active().is_some_and(|t| now >= t.until) {
            *self = Self::Finished("expired");
        }
    }
    pub(super) fn status(&self, now: DeviceTime) -> serde_json::Value {
        match self {
            Self::Closed => serde_json::Value::Null,
            Self::Finished(s) => serde_json::json!({"state":s}),
            Self::Active(t) => {
                serde_json::json!({
                    "state": if t.draft.is_some() { "pending" } else { "open" },
                    "id": t.public_id,
                    "seconds": t.until.saturating_sub(now).as_secs(),
                })
            }
        }
    }
}
impl State {
    // Revocation only. A status response can identify a pending draft but
    // cannot supply the private frame ticket required to submit text.
    pub(in super::super) fn withdraw_draft(
        &mut self,
        key: &str,
        view_id: &str,
        question: &str,
        now: DeviceTime,
    ) -> bool {
        self.prune(now);
        let Some(view) = self
            .devices
            .iter_mut()
            .find(|d| d.matches(key))
            .and_then(|d| d.view.as_mut())
            .filter(|v| v.id == view_id)
        else {
            return false;
        };
        if !view
            .exchange
            .active()
            .is_some_and(|t| t.public_id == question && t.draft.is_some())
        {
            return false;
        }
        view.exchange = Exchange::Finished("cancelled");
        true
    }

    pub(in super::super) fn propose(
        &mut self,
        key: &str,
        id: &str,
        body: &[u8],
        now: DeviceTime,
    ) -> bool {
        self.prune(now);
        let Some(view) = self
            .devices
            .iter_mut()
            .find(|d| d.matches(key))
            .and_then(|d| d.view.as_mut())
        else {
            return false;
        };
        let Exchange::Active(t) = &mut view.exchange else {
            return false;
        };
        if t.id != id {
            return false;
        }
        if body.is_empty() {
            if t.draft.is_none() {
                return false;
            }
            view.exchange = Exchange::Finished("cancelled");
            return true;
        }
        let Ok(text) = std::str::from_utf8(body) else {
            return false;
        };
        if t.draft.is_some() || !valid_answer(text) || view.text.is_none() {
            return false;
        }
        t.draft = Some(text.to_owned());
        true
    }
    fn view_for(&mut self, code: &str) -> Option<&mut View> {
        self.devices
            .iter_mut()
            .find(|g| g.code == code)?
            .view
            .as_mut()
    }
}
impl Host {
    pub fn check_replies(&self, current: impl Fn(Target) -> Option<QuestionStamp>) {
        // Don't hold the HTTP mutex while reading the terminal.
        let pending = {
            let s = self.lock();
            s.devices
                .iter()
                .filter_map(|g| {
                    let t = g.view.as_ref()?.exchange.active()?;
                    Some((g.code.clone(), t.id.clone(), t.target, t.stamp))
                })
                .collect::<Vec<_>>()
        };
        for (code, id, target, stamp) in pending {
            if current(target) != Some(stamp)
                && let Some(v) = self.lock().view_for(&code)
                && v.exchange.active().is_some_and(|t| t.id == id)
            {
                v.exchange = Exchange::Finished("changed");
            }
        }
    }
    pub fn reply_target(&self, code: &str) -> Option<Target> {
        let mut s = self.lock();
        s.prune(device_time());
        let v = s.view_for(code)?;
        v.text.as_ref().map(|_| v.target)
    }
    pub fn ticket(&self, code: &str) -> Option<Ticket> {
        let mut s = self.lock();
        s.prune(device_time());
        s.view_for(code)?.exchange.active().cloned()
    }
    pub fn invite_reply(&self, code: &str, target: Target, stamp: QuestionStamp) -> Result<()> {
        let mut s = self.lock();
        let now = device_time();
        s.prune(now);
        ensure!(
            !s.devices
                .iter()
                .filter_map(|g| g.view.as_ref())
                .any(|v| v.target.terminal == target.terminal && v.exchange.active().is_some()),
            "Another device is preparing a reply for this pane."
        );
        let v = s.view_for(code).context("Device unavailable.")?;
        ensure!(v.target == target && v.text.is_some(), "View unavailable.");
        // The cached frame can predate this question. Wait for a capture
        // after the invitation before serving either text or the ticket.
        v.text = None;
        v.exchange = Exchange::Active(Ticket {
            public_id: random::<16>()?,
            target,
            stamp,
            id: random::<16>()?,
            draft: None,
            until: v.until.min(now + Duration::from_secs(90)),
        });
        Ok(())
    }
    pub fn cancel_reply(&self, code: &str, ticket: &Ticket) {
        let mut s = self.lock();
        if let Some(v) = s.view_for(code)
            && v.exchange.active().is_some_and(|t| t.id == ticket.id)
        {
            v.exchange = Exchange::Finished("cancelled");
        }
    }
    pub fn consume_reply(
        &self,
        code: &str,
        ticket: &Ticket,
        paste: impl FnOnce(&str) -> Result<()>,
    ) -> Result<()> {
        let mut s = self.lock();
        s.prune(device_time());
        let v = s.view_for(code).context("Device expired.")?;
        ensure!(
            v.exchange.active() == Some(ticket) && v.target == ticket.target,
            "Reply expired or withdrawn."
        );
        let text = ticket.draft.as_deref().context("No reply.")?;
        // Serialize admission with cancellation, revocation and disconnect.
        v.exchange = Exchange::Finished("changed");
        ensure!(v.text.is_some(), "Screen paused.");
        paste(text)?;
        v.exchange = Exchange::Finished("queued");
        Ok(())
    }
}

#[cfg(all(test, unix))]
pub(crate) mod tests {
    use super::*;
    use rmux_terminal::session::Session;
    use std::{fs, thread};
    pub(crate) fn fixture(kind: &str, bracketed: bool, dir: &std::path::Path) -> (Session, u64) {
        let mode = if bracketed { "\\033[?2004h" } else { "" };
        let script = format!(
            r"stty raw -echo; printf '{mode}\033]7501;state=blocked:id=rmux-codex:app=Codex:kind={kind}\007Question?'; exec /bin/cat > received"
        );
        let session = Session::command_in(
            &["/bin/sh".into(), "-c".into(), script.into()],
            80,
            24,
            Some(dir),
        )
        .unwrap();
        for _ in 0..300 {
            if let Some((rev, Some(_))) = session.program_status_since(0)
                && session.frame().unwrap().text().contains("Question?")
            {
                return (session, rev);
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("Missing question")
    }
    #[test]
    fn agent_remote_reply_turn_boundaries() {
        let dir = tempfile::tempdir().unwrap();
        for (kind, mode) in [("permission", true), ("auth", true), ("question", false)] {
            let (s, rev) = fixture(kind, mode, dir.path());
            assert!(s.question_stamp("rmux-codex", rev).is_none());
        }
        let (s, rev) = fixture("question", true, dir.path());
        assert!(s.question_stamp("rmux-claude", rev).is_none());
        assert!(s.question_stamp("rmux-codex", rev + 1).is_none());
        let stamp = s.question_stamp("rmux-codex", rev).unwrap();
        s.input(b"local").unwrap();
        assert!(
            s.paste_reviewed_answer("rmux-codex", stamp, "remote")
                .is_err()
        );
        assert!(s.question_stamp("rmux-codex", rev).is_none());
    }
    #[test]
    fn agent_remote_reply_invalidation_during_review() {
        let dir = tempfile::tempdir().unwrap();
        let (s, rev) = fixture("question", true, dir.path());
        let stamp = s.question_stamp("rmux-codex", rev).unwrap();
        let host = Host::start(PathBuf::new()).unwrap();
        let code = host.paired_fixture();
        let target = Target {
            terminal: 1,
            started: std::time::Instant::now(),
            foreground: None,
            provider: "Codex",
            location: [1; 3],
        };
        host.allow_view(&code, target).unwrap();
        host.refresh_views(|_| Some(Some("Question?".into())));
        let key = host.lock().devices[0].key.clone();
        let pending = || {
            host.invite_reply(&code, target, stamp).unwrap();
            host.refresh_views(|_| Some(Some("Question?".into())));
            let id = host.ticket(&code).unwrap().id;
            assert!(host.lock().propose(&key, &id, b"draft", device_time()));
            host.ticket(&code).unwrap()
        };
        let expired = pending();
        host.lock()
            .view_for(&code)
            .unwrap()
            .exchange
            .expire(expired.until);
        assert!(host.consume_reply(&code, &expired, |_| panic!()).is_err());
        let stale = pending();
        host.check_replies(|_| Some(stamp));
        assert!(host.ticket(&code).is_some());
        host.check_replies(|_| None);
        assert!(host.consume_reply(&code, &stale, |_| panic!()).is_err());
        let paused = pending();
        host.refresh_views(|_| Some(None));
        host.refresh_views(|_| Some(Some("Question?".into())));
        assert!(host.consume_reply(&code, &paused, |_| panic!()).is_err());
        let changed = pending();
        host.refresh_views(|_| Some(Some("Another question?".into())));
        host.refresh_views(|_| Some(Some("Question?".into())));
        assert!(host.consume_reply(&code, &changed, |_| panic!()).is_err());
        let revoked = pending();
        host.revoke(&code);
        assert!(host.consume_reply(&code, &revoked, |_| panic!()).is_err());
    }
    #[test]
    fn agent_remote_reply_withdraw_replay_and_exact_paste() {
        let dir = tempfile::tempdir().unwrap();
        let (s, rev) = fixture("question", true, dir.path());
        let stamp = s.question_stamp("rmux-codex", rev).unwrap();
        let host = Host::start(PathBuf::new()).unwrap();
        let code = host.paired_fixture();
        host.invite();
        let other = host.paired_fixture();
        let target = Target {
            terminal: 1,
            started: std::time::Instant::now(),
            foreground: None,
            provider: "Codex",
            location: [1; 3],
        };
        for id in [&code, &other] {
            host.allow_view(id, target).unwrap();
        }
        host.refresh_views(|_| Some(Some("Question?".into())));
        let (key, foreign) = {
            let h = host.lock();
            (h.devices[0].key.clone(), h.devices[1].key.clone())
        };
        let post = |peer: &str, id: &str, text: &str| {
            let mut req = crate::agent_remote::tests::post("/draft", peer);
            req.headers_mut()
                .insert("x-rmux-ticket", id.parse().unwrap());
            route_body(req, 4593, &host.state, text.as_bytes())
                .status()
                .as_u16()
        };
        host.invite_reply(&code, target, stamp).unwrap();
        assert!(host.invite_reply(&other, target, stamp).is_err());
        let ticket = host.ticket(&code).unwrap();
        let id = ticket.id;
        let view = host.lock().devices[0].view.as_ref().unwrap().id.clone();
        let frame = |peer: &str, question: &str| {
            let mut req = crate::agent_remote::tests::post("/screen", peer);
            req.headers_mut()
                .insert("x-rmux-view", view.parse().unwrap());
            req.headers_mut()
                .insert("x-rmux-ticket", question.parse().unwrap());
            route(req, 4593, &host.state)
        };
        let withdraw = |peer: &str, grant: &str, question: &str| {
            let mut req = crate::agent_remote::tests::post("/withdraw-draft", peer);
            req.headers_mut()
                .insert("x-rmux-view", grant.parse().unwrap());
            req.headers_mut()
                .insert("x-rmux-ticket", question.parse().unwrap());
            route(req, 4593, &host.state).status().as_u16()
        };
        assert_eq!(withdraw(&key, &view, &ticket.public_id), 403);
        let status = host.lock().status(&key, device_time()).1;
        assert!(status.contains(&ticket.public_id) && !status.contains(&id));
        assert_eq!(frame(&key, &ticket.public_id).status(), 204);
        assert_eq!(post(&key, &id, "not ready"), 403);
        host.refresh_views(|_| Some(Some("Question?".into())));
        assert_eq!(post(&key, &ticket.public_id, "status only"), 403);
        assert!(
            !frame(&foreign, &ticket.public_id)
                .headers()
                .contains_key("x-rmux-reply")
        );
        assert!(!frame(&key, "older").headers().contains_key("x-rmux-reply"));
        assert_eq!(frame(&key, &ticket.public_id).headers()["x-rmux-reply"], id);
        assert_eq!(post(&foreign, &id, "x"), 403);
        assert_eq!(post(&key, &id, ""), 403);
        for invalid in [
            "text\r",
            "one\ntwo",
            "\x1b[201~",
            "a\u{202e}b",
            &"x".repeat(513),
        ] {
            assert_eq!(post(&key, &id, invalid), 403);
        }
        assert_eq!(post(&key, &id, "withdraw me"), 204);
        let old = host.ticket(&code).unwrap();
        assert!(
            !host
                .lock()
                .status(&key, device_time())
                .1
                .contains("withdraw me")
        );
        assert_eq!(post(&key, &id, "replace"), 403);
        assert_eq!(withdraw(&foreign, &view, &ticket.public_id), 403);
        assert_eq!(withdraw(&key, "stale", &ticket.public_id), 403);
        assert_eq!(withdraw(&key, &view, &id), 403);
        assert_eq!(withdraw(&key, &view, &ticket.public_id), 204);
        assert_eq!(withdraw(&key, &view, &ticket.public_id), 403);
        assert!(host.consume_reply(&code, &old, |_| panic!()).is_err());
        host.invite_reply(&code, target, stamp).unwrap();
        host.refresh_views(|_| Some(Some("Question?".into())));
        // Existing devices can still withdraw with the original frame ticket.
        let legacy = host.ticket(&code).unwrap().id;
        assert_eq!(post(&key, &legacy, "legacy"), 204);
        assert_eq!(post(&key, &legacy, ""), 204);
        host.invite_reply(&code, target, stamp).unwrap();
        host.refresh_views(|_| Some(Some("Question?".into())));
        let current = host.ticket(&code).unwrap().id;
        assert!(
            !frame(&key, &ticket.public_id)
                .headers()
                .contains_key("x-rmux-reply")
        );
        assert_eq!(post(&key, &id, "replay"), 403);
        assert_eq!(post(&key, &current, "Check totals ✓"), 204);
        assert_eq!(withdraw(&key, &view, &ticket.public_id), 403);
        let ticket = host.ticket(&code).unwrap();
        host.consume_reply(&code, &ticket, |text| {
            s.paste_reviewed_answer("rmux-codex", stamp, text)
        })
        .unwrap();
        assert!(host.consume_reply(&code, &ticket, |_| panic!()).is_err());
        assert_eq!(withdraw(&key, &view, &ticket.public_id), 403);
        assert!(
            s.paste_reviewed_answer("rmux-codex", stamp, "again")
                .is_err()
        );
        let file = dir.path().join("received");
        for _ in 0..100 {
            if fs::read(&file).is_ok_and(|v| !v.is_empty()) {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            fs::read(file).unwrap(),
            "\x1b[200~Check totals ✓\x1b[201~".as_bytes()
        );
    }
}
