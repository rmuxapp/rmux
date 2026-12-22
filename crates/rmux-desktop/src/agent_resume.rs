//! Exact provider session references for explicitly opted-in local launches.
//! No transcript contents or terminal text are read by this module.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub provider: String,
    pub id: String,
    pub cwd: PathBuf,
    transcript: PathBuf,
    #[serde(default)]
    identity: Option<[u64; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    repository: Option<Repository>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Repository {
    Plain,
    Git {
        worktree: [u64; 2],
        common: [u64; 2],
        head: String,
    },
}

impl Repository {
    fn inspect(project: &Path) -> Result<Self> {
        #[cfg(unix)]
        {
            use crate::git_context::{common_directory, discover, full_branch_at};
            use std::os::unix::fs::MetadataExt;
            let Some(git) = discover(&project.canonicalize()?)? else {
                return Ok(Self::Plain);
            };
            let identity = |path: &Path| -> Result<_> {
                let meta = path.metadata()?;
                Ok([meta.dev(), meta.ino()])
            };
            Ok(Self::Git {
                worktree: identity(&git)?,
                common: identity(&common_directory(&git)?)?,
                head: full_branch_at(&git).context("Cannot verify Git HEAD")?,
            })
        }
        #[cfg(not(unix))]
        {
            let _ = project;
            anyhow::bail!("Recovery is unavailable on this platform")
        }
    }
}

pub fn enabled(cx: &gpui::App) -> bool {
    cfg!(unix)
        && crate::agent_history::active_path(cx).is_some()
        && cx.global::<crate::Preferences>().agents_resume
        && cx
            .global::<crate::preferences::AppearanceBaseline>()
            .0
            .agents_resume
}

fn storage(provider: &str) -> Option<PathBuf> {
    let (key, folder, subdir) = match provider {
        "codex" => ("CODEX_HOME", ".codex", "sessions"),
        "claude" => ("CLAUDE_CONFIG_DIR", ".claude", "projects"),
        _ => return None,
    };
    std::env::var_os(key)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(folder)))
        .filter(|p| p.is_absolute())
        .map(|p| p.join(subdir))
}

impl Target {
    pub fn unpinned(&self) -> Self {
        Self {
            identity: None,
            repository: None,
            ..self.clone()
        }
    }
    pub fn pinned(&self) -> bool {
        self.identity.is_some() && self.repository.is_some()
    }
    pub fn branch(&self) -> Option<&str> {
        match self.repository.as_ref()? {
            Repository::Git { head, .. } => Some(head),
            Repository::Plain => None,
        }
    }
    // A reported branch switch is legitimate while the same session works
    // in the same repository. Never infer one from a later disk scan alone.
    pub fn reported_branch(&mut self, project: &Path, branch: &str) {
        let Some(Repository::Git {
            worktree,
            common,
            head,
        }) = &mut self.repository
        else {
            return;
        };
        if !branch.is_empty()
            && branch != head
            && !branch.starts_with("detached ")
            && let Ok(Repository::Git {
                worktree: actual,
                common: base,
                head: name,
            }) = Repository::inspect(project)
            && *worktree == actual
            && *common == base
            && branch == name
        {
            *head = name;
        }
    }
    pub fn pin(&mut self, project: &Path) -> Result<()> {
        self.identity = Some(self.inspect(project)?);
        self.repository = Some(Repository::inspect(project)?);
        Ok(())
    }
    pub fn validate(&self, project: &Path) -> Result<()> {
        ensure!(
            Some(self.inspect(project)?) == self.identity,
            "The original project or provider file was replaced."
        );
        ensure!(
            Some(Repository::inspect(project)?) == self.repository,
            "The Git checkout or branch changed. Restore the original checkout before recovery."
        );
        Ok(())
    }
    fn inspect(&self, project: &Path) -> Result<[u64; 4]> {
        self.check(
            project,
            &storage(&self.provider).context("Unsupported provider profile")?,
        )
    }
    fn check(&self, project: &Path, root: &Path) -> Result<[u64; 4]> {
        ensure!(
            rmux_protocol::valid_session_id(&self.id),
            "Invalid session ID"
        );
        ensure!(
            project.is_absolute()
                && self.cwd.is_absolute()
                && self.cwd.is_dir()
                && self.cwd.canonicalize()? == project.canonicalize()?,
            "Original project folder is missing or has changed"
        );
        let name = self
            .transcript
            .file_name()
            .and_then(|s| s.to_str())
            .context("Invalid provider session path")?;
        let suffix = format!("{}.jsonl", self.id);
        let matches = match self.provider.as_str() {
            "codex" => name.starts_with("rollout-") && name.ends_with(&format!("-{suffix}")),
            "claude" => name == suffix,
            _ => false,
        };
        ensure!(
            matches && self.transcript.is_absolute(),
            "Provider session ID does not match the session file"
        );
        let path = self
            .transcript
            .canonicalize()
            .context("Provider session file is unavailable")?;
        ensure!(
            path.starts_with(root.canonicalize()?)
                && path.file_name() == self.transcript.file_name(),
            "Provider session is outside the current profile"
        );
        let meta = self.transcript.symlink_metadata()?;
        ensure!(
            meta.is_file() && meta.len() > 0,
            "Provider session is empty or unavailable"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let folder = project.metadata()?;
            Ok([folder.dev(), folder.ino(), meta.dev(), meta.ino()])
        }
        #[cfg(not(unix))]
        anyhow::bail!("Recovery is unavailable on this platform")
    }
}

// Only this process can offer Hibernate for a terminal it owns.
// The lease follows terminal ownership, including transfers between windows.
type Key = (String, String);
static LIVE: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<Key>>> =
    std::sync::LazyLock::new(Default::default);
struct Lease {
    key: std::sync::OnceLock<Key>,
    #[cfg(unix)]
    file: std::fs::File,
}

impl Lease {
    #[cfg(unix)]
    fn open(root: &Path) -> Result<Self> {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
        ensure!(root.is_absolute(), "Invalid recovery state directory");
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(root)?;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(root.join("provider-sessions.lock"))?;
        let meta = file.metadata()?;
        // SAFETY: geteuid has no arguments or preconditions.
        let owner = unsafe { libc::geteuid() };
        ensure!(
            meta.is_file()
                && meta.uid() == owner
                && meta.nlink() == 1
                && meta.mode() & 0o077 == 0
                && meta.len() == 0,
            "Unsafe provider session lock file"
        );
        Ok(Self {
            key: Default::default(),
            file,
        })
    }

    fn acquire(&self, target: &Target) -> Result<()> {
        ensure!(self.key.get().is_none(), "Session already reserved");
        let key = target.key();
        let mut live = LIVE.lock().unwrap_or_else(|p| p.into_inner());
        ensure!(
            !live.contains(&key),
            "This session is already open in rmux."
        );
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            use std::os::fd::AsRawFd;
            // Each capture opens its own file description. Lock one byte past
            // EOF without writing session IDs or extending the file. A hash
            // collision safely refuses a launch. Closing unrelated fds cannot
            // release an OFD lock, even in the same process.
            let digest = ring::digest::digest(
                &ring::digest::SHA256,
                format!("{}\0{}", key.0, key.1).as_bytes(),
            );
            let offset = u64::from_be_bytes(digest.as_ref()[..8].try_into().unwrap()) >> 4;
            // SAFETY: flock contains integer fields. Zero also sets l_pid to
            // zero as required for OFD locks.
            let mut range: libc::flock = unsafe { std::mem::zeroed() };
            range.l_type = libc::F_WRLCK as _;
            range.l_whence = libc::SEEK_SET as _;
            range.l_start = offset as _;
            range.l_len = 1;
            // SAFETY: file remains open and range is valid for this nonblocking call.
            if unsafe { libc::fcntl(self.file.as_raw_fd(), libc::F_OFD_SETLK, &range) } == -1 {
                let error = std::io::Error::last_os_error();
                if matches!(error.raw_os_error(), Some(libc::EAGAIN | libc::EACCES)) {
                    anyhow::bail!(
                        "This session is already open in another rmux process. Close it there before resuming."
                    );
                }
                return Err(error).context("Could not reserve the provider session");
            }
        }
        ensure!(
            self.key.set(key.clone()).is_ok(),
            "Session already reserved"
        );
        live.insert(key);
        Ok(())
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(key) = self.key.get() {
            LIVE.lock().unwrap_or_else(|p| p.into_inner()).remove(key);
        }
    }
}
impl Target {
    fn key(&self) -> Key {
        (self.provider.clone(), self.id.to_ascii_lowercase())
    }
    pub fn live(&self) -> bool {
        LIVE.lock()
            .unwrap_or_else(|p| p.into_inner())
            .contains(&self.key())
    }
    pub fn argv(&self, mut command: Vec<OsString>) -> Result<Vec<OsString>> {
        ensure!(
            command.len() == 3
                && command[1].to_str() == Some(&self.provider)
                && command[2].to_str() == Some(&self.id)
                && rmux_protocol::valid_session_id(&self.id),
            "Unexpected resume arguments"
        );
        let flag = match self.provider.as_str() {
            "codex" => "resume",
            "claude" => "--resume",
            _ => anyhow::bail!("Unsupported provider"),
        };
        command.insert(2, flag.into());
        Ok(command)
    }
}

pub struct Capture {
    lease: Option<std::sync::Arc<Lease>>,
    #[cfg(unix)]
    socket: std::os::unix::net::UnixDatagram,
    #[cfg(unix)]
    _dir: tempfile::TempDir,
    #[cfg(unix)]
    provider: &'static str,
    #[cfg(unix)]
    target: Option<Target>,
    #[cfg(unix)]
    invalid: bool,
}

impl Capture {
    #[cfg(unix)]
    pub fn bind(provider: usize, env: &mut Vec<(OsString, OsString)>) -> Result<Self> {
        use std::os::unix::{fs::PermissionsExt, net::UnixDatagram};
        let provider = match provider {
            0 => "codex",
            1 => "claude",
            _ => anyhow::bail!("Unsupported provider"),
        };
        // Independent of the selected history profile and temporary directory.
        #[cfg(not(test))]
        let root = PathBuf::from(std::env::var_os("HOME").context("Missing home directory")?)
            .join(".local/state/rmux");
        // A short private path also fits Darwin's sockaddr_un.
        let dir = tempfile::Builder::new()
            .prefix(rmux_protocol::RESUME_PREFIX)
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")?;
        #[cfg(test)]
        let root = dir.path();
        let lease = Lease::open(root.as_ref()).context("Cannot open provider session lock")?;
        let path = dir.path().join("r");
        let socket = UnixDatagram::bind(&path)?;
        socket.set_nonblocking(true)?;
        env.push((rmux_protocol::RESUME_CHANNEL.into(), path.into_os_string()));
        Ok(Self {
            lease: Some(std::sync::Arc::new(lease)),
            socket,
            _dir: dir,
            provider,
            target: None,
            invalid: false,
        })
    }
    #[cfg(not(unix))]
    pub fn bind(_: usize, _: &mut Vec<(OsString, OsString)>) -> Result<Self> {
        anyhow::bail!("Session capture is unavailable on this platform")
    }

    pub fn reserve(&mut self, target: &Target) -> Result<()> {
        self.lease
            .as_ref()
            .context("Session capture ended")?
            .acquire(target)
    }

    pub fn protect_shutdown(
        &self,
        session: &rmux_terminal::session::Session,
        executor: &gpui::BackgroundExecutor,
    ) {
        let lease = self.lease.clone();
        let shutdown = session.shutdown_handle();
        executor
            .spawn(async move {
                shutdown.wait().await;
                shutdown.wait_output_drained().await;
                drop(lease);
            })
            .detach();
    }

    pub fn release(&mut self) {
        // Read any last queued identity before releasing the lease. No more
        // hooks can arrive once both the provider and PTY have exited.
        self.read();
        self.lease = None;
    }

    // Stop collection on opt-out without allowing a duplicate launch.
    pub fn disable(&mut self) {
        #[cfg(unix)]
        {
            self.invalid = true;
            self.target = None;
        }
    }

    // A changed identity invalidates this launch. A task must never inherit
    // the resume button of a prior session in the same terminal.
    #[cfg(unix)]
    pub fn read(&mut self) -> Option<Target> {
        if self.invalid {
            return None;
        }
        let mut packet = [0u8; 8192];
        for _ in 0..16 {
            match self.socket.recv(&mut packet) {
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return self.target.clone(),
                Ok(n) if n < packet.len() => {
                    if let Ok((provider, id, cwd, transcript)) =
                        serde_json::from_slice::<(String, String, PathBuf, PathBuf)>(&packet[..n])
                        && provider == self.provider
                        && rmux_protocol::valid_session_id(&id)
                        && cwd.is_absolute()
                        && transcript.is_absolute()
                    {
                        let next = Target {
                            provider,
                            id,
                            cwd,
                            transcript,
                            identity: None,
                            repository: None,
                        };
                        if self.target.as_ref().is_none_or(|t| t == &next) {
                            if self.lease.as_ref()?.key.get().is_none()
                                && self.reserve(&next).is_err()
                            {
                                break;
                            }
                            if self.lease.as_ref()?.key.get() != Some(&next.key()) {
                                break;
                            }
                            self.target = Some(next);
                            continue;
                        }
                    }
                    break;
                }
                _ => break,
            }
        }
        self.disable();
        None
    }
    #[cfg(not(unix))]
    pub fn read(&mut self) -> Option<Target> {
        None
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, os::unix::net::UnixDatagram};
    #[test]
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn agent_resume_process_exclusion() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut target = Target {
            provider: "codex".into(),
            id: "019548e5-3344-7ed9-8912-aabbccddeefa".into(),
            cwd: dir.path().into(),
            transcript: dir.path().join("test"),
            identity: None,
            repository: None,
        };
        if let Some(root) = std::env::var_os("RMUX_TEST_LEASE_ROOT") {
            let root = Path::new(&root);
            target.id.make_ascii_uppercase();
            assert!(!target.live());
            let lease = Lease::open(root)?;
            let err = lease.acquire(&target).unwrap_err();
            assert!(err.to_string().contains("another rmux process"), "{err}");
            target.provider = "claude".into();
            lease.acquire(&target)?;
            target.provider = "codex".into();
            target.id.replace_range(..1, "1");
            let other = Lease::open(root)?;
            other.acquire(&target)?;
            // Simulate abrupt exit without running either lease destructor.
            std::mem::forget((lease, other));
            return Ok(());
        }
        let root = dir.path();
        let lease = Lease::open(root)?;
        lease.acquire(&target)?;
        drop(Lease::open(root)?);
        let output = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", std::thread::current().name().unwrap()])
            .env("RMUX_TEST_LEASE_ROOT", root)
            .output()?;
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && log.contains("1 passed"),
            "{log} {}",
            String::from_utf8_lossy(&output.stderr)
        );
        target.provider = "claude".into();
        Lease::open(root)?.acquire(&target)?;
        drop(lease);
        target.provider = "codex".into();
        Lease::open(root)?.acquire(&target)?;
        let file = root.join("provider-sessions.lock");
        assert_eq!(fs::metadata(&file)?.len(), 0);
        fs::hard_link(&file, root.join("alias"))?;
        assert!(Lease::open(root).is_err());
        fs::remove_file(&file)?;
        std::os::unix::fs::symlink(root.join("alias"), file)?;
        assert!(Lease::open(root).is_err());
        Ok(())
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn agent_resume_protects_closing_terminal(cx: &mut gpui::TestAppContext) {
        let session =
            rmux_terminal::session::Session::command_in(&["/bin/cat".into()], 80, 24, None)
                .unwrap();
        let mut capture = Capture::bind(0, &mut vec![]).unwrap();
        let target = Target {
            provider: "codex".into(),
            id: "019548e5-3344-7ed9-8912-aabbccddeefb".into(),
            cwd: "/tmp".into(),
            transcript: "/tmp/fixture".into(),
            identity: None,
            repository: None,
        };
        capture.reserve(&target).unwrap();
        cx.update(|cx| capture.protect_shutdown(&session, cx.background_executor()));
        drop(capture);
        cx.run_until_parked();
        assert!(target.live());
        let shutdown = session.shutdown_handle();
        shutdown.request().unwrap();
        for _ in 0..200 {
            cx.run_until_parked();
            if !target.live() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(shutdown.is_finished() && shutdown.is_output_drained());
        assert!(!target.live());
    }

    #[test]
    fn agent_resume_worktree_and_detached_head_identity() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let project = dir.path().join("project");
        let nested = project.join("nested");
        let linked = dir.path().join("linked");
        let common = dir.path().join("common");
        fs::create_dir_all(&nested)?;
        assert_eq!(Repository::inspect(&nested)?, Repository::Plain);
        fs::write(project.join(".git"), "gitdir: ../linked\n")?;
        assert!(Repository::inspect(&nested).is_err());
        fs::create_dir(&linked)?;
        fs::create_dir(&common)?;
        fs::write(linked.join("commondir"), "../common\n")?;
        let head = linked.join("HEAD");
        fs::write(&head, "a".repeat(40))?;
        let expected = Repository::inspect(&nested)?;
        fs::write(&head, format!("aaaaaaaa{}", "b".repeat(32)))?;
        assert_eq!(
            crate::git_context::branch_at(&linked).as_deref(),
            Some("detached aaaaaaaa")
        );
        assert_ne!(expected, Repository::inspect(&nested)?);
        fs::write(&head, "a".repeat(40))?;
        assert_eq!(expected, Repository::inspect(&nested)?);
        fs::rename(&common, dir.path().join("old-common"))?;
        assert!(Repository::inspect(&nested).is_err());
        fs::create_dir(&common)?;
        assert_ne!(expected, Repository::inspect(&nested)?);
        fs::write(project.join(".git"), "not a link")?;
        assert!(Repository::inspect(&nested).is_err());
        Ok(())
    }

    #[test]
    fn agent_resume_requires_exact_session_and_original_folder() -> Result<()> {
        let root = tempfile::tempdir()?;
        let project = root.path().join("project");
        let profile = root.path().join("sessions");
        fs::create_dir(&project)?;
        fs::create_dir(&profile)?;
        let id = "019548e5-3344-7ed9-8912-aabbccddeeff";
        for (index, app, file) in [
            (0, "codex", format!("rollout-test-{id}.jsonl")),
            (1, "claude", format!("{id}.jsonl")),
        ] {
            let transcript = profile.join(file);
            fs::write(&transcript, b"fixture")?;
            let mut env = vec![];
            let mut capture = Capture::bind(index, &mut env)?;
            let sender = UnixDatagram::unbound()?;
            let payload = serde_json::to_vec(&(app, id, &project, &transcript))?;
            sender.send_to(&payload, &env[0].1)?;
            let t = capture.read().expect("identity");
            let identity = t.check(&project, &profile)?;
            fs::rename(&transcript, profile.join("original"))?;
            fs::write(&transcript, b"replacement")?;
            assert_ne!(identity, t.check(&project, &profile)?);
            assert!(t.live() && Capture::bind(index, &mut vec![])?.reserve(&t).is_err());
            let argv = t.argv(vec!["rmuxctl".into(), app.into(), id.into()])?;
            assert_eq!(argv[2], if app == "codex" { "resume" } else { "--resume" });
            assert_eq!(argv[3], id);
            assert!(
                t.argv(vec!["rmuxctl".into(), app.into(), "--last".into()])
                    .is_err()
            );
            assert!(t.check(root.path(), &profile).is_err());
            assert!(t.check(&project, &project).is_err());
            fs::remove_file(&transcript)?;
            assert!(t.check(&project, &profile).is_err());
            sender.send_to(b"untrusted", &env[0].1)?;
            assert!(capture.read().is_none());
            sender.send_to(&payload, &env[0].1)?;
            assert!(capture.read().is_none());
            capture.disable();
            assert!(t.live());
            drop(capture);
            assert!(!t.live());
        }
        Ok(())
    }
}
