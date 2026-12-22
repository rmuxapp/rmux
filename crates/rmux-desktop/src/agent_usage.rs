//! Numeric, launch-local usage. No transcript access or archive writes.
use crate::Preferences;
use anyhow::Result;
use rmux_protocol::{USAGE_CLAUDE, USAGE_CODEX, UsagePacket};
use std::{
    ffi::OsString,
    sync::{Arc, Mutex},
    time::Instant,
};

pub fn allowed(cx: &gpui::App) -> bool {
    let permitted = |p: &Preferences| p.agents_enabled && !p.agents_privacy;
    cfg!(unix)
        && permitted(cx.global::<Preferences>())
        && cx
            .try_global::<crate::preferences::AppearanceBaseline>()
            .is_some_and(|b| permitted(&b.0))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Reading {
    pub packet: UsagePacket,
    pub age_minutes: u64,
}
impl Reading {
    pub fn age(self) -> String {
        match self.age_minutes {
            0 => "<1m ago".into(),
            1 => "1m ago".into(),
            n => format!("Stale · {n}m ago"),
        }
    }
    pub fn has_data(self) -> bool {
        let (_, input, output, used, limit, cost) = self.packet;
        [input, output, used, limit, cost]
            .iter()
            .any(Option::is_some)
    }
    pub fn warning(self) -> bool {
        self.age_minutes >= 2 || self.packet.3.is_some_and(|p| p >= 9000)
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
        let percent = used.map_or("—".into(), |v| format!("{:.1}%", v as f64 / 100.));
        let cost = cost.map_or("Cost unavailable".into(), |v| {
            format!("Est. USD {:.4} session", v as f64 / 1_000_000.)
        });
        let capacity = limit.map_or(String::new(), |v| format!(" of {v}"));
        let tokens = format!("{} in · {} out", count(input), count(output));
        let compact = if provider == USAGE_CODEX {
            format!("Request · {tokens} · {age}")
        } else {
            format!("Context {percent} · {cost} · {age}")
        };
        let detail = if provider == USAGE_CODEX {
            format!("{source} · Tokens · Context unavailable · {cost}")
        } else {
            format!("{source}{capacity} · Tokens · {tokens}")
        };
        (compact, detail)
    }
}

struct Sample {
    received: Instant,
    changed: Option<Instant>,
    packet: UsagePacket,
    observed: [Option<u64>; 4],
}
impl Sample {
    fn record(last: Option<&Self>, packet: UsagePacket, received: Instant) -> Self {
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
            Some(received)
        } else {
            last.and_then(|s| s.changed)
        };
        Self {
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
                if n < bytes.len()
                    && let Ok(packet) = serde_json::from_slice::<UsagePacket>(&bytes[..n])
                    && packet.0 == provider
                    && rmux_protocol::valid_usage(&packet)
                {
                    let mut latest = writer.lock().unwrap_or_else(|e| e.into_inner());
                    *latest = Some(Sample::record(latest.as_ref(), packet, Instant::now()));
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
    pub fn reading(&self, id: &str) -> Option<Reading> {
        if !self.matches(id) {
            return None;
        }
        let (age_minutes, packet) = self
            .latest
            .try_lock()
            .ok()?
            .as_ref()
            .map(|s| (s.received.elapsed().as_secs() / 60, s.packet))
            .unwrap_or((0, (self.provider, None, None, None, None, None)));
        Some(Reading {
            age_minutes,
            packet,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_usage_progress_ignores_redraws_and_missing_fields() {
        let now = Instant::now();
        let later = now + std::time::Duration::from_secs(90);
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
            assert_eq!(s.received, later);
            assert_eq!(s.changed, Some(now));
        }
        let mut next = data;
        next.2 = Some(20);
        assert_eq!(Sample::record(Some(&s), next, later).changed, Some(later));
        let request = (USAGE_CODEX, None, None, None, None, None);
        let first = Sample::record(None, request, now);
        assert_eq!(
            Sample::record(Some(&first), request, later).changed,
            Some(later)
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
            age_minutes: 1,
        };
        assert!(!reading.warning());
        let (summary, detail) = reading.lines();
        assert!(summary.contains("USD 0.1250 session"));
        assert!(detail.contains("— in · 0 out"));
        reading.packet.3 = Some(9000);
        assert!(reading.warning());
        reading.packet = (USAGE_CODEX, Some(25), Some(12), None, None, None);
        reading.age_minutes = 2;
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
        if let Some(client) = std::env::var_os("RMUX_TEST_USAGE_CLIENT") {
            use std::{
                io::Write,
                process::{Command, Stdio},
            };
            let mut child = Command::new(client)
                .envs(env.clone())
                .arg("codex-usage")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(br#"{"hook_event_name":"PostModelRequest","status":"completed","token_usage":{"input_tokens":100,"output_tokens":8},"transcript_path":"PRIVATE"}"#).unwrap();
            let result = child.wait_with_output().unwrap();
            assert!(
                result.status.success() && result.stdout.is_empty() && result.stderr.is_empty()
            );
        } else {
            tx.send_to(b"[0,100,8,null,null,null]", path).unwrap();
        }
        for _ in 0..100 {
            cx.run_until_parked();
            if read().packet.1 == Some(100) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(read().packet, (0, Some(100), Some(8), None, None, None));
        assert!(monitor.last_activity("rmux-codex").is_some());
        assert!(monitor.last_activity("rmux-claude").is_none());
        drop(monitor);
        cx.run_until_parked();
        assert!(!path.exists());
    }
}
