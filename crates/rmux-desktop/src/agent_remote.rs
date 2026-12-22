//! Window-scoped status sharing over loopback. The peer must reach this exact
//! port through a trusted tunnel. No automation, PTY or filesystem dispatch.
use anyhow::{Context, Result, ensure};
use http_body_util::Full;
use hyper::{Request, Response, body::Bytes, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use std::{
    convert::Infallible,
    net::{Ipv4Addr, TcpListener},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;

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
    pub workspace: usize,
    pub tab: usize,
    pub pane: usize,
    pub provider: &'static str,
    pub state: &'static str,
    pub progress: Option<u8>,
}
struct Grant {
    key: String,
    code: String,
    expires: Instant,
    last: Instant,
}
impl Grant {
    fn matches(&self, key: &str) -> bool {
        self.key.as_bytes().ct_eq(key.as_bytes()).into()
    }
}
struct State {
    host: String,
    until: Instant,
    invite: Option<Instant>,
    pending: Option<Grant>,
    devices: Vec<Grant>,
    reports: Vec<Report>,
    updated: Instant,
}
type Shared = Arc<Mutex<State>>;
impl State {
    fn fresh(now: Instant) -> Result<Self> {
        Ok(Self {
            host: random::<5>()?,
            until: now + SESSION,
            invite: Some(now + INVITE),
            pending: None,
            devices: vec![],
            reports: vec![],
            updated: now,
        })
    }
    fn prune(&mut self, now: Instant) {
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
    }
    fn approve(&mut self, code: &str, now: Instant) -> bool {
        self.prune(now);
        if self.devices.len() >= LIMIT
            || !self.pending.as_ref().is_some_and(|p| {
                p.code == code && now.duration_since(p.last) < Duration::from_secs(10)
            })
        {
            return false;
        }
        let mut grant = self.pending.take().unwrap();
        grant.expires = self.until;
        self.devices.push(grant);
        true
    }
    fn pair(&mut self, now: Instant) -> Result<String> {
        self.prune(now);
        let expires = self.invite.context("Pairing closed")?;
        ensure!(self.pending.is_none() && self.devices.len() < LIMIT, "Busy");
        let code = random::<4>()?.to_uppercase();
        ensure!(!self.devices.iter().any(|g| g.code == code), "Retry");
        let key = random::<32>()?;
        let json = serde_json::json!({"key":key,"code":code,"host":self.host}).to_string();
        self.invite = None;
        self.pending = Some(Grant {
            code,
            key,
            expires,
            last: now,
        });
        Ok(json)
    }
    fn status(&mut self, key: &str, now: Instant) -> (u16, String) {
        self.prune(now);
        if let Some(p) = &mut self.pending
            && p.matches(key)
        {
            p.last = now;
            return (202, String::new());
        }
        let Some(peer) = self.devices.iter_mut().find(|p| p.matches(key)) else {
            return (401, String::new());
        };
        if now.duration_since(self.updated) > Duration::from_secs(6) {
            return (503, String::new());
        }
        peer.last = now;
        (
            200,
            serde_json::json!({"host":self.host,"reports":self.reports}).to_string(),
        )
    }
}
pub struct Host {
    pub profile: PathBuf,
    pub port: u16,
    state: Shared,
    stop: async_channel::Sender<()>,
    pub task: Option<gpui::Task<()>>,
}
pub struct Info {
    pub host: String,
    pub minutes: u64,
    pub inviting: bool,
    pub pending: Option<String>,
    pub devices: Vec<(String, bool)>,
}
impl Host {
    pub fn start(profile: PathBuf) -> Result<Self> {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        socket.set_nonblocking(true)?;
        let port = socket.local_addr()?.port();
        let state = Arc::new(Mutex::new(State::fresh(Instant::now())?));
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
                        let _ = tokio::time::timeout(SESSION, serve(listener, port, server)).await;
                    },
                ));
            })?;
        Ok(Self {
            profile,
            port,
            state,
            stop,
            task: None,
        })
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }
    pub fn update(&self, reports: Vec<Report>) -> bool {
        let mut state = self.lock();
        let now = Instant::now();
        state.prune(now);
        if self.stop.is_closed()
            || now >= state.until
            || (state.devices.is_empty() && state.pending.is_none() && state.invite.is_none())
        {
            return false;
        }
        state.reports = reports;
        state.updated = now;
        true
    }
    pub fn info(&self) -> Info {
        let mut state = self.lock();
        let now = Instant::now();
        state.prune(now);
        Info {
            host: state.host.clone(),
            minutes: state
                .until
                .saturating_duration_since(now)
                .as_secs()
                .div_ceil(60),
            inviting: state.invite.is_some(),
            pending: state.pending.as_ref().map(|p| p.code.clone()),
            devices: state
                .devices
                .iter()
                .map(|g| {
                    (
                        g.code.clone(),
                        now.duration_since(g.last) < Duration::from_secs(10),
                    )
                })
                .collect(),
        }
    }
    pub fn invite(&self) {
        let mut state = self.lock();
        let now = Instant::now();
        state.prune(now);
        if state.pending.is_none() && state.devices.len() < LIMIT && now < state.until {
            state.invite = Some(now + INVITE)
        }
    }
    pub fn approve(&self, code: &str) -> bool {
        self.lock().approve(code, Instant::now())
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
        state.until = Instant::now();
        state.prune(Instant::now());
        self.stop.close();
    }
}
async fn serve(listener: tokio::net::TcpListener, port: u16, state: Shared) {
    let mut jobs = tokio::task::JoinSet::new();
    while let Ok((stream, addr)) = listener.accept().await {
        while jobs.try_join_next().is_some() {}
        if !addr.ip().is_loopback() || jobs.len() >= 16 {
            continue;
        }
        let state = state.clone();
        jobs.spawn(async move {
            let service = service_fn(move |req| {
                std::future::ready(Ok::<_, Infallible>(route(req, port, &state)))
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
      .header("Content-Security-Policy","default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'")
      .header("Referrer-Policy","no-referrer").header("Cross-Origin-Resource-Policy","same-origin")
      .header("Cross-Origin-Opener-Policy","same-origin").header("X-Content-Type-Options","nosniff")
      .body(Full::new(body.into())).unwrap()
}
fn route<B>(req: Request<B>, port: u16, shared: &Shared) -> Reply {
    let host = format!("127.0.0.1:{port}");
    let header = |key: &str| {
        let mut values = req.headers().get_all(key).iter();
        let value = values.next()?.to_str().ok()?;
        values.next().is_none().then_some(value)
    };
    let deny = || respond(403, "text/plain", "Denied");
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
        || header("origin") != Some(format!("http://{host}").as_str())
        || header("x-rmux") != Some("1")
    {
        return deny();
    }
    let Ok(mut state) = shared.lock() else {
        return deny();
    };
    let now = Instant::now();
    if path == "/pair" {
        return match state.pair(now) {
            Ok(data) => respond(200, "application/json", data),
            Err(_) => deny(),
        };
    }
    let Some(key) = header("authorization").and_then(|s| s.strip_prefix("Bearer ")) else {
        return deny();
    };
    match path {
        "/status" => {
            let (code, data) = state.status(key, now);
            respond(code, "application/json", data)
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
    fn post(path: &str, key: &str) -> Request<()> {
        Request::post(path)
            .header("Host", "127.0.0.1:4593")
            .header("Origin", "http://127.0.0.1:4593")
            .header("X-Rmux", "1")
            .header("Authorization", format!("Bearer {key}"))
            .body(())
            .unwrap()
    }
    #[test]
    fn agent_remote_local_mode_rejects_tailnet_proxy() {
        let shared = Arc::new(Mutex::new(State::fresh(Instant::now()).unwrap()));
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
        let now = Instant::now();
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
        assert!(!shared.lock().unwrap().approve("wrong", Instant::now()));
        assert!(shared.lock().unwrap().approve(&code, Instant::now()));
        assert_eq!(request(post("/status", &code)), 401);
        assert_eq!(request(post("/status", &key)), 200);
        for path in ["/launch", "/input", "/rpc", "/admin"] {
            assert_eq!(request(post(path, &key)), 403);
        }
        assert_eq!(request(post("/disconnect", &key)), 204);
        assert_eq!(request(post("/status", &key)), 401);
    }
    #[test]
    fn agent_remote_timeout_staleness_limits() {
        let now = Instant::now();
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
