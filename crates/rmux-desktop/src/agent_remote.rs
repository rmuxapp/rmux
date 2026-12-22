//! Window-scoped status and separately authorized screen views.
#[path = "agent_dispatch.rs"]
pub(crate) mod dispatch;
#[path = "agent_push.rs"]
mod push;
#[path = "agent_screen.rs"]
pub(crate) mod screen;
#[cfg(unix)]
#[path = "agent_serve.rs"]
pub(crate) mod serve_proxy;
use anyhow::{Context, Result, ensure};
use http_body_util::Full;
use hyper::{Request, Response, body::Bytes, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use qrcodegen::{QrCode, QrCodeEcc};
use std::{
    convert::Infallible,
    net::{Ipv4Addr, TcpListener},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use subtle::ConstantTimeEq;

// Every sharing deadline, including approval and push delivery, must
// advance through suspend. A failed clock read expires existing grants.
type DeviceTime = Duration;
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn device_time() -> DeviceTime {
    crate::continuous_clock::continuous().unwrap_or(Duration::MAX)
}
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn device_time() -> DeviceTime {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed()
}

const INVITE: Duration = Duration::from_secs(120);
const SESSION: Duration = Duration::from_secs(8 * 3600);
const LIMIT: usize = 4;
fn random<const N: usize>() -> Result<String> {
    let mut buf = [0; N];
    getrandom::fill(&mut buf).map_err(|_| anyhow::anyhow!("Cannot create a device key."))?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}
#[derive(serde::Serialize)]
pub struct Report {
    #[serde(skip)]
    pub terminal: u64,
    pub workspace: usize,
    pub tab: usize,
    pub pane: usize,
    pub provider: &'static str,
    pub state: &'static str,
    pub progress: Option<u8>,
}
struct Grant {
    dispatch: dispatch::Dispatch,
    view: Option<screen::View>,
    alerts: Option<push::Alerts>,
    key: String,
    code: String,
    expires: DeviceTime,
    last: DeviceTime,
}
impl Grant {
    fn online(&self, now: DeviceTime) -> bool {
        now.saturating_sub(self.last) < Duration::from_secs(10)
    }
    fn matches(&self, key: &str) -> bool {
        self.key.as_bytes().ct_eq(key.as_bytes()).into()
    }
}
#[derive(Default)]
struct Tail {
    authority: String,
    ticket: Option<(String, Arc<QrCode>)>,
}
struct State {
    tail: Option<Tail>,
    host: String,
    until: DeviceTime,
    invite: Option<DeviceTime>,
    pending: Option<Grant>,
    devices: Vec<Grant>,
    reports: Vec<Report>,
    updated: DeviceTime,
}
type Shared = Arc<Mutex<State>>;
impl State {
    fn fresh(now: DeviceTime) -> Result<Self> {
        Ok(Self {
            host: random::<5>()?,
            tail: None,
            until: now
                .checked_add(SESSION)
                .context("Device clock unavailable.")?,
            invite: Some(now + INVITE),
            pending: None,
            devices: vec![],
            reports: vec![],
            updated: now,
        })
    }
    fn prune(&mut self, now: DeviceTime) {
        if now == Duration::MAX {
            self.until = Duration::ZERO;
        }
        self.expire_views(now);
        self.expire_dispatch(now);
        if self.invite.is_some_and(|e| e <= now) {
            self.invite = None
        }
        if self.pending.as_ref().is_some_and(|p| p.expires <= now) {
            self.pending = None
        }
        self.devices.retain(|p| p.expires > now);
        if self.until <= now {
            self.devices.clear();
            self.pending = None;
            self.invite = None;
            self.reports.clear();
        }
        if self.invite.is_none()
            && let Some(tail) = &mut self.tail
        {
            tail.ticket = None;
        }
    }
    fn invite(&mut self, now: DeviceTime) -> Result<()> {
        self.prune(now);
        ensure!(self.devices.len() < LIMIT && now < self.until);
        ensure!(self.pending.is_none() || self.tail.is_some());
        if let Some(tail) = &mut self.tail {
            ensure!(!tail.authority.is_empty());
            let key = random::<32>()?;
            let qr = QrCode::encode_text(
                &format!("https://{}/#{key}", tail.authority),
                QrCodeEcc::Medium,
            )
            .map_err(|_| anyhow::anyhow!("Cannot encode invitation"))?;
            tail.ticket = Some((key, Arc::new(qr)));
            self.pending = None;
        }
        self.invite = Some((now + INVITE).min(self.until));
        Ok(())
    }
    fn claim(&mut self, key: &str, now: DeviceTime) -> Result<String> {
        self.prune(now);
        let (secret, _) = self
            .tail
            .as_ref()
            .and_then(|t| t.ticket.as_ref())
            .context("Closed")?;
        ensure!(bool::from(secret.as_bytes().ct_eq(key.as_bytes())));
        let json = self.pair(now)?;
        // Consume the invitation immediately. Until the phone proves receipt
        // of its new key, keep only the original invitation deadline.
        self.prune(now);
        Ok(json)
    }
    fn approve(&mut self, code: &str, now: DeviceTime) -> bool {
        self.prune(now);
        if self.tail.is_some()
            || self.devices.len() >= LIMIT
            || !self
                .pending
                .as_ref()
                .is_some_and(|p| p.code == code && p.online(now))
        {
            return false;
        }
        let mut grant = self.pending.take().unwrap();
        grant.expires = self.until;
        self.devices.push(grant);
        true
    }
    fn pair(&mut self, now: DeviceTime) -> Result<String> {
        self.prune(now);
        let expires = self.invite.context("Pairing closed")?;
        ensure!(self.pending.is_none() && self.devices.len() < LIMIT, "Busy");
        let code = random::<4>()?.to_uppercase();
        ensure!(!self.devices.iter().any(|g| g.code == code), "Retry");
        let key = random::<32>()?;
        let json = serde_json::json!({
            "key": key, "code": code, "host": self.host,
            "hostMs": self.until.saturating_sub(now).as_millis()
        })
        .to_string();
        self.invite = None;
        self.pending = Some(Grant {
            dispatch: Default::default(),
            view: None,
            alerts: None,
            code,
            key,
            expires,
            last: now,
        });
        Ok(json)
    }
    fn status(&mut self, key: &str, now: DeviceTime) -> (u16, String) {
        self.prune(now);
        if let Some(p) = &mut self.pending
            && p.matches(key)
        {
            if self.tail.is_some() {
                // Only this authenticated request can finish a QR claim.
                let mut grant = self.pending.take().unwrap();
                grant.expires = self.until;
                grant.last = now;
                self.devices.push(grant);
            } else {
                p.last = now;
                return (
                    202,
                    serde_json::json!({
                        "host": self.host,
                        "pendingMs": p.expires.saturating_sub(now).as_millis()
                    })
                    .to_string(),
                );
            }
        }
        let Some(peer) = self.devices.iter_mut().find(|p| p.matches(key)) else {
            return (401, String::new());
        };
        if now.saturating_sub(self.updated) > Duration::from_secs(6) {
            return (503, String::new());
        }
        peer.last = now;
        (
            200,
            serde_json::json!({
                "host": self.host,
                "accessMs": peer.expires.min(self.until).saturating_sub(now).as_millis(),
                "reports": self.reports,
                "dispatch": peer.dispatch.status(now),
                "view": peer.view.as_ref().map(|v|v.status(now)),
                "alerts": peer.alerts.as_ref().map(push::Alerts::status)
            })
            .to_string(),
        )
    }
}
pub struct Host {
    pub profile: PathBuf,
    pub port: u16,
    state: Shared,
    stop: async_channel::Sender<()>,
    pub task: Option<gpui::Task<()>>,
    last_screen: std::cell::Cell<bool>,
    last_request: std::cell::Cell<bool>,
}
pub struct Info {
    pub views: Vec<(String, String, u64)>,
    pub tail: Option<String>,
    pub qr: Option<Arc<QrCode>>,
    pub seconds: u64,
    pub host: String,
    pub minutes: u64,
    pub inviting: bool,
    pub pending: Option<String>,
    pub pending_online: bool,
    pub devices: Vec<(String, bool, Option<&'static str>)>,
}
impl Host {
    pub fn start(profile: PathBuf) -> Result<Self> {
        Self::open(profile, false)
    }
    pub fn open(profile: PathBuf, tailscale: bool) -> Result<Self> {
        ensure!(!tailscale || cfg!(unix));
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        socket.set_nonblocking(true)?;
        let port = socket.local_addr()?.port();
        let state = Arc::new(Mutex::new(State::fresh(device_time())?));
        if tailscale {
            state.lock().unwrap().tail = Some(Tail::default());
        }
        let server = state.clone();
        let (stop, end) = async_channel::bounded(1);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let listener = {
            let _guard = rt.enter();
            tokio::net::TcpListener::from_std(socket)?
        };
        std::thread::Builder::new()
            .name("rmux-devices".into())
            .spawn(move || {
                rt.block_on(futures_lite::future::or(
                    async {
                        let _ = end.recv().await;
                    },
                    async {
                        let proxy = async {
                            #[cfg(unix)]
                            if tailscale {
                                let _ = serve_proxy::run(port, server.clone()).await;
                                return;
                            }
                            std::future::pending::<()>().await
                        };
                        let _ = tokio::time::timeout(
                            SESSION,
                            futures_lite::future::or(proxy, serve(listener, port, server.clone())),
                        )
                        .await;
                    },
                ));
            })?;
        Ok(Self {
            profile,
            port,
            state,
            stop,
            task: None,
            last_screen: Default::default(),
            last_request: Default::default(),
        })
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }
    pub fn proxy_failed(&self) -> bool {
        self.stop.is_closed() && self.lock().tail.is_some()
    }
    pub fn update(&self, reports: Vec<Report>) -> bool {
        let mut state = self.lock();
        let now = device_time();
        state.prune(now);
        if self.stop.is_closed()
            || now >= state.until
            || (state.devices.is_empty() && state.pending.is_none() && state.invite.is_none())
        {
            return false;
        }
        push::schedule(&mut state, &reports);
        state.reports = reports;
        state.updated = now;
        true
    }
    #[cfg(test)]
    pub(crate) fn pending_fixture(&self, online: bool) {
        let mut state = self.lock();
        let now = device_time();
        if state.pending.is_none() {
            state.pair(now).unwrap();
        }
        state.pending.as_mut().unwrap().last = if online {
            now
        } else {
            now.saturating_sub(Duration::from_secs(11))
        };
    }
    #[cfg(test)]
    pub(crate) fn claim_fixture(&self) {
        let mut state = self.lock();
        let now = device_time();
        state.tail = Some(Tail {
            authority: "demo.test.ts.net:4593".into(),
            ticket: None,
        });
        state.invite(now).unwrap();
        let key = state
            .tail
            .as_ref()
            .unwrap()
            .ticket
            .as_ref()
            .unwrap()
            .0
            .clone();
        state.claim(&key, now).unwrap();
    }
    pub fn info(&self) -> Info {
        let mut state = self.lock();
        let now = device_time();
        state.prune(now);
        Info {
            views: state.views(now),
            tail: state.tail.as_ref().map(|t| t.authority.clone()),
            qr: state
                .tail
                .as_ref()
                .and_then(|t| t.ticket.as_ref().map(|(_, qr)| qr.clone())),
            seconds: state
                .invite
                .or_else(|| state.pending.as_ref().map(|p| p.expires))
                .map_or(0, |e| {
                    e.saturating_sub(now).as_millis().div_ceil(1000) as u64
                }),
            host: state.host.clone(),
            minutes: state.until.saturating_sub(now).as_secs().div_ceil(60),
            inviting: state.invite.is_some(),
            pending: state.pending.as_ref().map(|p| p.code.clone()),
            pending_online: state.tail.is_none()
                && state.pending.as_ref().is_some_and(|p| p.online(now)),
            devices: state
                .devices
                .iter()
                .map(|g| {
                    (
                        g.code.clone(),
                        g.online(now),
                        g.alerts.as_ref().map(push::Alerts::label),
                    )
                })
                .collect(),
        }
    }
    pub fn invite(&self) {
        let _ = self.lock().invite(device_time());
    }
    pub fn approve(&self, code: &str) -> bool {
        self.lock().approve(code, device_time())
    }
    pub fn alerts(&self, code: &str, enabled: bool) -> Result<()> {
        let mut s = self.lock();
        s.prune(device_time());
        ensure!(s.tail.is_some());
        let device = s
            .devices
            .iter_mut()
            .find(|d| d.code == code)
            .context("Device expired")?;
        if !enabled {
            device.alerts = None;
        } else if device.alerts.is_none() {
            device.alerts = Some(push::Alerts::new()?);
        }
        Ok(())
    }
    pub fn revoke(&self, code: &str) {
        let mut state = self.lock();
        state.devices.retain(|g| g.code != code);
        if state.pending.as_ref().is_some_and(|p| p.code == code) {
            state.pending = None;
        }
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        let mut state = self.lock();
        state.until = Duration::ZERO;
        state.prune(device_time());
        self.stop.close();
    }
}
async fn serve(listener: tokio::net::TcpListener, port: u16, state: Shared) {
    let _alerts = tokio::spawn(push::worker(state.clone()));
    let mut jobs = tokio::task::JoinSet::new();
    while let Ok((stream, addr)) = listener.accept().await {
        while jobs.try_join_next().is_some() {}
        if !addr.ip().is_loopback() || jobs.len() >= 16 {
            continue;
        }
        let state = state.clone();
        jobs.spawn(async move {
            let service = service_fn(move |req: Request<hyper::body::Incoming>| {
                let state = state.clone();
                async move {
                    use http_body_util::{BodyExt, Limited};
                    let (parts, body) = req.into_parts();
                    let data = if parts.uri.path() == "/draft" && parts.method == "POST" {
                        let Ok(data) = Limited::new(body, 512).collect().await else {
                            return Ok::<_, Infallible>(respond(
                                413,
                                "text/plain",
                                "Invalid draft",
                            ));
                        };
                        data.to_bytes()
                    } else {
                        Bytes::new()
                    };
                    Ok(route_body(
                        Request::from_parts(parts, ()),
                        port,
                        &state,
                        &data,
                    ))
                }
            });
            let conn = http1::Builder::new()
                .keep_alive(false)
                .max_buf_size(16384)
                .serve_connection(TokioIo::new(stream), service);
            let _ = tokio::time::timeout(Duration::from_secs(4), conn).await;
        });
    }
}
type Reply = Response<Full<Bytes>>;
fn respond(status: u16, mime: &str, body: impl Into<Bytes>) -> Reply {
    Response::builder().status(status)
      .header("Content-Type",mime).header("Cache-Control","no-store")
      .header("Content-Security-Policy","default-src 'none'; script-src 'self'; worker-src 'self'; manifest-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'")
      .header("Referrer-Policy","no-referrer").header("Cross-Origin-Resource-Policy","same-origin")
      .header("Cross-Origin-Opener-Policy","same-origin").header("X-Content-Type-Options","nosniff")
      .body(Full::new(body.into())).unwrap()
}
#[cfg(test)]
fn route<B>(req: Request<B>, port: u16, shared: &Shared) -> Reply {
    route_body(req, port, shared, &[])
}
fn route_body<B>(req: Request<B>, port: u16, shared: &Shared, body: &[u8]) -> Reply {
    let header = |key: &str| {
        let mut values = req.headers().get_all(key).iter();
        let value = values.next()?.to_str().ok()?;
        values.next().is_none().then_some(value)
    };
    let deny = || respond(403, "text/plain", "Denied");
    let Ok(mut state) = shared.lock() else {
        return deny();
    };
    let (host, scheme) = match &state.tail {
        Some(t) if t.authority.is_empty() => return deny(),
        Some(t) => (t.authority.clone(), "https"),
        None => (format!("127.0.0.1:{port}"), "http"),
    };
    if header("host") != Some(host.as_str())
        || req.uri().authority().is_some()
        || req.uri().query().is_some()
    {
        return deny();
    }
    let path = req.uri().path();
    if req.method() == "GET" {
        return match path {
            "/" => respond(
                200,
                "text/html; charset=utf-8",
                include_str!("remote/index.html"),
            ),
            "/worker.js" if state.tail.is_some() => respond(
                200,
                "text/javascript; charset=utf-8",
                include_str!("remote/worker.js"),
            ),
            "/manifest.webmanifest" => respond(
                200,
                "application/manifest+json",
                include_str!("remote/manifest.webmanifest"),
            ),
            "/app.js" => respond(
                200,
                "text/javascript; charset=utf-8",
                include_str!("remote/app.js"),
            ),
            "/app.css" => respond(
                200,
                "text/css; charset=utf-8",
                include_str!("remote/app.css"),
            ),
            _ => deny(),
        };
    }
    if req.method() != "POST"
        || header("origin") != Some(format!("{scheme}://{host}").as_str())
        || header("x-rmux") != Some("1")
    {
        return deny();
    }

    let now = device_time();
    if path == "/pair" && state.tail.is_none() {
        return match state.pair(now) {
            Ok(data) => respond(200, "application/json", data),
            Err(_) => deny(),
        };
    }
    let Some(key) = header("authorization").and_then(|s| s.strip_prefix("Bearer ")) else {
        return deny();
    };
    match path {
        "/claim" => match state.claim(key, now) {
            Ok(json) => respond(200, "application/json", json),
            Err(_) => deny(),
        },
        "/status" => {
            let (code, data) = state.status(key, now);
            respond(code, "application/json", data)
        }
        "/request" | "/withdraw"
            if header("x-rmux-ticket")
                .is_some_and(|id| state.request_dispatch(key, id, path == "/withdraw", now)) =>
        {
            respond(204, "text/plain", "")
        }
        "/withdraw-draft"
            if header("x-rmux-view")
                .zip(header("x-rmux-ticket"))
                .is_some_and(|(view, question)| state.withdraw_draft(key, view, question, now)) =>
        {
            respond(204, "text/plain", "")
        }
        "/draft" if header("x-rmux-ticket").is_some_and(|id| state.propose(key, id, body, now)) => {
            respond(204, "text/plain", "")
        }
        "/screen" => header("x-rmux-view")
            .and_then(|id| state.screen(key, id, header("x-rmux-ticket"), now))
            .unwrap_or_else(deny),
        "/alerts" | "/mute" if state.tail.is_some() => {
            state.prune(now);
            let Some(a) = state
                .devices
                .iter_mut()
                .find(|d| d.matches(key))
                .and_then(|d| d.alerts.as_mut())
            else {
                return deny();
            };
            if !a.matches_grant(header("x-rmux-ticket")) {
                return deny();
            }
            if path == "/mute" {
                a.unsubscribe();
            } else if !header("x-rmux-push").is_some_and(|v| a.subscribe(v).is_ok()) {
                return deny();
            }
            respond(204, "text/plain", "")
        }
        "/disconnect" => {
            state.devices.retain(|p| !p.matches(key));
            if state.pending.as_ref().is_some_and(|p| p.matches(key)) {
                state.pending = None;
            }
            respond(204, "text/plain", "")
        }
        _ => deny(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn post(path: &str, key: &str) -> Request<()> {
        Request::post(path)
            .header("Host", "127.0.0.1:4593")
            .header("Origin", "http://127.0.0.1:4593")
            .header("X-Rmux", "1")
            .header("Authorization", format!("Bearer {key}"))
            .body(())
            .unwrap()
    }
    #[test]
    fn agent_remote_tailnet_ticket_rotation_and_expiry() {
        let now = device_time();
        let mut s = State::fresh(now).unwrap();
        s.tail = Some(Tail {
            authority: "demo.test.ts.net:4593".into(),
            ticket: None,
        });
        let key = |s: &State| s.tail.as_ref().unwrap().ticket.as_ref().unwrap().0.clone();
        s.invite(now).unwrap();
        let first = key(&s);
        s.invite(now).unwrap();
        let second = key(&s);
        assert!(s.claim(&first, now).is_err());
        assert!(s.claim(&second, now + INVITE).is_err());
        assert!(s.devices.is_empty() && s.tail.unwrap().ticket.is_none());
    }
    #[test]
    fn agent_remote_lost_claim_expires_or_is_replaced() -> Result<()> {
        let now = device_time();
        let mut state = State::fresh(now)?;
        state.tail = Some(Tail {
            authority: "demo.test.ts.net:4593".into(),
            ticket: None,
        });
        let claim = |s: &mut State, at| -> Result<String> {
            let secret = s.tail.as_ref().unwrap().ticket.as_ref().unwrap().0.clone();
            let json: serde_json::Value = serde_json::from_str(&s.claim(&secret, at)?)?;
            assert!(s.claim(&secret, at).is_err());
            assert!(s.tail.as_ref().unwrap().ticket.is_none());
            assert!(!s.approve(json["code"].as_str().unwrap(), at));
            Ok(json["key"].as_str().unwrap().to_owned())
        };
        state.invite(now)?;
        let late = now + INVITE - Duration::from_millis(1);
        let lost = claim(&mut state, late)?;
        assert_eq!(state.status(&lost, now + INVITE).0, 401);
        assert!(state.devices.is_empty() && state.pending.is_none());

        let start = now + INVITE;
        state.invite(start)?;
        let replaced = claim(&mut state, start)?;
        state.invite(start)?;
        let valid = claim(&mut state, start)?;
        assert_eq!(state.status(&replaced, start).0, 401);
        assert!(state.devices.is_empty());
        let connected = start + Duration::from_secs(20);
        state.updated = connected;
        assert_eq!(state.status(&valid, connected).0, 200);
        assert!(state.pending.is_none());
        assert_eq!(state.devices.len(), 1);
        assert_eq!(state.devices[0].expires, state.until);
        state.invite(connected)?;
        let lost = claim(&mut state, connected)?;
        state.updated = connected + INVITE;
        assert_eq!(state.status(&lost, state.updated).0, 401);
        assert_eq!(state.status(&valid, state.updated).0, 200);
        Ok(())
    }

    #[test]
    fn agent_remote_local_mode_rejects_tailnet_proxy() {
        let shared = Arc::new(Mutex::new(State::fresh(device_time()).unwrap()));
        // Neither a preserved Host nor a rewritten loopback Host grants proxy access.
        for host in ["desktop.example.ts.net", "127.0.0.1:4593"] {
            let mut req = post("/pair", "");
            let headers = req.headers_mut();
            headers.insert("host", host.parse().unwrap());
            headers.insert("origin", "https://desktop.example.ts.net".parse().unwrap());
            headers.insert("tailscale-user-login", "test@example.org".parse().unwrap());
            headers.insert("x-forwarded-proto", "https".parse().unwrap());
            assert_eq!(route(req, 4593, &shared).status(), 403);
        }
        assert_eq!(route(post("/pair", ""), 4593, &shared).status(), 200);
    }

    #[test]
    fn agent_remote_boundaries_and_revocation() {
        let now = device_time();
        let shared = Arc::new(Mutex::new(State::fresh(now).unwrap()));
        let request = |r| route(r, 4593, &shared).status().as_u16();
        for (header, bad) in [
            ("host", "evil.invalid:4593"),
            ("origin", "https://evil.invalid"),
            ("x-rmux", "0"),
        ] {
            let mut r = post("/pair", "");
            r.headers_mut().insert(header, bad.parse().unwrap());
            assert_eq!(request(r), 403);
        }
        assert_eq!(request(post("/pair?x=1", "")), 403);
        assert_eq!(request(post("/status", "guess")), 401);
        assert_eq!(request(post("/pair", "")), 200);
        assert_eq!(request(post("/pair", "")), 403);
        let (key, code) = {
            let guard = shared.lock().unwrap();
            let p = guard.pending.as_ref().unwrap();
            (p.key.clone(), p.code.clone())
        };
        assert_eq!(request(post("/status", &key)), 202);
        assert!(!shared.lock().unwrap().approve("wrong", device_time()));
        assert!(shared.lock().unwrap().approve(&code, device_time()));
        assert_eq!(request(post("/status", &code)), 401);
        assert_eq!(request(post("/status", &key)), 200);
        for path in ["/launch", "/input", "/rpc", "/admin"] {
            assert_eq!(request(post(path, &key)), 403);
        }
        assert_eq!(request(post("/disconnect", &key)), 204);
        assert_eq!(request(post("/status", &key)), 401);
    }
    #[test]
    fn agent_remote_pending_deadline_survives_reconnect() -> Result<()> {
        let now = device_time();
        let mut state = State::fresh(now)?;
        let start = now + Duration::from_secs(95);
        state.pair(start)?;
        let pending = state.pending.as_ref().unwrap();
        let (key, code) = (pending.key.clone(), pending.code.clone());
        let reconnect = start + Duration::from_secs(10);
        assert!(!state.approve(&code, reconnect));
        let (status, json) = state.status(&key, reconnect);
        assert_eq!(status, 202);
        let reply: serde_json::Value = serde_json::from_str(&json)?;
        assert_eq!(
            reply,
            serde_json::json!({"host": state.host, "pendingMs": 15000})
        );
        let last = now + INVITE - Duration::from_millis(250);
        let reply: serde_json::Value = serde_json::from_str(&state.status(&key, last).1)?;
        assert_eq!(reply["pendingMs"], 250);
        assert!(!state.approve(&code, now + INVITE));
        assert_eq!(state.status(&key, now + INVITE).0, 401);
        Ok(())
    }
    #[test]
    fn agent_remote_elapsed_expiry_and_clock_failure() -> Result<()> {
        let now = device_time();
        assert!(State::fresh(Duration::MAX).is_err());
        let mut state = State::fresh(now)?;
        state.pair(now)?;
        let code = state.pending.as_ref().unwrap().code.clone();
        assert!(state.approve(&code, now));
        let key = state.devices[0].key.clone();
        state.invite(now)?;
        let wake = now + Duration::from_secs(900);
        assert_eq!(state.status(&key, wake).0, 503);
        assert!(state.pair(wake).is_err());
        state.updated = wake;
        let (status, json) = state.status(&key, wake);
        assert_eq!(status, 200);
        let reply: serde_json::Value = serde_json::from_str(&json)?;
        assert_eq!(reply["accessMs"], (8 * 3600 - 900) * 1000);
        let last = now + SESSION - Duration::from_millis(250);
        state.updated = last;
        let reply: serde_json::Value = serde_json::from_str(&state.status(&key, last).1)?;
        assert_eq!(reply["accessMs"], 250);
        assert_eq!(state.status(&key, now + SESSION).0, 401);
        let mut state = State::fresh(now)?;
        state.pair(now)?;
        let pending = state.pending.as_ref().unwrap().code.clone();
        assert!(!state.approve(&pending, Duration::MAX));
        assert!(state.pending.is_none());
        assert!(state.invite(now).is_err());
        Ok(())
    }

    #[test]
    fn agent_remote_timeout_staleness_limits() {
        let now = device_time();
        let mut state = State::fresh(now).unwrap();
        assert!(state.pair(now + INVITE).is_err());
        let mut state = State::fresh(now).unwrap();
        state.pair(now).unwrap();
        let code = state.pending.as_ref().unwrap().code.clone();
        assert!(!state.approve(&code, now + Duration::from_secs(11)));
        assert!(!state.approve(&code, now + INVITE));
        let mut state = State::fresh(now).unwrap();
        for _ in 0..LIMIT {
            state.invite = Some(now + INVITE);
            state.pair(now).unwrap();
            let code = state.pending.as_ref().unwrap().code.clone();
            assert!(state.approve(&code, now));
        }
        state.invite = Some(now + INVITE);
        assert!(state.pair(now).is_err());
        let key = state.devices[0].key.clone();
        assert_eq!(state.status(&key, now + Duration::from_secs(8)).0, 503);
        assert_eq!(state.status(&key, now + SESSION).0, 401);
        assert!(state.devices.is_empty());
    }
    // Optional browser check. Only the code read back by the isolated test
    // browser is approved. No real reports or user profiles are shared.
    #[cfg(unix)]
    #[test]
    #[ignore = "requires RMUX_TEST_CHROME and Node 24"]
    fn agent_remote_two_host_browser() -> Result<()> {
        let chrome = std::env::var_os("RMUX_TEST_CHROME").context("Set RMUX_TEST_CHROME")?;
        let dir = tempfile::tempdir()?;
        let (terminal, revision) = screen::question_fixture("question", true, dir.path());
        let stamp = terminal.question_stamp("rmux-codex", revision).unwrap();
        let target = screen::Target {
            terminal: 123,
            started: std::time::Instant::now(),
            foreground: None,
            provider: "Codex",
            location: [1, 1, 2],
        };
        let hosts = [Host::start(PathBuf::new())?, Host::start(PathBuf::new())?];
        let mut browser = std::process::Command::new("node")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../scripts/test-device-browser.mjs"
            ))
            .arg(chrome)
            .arg(dir.path())
            .args(hosts.iter().map(|host| host.port.to_string()))
            .spawn()?;
        let mut short_session = false;
        let deadline = std::time::Instant::now() + Duration::from_secs(80);
        loop {
            if let Some(status) = browser.try_wait()? {
                ensure!(status.success(), "Browser check failed");
                break;
            }
            if std::time::Instant::now() >= deadline {
                let _ = browser.kill();
                let _ = browser.wait();
                anyhow::bail!("Browser check timed out");
            }
            for (index, host) in hosts.iter().enumerate() {
                let code_path = dir.path().join(format!("code-{index}"));
                if let Ok(code) = std::fs::read_to_string(&code_path)
                    && host.approve(&code)
                {
                    std::fs::remove_file(code_path)?;
                    if index == 0 {
                        if short_session {
                            let mut state = host.lock();
                            state.until = device_time() + Duration::from_secs(6);
                            state.devices[0].expires = state.until;
                        }
                        host.allow_view(&code, target)?;
                        host.refresh_views(|_| Some(Some("Synthetic terminal text".into())));
                        host.invite_reply(&code, target, stamp)?;
                    }
                }
                let offer = dir.path().join("offer");
                if index == 1 && offer.exists() {
                    use crate::agent_tasks::{Change, Spec, change};
                    std::fs::remove_file(offer)?;
                    let (code, _, _) = host
                        .info()
                        .devices
                        .into_iter()
                        .next()
                        .context("No device")?;
                    let path = dir.path().join("tasks.json");
                    let board = change(
                        &path,
                        Change::Add(Spec {
                            review_source: None,
                            workspace: "Checkout review".into(),
                            task: "private prompt".into(),
                            directory: dir.path().into(),
                            provider: 1,
                            isolated: false,
                            split: false,
                            base: "HEAD".into(),
                            branch: String::new(),
                        }),
                    )?;
                    host.offer(&code, dispatch::Target::Task(path, board.items[0].clone()))?;
                }
                let renew = dir.path().join("renew");
                let question = dir.path().join("next-question");
                if index == 0 && (renew.exists() || question.exists()) {
                    let new_view = renew.exists();
                    std::fs::remove_file(if new_view { renew } else { question })?;
                    let (code, _, _) = host
                        .info()
                        .devices
                        .into_iter()
                        .next()
                        .context("No device")?;
                    if new_view {
                        host.allow_view(&code, target)?;
                    }
                    host.refresh_views(|_| Some(Some("Synthetic terminal text".into())));
                    host.invite_reply(&code, target, stamp)?;
                }
                host.refresh_views(|_| Some(Some("Synthetic terminal text".into())));
                if index == 0 && dir.path().join("revoke").exists() {
                    std::fs::remove_file(dir.path().join("revoke"))?;
                    for (code, _, _) in host.info().devices {
                        host.revoke(&code);
                    }
                    short_session = true;
                    host.invite();
                }
                let mut reports = vec![Report {
                    terminal: 123,
                    workspace: index + 1,
                    tab: 1,
                    pane: 2,
                    provider: ["Codex", "Claude"][index],
                    state: ["Working", "Blocked"][index],
                    progress: (index == 0).then_some(51),
                }];
                if index == 0 && dir.path().join("blocked").exists() {
                    reports[0].state = "Blocked";
                    reports[0].progress = None;
                }
                if index == 1
                    && let Ok(mode) = std::fs::read_to_string(dir.path().join("swarm"))
                {
                    let resolved = mode == "resolved";
                    if resolved {
                        reports[0].state = "Done";
                    }
                    for (i, (provider, state, progress)) in [
                        ("Codex", "Working", Some(68)),
                        ("Claude", "Quiet", None),
                        ("Codex", "Error", None),
                        ("Claude", "Done", None),
                        ("Codex", "Idle", None),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        reports.push(Report {
                            terminal: 124 + i as u64,
                            workspace: 3 + i,
                            tab: 1,
                            pane: 1,
                            provider,
                            state: if resolved && matches!(state, "Quiet" | "Error") {
                                "Done"
                            } else {
                                state
                            },
                            progress,
                        });
                    }
                }
                host.update(reports);
            }
            std::thread::sleep(Duration::from_millis(75));
        }
        ensure!(
            std::fs::read(dir.path().join("received"))?.is_empty(),
            "Unapproved terminal input"
        );
        for host in hosts {
            ensure!(host.info().devices.is_empty(), "Device still paired");
        }
        Ok(())
    }
    #[test]
    fn agent_remote_real_loopback() {
        use std::io::{Read, Write};
        let host = Host::start(PathBuf::new()).unwrap();
        let port = host.port;
        let call = |method: &str, path: &str, key: &str| {
            let mut socket = std::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            write!(socket,"{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:{port}\r\nX-Rmux: 1\r\nAuthorization: Bearer {key}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            let mut out = String::new();
            socket.read_to_string(&mut out).unwrap();
            out
        };
        let page = call("GET", "/", "");
        assert!(page.contains("Request access") && page.contains("frame-ancestors 'none'"));
        let body = call("POST", "/pair", "");
        let obj: serde_json::Value =
            serde_json::from_str(body.split_once("\r\n\r\n").unwrap().1).unwrap();
        let key = obj["key"].as_str().unwrap();
        let code = obj["code"].as_str().unwrap();
        assert!(call("POST", "/status", key).starts_with("HTTP/1.1 202"));
        assert!(host.approve(code));
        assert!(host.update(vec![Report {
            terminal: 98231,
            workspace: 1,
            tab: 1,
            pane: 2,
            provider: "Claude",
            state: "Working",
            progress: Some(51)
        }]));
        let data = call("POST", "/status", key);
        assert!(data.contains("Working") && !data.contains(key));
        host.revoke(code);
        assert!(call("POST", "/status", key).starts_with("HTTP/1.1 401"));
        host.invite();
        assert!(call("POST", "/pair", "").starts_with("HTTP/1.1 200"));
        let shared = host.state.clone();
        drop(host);
        assert!(shared.lock().unwrap().pending.is_none());
    }
}
