//! Short-lived permission for one device to read one live terminal viewport.
use super::*;
#[path = "agent_device_reply.rs"]
mod reply;
use reply::Exchange;
#[cfg(all(test, unix))]
pub(super) use reply::tests::fixture as question_fixture;

const VIEW: Duration = Duration::from_secs(600);
const OFFLINE: Duration = Duration::from_secs(10);
const FRESH: Duration = Duration::from_secs(6);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub terminal: u64,
    pub started: std::time::Instant,
    pub foreground: Option<u32>,
    pub provider: &'static str,
    pub location: [usize; 3],
}
impl Target {
    pub fn label(self) -> String {
        let [workspace, tab, pane] = self.location;
        format!(
            "{} · Workspace {workspace} · Tab {tab} · Pane {pane}",
            self.provider
        )
    }
}
pub(super) struct View {
    exchange: Exchange,
    target: Target,
    id: String,
    until: DeviceTime,
    text: Option<String>,
}
impl View {
    pub(super) fn status(&self, now: DeviceTime) -> serde_json::Value {
        serde_json::json!({"reply":self.exchange.status(now),"id":self.id,"label":self.target.label(),"seconds":self.until.saturating_sub(now).as_secs()})
    }
}
impl State {
    pub(super) fn expire_views(&mut self, now: DeviceTime) {
        for g in &mut self.devices {
            if let Some(v) = &mut g.view {
                v.exchange.expire(now);
            }
            if g.view.as_ref().is_some_and(|v| {
                now >= v.until
                    || now.saturating_sub(g.last) >= OFFLINE
                    || now.saturating_sub(self.updated) > FRESH
            }) {
                g.view = None;
            }
        }
    }
    fn allow_view(&mut self, code: &str, target: Target, now: DeviceTime) -> Result<()> {
        self.prune(now);
        ensure!(now.saturating_sub(self.updated) <= FRESH);
        let g = self
            .devices
            .iter_mut()
            .find(|g| g.code == code)
            .context("Device removed")?;
        ensure!(g.view.is_none() && now.saturating_sub(g.last) < OFFLINE);
        g.view = Some(View {
            exchange: Default::default(),
            target,
            id: random::<16>()?,
            until: (now + VIEW).min(g.expires),
            text: None,
        });
        Ok(())
    }
    pub(super) fn screen(
        &mut self,
        key: &str,
        id: &str,
        question: Option<&str>,
        now: DeviceTime,
    ) -> Option<Reply> {
        self.prune(now);
        let view = self
            .devices
            .iter()
            .find(|g| g.matches(key))?
            .view
            .as_ref()?;
        if view.id != id {
            return None;
        }
        Some(match &view.text {
            Some(text) => {
                let mut response = respond(200, "text/plain; charset=utf-8", text.clone());
                if let Some(ticket) = question.and_then(|q| view.exchange.frame_ticket(q)) {
                    response
                        .headers_mut()
                        .insert("x-rmux-reply", ticket.parse().ok()?);
                }
                response
            }
            None => respond(204, "text/plain", ""),
        })
    }
    pub(super) fn views(&self, now: DeviceTime) -> Vec<(String, String, u64)> {
        self.devices
            .iter()
            .filter_map(|g| {
                let v = g.view.as_ref()?;
                Some((
                    g.code.clone(),
                    v.target.label(),
                    v.until.saturating_sub(now).as_secs().div_ceil(60),
                ))
            })
            .collect()
    }
}
impl Host {
    pub fn sharing_screen(&self) -> bool {
        self.lock().devices.iter().any(|g| g.view.is_some())
    }
    pub fn screen_changed(&self) -> bool {
        let active = self.sharing_screen();
        self.last_screen.replace(active) != active
    }
    pub fn allow_view(&self, code: &str, target: Target) -> Result<()> {
        self.lock().allow_view(code, target, device_time())?;
        self.last_screen.set(true);
        Ok(())
    }
    pub fn stop_view(&self, code: Option<&str>) {
        for g in &mut self.lock().devices {
            if code.is_none_or(|code| g.code == code) {
                g.view = None;
            }
        }
    }
    pub fn refresh_views(&self, mut capture: impl FnMut(Target) -> Option<Option<String>>) {
        // Never hold the listener mutex across terminal rendering.
        let targets = {
            let mut s = self.lock();
            s.prune(device_time());
            s.devices
                .iter()
                .filter_map(|g| g.view.as_ref().map(|v| (v.id.clone(), v.target)))
                .collect::<Vec<_>>()
        };
        for (id, target) in targets {
            let frame = capture(target);
            let mut s = self.lock();
            s.prune(device_time());
            if let Some(g) = s
                .devices
                .iter_mut()
                .find(|g| g.view.as_ref().is_some_and(|v| v.id == id))
            {
                if let Some(text) = frame {
                    let view = g.view.as_mut().unwrap();
                    // A temporary pause or redraw must invalidate pending desktop
                    // confirmations even if the original text later reappears.
                    if text.is_none() || view.text.is_some() && view.text != text {
                        view.exchange.invalidate();
                    }
                    view.text = text;
                } else {
                    g.view = None;
                }
            }
        }
    }
}

// Never use the raw PTY stream or scrollback. Hidden cells may contain
// secrets. Reject all control sequences and directional overrides.
pub(crate) fn viewport(frame: &rmux_core::terminal_frame::Frame) -> Option<String> {
    if frame.scrollback_offset != 0 {
        return None;
    }
    let mut out = String::new();
    for row in frame.rows.iter() {
        for cell in row.iter().filter(|c| c.width > 0) {
            if cell.hidden || cell.text.is_empty() {
                for _ in 0..cell.width {
                    out.push(' ');
                }
            } else {
                for c in cell.text.chars() {
                    if out.len() + c.len_utf8() > 32768 {
                        return None;
                    }
                    if !c.is_control()
                        && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                    {
                        out.push(c);
                    }
                }
            }
            if out.len() > 32768 {
                return None;
            }
        }
        out.truncate(out.trim_end_matches(' ').len());
        out.push('\n');
        if out.len() > 32768 {
            return None;
        }
    }
    out.truncate(out.trim_end().len());
    Some(out)
}
#[cfg(test)]
impl Host {
    pub(crate) fn paired_fixture(&self) -> String {
        let mut s = self.lock();
        let now = device_time();
        s.pair(now).unwrap();
        let code = s.pending.as_ref().unwrap().code.clone();
        assert!(s.approve(&code, now));
        code
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn target() -> Target {
        Target {
            terminal: 34,
            started: std::time::Instant::now(),
            foreground: Some(12),
            provider: "Codex",
            location: [2, 1, 1],
        }
    }
    #[test]
    fn agent_remote_view_scoped_revoked_and_fresh() {
        let host = Host::start(PathBuf::new()).unwrap();
        let code = host.paired_fixture();
        host.invite();
        let other = host.paired_fixture();
        let (key, second) = {
            let s = host.lock();
            (s.devices[0].key.clone(), s.devices[1].key.clone())
        };
        let access = |key: &str, id: &str| {
            let mut r = super::super::tests::post("/screen", key);
            r.headers_mut().insert("x-rmux-view", id.parse().unwrap());
            route(r, 4593, &host.state).status().as_u16()
        };
        assert_eq!(access(&key, "x"), 403);
        host.allow_view(&code, target()).unwrap();
        assert!(host.allow_view(&code, target()).is_err());
        let id = host.lock().devices[0].view.as_ref().unwrap().id.clone();
        assert_eq!(access(&key, &id), 204);
        host.refresh_views(|_| Some(Some("private text".into())));
        assert_eq!(access(&key, &id), 200);
        assert_eq!(access(&second, &id), 403);
        assert_eq!(access("invalid", &id), 403);
        let mut s = host.lock();
        let now = device_time();
        assert!(!s.status(&key, now).1.contains("private text"));
        assert!(!s.status(&second, now).1.contains(&id));
        drop(s);
        host.stop_view(Some(&code));
        host.allow_view(&code, target()).unwrap();
        assert_eq!(access(&key, &id), 403);
        host.refresh_views(|_| None);
        assert!(host.info().views.is_empty());
        host.allow_view(&other, target()).unwrap();
        host.revoke(&other);
        assert!(host.info().views.is_empty());
        host.allow_view(&code, target()).unwrap();
        let mut s = host.lock();
        let now = device_time();
        s.prune(now + FRESH + Duration::from_secs(1));
        assert!(s.devices[0].view.is_none());
        s.updated = now;
        s.allow_view(&code, target(), now).unwrap();
        s.updated = now + OFFLINE;
        s.prune(now + OFFLINE);
        assert!(s.devices[0].view.is_none());
        let late = now + OFFLINE;
        s.status(&key, late);
        s.allow_view(&code, target(), late).unwrap();
        s.updated = late + VIEW;
        s.devices[0].last = late + VIEW;
        s.prune(late + VIEW);
        assert!(s.devices[0].view.is_none());
    }

    #[test]
    fn agent_remote_view_excludes_hidden_and_scrollback() {
        use rmux_core::terminal_frame::*;
        let cell = |text: &str, hidden| Cell {
            text: text.into(),
            hidden,
            column: 0,
            width: 1,
            foreground: DEFAULT_FOREGROUND,
            background: DEFAULT_BACKGROUND,
            bold: false,
            italic: false,
            underline: false,
            underline_color: DEFAULT_FOREGROUND,
            underline_curly: false,
            strikethrough: false,
            overline: false,
        };
        let mut frame = Frame {
            revision: 0,
            selections: Arc::new(vec![]),
            columns: 80,
            rows: Arc::new(vec![Arc::new(vec![
                cell("a", false),
                cell("secret", true),
                cell("\u{202e}\x1b界", false),
            ])]),
            background: DEFAULT_BACKGROUND,
            cursor: None,
            cursor_shape: CursorShape::Block,
            cursor_color: DEFAULT_CURSOR,
            cursor_color_explicit: false,
            scrollback_lines: 5,
            scrollback_offset: 0,
        };
        assert_eq!(viewport(&frame).as_deref(), Some("a 界"));
        frame.scrollback_offset = 1;
        assert_eq!(viewport(&frame), None);
        frame.scrollback_offset = 0;
        frame.rows = Arc::new(vec![Arc::new(vec![cell(&"x".repeat(32769), false)])]);
        assert_eq!(viewport(&frame), None);
    }
}
