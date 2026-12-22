//! Numeric, launch-local usage. No transcript access or archive writes.
use crate::Preferences;
use anyhow::Result;
use rmux_protocol::{USAGE_CLAUDE, USAGE_CODEX, UsagePacket};
use std::{
    ffi::OsString,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub fn allowed(cx: &gpui::App) -> bool {
    let permitted = |p: &Preferences| p.agents_enabled && !p.agents_privacy;
    cfg!(unix)
        && permitted(cx.global::<Preferences>())
        && cx
            .try_global::<crate::preferences::AppearanceBaseline>()
            .is_some_and(|b| permitted(&b.0))
}

/// A sleeping computer ages the displayed report but cannot make progress.
/// Only the awake clock participates in quiet-alert decisions.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ReportTime {
    pub awake: Instant,
    elapsed: Option<Duration>,
}
impl ReportTime {
    pub fn now() -> Self {
        Self {
            awake: Instant::now(),
            elapsed: crate::continuous_clock::continuous(),
        }
    }
    pub fn age(self) -> Age {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        return self.age_at(crate::continuous_clock::continuous());
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        Age(Some(self.awake.elapsed().as_secs() / 60))
    }
    fn age_at(self, now: Option<Duration>) -> Age {
        Age(self
            .elapsed
            .zip(now)
            .and_then(|(then, now)| now.checked_sub(then))
            .map(|d| d.as_secs() / 60))
    }
    #[cfg(test)]
    pub fn after_sleep(seconds: u64) -> Self {
        let mut t = Self::now();
        t.elapsed = t
            .elapsed
            .and_then(|v| v.checked_sub(Duration::from_secs(seconds)));
        t
    }
    #[cfg(test)]
    pub fn ago(seconds: u64) -> Self {
        let mut t = Self::after_sleep(seconds);
        t.awake -= Duration::from_secs(seconds);
        t
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Age(Option<u64>);
impl Age {
    pub fn label(self) -> String {
        match self.0 {
            None => "Age unknown".into(),
            Some(0) => "<1m ago".into(),
            Some(n) => format!("{n}m ago"),
        }
    }
    pub fn uncertain(self) -> bool {
        self.0.is_none()
    }
    pub fn stale(self) -> bool {
        self.0.is_none_or(|minutes| minutes >= 2)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Reading {
    pub packet: UsagePacket,
    pub received: Age,
    pub requests: u64,
}
impl Reading {
    pub fn age(self) -> String {
        if self.received.stale() && !self.received.uncertain() {
            format!("Stale · {}", self.received.label())
        } else {
            self.received.label()
        }
    }
    pub fn has_data(self) -> bool {
        let (_, input, output, used, limit, cost) = self.packet;
        self.requests > 0
            || [input, output, used, limit, cost]
                .iter()
                .any(Option::is_some)
    }
    pub fn warning(self) -> bool {
        (self.has_data() && self.received.stale()) || self.packet.3.is_some_and(|p| p >= 9000)
    }
    pub fn lines(self) -> (String, String) {
        let (provider, input, output, used, limit, cost) = self.packet;
        let source = if provider == USAGE_CODEX {
            "Codex · latest model request"
        } else {
            "Claude Code · latest context"
        };
        if !self.has_data() {
            return (
                format!("{source} · No data"),
                if provider == USAGE_CODEX {
                    "Check the PostModelRequest hook."
                } else {
                    "Waiting for status line data."
                }
                .into(),
            );
        }
        let count = |v: Option<u64>| v.map_or("—".to_owned(), |n| n.to_string());
        let age = self.age();
        let percent = used.map_or("—".into(), rmux_protocol::usage_percent);
        let cost = cost.map_or("Cost unavailable".into(), |v| {
            format!("Est. {} session", rmux_protocol::usage_usd(v))
        });
        let capacity = limit.map_or(String::new(), |v| format!(" of {v}"));
        let tokens = format!("{} in · {} out", count(input), count(output));
        let compact = if provider == USAGE_CODEX {
            if input.is_none() && output.is_none() {
                format!("Request · Tokens unavailable")
            } else {
                format!("Request tokens · {tokens}")
            }
        } else {
            format!("Context {percent} · {cost}")
        };
        // Keep the warning visible even when a narrow card truncates the metrics.
        let compact = if self.received.stale() {
            format!("{age} · {compact}")
        } else {
            format!("{compact} · {age}")
        };
        let detail = if provider == USAGE_CODEX {
            let reports = if self.requests == 1 {
                "1 request report".into()
            } else {
                format!("{} request reports", self.requests)
            };
            format!("Codex · {reports} · Context unavailable · {cost}")
        } else {
            format!("{source}{capacity} · Tokens · {tokens}")
        };
        (compact, detail)
    }
}

struct Sample {
    requests: u64,
    received: ReportTime,
    changed: Option<Instant>,
    packet: UsagePacket,
    observed: [Option<u64>; 4],
}
impl Sample {
    fn receive(last: &mut Option<Self>, provider: u8, bytes: &[u8], received: ReportTime) {
        let empty = (USAGE_CODEX, None, None, None, None, None);
        let packet = if bytes == rmux_protocol::CODEX_UNMETERED_REQUEST && provider == USAGE_CODEX {
            empty
        } else {
            let Ok(packet) = serde_json::from_slice::<UsagePacket>(bytes) else {
                return;
            };
            if packet.0 != provider || !rmux_protocol::valid_usage(&packet) {
                return;
            }
            if packet == empty {
                // SessionStart has no model response and must not clear a quiet alert.
                *last = None;
                return;
            }
            packet
        };
        *last = Some(Self::record(last.as_ref(), packet, received));
    }

    fn record(last: Option<&Self>, packet: UsagePacket, received: ReportTime) -> Self {
        // Codex sends one event per completed request, even when token
        // counts are unavailable. Claude redraws its status line repeatedly.
        // A missing field, a capacity change or the return of the same
        // number after a partial report is not evidence of progress.
        let mut observed = last.map_or([None; 4], |s| s.observed);
        let mut progress = packet.0 == USAGE_CODEX;
        for (previous, current) in observed
            .iter_mut()
            .zip([packet.1, packet.2, packet.3, packet.5])
        {
            if current.is_some() && *previous != current {
                progress = true;
                *previous = current;
            }
        }
        let changed = if progress {
            Some(received.awake)
        } else {
            last.and_then(|s| s.changed)
        };
        let requests = if packet.0 == USAGE_CODEX {
            last.map_or(1, |s| s.requests.saturating_add(1))
        } else {
            0
        };
        Self {
            requests,
            received,
            changed,
            packet,
            observed,
        }
    }
}
pub struct Monitor {
    provider: u8,
    latest: Arc<Mutex<Option<Sample>>>,
    #[cfg(unix)]
    _reader: gpui::Task<()>,
}
impl Monitor {
    #[cfg(unix)]
    pub fn bind(
        provider: usize,
        env: &mut Vec<(OsString, OsString)>,
        executor: &gpui::BackgroundExecutor,
    ) -> Result<Self> {
        use std::os::unix::{fs::PermissionsExt, net::UnixDatagram};
        let provider = match provider {
            0 => USAGE_CODEX,
            1 => USAGE_CLAUDE,
            _ => anyhow::bail!("Unknown usage source"),
        };
        let dir = tempfile::Builder::new()
            .prefix(rmux_protocol::USAGE_PREFIX)
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")?;
        let path = dir.path().join("u");
        let socket = async_io::Async::new(UnixDatagram::bind(&path)?)?;
        env.push((rmux_protocol::USAGE_CHANNEL.into(), path.into_os_string()));
        let latest = Arc::new(Mutex::new(None::<Sample>));
        let writer = latest.clone();
        let reader = executor.spawn(async move {
            let _dir = dir;
            let mut bytes = [0; 256];
            while let Ok(n) = socket.recv(&mut bytes).await {
                if n < bytes.len() {
                    let mut latest = writer.lock().unwrap_or_else(|e| e.into_inner());
                    Sample::receive(&mut latest, provider, &bytes[..n], ReportTime::now());
                }
                futures_lite::future::yield_now().await;
            }
        });
        Ok(Self {
            provider,
            latest,
            _reader: reader,
        })
    }
    #[cfg(not(unix))]
    pub fn bind(
        _: usize,
        _: &mut Vec<(OsString, OsString)>,
        _: &gpui::BackgroundExecutor,
    ) -> Result<Self> {
        anyhow::bail!("Usage reporting requires Unix")
    }
    #[cfg(all(test, unix, feature = "ui-tests"))]
    pub(crate) fn test_sample(&self, packet: UsagePacket, seconds: u64) {
        let received = ReportTime::after_sleep(seconds);
        *self.latest.lock().unwrap() = Some(Sample::record(None, packet, received));
    }
    fn matches(&self, id: &str) -> bool {
        matches!(
            (self.provider, id),
            (USAGE_CODEX, "rmux-codex") | (USAGE_CLAUDE, "rmux-claude")
        )
    }
    pub(super) fn last_activity(&self, id: &str) -> Option<Instant> {
        if !self.matches(id) {
            return None;
        }
        self.latest
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()?
            .changed
    }
    pub fn dashboard_reading(&self, id: &str, app: &str) -> Option<Reading> {
        // Native Codex can report status without inheriting our hooks. Show
        // the missing data without attaching a previous turn's measurements.
        if self.provider == USAGE_CODEX && id.is_empty() && app == "codex" {
            return Some(Reading {
                packet: (USAGE_CODEX, None, None, None, None, None),
                received: Age(None),
                requests: 0,
            });
        }
        self.reading(id)
    }
    fn reading(&self, id: &str) -> Option<Reading> {
        if !self.matches(id) {
            return None;
        }
        let (received, packet, requests) = self
            .latest
            .try_lock()
            .ok()?
            .as_ref()
            .map(|s| (s.received.age(), s.packet, s.requests))
            .unwrap_or((Age(None), (self.provider, None, None, None, None, None), 0));
        Some(Reading {
            received,
            packet,
            requests,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_usage_suspend_and_clock_failure() {
        let start = Duration::from_secs(100);
        let report = ReportTime {
            awake: Instant::now(),
            elapsed: Some(start),
        };
        let sample = Sample::record(
            None,
            (USAGE_CLAUDE, None, None, Some(4300), None, Some(125000)),
            report,
        );
        let reading = |at| Reading {
            packet: sample.packet,
            received: sample.received.age_at(at),
            requests: 0,
        };
        assert!(!reading(Some(start + Duration::from_secs(119))).warning());
        let after_sleep = reading(Some(start + Duration::from_secs(900)));
        assert!(
            after_sleep
                .lines()
                .0
                .starts_with("Stale · 15m ago · Context 43.0%")
        );
        assert!(after_sleep.warning());
        assert_eq!(sample.changed, Some(report.awake));
        for at in [None, Some(Duration::ZERO)] {
            let unknown = reading(at);
            assert!(unknown.warning() && unknown.lines().0.starts_with("Age unknown"));
        }
        assert!(
            ReportTime {
                elapsed: None,
                ..report
            }
            .age_at(Some(start))
            .uncertain()
        );
    }

    #[test]
    fn agent_usage_progress_ignores_redraws_and_missing_fields() {
        let now = ReportTime::ago(90);
        let later = ReportTime::now();
        let empty = (USAGE_CLAUDE, None, None, None, None, None);
        let capacity = (USAGE_CLAUDE, None, None, None, Some(200000), None);
        let data = (
            USAGE_CLAUDE,
            Some(30),
            Some(10),
            Some(4500),
            Some(200000),
            Some(100),
        );
        let mut s = Sample::record(None, empty, now);
        s = Sample::record(Some(&s), capacity, now);
        assert_eq!(s.changed, None);
        s = Sample::record(Some(&s), data, now);
        for packet in [data, empty, capacity, data] {
            s = Sample::record(Some(&s), packet, later);
            assert_eq!(s.received.awake, later.awake);
            assert_eq!(s.changed, Some(now.awake));
        }
        let mut next = data;
        next.2 = Some(20);
        assert_eq!(
            Sample::record(Some(&s), next, later).changed,
            Some(later.awake)
        );
        let request = (USAGE_CODEX, None, None, None, None, None);
        let first = Sample::record(None, request, now);
        assert_eq!(
            Sample::record(Some(&first), request, later).changed,
            Some(later.awake)
        );
    }

    #[test]
    fn agent_usage_labels_distinguish_scope_staleness_and_missing_values() {
        let mut reading = Reading {
            packet: (
                USAGE_CLAUDE,
                None,
                Some(0),
                Some(8999),
                Some(200000),
                Some(125000),
            ),
            received: Age(Some(1)),
            requests: 0,
        };
        assert!(!reading.warning());
        assert!(reading.lines().0.contains("89.99%"));
        let (summary, detail) = reading.lines();
        assert!(summary.contains("USD 0.1250 session"));
        assert!(detail.contains("— in · 0 out"));
        reading.packet.3 = Some(9000);
        assert!(reading.warning());
        reading.packet = (USAGE_CODEX, Some(25), Some(12), None, None, None);
        reading.requests = 1;
        reading.received = Age(Some(2));
        assert!(reading.warning());
        assert!(reading.lines().0.contains("Stale"));
        assert!(reading.lines().1.contains("Cost unavailable"));
    }

    #[cfg(all(unix, feature = "ui-tests"))]
    #[gpui::test]
    fn agent_usage_isolated_launch_receiver(cx: &mut gpui::TestAppContext) {
        use std::os::unix::net::UnixDatagram;
        let executor = cx.update(|cx| cx.background_executor().clone());
        let mut env = vec![];
        let monitor = Monitor::bind(0, &mut env, &executor).unwrap();
        let path = std::path::Path::new(&env[0].1);
        assert!(monitor.reading("rmux-claude").is_none());
        let read = || monitor.reading("rmux-codex").unwrap();
        assert!(read().lines().0.contains("No data"));
        let tx = UnixDatagram::unbound().unwrap();
        for payload in ["bad", "[1,25,2,null,null,null]", "[0,25,2,9999,null,null]"] {
            tx.send_to(payload.as_bytes(), path).unwrap();
        }
        cx.run_until_parked();
        assert_eq!(read().packet.1, None);
        let events = tempfile::tempdir().unwrap();
        let mut deliver = |verb: &str, body: &[u8], fallback: &[u8], expected: u64| {
            if let Some(client) = std::env::var_os("RMUX_TEST_USAGE_CLIENT") {
                use std::{
                    io::Write,
                    process::{Command, Stdio},
                };
                let mut child = Command::new(client)
                    .envs(env.clone())
                    .env("RMUX_CODEX_EVENTS", events.path())
                    .env_remove(rmux_protocol::RESUME_CHANNEL)
                    .arg(verb)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap();
                child.stdin.take().unwrap().write_all(body).unwrap();
                let result = child.wait_with_output().unwrap();
                assert!(
                    result.status.success() && result.stdout.is_empty() && result.stderr.is_empty()
                );
            } else {
                tx.send_to(fallback, path).unwrap();
            }
            for _ in 0..100 {
                cx.run_until_parked();
                if read().requests == expected {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            assert_eq!(read().requests, expected);
        };
        deliver("codex-usage", br#"{"hook_event_name":"PostModelRequest","status":"completed","token_usage":{"input_tokens":100,"output_tokens":8},"transcript_path":"PRIVATE"}"#, b"[0,100,8,null,null,null]", 1);
        assert_eq!(read().packet, (0, Some(100), Some(8), None, None, None));
        assert!(monitor.last_activity("rmux-codex").is_some());
        assert!(monitor.last_activity("rmux-claude").is_none());
        deliver(
            "codex-usage",
            br#"{"hook_event_name":"PostModelRequest","status":"completed"}"#,
            rmux_protocol::CODEX_UNMETERED_REQUEST,
            2,
        );
        assert_eq!(read().packet.1, None);
        assert!(read().lines().0.contains("Tokens unavailable"));
        assert!(read().lines().1.contains("2 request reports"));
        deliver(
            "codex-hook",
            br#"{"hook_event_name":"SessionStart","session_id":"fixture"}"#,
            b"[0,null,null,null,null,null]",
            0,
        );
        assert!(!read().has_data());
        assert!(monitor.last_activity("rmux-codex").is_none());
        drop(monitor);
        cx.run_until_parked();
        assert!(!path.exists());
    }
}
