//! Web Push without payloads. Only the browser's push service receives an
//! empty POST. Device credentials and agent reports never leave the dashboard.
use super::{DeviceTime, Report, Shared, device_time};
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use http_body_util::Empty;
use hyper::{Request, Uri, body::Bytes};
use ring::{
    rand::SystemRandom,
    signature::{ECDSA_P256_SHA256_FIXED_SIGNING as ES256, EcdsaKeyPair, KeyPair},
};
use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub(super) struct Alerts {
    signer: Arc<EcdsaKeyPair>,
    public: String,
    endpoint: Option<Arc<Uri>>,
    due: bool,
    last: Option<DeviceTime>,
    failed: bool,
}

impl Alerts {
    pub fn new() -> Result<Self> {
        let rng = SystemRandom::new();
        let der = EcdsaKeyPair::generate_pkcs8(&ES256, &rng)
            .map_err(|_| anyhow::anyhow!("Key unavailable"))?;
        let signer = EcdsaKeyPair::from_pkcs8(&ES256, der.as_ref(), &rng)
            .map_err(|_| anyhow::anyhow!("Key unavailable"))?;
        Ok(Self {
            public: B64.encode(signer.public_key().as_ref()),
            signer: Arc::new(signer),
            endpoint: None,
            due: false,
            last: None,
            failed: false,
        })
    }
    pub fn label(&self) -> &'static str {
        if self.failed {
            "Delivery failed"
        } else if self.endpoint.is_some() {
            "Alerts on"
        } else {
            "Awaiting phone"
        }
    }
    pub fn status(&self) -> serde_json::Value {
        serde_json::json!({"public":self.public,"active":self.endpoint.is_some(),"failed":self.failed})
    }
    // Each desktop approval has a new public key, even on the same device.
    pub fn matches_grant(&self, ticket: Option<&str>) -> bool {
        ticket == Some(self.public.as_str())
    }
    pub fn subscribe(&mut self, value: &str) -> Result<()> {
        let uri = endpoint(value)?;
        ensure!(
            self.endpoint
                .as_deref()
                .is_none_or(|existing| existing == &uri)
        );
        // Retries keep the same subscription. A mute followed by a new
        // opt-in gets a distinct identity even if the browser reuses its URL.
        self.endpoint.get_or_insert_with(|| Arc::new(uri));
        self.failed = false;
        Ok(())
    }
    pub fn unsubscribe(&mut self) {
        self.endpoint = None;
        self.due = false;
        self.failed = false;
    }
}

// Strict provider and path allowlist. Never follow redirects or connect to
// an arbitrary address supplied by a paired browser.
fn endpoint(value: &str) -> Result<Uri> {
    ensure!(value.len() <= 2048);
    let token = [
        "https://fcm.googleapis.com/fcm/send/",
        "https://updates.push.services.mozilla.com/wpush/v2/",
        "https://web.push.apple.com/",
    ]
    .iter()
    .find_map(|prefix| value.strip_prefix(prefix))
    .ok_or_else(|| anyhow::anyhow!("Unsupported service"))?;
    ensure!(
        token.len() >= 16
            && token
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_:=".contains(&c))
    );
    Ok(value.parse()?)
}
pub(super) fn attention(old: &[Report], new: &[Report]) -> bool {
    new.iter().any(|r| {
        matches!(r.state, "Blocked" | "Error" | "Quiet")
            && !old
                .iter()
                .any(|p| p.terminal == r.terminal && p.provider == r.provider && p.state == r.state)
    })
}

struct Delivery {
    signer: Arc<EcdsaKeyPair>,
    uri: Arc<Uri>,
}
impl Delivery {
    fn request(&self) -> Result<Request<Empty<Bytes>>> {
        // RFC 8292 VAPID, a fresh per-grant key and a short-lived signature.
        let audience = format!("https://{}", self.uri.authority().unwrap());
        let claims = serde_json::json!({"aud":audience,"sub":"https://rmux.app/","exp":SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs()+300});
        let signed = format!(
            "{}.{}",
            B64.encode(br#"{"typ":"JWT","alg":"ES256"}"#),
            B64.encode(claims.to_string())
        );
        let sig = self
            .signer
            .sign(&SystemRandom::new(), signed.as_bytes())
            .map_err(|_| anyhow::anyhow!("Cannot sign push"))?;
        let auth = format!(
            "vapid t={signed}.{}, k={}",
            B64.encode(sig.as_ref()),
            B64.encode(self.signer.public_key().as_ref())
        );
        Ok(Request::post(self.uri.as_ref().clone())
            .header("Authorization", auth)
            .header("TTL", "60")
            .header("Urgency", "normal")
            .header("Content-Length", "0")
            .body(Empty::new())?)
    }
    fn belongs_to(&self, alerts: &Alerts) -> bool {
        Arc::ptr_eq(&alerts.signer, &self.signer)
            && alerts
                .endpoint
                .as_ref()
                .is_some_and(|uri| Arc::ptr_eq(uri, &self.uri))
    }
    fn current(&self, s: &super::State, now: DeviceTime) -> bool {
        s.until > now
            && now.saturating_sub(s.updated) <= Duration::from_secs(6)
            && s.devices
                .iter()
                .any(|d| d.expires > now && d.alerts.as_ref().is_some_and(|a| self.belongs_to(a)))
    }
    async fn send(&self, state: &Shared) -> Result<()> {
        let https = tokio::task::spawn_blocking(|| {
            hyper_rustls::HttpsConnectorBuilder::new()
                .with_native_roots()
                .map(|b| b.https_only().enable_http1().enable_http2().build())
        })
        .await??;
        let client =
            hyper_util::client::legacy::Client::builder(hyper_util::rt::TokioExecutor::new())
                .build(https);
        ensure!(self.current(&state.lock().unwrap(), device_time()));
        let response = client.request(self.request()?).await?;
        ensure!(response.status().is_success());
        Ok(())
    }
}
pub(super) fn schedule(s: &mut super::State, new: &[Report]) {
    if s.devices.iter().any(|d| d.alerts.is_some()) && attention(&s.reports, new) {
        for a in s.devices.iter_mut().filter_map(|d| d.alerts.as_mut()) {
            a.due = a.endpoint.is_some();
        }
    }
}
fn next(s: &mut super::State, now: DeviceTime) -> Option<Delivery> {
    s.prune(now);
    if now.saturating_sub(s.updated) > Duration::from_secs(6) {
        return None;
    }
    for a in s.devices.iter_mut().filter_map(|d| d.alerts.as_mut()) {
        if !a.due
            || a.last
                .is_some_and(|t| now.saturating_sub(t) < Duration::from_secs(30))
        {
            continue;
        }
        a.due = false;
        if !attention(&[], &s.reports) {
            continue;
        }
        a.last = Some(now);
        return Some(Delivery {
            signer: a.signer.clone(),
            uri: a.endpoint.clone()?,
        });
    }
    None
}
pub(super) async fn worker(state: Shared) {
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let delivery = next(&mut state.lock().unwrap(), device_time());
        if let Some(job) = delivery {
            let sent = matches!(
                tokio::time::timeout(Duration::from_secs(6), job.send(&state)).await,
                Ok(Ok(()))
            );
            if !sent {
                let mut s = state.lock().unwrap();
                for a in s.devices.iter_mut().filter_map(|d| d.alerts.as_mut()) {
                    if job.belongs_to(a) {
                        a.unsubscribe();
                        a.failed = true;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{State, Tail, route};
    use super::*;
    use std::sync::Mutex;
    const ENDPOINT: &str = "https://fcm.googleapis.com/fcm/send/abcdefghijklmnopqrstuv";
    #[test]
    fn agent_remote_alert_provider_boundaries() {
        for s in [
            "http://fcm.googleapis.com/fcm/send/abcdefghijklmnopqrstuv",
            "https://web.push.apple.com.evil.invalid/abcdefghijklmnopqrstuv",
            "https://127.0.0.1/private",
            "https://web.push.apple.com/abcdefghijklmnop/../admin",
            "https://web.push.apple.com/abcdefghijklmnop?bad",
            "https://fcm.googleapis.com/fcm/send/short",
            "https://web.push.apple.com/@evil.invalid/abcdefghijklmnopqrstuv",
        ] {
            assert!(endpoint(s).is_err());
        }
        assert!(
            endpoint("https://updates.push.services.mozilla.com/wpush/v2/abcdefghijklmnop==")
                .is_ok()
        );
        assert!(endpoint("https://web.push.apple.com/abcdefghijklmnop").is_ok());
    }
    fn report(state: &'static str) -> Report {
        Report {
            terminal: 12345,
            workspace: 1,
            tab: 2,
            pane: 3,
            provider: "Claude",
            state,
            progress: None,
        }
    }
    #[test]
    fn agent_remote_alert_consent_dedup_and_revocation() {
        let now = device_time();
        let mut s = State::fresh(now).unwrap();
        s.tail = Some(Tail {
            authority: "demo.example.ts.net:4593".into(),
            ticket: None,
        });
        s.invite(now).unwrap();
        let secret = s.tail.as_ref().unwrap().ticket.as_ref().unwrap().0.clone();
        s.claim(&secret, now).unwrap();
        let key = s.pending.as_ref().unwrap().key.clone();
        assert_eq!(s.status(&key, now).0, 200);
        let shared = Arc::new(Mutex::new(s));
        let grant = Alerts::new().unwrap();
        let ticket = grant.public.clone();
        let send_with = |path: &str, bearer: &str, ticket: &str| {
            let req = Request::post(path)
                .header("host", "demo.example.ts.net:4593")
                .header("origin", "https://demo.example.ts.net:4593")
                .header("x-rmux", "1")
                .header("authorization", format!("Bearer {bearer}"))
                .header("x-rmux-push", ENDPOINT)
                .header("x-rmux-ticket", ticket)
                .body(())
                .unwrap();
            route(req, 4593, &shared).status().as_u16()
        };
        let send = |path: &str, bearer: &str| send_with(path, bearer, &ticket);
        assert_eq!(send("/alerts", &key), 403);
        assert!(!grant.matches_grant(None));
        shared.lock().unwrap().devices[0].alerts = Some(grant);
        assert_eq!(send_with("/alerts", &key, "stale"), 403);
        assert_eq!(send("/alerts", "unpaired"), 403);
        assert_eq!(send("/alerts", &key), 204);
        let mut s = shared.lock().unwrap();
        let update = |s: &mut State, name| {
            let batch = vec![report(name)];
            schedule(s, &batch);
            s.reports = batch;
        };
        update(&mut s, "Working");
        assert!(next(&mut s, now).is_none());
        update(&mut s, "Blocked");
        let job = next(&mut s, now).unwrap();
        assert!(job.current(&s, now));
        let req = job.request().unwrap();
        assert_eq!(req.headers()["Content-Length"], "0");
        assert_eq!(req.headers()["TTL"], "60");
        let auth = req.headers()["authorization"].to_str().unwrap();
        let (jwt, public) = auth
            .strip_prefix("vapid t=")
            .unwrap()
            .split_once(", k=")
            .unwrap();
        let (signed, sig) = jwt.rsplit_once('.').unwrap();
        ring::signature::UnparsedPublicKey::new(
            &ring::signature::ECDSA_P256_SHA256_FIXED,
            B64.decode(public).unwrap(),
        )
        .verify(signed.as_bytes(), &B64.decode(sig).unwrap())
        .unwrap();
        let json: serde_json::Value =
            serde_json::from_slice(&B64.decode(signed.split_once('.').unwrap().1).unwrap())
                .unwrap();
        assert_eq!(json["aud"], "https://fcm.googleapis.com");
        assert_eq!(json.as_object().unwrap().len(), 3);
        assert!(!s.status(&key, now).1.contains(ENDPOINT));
        update(&mut s, "Blocked");
        assert!(!s.devices[0].alerts.as_ref().unwrap().due);
        update(&mut s, "Quiet");
        assert!(next(&mut s, now).is_none());
        let later = now + Duration::from_secs(31);
        s.updated = later;
        assert!(next(&mut s, later).is_some());
        drop(s);
        assert_eq!(send("/mute", &key), 204);
        assert!(!job.current(&shared.lock().unwrap(), later));
        assert_eq!(send("/alerts", &key), 204);
        {
            let state = shared.lock().unwrap();
            assert!(!job.current(&state, later));
            assert!(!job.belongs_to(state.devices[0].alerts.as_ref().unwrap()));
        }
        let replacement = Alerts::new().unwrap();
        let current = replacement.public.clone();
        shared.lock().unwrap().devices[0].alerts = Some(replacement);
        assert_eq!(send("/alerts", &key), 403);
        assert_eq!(send_with("/alerts", &key, &current), 204);
        assert_eq!(send("/mute", &key), 403);
        assert!(
            shared.lock().unwrap().devices[0]
                .alerts
                .as_ref()
                .unwrap()
                .endpoint
                .is_some()
        );
        assert_eq!(send_with("/mute", &key, &current), 204);
        assert_eq!(send("/disconnect", &key), 204);
        assert_eq!(send("/alerts", &key), 403);
    }
}
