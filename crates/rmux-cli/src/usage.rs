//! Read the numeric fields in provider callbacks. Never forward the original
//! hook input, which may also include messages, working directories or paths.
use rmux_protocol::{USAGE_CLAUDE, USAGE_CODEX, UsagePacket};
use serde::Deserialize;
use std::{io::Read, path::Path};

#[derive(Deserialize, Default)]
struct Counts {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
}
#[derive(Deserialize)]
struct ModelRequest {
    hook_event_name: String,
    status: Option<String>,
    token_usage: Option<Counts>,
}
#[derive(Deserialize, Default)]
struct Context {
    total_input_tokens: Option<u64>,
    total_output_tokens: Option<u64>,
    used_percentage: Option<f64>,
    context_window_size: Option<u64>,
}
#[derive(Deserialize)]
struct Cost {
    total_cost_usd: Option<f64>,
}
#[derive(Deserialize)]
struct Status {
    cost: Option<Cost>,
    context_window: Option<Context>,
}
fn scaled(n: f64, factor: f64, max: f64) -> Option<u64> {
    (n.is_finite() && (0.0..=max).contains(&n)).then(|| (n * factor).round() as u64)
}
fn parse(input: impl Read, claude: bool) -> Option<UsagePacket> {
    let mut reader = std::io::BufReader::new(input).take(1024 * 1024 + 1);
    let packet = if claude {
        let event: Status = serde_json::from_reader(&mut reader).ok()?;
        let mut c = event.context_window.unwrap_or_default();
        let mut cost = event.cost.and_then(|cost| cost.total_cost_usd);
        // Claude can send only a startup placeholder before a short session ends.
        if c.total_input_tokens == Some(0)
            && c.total_output_tokens == Some(0)
            && c.used_percentage.is_none()
            && cost == Some(0.0)
        {
            c.total_input_tokens = None;
            c.total_output_tokens = None;
            cost = None;
        }
        (
            USAGE_CLAUDE,
            c.total_input_tokens,
            c.total_output_tokens,
            c.used_percentage.and_then(|v| scaled(v, 100., 100.)),
            c.context_window_size,
            cost.and_then(|v| scaled(v, 1_000_000., 1_000_000.)),
        )
    } else {
        let event: ModelRequest = serde_json::from_reader(&mut reader).ok()?;
        if event.hook_event_name != "PostModelRequest"
            || event.status.as_deref() != Some("completed")
        {
            return None;
        }
        let usage = event.token_usage.unwrap_or_default();
        (
            USAGE_CODEX,
            usage.input_tokens,
            usage.output_tokens,
            None,
            None,
            None,
        )
    };
    (reader.limit() > 0 && rmux_protocol::valid_usage(&packet)).then_some(packet)
}

#[cfg(unix)]
fn send(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::{
        fs::{FileTypeExt, MetadataExt},
        net::UnixDatagram,
    };
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    if parent.parent() != Some(Path::new("/tmp"))
        || !parent.file_name().is_some_and(|x| {
            x.as_encoded_bytes()
                .starts_with(rmux_protocol::USAGE_PREFIX.as_bytes())
        })
        || path.file_name() != Some(std::ffi::OsStr::new("u"))
    {
        return Ok(());
    }
    let dir = parent.symlink_metadata()?;
    let socket = path.symlink_metadata()?;
    // SAFETY: geteuid has no preconditions.
    let uid = unsafe { libc::geteuid() };
    if !dir.is_dir()
        || dir.mode() & 0o077 != 0
        || dir.uid() != uid
        || !socket.file_type().is_socket()
        || socket.uid() != uid
    {
        return Ok(());
    }
    let tx = UnixDatagram::unbound()?;
    tx.set_nonblocking(true)?;
    tx.send_to(bytes, path)?;
    Ok(())
}

pub fn reset(provider: u8) {
    publish((provider, None, None, None, None, None), false);
}

fn publish(packet: UsagePacket, completed: bool) {
    #[cfg(unix)]
    if let Some(path) = std::env::var_os(rmux_protocol::USAGE_CHANNEL) {
        if completed && packet.0 == USAGE_CODEX && packet.1.is_none() && packet.2.is_none() {
            let _ = send(Path::new(&path), rmux_protocol::CODEX_UNMETERED_REQUEST);
        } else if let Ok(bytes) = serde_json::to_vec(&packet) {
            let _ = send(Path::new(&path), &bytes);
        }
    }
    #[cfg(not(unix))]
    let _ = (packet, completed);
}

fn status_line(packet: UsagePacket) -> String {
    let context = packet.3.map_or("—".into(), rmux_protocol::usage_percent);
    let cost = packet.5.map_or("—".into(), rmux_protocol::usage_usd);
    format!("Context {context} · Est. {cost}")
}

pub fn run(claude: bool) -> Result<i32, String> {
    // Neither provider hook should ever deny an action on a reporting error.
    if std::env::var_os(rmux_protocol::USAGE_CHANNEL).is_none() {
        return Ok(0);
    }
    if let Some(packet) = parse(std::io::stdin().lock(), claude) {
        publish(packet, !claude);
        if claude {
            println!("{}", status_line(packet));
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agent_usage_claude_initial_status_keeps_capacity_until_measured() {
        for (percent, value) in [("null", None), ("0", Some(0))] {
            let input = format!(
                r#"{{"context_window":{{"total_input_tokens":0,"total_output_tokens":0,"used_percentage":{percent},"context_window_size":1000000}},"cost":{{"total_cost_usd":0}}}}"#
            );
            assert_eq!(
                parse(input.as_bytes(), true),
                Some((USAGE_CLAUDE, value, value, value, Some(1_000_000), value))
            );
        }
    }

    #[test]
    fn agent_usage_precision_matches_thresholds_and_small_charges() {
        for (percent, cost, expected) in [
            (8999, 1, "Context 89.99% · Est. USD 0.000001"),
            (9000, 0, "Context 90.0% · Est. USD 0.0000"),
            (10000, 125000, "Context 100.0% · Est. USD 0.1250"),
        ] {
            assert_eq!(
                status_line((USAGE_CLAUDE, None, None, Some(percent), None, Some(cost))),
                expected
            );
        }
    }

    #[test]
    fn agent_usage_payloads_keep_scope_and_discard_sensitive_fields() {
        let codex=br#"{"hook_event_name":"PostModelRequest","status":"completed","model":"PRIVATE","token_usage":{"input_tokens":101,"cached_input_tokens":100,"output_tokens":25,"reasoning_output_tokens":10},"transcript_path":"PRIVATE"}"#;
        assert_eq!(
            parse(codex.as_slice(), false),
            Some((0, Some(101), Some(25), None, None, None))
        );
        let status=br#"{"session_id":"PRIVATE","context_window":{"total_input_tokens":150,"total_output_tokens":80,"used_percentage":42.25,"context_window_size":200000},"cost":{"total_cost_usd":0.123456}}"#;
        let packet = parse(status.as_slice(), true).unwrap();
        assert_eq!(
            packet,
            (
                1,
                Some(150),
                Some(80),
                Some(4225),
                Some(200000),
                Some(123456)
            )
        );
        assert!(!status_line(packet).contains("PRIVATE"));
        for input in [
            "{}",
            r#"{"hook_event_name":"Stop","status":"completed"}"#,
            r#"{"hook_event_name":"PostModelRequest","status":"failed"}"#,
            r#"{"hook_event_name":"PostModelRequest","status":"completed","token_usage":{"input_tokens":-1}}"#,
        ] {
            assert!(parse(input.as_bytes(), false).is_none());
        }
        assert_eq!(
            parse(
                br#"{"context_window":{"used_percentage":101},"cost":{"total_cost_usd":-1}}"#
                    .as_slice(),
                true
            ),
            Some((1, None, None, None, None, None))
        );
        assert!(parse(format!("{{}}{}", " ".repeat(1_048_576)).as_bytes(), true).is_none());
    }
}
