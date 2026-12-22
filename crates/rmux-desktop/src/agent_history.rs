//! Private, opt-in agent metadata. All file operations run on one ordered worker.
//! Never consume terminal output, provider transcripts or notification bodies.
use crate::{Preferences, TerminalView};
use anyhow::{Context, Result, ensure};
use rmux_terminal::program_status::State;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

const LIMIT: usize = 200;
const MAX_BYTES: u64 = 2 * 1024 * 1024;
static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub updated: u64,
    pub provider: String,
    pub task: String,
    pub branch: String,
    pub directory: String,
    pub status: String,
    pub elapsed: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<crate::agent_resume::Target>,
}
impl Entry {
    pub fn branch_label(&self) -> &str {
        if self.branch.is_empty() {
            self.resume.as_ref().and_then(|t| t.branch()).unwrap_or("")
        } else {
            &self.branch
        }
    }
    pub fn checked_target(&self, path: &Path) -> Result<&crate::agent_resume::Target> {
        ensure!(
            load(path)?.contains(self),
            "This saved session changed. Refresh History."
        );
        let target = self.resume.as_ref().context("Missing provider session")?;
        ensure!(
            target.provider.eq_ignore_ascii_case(&self.provider),
            "Provider mismatch"
        );
        let dir = Path::new(&self.directory);
        target.validate(dir)?;
        if !self.branch.is_empty() {
            let branch = crate::git_context::git_directory(dir)
                .and_then(|git| crate::git_context::branch_at(&git));
            ensure!(
                branch.as_deref() == Some(&self.branch),
                "The project branch has changed. Restore the original branch before resuming."
            );
        }
        Ok(target)
    }
    pub fn matches(&self, query: &str) -> bool {
        let fields = [
            self.provider.as_str(),
            &self.task,
            &self.directory,
            self.branch_label(),
            &self.status,
        ];
        query.split_whitespace().all(|word| {
            let word = word.to_lowercase();
            fields.iter().any(|v| v.to_lowercase().contains(&word))
        })
    }
    pub fn reported_at(&self) -> String {
        let Some(ts) = i64::try_from(self.updated)
            .ok()
            .and_then(|s| jiff::Timestamp::from_second(s).ok())
        else {
            return "Time unavailable".into();
        };
        let zone = jiff::tz::TimeZone::system();
        format!(
            "{} UTC{}",
            zone.to_datetime(ts).strftime("%b %d, %Y · %H:%M:%S"),
            zone.to_offset(ts)
        )
    }
    pub fn age(&self) -> String {
        let Some(seconds) = now().checked_sub(self.updated) else {
            return "Future timestamp".into();
        };
        match seconds {
            0..60 => "Just now".into(),
            60..3600 => format!("{}m ago", seconds / 60),
            3600..86400 => format!("{}h ago", seconds / 3600),
            _ => format!("{}d ago", seconds / 86400),
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn clean(value: &str, limit: usize) -> String {
    value
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .take(limit)
        .collect()
}
#[derive(Default)]
pub struct Session {
    last: Option<Entry>,
    retry: bool,
}

// Settings controls preview unsaved values. Require both current and saved
// permission, so enabling waits for Save and disabling takes effect at once.
pub fn active_path(cx: &gpui::App) -> Option<PathBuf> {
    let current = cx.global::<Preferences>().agent_history_path()?;
    let saved = cx
        .try_global::<crate::preferences::AppearanceBaseline>()?
        .0
        .agent_history_path()?;
    (current == saved).then_some(current)
}

impl TerminalView {
    pub fn completed_launch(&self, entry: &Entry) -> bool {
        let Some(target) = &entry.resume else {
            return false;
        };
        let Some(summary) = &self.program_status else {
            return false;
        };
        if self.agent_history.retry
            || self.agent_capture.is_none()
            || self.process_exit.is_some()
            || self.session.remote_destination().is_some()
            || self.agent_directory.as_deref() != Some(Path::new(&entry.directory))
            || entry.status != "Done"
            || summary.count != 1
            || summary.record.state != State::Done
            || summary.record.id != format!("rmux-{}", target.provider)
            || !target.live()
        {
            return false;
        }
        let mut expected = entry.clone();
        expected.resume = Some(target.unpinned());
        self.agent_history.last.as_ref() == Some(&expected)
    }

    pub fn fill_history_branch(&mut self, cx: &mut gpui::Context<Self>) {
        if self
            .agent_history
            .last
            .as_ref()
            .is_some_and(|e| e.branch.is_empty())
            && self.git_branch.is_some()
        {
            self.record_agent_history(cx);
        }
    }
    pub fn record_agent_history(&mut self, cx: &mut gpui::Context<Self>) {
        if !crate::agent_resume::enabled(cx)
            && let Some(capture) = &mut self.agent_capture
        {
            capture.disable();
        }
        let Some(path) = active_path(cx) else {
            self.agent_history = Session::default();
            return;
        };
        let Some(summary) = self.program_status.as_ref() else {
            self.agent_history = Session::default();
            return;
        };
        if self.session.remote_destination().is_some() || self.remote_directory_label.is_some() {
            self.agent_history = Session::default();
            return;
        }
        let report = &summary.record;
        let status = match report.state {
            State::Idle => "Idle",
            State::Working => "Working",
            State::Done => "Done",
            State::Blocked => "Needs attention",
            State::Error => "Error",
        };
        let previous = self.agent_history.last.as_ref();
        let id = previous.map(|p| p.id.clone()).unwrap_or_else(|| {
            format!(
                "{}-{}-{}",
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos(),
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            )
        });
        let directory = self
            .agent_directory
            .as_ref()
            .or(self.snapshot_directory.as_ref());
        let task = self
            .agent_task
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&report.title);
        let resume = self
            .agent_capture
            .as_mut()
            .and_then(|c| c.read())
            .filter(|t| {
                report.id == format!("rmux-{}", t.provider)
                    && report.app.eq_ignore_ascii_case(&t.provider)
            });
        let mut entry = Entry {
            resume,
            id,
            updated: now(),
            provider: clean(&report.app, 64),
            task: clean(task, 256),
            directory: directory
                .map(|p| clean(&p.to_string_lossy(), 512))
                .unwrap_or_default(),
            branch: clean(self.git_branch.as_deref().unwrap_or(""), 128),
            status: status.into(),
            elapsed: self
                .agent_elapsed
                .unwrap_or_else(|| self.agent_started.elapsed())
                .as_secs(),
        };
        if let Some(prev) = previous {
            if entry.task.is_empty() {
                entry.task = prev.task.clone();
            }
            if !self.agent_history.retry
                && entry.status == prev.status
                && entry.resume == prev.resume
                && entry.provider == prev.provider
                && entry.task == prev.task
                && entry.branch == prev.branch
                && entry.directory == prev.directory
            {
                return;
            }
        }
        let reply = match request(path, Op::Save(entry.clone())) {
            Ok(reply) => reply,
            Err(e) => {
                self.error = Some(format!("Agent history: {e}"));
                cx.notify();
                return;
            }
        };
        self.agent_history.retry = false;
        self.agent_history.last = Some(entry.clone());
        cx.spawn(async move |terminal, cx| {
            let result = reply
                .recv()
                .await
                .context("History worker stopped")
                .and_then(|r| r);
            if let Err(error) = result {
                let _ = terminal.update(cx, |view, cx| {
                    if view.agent_history.last.as_ref() == Some(&entry) {
                        // A failed write must not suppress a later identical report.
                        view.agent_history.retry = true;
                        view.error = Some(format!("Agent history could not be saved. {error}"));
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    version: u8,
    sessions: Vec<Entry>,
}

pub enum Op {
    Save(Entry),
    Hibernated(Entry),
    List,
    Delete(Entry),
    Clear(Vec<Entry>),
    Barrier,
}
pub type Response = Result<Vec<Entry>>;
type Reply = async_channel::Sender<Response>;
struct Job {
    path: PathBuf,
    op: Op,
    reply: Option<Reply>,
}
static QUEUE: OnceLock<Result<async_channel::Sender<Job>, String>> = OnceLock::new();

fn enqueue(path: PathBuf, op: Op, reply: Option<Reply>) -> Result<()> {
    let queue = QUEUE
        .get_or_init(|| {
            let (tx, rx) = async_channel::bounded::<Job>(256);
            std::thread::Builder::new()
                .name("rmux-agent-history".into())
                .spawn(move || {
                    while let Ok(job) = rx.recv_blocking() {
                        let result = update(&job.path, job.op);
                        if let Some(reply) = job.reply {
                            let _ = reply.try_send(result);
                        } else if let Err(e) = result {
                            eprintln!("rmux: agent history could not be saved: {e}");
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
            Ok(tx)
        })
        .as_ref()
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    queue
        .try_send(Job { path, op, reply })
        .map_err(|_| anyhow::anyhow!("History queue unavailable"))
}

pub fn request(path: PathBuf, op: Op) -> Result<async_channel::Receiver<Response>> {
    let (tx, rx) = async_channel::bounded(1);
    enqueue(path, op, Some(tx))?;
    Ok(rx)
}

pub async fn flush() {
    if let Some(Ok(queue)) = QUEUE.get() {
        let (tx, rx) = async_channel::bounded(1);
        if queue
            .send(Job {
                path: PathBuf::new(),
                op: Op::Barrier,
                reply: Some(tx),
            })
            .await
            .is_ok()
        {
            let _ = rx.recv().await;
        }
    }
}

fn load(path: &Path) -> Result<Vec<Entry>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    };
    ensure!(
        meta.is_file() && meta.len() <= MAX_BYTES,
        "Invalid agent history file"
    );
    let mut buf = Vec::new();
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut buf)?;
    ensure!(buf.len() as u64 <= MAX_BYTES, "History exceeds size limit");
    let archive: Archive = serde_json::from_slice(&buf).context("Cannot read agent history")?;
    ensure!(
        archive.version == 1 && archive.sessions.len() <= LIMIT,
        "Unsupported agent history format"
    );
    let mut ids = std::collections::HashSet::new();
    ensure!(
        archive
            .sessions
            .iter()
            .all(|e| !e.id.is_empty() && ids.insert(&e.id)),
        "Invalid or duplicate session identifier"
    );
    Ok(archive.sessions)
}

fn update(path: &Path, op: Op) -> Response {
    if matches!(op, Op::Barrier) {
        return Ok(vec![]);
    }
    if matches!(op, Op::List) {
        return load(path);
    }
    let parent = path.parent().context("No history directory")?;
    fs::create_dir_all(parent)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("lock"))?;
    let _guard = crate::recovery::FileLock::acquire(lock, std::time::Duration::ZERO)
        .context("This history is being updated by another rmux process")?;
    // Compare under the same process lock as the write. A prompt may have
    // been open while a live session reported again or another window edited.
    let mut sessions = load(path)?;
    if let Op::Clear(expected) = &op {
        ensure!(
            sessions == *expected,
            "History changed. Review the updated list before clearing it."
        );
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        return Ok(vec![]);
    }
    let writing = matches!(op, Op::Save(_));
    match op {
        Op::Save(mut entry) => {
            if let Some(target) = &mut entry.resume {
                // Status updates must not silently authorize a replacement
                // transcript, checkout or folder at the same path.
                let previous = sessions
                    .iter()
                    .find(|e| e.id == entry.id)
                    .and_then(|e| e.resume.as_ref());
                if let Some(saved) = previous {
                    entry.resume = (saved.unpinned() == target.unpinned()).then(|| {
                        let mut original = saved.clone();
                        original.reported_branch(Path::new(&entry.directory), &entry.branch);
                        original
                    });
                } else if target.pin(Path::new(&entry.directory)).is_err() {
                    entry.resume = None;
                }
            }
            sessions.retain(|e| e.id != entry.id);
            sessions.insert(0, entry);
            sessions.truncate(LIMIT);
        }
        Op::Hibernated(entry) => {
            let saved = sessions
                .iter_mut()
                .find(|e| **e == entry)
                .context("History changed during shutdown. Refresh to see current records.")?;
            saved.status = "Hibernated".into();
            saved.updated = now();
        }
        Op::Delete(expected) => {
            let index = sessions
                .iter()
                .position(|e| e == &expected)
                .context("Session changed. Review the updated list before deleting it.")?;
            sessions.remove(index);
        }
        _ => unreachable!(),
    }
    let archive = Archive {
        version: 1,
        sessions,
    };
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    let data = serde_json::to_vec(&archive)?;
    ensure!(data.len() as u64 <= MAX_BYTES, "History exceeds size limit");
    file.write_all(&data)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(if writing { vec![] } else { archive.sessions })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(i: usize) -> Entry {
        Entry {
            id: i.to_string(),
            updated: now(),
            provider: "Codex".into(),
            task: "Stripe Checkout".into(),
            directory: "/tmp/store".into(),
            branch: "feat/pay".into(),
            status: "Working".into(),
            elapsed: 10,
            resume: None,
        }
    }
    #[cfg(unix)]
    #[test]
    fn agent_history_resume_validates_saved_identity() -> Result<()> {
        // Isolate provider configuration without mutating a shared environment.
        let tmp = tempfile::tempdir()?;
        if std::env::var_os("RMUX_TEST_RECOVERY_CHILD").is_none() {
            let output = std::process::Command::new(std::env::current_exe()?)
                .args(["--exact", std::thread::current().name().unwrap()])
                .env("RMUX_TEST_RECOVERY_CHILD", "1")
                .env("CODEX_HOME", tmp.path())
                .output()?;
            let log = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && log.contains("1 passed"), "{log}");
            return Ok(());
        }
        let project = tmp.path().join("repo");
        fs::create_dir_all(project.join(".git"))?;
        let head = project.join(".git/HEAD");
        fs::write(&head, "ref: refs/heads/feat/pay\n")?;
        let path = tmp.path().join("history.json");
        let id = "018548e5-3344-7ed9-8912-aabbccddeeff";
        let dir = tempfile::Builder::new().prefix("fixture").tempdir_in({
            let root = PathBuf::from(std::env::var_os("CODEX_HOME").unwrap()).join("sessions");
            fs::create_dir_all(&root)?;
            root
        })?;
        let file = dir.path().join(format!("rollout-test-{id}.jsonl"));
        fs::write(&file, b"fixture")?;
        let mut entry = sample(2);
        entry.directory = project.to_string_lossy().into_owned();
        entry.resume = Some(serde_json::from_value(serde_json::json!({
            "provider":"codex", "id":id, "cwd":project, "transcript":file
        }))?);
        let report = entry.clone();
        update(&path, Op::Save(entry))?;
        let saved = load(&path)?.remove(0);
        assert_eq!(saved.checked_target(&path)?.id, id);
        fs::write(&head, "ref: refs/heads/main\n")?;
        assert!(saved.checked_target(&path).is_err());
        fs::write(&head, "ref: refs/heads/feat/pay\n")?;
        fs::rename(&file, dir.path().join("old"))?;
        fs::write(&file, b"new")?;
        assert!(saved.checked_target(&path).is_err());
        update(&path, Op::Save(report.clone()))?;
        assert!(load(&path)?[0].checked_target(&path).is_err());
        fs::rename(dir.path().join("old"), &file)?;
        saved.checked_target(&path)?;
        // Leave the folder, HEAD text and transcript untouched while
        // replacing just the Git metadata directory.
        let original = project.join("saved-git");
        fs::rename(project.join(".git"), &original)?;
        fs::create_dir(project.join(".git"))?;
        fs::write(&head, "ref: refs/heads/feat/pay\n")?;
        update(&path, Op::Save(report.clone()))?;
        assert!(load(&path)?[0].checked_target(&path).is_err());
        fs::rename(project.join(".git"), project.join("replacement"))?;
        fs::rename(&original, project.join(".git"))?;
        saved.checked_target(&path)?;
        let mut legacy = serde_json::to_value(&saved)?;
        legacy["resume"]
            .as_object_mut()
            .unwrap()
            .remove("repository");
        let legacy: Entry = serde_json::from_value(legacy)?;
        let target = legacy.resume.unwrap();
        assert!(!target.pinned());
        assert!(target.validate(&project).is_err());
        let mut switched = report.clone();
        switched.branch = "review".into();
        fs::write(&head, "ref: refs/heads/review\n")?;
        update(&path, Op::Save(switched))?;
        load(&path)?[0].checked_target(&path)?;
        fs::write(&head, "ref: refs/heads/feat/pay\n")?;
        update(&path, Op::Save(report))?;
        saved.checked_target(&path)?;
        update(&path, Op::Delete(saved.clone()))?;
        assert!(saved.checked_target(&path).is_err());
        assert!(update(&path, Op::Hibernated(saved)).is_err());
        assert!(load(&path)?.is_empty());
        Ok(())
    }
    #[test]
    fn agent_history_ambiguous_ids_and_invalid_time() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("history.json");
        let mut other = sample(1);
        assert!(other.reported_at().contains(" UTC"));
        other.updated = u64::MAX;
        assert_eq!(other.reported_at(), "Time unavailable");
        assert_eq!(other.age(), "Future timestamp");
        let data = serde_json::to_vec(&Archive {
            version: 1,
            sessions: vec![sample(1), other.clone()],
        })?;
        fs::write(&path, &data)?;
        assert!(update(&path, Op::Delete(other)).is_err());
        assert_eq!(fs::read(&path)?, data);
        Ok(())
    }
    #[test]
    fn agent_history_order_search_retention_and_deletion() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("agent-history.json");
        let mut entries = (0..LIMIT).map(sample).collect::<Vec<_>>();
        entries.reverse();
        fs::write(
            &path,
            serde_json::to_vec(&Archive {
                version: 1,
                sessions: entries,
            })?,
        )?;
        enqueue(path.clone(), Op::Save(sample(LIMIT)), None)?;
        let mut latest = sample(LIMIT);
        latest.status = "Done".into();
        enqueue(path.clone(), Op::Save(latest.clone()), None)?;
        let list = request(path.clone(), Op::List)?.recv_blocking()??;
        assert_eq!(list.len(), LIMIT);
        assert_eq!(clean("Cart\ncheckout\u{202e}", 64), "Cart checkout");
        assert_eq!(list[0], latest);
        assert!(list[0].matches("done stripe PAY /tmp"));
        assert!(!list[0].matches("working"));
        assert_eq!(list.last().unwrap().id, "1");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o077, 0);
        }
        assert_eq!(update(&path, Op::Delete(latest))?.len(), LIMIT - 1);
        update(&path, Op::Clear(load(&path)?))?;
        assert!(!path.exists());
        fs::write(&path, b"broken")?;
        assert!(update(&path, Op::Save(sample(1))).is_err());
        assert_eq!(fs::read(path)?, b"broken");
        Ok(())
    }
    #[cfg(all(unix, feature = "ui-tests"))]
    #[test]
    fn agent_history_requires_opt_in_and_respects_privacy() {
        let mut p = Preferences::agent_test_profile("/tmp/config.json".into());
        p.agents_enabled = true;
        assert_eq!(p.agent_history_path(), None);
        p.agents_history = true;
        assert!(p.agent_history_path().is_some());
        p.agents_privacy = true;
        assert_eq!(p.agent_history_path(), None);
    }
}
