//! Shared wire vocabulary. No runtime, rendering or OS dependencies.
pub const EVENT_KINDS: &[&str] = &[
    "notification.received", "notification.read", "notification.all_read",
    "notification.dismissed", "notification.cleared",
    "surface.created", "surface.closed", "surface.exited",
    "surface.title_changed", "surface.directory_changed", "surface.status_changed",
    "surface.progress_changed", "surface.focus_changed", "surface.bell",
    "surface.location_invalidated", "workspace.created", "workspace.closed",
    "workspace.location_invalidated", "workspace.renamed",
];

/// Private, per-launch channel for opted-in desktop session recovery.
/// Independent of the status spool and never passed as a provider argument.
pub const RESUME_CHANNEL: &str = "RMUX_AGENT_RESUME_CHANNEL";
pub const RESUME_PREFIX: &str = "rmux-resume-";

/// An explicit ID is a single literal argument. Names, paths and provider
/// shortcuts like "--last" are never valid recovery identities.
pub fn valid_session_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
        && id.bytes().any(|b| b != b'0' && b != b'-')
}

#[cfg(test)]
mod tests {
    #[test]
    fn agent_resume_ids_are_literal_and_unambiguous() {
        assert!(super::valid_session_id(
            "019548e5-3344-7ed9-8912-aabbccddeeff"
        ));
        for id in [
            "",
            "--last",
            "latest",
            "../session",
            "00000000-0000-0000-0000-000000000000",
            "019548e5-3344-7ed9-8912-aabbccddeeff\n",
            "019548e5-3344-7ed9-8912-aabbccddeefg",
        ] {
            assert!(!super::valid_session_id(id));
        }
    }
}

pub const TEAM_SOCKET: &str = "RMUX_TEAM_SOCKET";
pub const TEAM_GRANT: &str = "RMUX_TEAM_GRANT";
pub const TEAM_PREFIX: &str = "rmux-team-";
pub const TEAM_WAIT_SECONDS: u64 = 60;
pub const TEAM_MESSAGE_BYTES: usize = 2048;

pub fn valid_team_message(text: &str) -> bool {
    text.len() <= TEAM_MESSAGE_BYTES
        && !text.trim().is_empty()
        && !text.chars().any(|c| {
            (c.is_control() && c != '\n' && c != '\t')
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

/// Opt-in, launch-local provider measurements. Numeric fields only, in order:
/// provider, input tokens, output tokens, context basis points, context limit
/// in tokens and estimated session cost in millionths of a US dollar.
pub type UsagePacket = (u8, Option<u64>, Option<u64>, Option<u64>, Option<u64>, Option<u64>);
pub const USAGE_CHANNEL: &str = "RMUX_AGENT_USAGE_CHANNEL";
pub const USAGE_PREFIX: &str = "rmux-usage-";
pub const USAGE_CODEX: u8 = 0;
pub const USAGE_CLAUDE: u8 = 1;

// A six-field Codex packet with no measurements is a SessionStart reset
// from existing launchers. An unmetered completion must be distinguishable.
pub const CODEX_UNMETERED_REQUEST: &[u8] = b"[0]";

/// Preserve basis points near alert thresholds and nonzero microdollar costs.
pub fn usage_percent(basis_points: u64) -> String {
    let whole = basis_points / 100;
    let rest = basis_points % 100;
    if rest.is_multiple_of(10) {
        format!("{whole}.{}%", rest / 10)
    } else {
        format!("{whole}.{rest:02}%")
    }
}

pub fn usage_usd(micros: u64) -> String {
    let whole = micros / 1_000_000;
    let rest = micros % 1_000_000;
    if rest.is_multiple_of(100) {
        format!("USD {whole}.{:04}", rest / 100)
    } else {
        format!("USD {whole}.{rest:06}")
    }
}

pub fn valid_usage(packet: &UsagePacket) -> bool {
    let (provider, input, output, percent, limit, cost) = *packet;
    [input, output, limit].into_iter().flatten().all(|v| v <= 1_000_000_000_000)
        && limit != Some(0)
        && percent.is_none_or(|p| p <= 10_000)
        && cost.is_none_or(|v| v <= 1_000_000_000_000)
        && match provider {
            USAGE_CODEX => percent.is_none() && limit.is_none() && cost.is_none(),
            USAGE_CLAUDE => true,
            _ => false,
        }
}

/// Private desktop-to-rmuxctl argv protocol. An older launcher must reject
/// this verb instead of passing an unrecognized option to the provider.
pub const SCHEDULED_LAUNCH: &str = "__scheduled-v2";

/// A short-lived comparison of file metadata across the PTY handoff.
/// This is neither a credential nor a substitute for reviewing file contents.
#[cfg(unix)]
pub fn scheduled_identity(file: &std::fs::Metadata) -> String {
    use std::os::unix::fs::MetadataExt;
    format!(
        "{}:{}:{}:{}:{}:{}:{}:{}",
        file.dev(), file.ino(), file.mode(), file.size(),
        file.ctime(), file.ctime_nsec(), file.mtime(), file.mtime_nsec()
    )
}

pub fn valid_scheduled_model(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 128
        && !model.starts_with('-')
        && model.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
}
