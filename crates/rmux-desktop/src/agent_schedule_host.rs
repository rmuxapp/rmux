//! A host pin restricts where a schedule can queue and claim work. It is
//! never launch authority. The board and its lease remain authoritative.
use super::{Board, Phase, Schedule, run_lock};
use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Owner {
    #[default]
    Local,
    Pinned {
        epoch: u64,
        tag: [u8; 16],
    },
    Released,
}

#[cfg(target_os = "macos")]
fn system_id() -> Option<[u8; 16]> {
    let mut id = [0; 16];
    let timeout = libc::timespec {
        tv_sec: 0,
        tv_nsec: 100_000_000,
    };
    // SAFETY: gethostuuid writes one 16-byte UUID and reads the timeout.
    (unsafe { libc::gethostuuid(id.as_mut_ptr(), &timeout) } == 0).then_some(id)
}
#[cfg(target_os = "linux")]
fn system_id() -> Option<[u8; 16]> {
    let text = std::fs::read_to_string("/etc/machine-id").ok()?;
    let hex = text.trim();
    if hex.len() != 32 || !hex.is_ascii() {
        return None;
    }
    let mut id = [0; 16];
    for (i, b) in id.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(id)
}
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn system_id() -> Option<[u8; 16]> {
    None
}

fn machine() -> Option<[u8; 16]> {
    #[cfg(test)]
    if let Some(value) = TEST_MACHINE.get() {
        return value;
    }
    static ID: std::sync::OnceLock<Option<[u8; 16]>> = std::sync::OnceLock::new();
    *ID.get_or_init(|| system_id().filter(|id| *id != [0; 16] && *id != [255; 16]))
}
#[cfg(test)]
thread_local! {pub(super) static TEST_MACHINE: std::cell::Cell<Option<Option<[u8;16]>>> = const { std::cell::Cell::new(None) };}

fn tag(id: [u8; 16], schedule: u64, epoch: u64) -> [u8; 16] {
    use ring::digest::{Context, SHA256};
    let mut ctx = Context::new(&SHA256);
    ctx.update(b"rmux/schedule-host/v1");
    ctx.update(&schedule.to_le_bytes());
    ctx.update(&epoch.to_le_bytes());
    ctx.update(&id);
    ctx.finish().as_ref()[..16].try_into().unwrap()
}

impl Owner {
    pub fn local(&self) -> bool {
        matches!(self, Self::Local)
    }
    pub fn pinned(&self) -> bool {
        matches!(self, Self::Pinned { .. })
    }
    pub fn released(&self) -> bool {
        *self == Self::Released
    }
    pub(super) fn epoch(self) -> Option<u64> {
        match self {
            Self::Pinned { epoch, .. } => Some(epoch),
            _ => None,
        }
    }
}
impl Schedule {
    pub fn on_host(&self) -> bool {
        match self.owner {
            Owner::Local => true,
            Owner::Released => false,
            Owner::Pinned {
                epoch,
                tag: expected,
            } => machine().is_some_and(|id| tag(id, self.id, epoch) == expected),
        }
    }
    pub fn host_label(&self) -> &'static str {
        match self.owner {
            Owner::Local => "Local schedule",
            Owner::Released => "No host",
            Owner::Pinned { .. } if self.on_host() => "This computer",
            Owner::Pinned { .. } if machine().is_none() => "Host unavailable",
            Owner::Pinned { .. } => "Another computer",
        }
    }
}

impl Board {
    // Once issued, a step always belongs to the same host assignment.
    // Rebinding even on the same machine must not reactivate old work.
    pub fn host_allows(&self, item: &super::super::Item) -> bool {
        let scheduled = item
            .schedule
            .and_then(|id| self.schedules.iter().find(|s| s.id == id));
        match scheduled {
            Some(s) => s.on_host() && s.owner.epoch() == item.host_epoch,
            None => item.host_epoch.is_none(),
        }
    }
    // Only a retired epoch can be reconciled away from the assigned host.
    // A missing machine ID or an active assignment on another computer is
    // not evidence of retirement. This never authorizes launch or retry.
    pub fn assignment_retired(&self, item: &super::super::Item) -> bool {
        item.host_epoch.is_some()
            && !self.schedules.iter().any(|schedule| {
                Some(schedule.id) == item.schedule && schedule.owner.epoch() == item.host_epoch
            })
    }

    pub(super) fn change_owner(&mut self, path: &Path, index: usize) -> Result<()> {
        let s = &self.schedules[index];
        let next = if s.owner.pinned() {
            Owner::Released
        } else {
            for item in self.items.iter().filter(|item| item.schedule == Some(s.id)) {
                ensure!(
                    !matches!(item.phase, Phase::Queued | Phase::Running | Phase::Review)
                        && (item.attempts == 0 || run_lock(path, item.id).is_ok()),
                    "Finish or cancel outstanding steps and close their terminals before assigning a host."
                );
            }
            let id =
                machine().context("Cannot identify this computer. Host assignment unavailable.")?;
            let epoch = getrandom::u64()
                .map_err(|_| anyhow::anyhow!("Cannot identify the new assignment."))?;
            Owner::Pinned {
                epoch,
                tag: tag(id, s.id, epoch),
            }
        };
        let s = &mut self.schedules[index];
        s.revision = s
            .revision
            .checked_add(1)
            .context("Schedule revision exhausted")?;
        if next.released() {
            s.paused = true;
        }
        s.owner = next;
        s.missed = None;
        Ok(())
    }
}

// On a Mac directory exported to Linux over virtiofs both kernels can
// successfully lock the same board at once. Match the device number, so
// bind mounts and paths containing spaces get the same treatment.
#[cfg(any(target_os = "linux", test))]
fn mac_share(mounts: &[u8], device: &str) -> bool {
    mounts.split(|b| *b == b'\n').any(|line| {
        let mut fields = line.split(|b| *b == b' ');
        fields.nth(2) == Some(device.as_bytes())
            && fields.find(|field| *field == b"-").is_some()
            && fields.next() == Some(b"virtiofs")
            && fields.next() == Some(b"mac")
    })
}

#[cfg(target_os = "linux")]
pub(crate) fn check_host_storage(path: &Path) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dev = parent.metadata()?.dev();
    let device = format!("{}:{}", libc::major(dev), libc::minor(dev));
    let mounts = std::fs::read("/proc/self/mountinfo")
        .context("Cannot verify the storage for host assignment.")?;
    ensure!(
        !mac_share(&mounts, &device),
        "Mac shared folders cannot coordinate scheduled tasks across hosts. Use the original Mac or a board with shared file locks."
    );
    Ok(())
}

#[cfg(test)]
#[test]
fn agent_schedule_mac_share_checks_the_board_mount_only() {
    let mounts = b"1 0 0:3 / / rw - overlay overlay rw\n\
        2 1 0:37 /private/tmp/My\\040Board /board rw shared:12 - virtiofs mac rw\n\
        3 1 0:38 / /other rw - ext4 mac rw\n";
    assert!(mac_share(mounts, "0:37"));
    assert!(!mac_share(mounts, "0:3"));
    assert!(!mac_share(mounts, "0:38"));
}
