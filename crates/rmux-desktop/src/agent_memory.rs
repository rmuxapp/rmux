//! User-written project notes. Attachments are one-shot and are never part of a task spec.
use super::*;
#[cfg(unix)]
use crate::git_context::Repository;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Weak};
use std::{fs, io::Read};

const MAX_FILE: u64 = 2 * 1024 * 1024;
const MAX_PROJECTS: usize = 128;
const PROMPT_LIMIT: usize = 8192;
const NOTE_PREFIX: &str = "\n\nProject notes supplied by the user:\n";

pub(super) fn profile(cx: &App) -> Option<PathBuf> {
    let get = |p: &Preferences| {
        if !p.agents_enabled || p.agents_privacy {
            return None;
        }
        p.agent_memory_path()
    };
    let path = get(cx.global::<Preferences>())?;
    (get(&cx.try_global::<crate::preferences::AppearanceBaseline>()?.0).as_ref() == Some(&path))
        .then_some(path)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Folder {
    path: PathBuf,
    #[cfg(unix)]
    identity: [u64; 2],
}
impl Folder {
    fn resolve(path: &Path) -> Result<Self> {
        ensure!(path.is_absolute(), "Choose an absolute repository path.");
        let path = path
            .canonicalize()
            .context("Choose an existing project folder.")?;
        let meta = path.metadata()?;
        ensure!(
            meta.is_dir() && valid_path(&path),
            "Choose a valid project folder."
        );
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt;
            [meta.dev(), meta.ino()]
        };
        Ok(Self {
            path,
            #[cfg(unix)]
            identity,
        })
    }
}
fn valid_path(path: &Path) -> bool {
    path.is_absolute()
        && path
            .to_str()
            .is_some_and(|s| s.len() <= 4096 && !s.chars().any(hidden))
}
fn hidden(c: char) -> bool {
    c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
}
fn validate(text: &str) -> Result<()> {
    ensure!(
        !text.trim().is_empty()
            && text.len() <= 4096
            && !text.chars().any(|c| c != '\n' && c != '\t' && hidden(c)),
        "Enter up to 4096 bytes of project notes without hidden control characters."
    );
    Ok(())
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Note {
    // A deleted and recreated note needs a new review, even for identical text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    revision: Option<u64>,
    folder: Folder,
    text: String,
}

fn load(path: &Path) -> Result<Vec<Note>> {
    let meta = match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        other => other?,
    };
    ensure!(
        meta.is_file() && meta.len() <= MAX_FILE,
        "Invalid project memory file."
    );
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    ensure!(meta.is_file(), "Expected a regular project memory file.");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid takes no arguments.
        ensure!(
            meta.uid() == unsafe { libc::geteuid() }
                && meta.mode() & 0o077 == 0
                && meta.nlink() == 1,
            "Project memory requires a private file owned by this user."
        );
    }
    let mut bytes = vec![];
    file.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_FILE,
        "Project memory is too large."
    );
    let notes: Vec<Note> = serde_json::from_slice(&bytes)
        .context("Cannot read project memory. Existing file preserved.")?;
    ensure!(notes.len() <= MAX_PROJECTS, "Too many projects in memory.");
    for (i, n) in notes.iter().enumerate() {
        ensure!(
            valid_path(&n.folder.path) && !notes[..i].iter().any(|other| other.folder == n.folder),
            "Invalid or duplicate memory folder."
        );
        validate(&n.text)?;
    }
    Ok(notes)
}

// Return the exact snapshot seen under the save lock. Never print note text
// when reporting the conflict, even through an error chain.
struct SaveConflict(Vec<Note>);
impl std::fmt::Display for SaveConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Project memory changed elsewhere. Review the saved version.")
    }
}
impl std::fmt::Debug for SaveConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, f)
    }
}
impl std::error::Error for SaveConflict {}

enum Change {
    Read,
    Save(Folder, Option<Note>, String),
    Delete(Note),
}
fn note_lock(path: &Path) -> Result<Arc<crate::recovery::Lease>> {
    crate::recovery::Lease::acquire_with_wait(path.into(), Duration::from_millis(200))
        .context("Project memory is busy. Try again.")
}
fn change(path: &Path, dir: &Path, op: Change) -> Result<(Option<Folder>, Vec<Note>)> {
    let _lock = if matches!(op, Change::Read) {
        None
    } else {
        Some(note_lock(path)?)
    };
    let mut notes = load(path)?;
    // A missing folder must not prevent deleting an orphaned note.
    let folder = Folder::resolve(dir).ok();
    match op {
        Change::Read => return Ok((folder, notes)),
        Change::Save(expected, old, text) => {
            ensure!(
                folder.as_ref() == Some(&expected),
                "Project folder changed. Reopen memory."
            );
            validate(&text)?;
            let existing = notes.iter().position(|n| n.folder == expected);
            if existing.map(|i| &notes[i]) != old.as_ref() {
                return Err(SaveConflict(notes).into());
            }
            let note = Note {
                revision: Some(
                    getrandom::u64()
                        .map_err(|_| anyhow::anyhow!("Cannot identify this note revision"))?,
                ),
                folder: expected,
                text,
            };
            if let Some(i) = existing {
                notes[i] = note;
            } else {
                ensure!(
                    notes.len() < MAX_PROJECTS,
                    "Memory is full. Delete an unused note."
                );
                notes.push(note);
            }
        }
        Change::Delete(old) => {
            let i = notes
                .iter()
                .position(|n| n == &old)
                .context("Note changed or deleted. Reopen memory.")?;
            notes.remove(i);
        }
    }
    let bytes = serde_json::to_vec(&notes)?;
    ensure!(bytes.len() as u64 <= MAX_FILE, "Project memory is full.");
    crate::snapshot::atomic_save(path, &bytes)?;
    Ok((folder, notes))
}

#[derive(Clone)]
pub(super) struct Attachment {
    file: PathBuf,
    directory: PathBuf,
    provider: usize,
    note: Note,
    #[cfg(unix)]
    repository: Repository,
}
impl Attachment {
    fn recheck(&self, dir: &Path, provider: usize) -> Result<()> {
        ensure!(
            provider == self.provider
                && dir == self.directory
                && Folder::resolve(dir)? == self.note.folder,
            "Project or provider changed. Review memory again."
        );
        #[cfg(unix)]
        ensure!(
            Repository::inspect(dir)? == self.repository,
            "Repository or branch changed. Review memory again."
        );
        let notes = load(&self.file)?;
        let saved = notes
            .iter()
            .find(|note| note.folder == self.note.folder)
            .context("The attached project note was deleted.")?;
        ensure!(saved == &self.note, "The attached project note changed.");
        Ok(())
    }
    pub(super) fn check_permission(&self, permission: &Weak<PathBuf>) -> Result<()> {
        ensure!(
            permission.upgrade().as_deref() == Some(&self.file),
            "Project memory sharing was cancelled. Review the note again."
        );
        Ok(())
    }
    pub(super) fn authorize(
        &self,
        dir: &Path,
        provider: usize,
        permission: &Weak<PathBuf>,
    ) -> Result<Arc<crate::recovery::Lease>> {
        // Coordinate with saves and deletes through the handoff to the PTY.
        let guard = note_lock(&self.file)?;
        self.recheck(dir, provider)?;
        self.check_permission(permission)?;
        Ok(guard)
    }
    fn prompt_size(&self, task: &str) -> usize {
        task.len() + NOTE_PREFIX.len() + self.note.text.len()
    }
    pub(super) fn check_size(&self, task: &str) -> Result<()> {
        let size = self.prompt_size(task);
        if size > PROMPT_LIMIT {
            anyhow::bail!(
                "Prompt uses {} bytes and exceeds the 8192-byte limit. Shorten the task or detach the note.",
                size
            );
        }
        Ok(())
    }
    fn combined(&self, task: &str) -> String {
        format!("{task}{NOTE_PREFIX}{}", self.note.text)
    }
    pub(super) fn prompt(&self, dir: &Path, provider: usize, task: &str) -> Result<String> {
        self.recheck(dir, provider)?;
        self.check_size(task)?;
        Ok(self.combined(task))
    }
}

#[derive(Default)]
pub(super) struct Memory {
    pub(super) editor: Option<Editor>,
    pub(super) preview: Option<ScrollHandle>,
    pub(super) attached: Option<Attachment>,
    // The launcher is the sole owner. Closing it or entering privacy mode
    // invalidates work already queued on the background executor.
    pending: Option<Arc<PathBuf>>,
    watch: Option<Task<()>>,
    pub(super) stale: Option<(PathBuf, &'static str)>,
}
impl Memory {
    pub(super) fn begin(&mut self, file: PathBuf) -> Weak<PathBuf> {
        self.watch = None;
        self.attached = None;
        self.preview = None;
        Arc::downgrade(self.pending.insert(Arc::new(file)))
    }
    pub(super) fn begin_share(&mut self, note: &Attachment) -> Weak<PathBuf> {
        self.begin(note.file.clone())
    }
    // One-shot consent was consumed even when preparation failed. Never
    // let a second Enter silently retry without the reviewed note.
    pub(super) fn finish_launch(&mut self, failed: bool) {
        if let Some(file) = self.pending.take()
            && failed
        {
            self.stale = Some((file.as_ref().clone(), "Review memory before retrying"));
        }
    }
    fn finish(&mut self) {
        self.pending = None;
    }
}
pub(super) struct Editor {
    file: PathBuf,
    dir: PathBuf,
    folder: Option<Folder>,
    #[cfg(unix)]
    repository: Option<Repository>,
    notes: Vec<Note>,
    field: Entity<TextField>,
    other: Option<usize>,
    conflict: Option<ScrollHandle>,
}
impl Editor {
    fn current(&self) -> Option<&Note> {
        if let Some(i) = self.other {
            return self.notes.get(i);
        }
        self.notes
            .iter()
            .find(|n| Some(&n.folder) == self.folder.as_ref())
    }
    fn dirty(&self, cx: &App) -> bool {
        self.conflict.is_some()
            || self.other.is_none()
                && self.field.read(cx).value() != self.current().map_or("", |n| n.text.as_str())
    }
}

impl Root {
    pub(in crate::window_view) fn enforce_memory_settings(&mut self, cx: &App) {
        if let Some(b) = &mut self.dashboard {
            b.tools.forget_memory(cx);
        }
    }
}
impl Tools {
    pub(in crate::window_view::agent_dashboard) fn forget_memory(&mut self, cx: &App) {
        let file = profile(cx);
        if self
            .memory
            .stale
            .as_ref()
            .is_some_and(|(p, _)| Some(p) != file.as_ref())
            || self
                .memory
                .pending
                .as_deref()
                .is_some_and(|p| Some(p) != file.as_ref())
            || self
                .memory
                .editor
                .as_ref()
                .is_some_and(|e| Some(&e.file) != file.as_ref())
            || self
                .memory
                .attached
                .as_ref()
                .is_some_and(|a| Some(&a.file) != file.as_ref())
        {
            self.memory = Memory::default();
            self.message =
                "Project memory closed because privacy or profile settings changed.".into();
        }
    }
    pub(super) fn attachment(&self, cx: &App) -> Result<Option<Attachment>> {
        ensure!(
            self.memory.stale.is_none(),
            "Project memory changed. Reopen it or continue without a note."
        );
        let Some(a) = self.memory.attached.as_ref() else {
            return Ok(None);
        };
        ensure!(
            self.page == Page::Launch
                && profile(cx).as_ref() == Some(&a.file)
                && self.repo(cx) == a.directory
                && self.provider == a.provider,
            "Project or provider changed. Remove or review the attached note."
        );
        Ok(Some(a.clone()))
    }
}

impl Root {
    // The editor and one-shot attachment share this watch. Dropping Memory
    // or starting a new request cancels it. Launch still checks under lock.
    fn watch_memory(file: PathBuf, w: &mut Window, cx: &mut Cx) -> Task<()> {
        cx.spawn_in(w, async move |root, cx| {
            let mut stamp = None;
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let path = file.clone();
                let (current, result) = cx
                    .background_executor()
                    .spawn(async move {
                        let current = crate::snapshot::file_stamp(&path);
                        let result = (current.is_none() || current != stamp).then(|| load(&path));
                        (current, result)
                    })
                    .await;
                stamp = current;
                let Some(result) = result else { continue };
                if result.is_err() {
                    stamp = None;
                }
                let keep = cx
                    .update(|w, cx| {
                        root.update(cx, |r, cx| r.reconcile_memory(&file, result, w, cx))
                    })
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
    }

    fn reconcile_memory(
        &mut self,
        file: &Path,
        result: Result<Vec<Note>>,
        w: &mut Window,
        cx: &mut Cx,
    ) -> bool {
        if profile(cx).as_deref() != Some(file) {
            return false;
        }
        let Some(b) = &mut self.dashboard else {
            return false;
        };
        let t = &mut b.tools;
        if t.busy || t.page != Page::Launch {
            return false;
        }
        let mut reason = "Project memory unavailable";
        if let Some(e) = &mut t.memory.editor {
            if e.file != file {
                return false;
            }
            if let Ok(notes) = result.as_ref() {
                let latest = notes.iter().find(|n| Some(&n.folder) == e.folder.as_ref());
                let original = e
                    .notes
                    .iter()
                    .find(|n| Some(&n.folder) == e.folder.as_ref());
                let selected = e.current().and_then(|n| notes.iter().position(|v| v == n));
                if original == latest && (e.other.is_none() || selected.is_some()) {
                    if e.notes != *notes {
                        if e.other.is_some() {
                            e.other = selected;
                        }
                        e.notes.clone_from(notes);
                        cx.notify();
                    }
                    return true;
                }
                reason = if latest.is_none() && original.is_some() {
                    "Project note deleted"
                } else {
                    "Project memory changed"
                };
            }
            if e.dirty(cx) || e.field.read(cx).is_composing() {
                if let Ok(notes) = result {
                    e.notes = notes;
                    e.conflict = Some(ScrollHandle::new());
                    t.message.clear();
                } else {
                    t.message = "Cannot read project memory. Your draft is still here.".into();
                }
                cx.notify();
                return true;
            }
        } else if let Some(a) = &t.memory.attached {
            if a.file != file {
                return false;
            }
            if let Ok(notes) = result {
                reason = match notes.iter().find(|n| n.folder == a.note.folder) {
                    Some(n) if n == &a.note => return true,
                    Some(_) => "Project note changed",
                    None => "Project note deleted",
                };
            }
        } else {
            return false;
        }
        t.memory.editor = None;
        t.memory.attached = None;
        t.memory.preview = None;
        b.focus.focus(w);
        t.memory.stale = Some((file.to_owned(), reason));
        t.message.clear();
        cx.notify();
        false
    }

    fn memory_request(&mut self, op: Change, w: &mut Window, cx: &mut Cx) {
        let Some(file) = profile(cx) else { return };
        let Some(board) = self.dashboard.as_mut() else {
            return;
        };
        let t = &mut board.tools;
        if t.page != Page::Launch || t.tasks.drafting || t.busy {
            return;
        }
        let dir = t.repo(cx);
        if !matches!(op, Change::Read)
            && !t
                .memory
                .editor
                .as_ref()
                .is_some_and(|e| e.file == file && e.dir == dir)
        {
            return;
        }
        let message = match &op {
            Change::Read => "",
            Change::Save(..) => "Saved on this device. Attach separately to share.",
            Change::Delete(_) => "Project note deleted.",
        };
        board.focus.focus(w);
        let focus = board.focus.clone();
        t.busy = true;
        t.message.clear();
        let permission = t.memory.begin(file.clone());
        let job = cx.background_executor().spawn({
            let file = file.clone();
            let dir = dir.clone();
            async move {
                let (folder, notes) = change(&file, &dir, op)?;
                #[cfg(unix)]
                let repository = Repository::inspect(&dir).ok();
                #[cfg(not(unix))]
                let repository = ();
                Ok::<_, anyhow::Error>((folder, notes, repository))
            }
        });
        cx.spawn_in(w, async move |root, cx| {
            let result = job.await;
            let _ = cx.update(|w, cx| {
                root.update(cx, |r, cx| {
                    let Some(board) = &mut r.dashboard else {
                        return;
                    };
                    if board.focus != focus || board.tools.page != Page::Launch {
                        return;
                    }
                    let t = &mut board.tools;
                    t.busy = false;
                    cx.notify();
                    let valid = permission.strong_count() != 0;
                    t.memory.finish();
                    if !valid || profile(cx).as_ref() != Some(&file) || t.repo(cx) != dir {
                        t.memory = Memory::default();
                        t.message = "Project or profile changed. Reopen memory.".into();
                        return;
                    }
                    if result.is_ok() || t.memory.editor.is_some() {
                        t.memory.watch = Some(Self::watch_memory(file.clone(), w, cx));
                    }
                    let (folder, notes, _repository) = match result {
                        Ok(data) => data,
                        Err(e) => {
                            match (e.downcast::<SaveConflict>(), t.memory.editor.as_mut()) {
                                (Ok(SaveConflict(notes)), Some(editor)) => {
                                    editor.notes = notes;
                                    editor.conflict = Some(ScrollHandle::new());
                                }
                                (Err(error), _) => t.message = error.to_string(),
                                (Ok(error), None) => t.message = error.to_string(),
                            }
                            return;
                        }
                    };
                    let text = notes
                        .iter()
                        .find(|n| Some(&n.folder) == folder.as_ref())
                        .map_or("", |n| n.text.as_str());
                    let field = cx.new(|cx| TextField::project_note(text, cx));
                    cx.subscribe_in(&field, w, |r, field, event: &EditEvent, w, cx| {
                        let Some(b) = &mut r.dashboard else { return };
                        if !b
                            .tools
                            .memory
                            .editor
                            .as_ref()
                            .is_some_and(|e| &e.field == field)
                        {
                            return;
                        }
                        match event {
                            EditEvent::Cancelled | EditEvent::Submitted { .. } => b.focus.focus(w),
                            EditEvent::Changed(_) => b.tools.message.clear(),
                        }
                        cx.notify();
                    })
                    .detach();
                    t.memory.stale = None;
                    t.memory.editor = Some(Editor {
                        file,
                        dir,
                        folder,
                        #[cfg(unix)]
                        repository: _repository,
                        notes,
                        field,
                        other: None,
                        conflict: None,
                    });
                    t.message = message.into();
                    board.focus.focus(w);
                })
            });
        })
        .detach();
    }

    pub(super) fn memory_action(&mut self, key: &str, w: &mut Window, cx: &mut Cx) -> bool {
        let Some(board) = self.dashboard.as_mut() else {
            return false;
        };
        let t = &mut board.tools;
        if t.page != Page::Launch || t.tasks.drafting || t.busy {
            return false;
        }
        t.forget_memory(cx);
        if t.memory.stale.is_some() {
            match key {
                "m" => self.memory_request(Change::Read, w, cx),
                "x" | "escape" => {
                    t.memory = Memory::default();
                    t.message.clear();
                }
                _ => {}
            }
            return true;
        }
        if key == "x" && t.memory.attached.is_some() && t.memory.editor.is_none() {
            t.memory = Memory::default();
            t.message.clear();
            return true;
        }
        if let Some(scroll) = &t.memory.preview {
            match key {
                "escape" | "p" => t.memory.preview = None,
                _ => {
                    scroll_page(scroll, key);
                }
            }
            return true;
        }
        let Some(e) = t.memory.editor.as_mut() else {
            match key {
                "p" if t.memory.attached.is_some() => {
                    board.focus.focus(w);
                    t.memory.preview = Some(ScrollHandle::new());
                }
                "m" if profile(cx).is_some() => self.memory_request(Change::Read, w, cx),
                _ => return false,
            }
            return true;
        };
        let dirty = e.dirty(cx);
        let current = e.current().cloned();
        let folder = e.folder.clone();
        let field = e.field.clone();
        if field.read(cx).is_composing() {
            return true;
        }
        match key {
            "tab" | "e" if folder.is_some() && e.other.is_none() => {
                if field.read(cx).focus.is_focused(w) {
                    board.focus.focus(w)
                } else {
                    field.read(cx).focus.focus(w)
                }
            }
            "k" if e.conflict.is_some() => {
                // Acknowledge only. A subsequent explicit save checks the
                // reviewed revision again, including a concurrent deletion.
                e.conflict = None;
                board.focus.focus(w);
            }
            _ if e
                .conflict
                .as_ref()
                .is_some_and(|scroll| scroll_page(scroll, key)) => {}
            "s" if dirty && e.conflict.is_none() && folder.is_some() => {
                let text = field.read(cx).value().to_string();
                self.memory_request(Change::Save(folder.unwrap(), current, text), w, cx);
            }
            "a" if !dirty && e.other.is_none() && current.is_some() => {
                #[cfg(unix)]
                let Some(repository) = e.repository.clone() else {
                    t.message =
                        "Cannot verify the repository. Check the folder and reopen memory.".into();
                    return true;
                };
                t.memory.attached = Some(Attachment {
                    #[cfg(unix)]
                    repository,
                    file: e.file.clone(),
                    directory: e.dir.clone(),
                    provider: t.provider,
                    note: current.unwrap(),
                });
                t.memory.editor = None;
                t.message.clear();
                board.focus.focus(w);
            }
            "escape" if !dirty => {
                t.memory = Memory::default();
                t.message.clear();
                board.focus.focus(w);
            }
            "escape" | "d" | "r"
                if key == "escape"
                    || (key == "r" && e.conflict.is_some())
                    || (key == "d" && !dirty && current.is_some()) =>
            {
                let reload = key == "r";
                let deleting = key == "d";
                let Some(permit) = cx.global::<PromptGate>().acquire() else {
                    return true;
                };
                let (question, detail, verb) = if reload {
                    ("Discard your draft and reload?", "Load the latest project memory from this device. If the note was deleted, the editor will be empty.".to_owned(), "Reload")
                } else if deleting {
                    (
                        "Delete this project note?",
                        format!(
                            "Remove the local note for {}. Previously shared copies remain with the provider.",
                            current.as_ref().unwrap().folder.path.display()
                        ),
                        "Delete note",
                    )
                } else {
                    (
                        "Discard your edits?",
                        "Saved project memory will stay unchanged.".to_owned(),
                        "Discard",
                    )
                };
                let answer = w.prompt(
                    PromptLevel::Warning,
                    question,
                    Some(&detail),
                    &["Cancel", verb],
                    cx,
                );
                cx.spawn_in(w, async move |root, cx| {
                    let ok = matches!(answer.await, Ok(1));
                    drop(permit);
                    if !ok {
                        return;
                    }
                    let _ = cx.update(|w, cx| {
                        root.update(cx, |r, cx| {
                            let Some(b) = &mut r.dashboard else { return };
                            if !b.tools.memory.editor.as_ref().is_some_and(|e| {
                                e.field == field
                                    && e.current() == current.as_ref()
                                    && Some(&e.file) == profile(cx).as_ref()
                            }) {
                                return;
                            }
                            if reload {
                                r.memory_request(Change::Read, w, cx)
                            } else if deleting {
                                r.memory_request(Change::Delete(current.unwrap()), w, cx)
                            } else {
                                b.tools.memory = Memory::default();
                                b.tools.message.clear();
                                b.focus.focus(w);
                            }
                            cx.notify();
                        })
                    });
                })
                .detach();
            }
            "left" | "right" if !dirty => {
                let choices = std::iter::once(None)
                    .chain(
                        e.notes
                            .iter()
                            .enumerate()
                            .filter(|(_, n)| Some(&n.folder) != folder.as_ref())
                            .map(|(i, _)| Some(i)),
                    )
                    .collect::<Vec<_>>();
                let pos = choices.iter().position(|&v| v == e.other).unwrap_or(0);
                e.other = choices
                    [(pos + if key == "left" { choices.len() - 1 } else { 1 }) % choices.len()];
                t.message.clear();
                board.focus.focus(w);
            }
            _ => {}
        }
        true
    }
}

fn action(key: &'static str, label: &'static str, cx: &Cx) -> Stateful<Div> {
    button(
        SharedString::from(format!("memory-{key}")),
        label,
        false,
        cx,
        move |r, w, cx| {
            r.memory_action(key, w, cx);
        },
    )
    .child(crate::keycap::cap(match key {
        "escape" => "Esc".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        _ => key.to_uppercase(),
    }))
}

fn provider_name(provider: usize) -> &'static str {
    if provider == 0 {
        "Codex"
    } else {
        "Claude Code"
    }
}
fn size_label(note: &Attachment, task: &str) -> Div {
    let size = note.prompt_size(task);
    let over = size.saturating_sub(PROMPT_LIMIT);
    let text = if over > 0 {
        format!("{size} / {PROMPT_LIMIT} bytes · {over} over limit")
    } else {
        format!("{size} / {PROMPT_LIMIT} bytes")
    };
    muted(text)
        .text_xs()
        .when(over > 0, |d| d.text_color(color::warning()))
}

pub(super) fn control(t: &Tools, cx: &Cx) -> Div {
    let line = row().child(action("m", "Project memory", cx));
    let Some(note) = &t.memory.attached else {
        return line.child(muted("Nothing attached").text_xs());
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            line.child(action("p", "Preview prompt", cx))
                .child(action("x", "Detach", cx)),
        )
        .child(
            row()
                .justify_between()
                .child(badge(
                    format!("Attached once · {}", provider_name(note.provider)),
                    color::accent(),
                ))
                .child(size_label(note, &t.value(3, cx))),
        )
}

pub(super) fn preview(t: &Tools, cx: &Cx) -> Option<Div> {
    if let Some((_, reason)) = &t.memory.stale {
        return Some(
            panel()
                .p_4()
                .gap_3()
                .debug_selector(|| "memory-stale".into())
                .child(title(*reason))
                .when(!t.message.is_empty(), |d| {
                    d.child(muted(t.message.clone()).text_color(color::warning()))
                })
                .child(muted("Nothing is attached. Your task is unchanged."))
                .child(
                    row()
                        .child(action("x", "Continue without note", cx))
                        .child(action("m", "Reopen memory", cx).ml_auto()),
                ),
        );
    }
    let scroll = t.memory.preview.as_ref()?;
    let note = t.memory.attached.as_ref()?;
    if profile(cx).as_ref() != Some(&note.file) {
        return None;
    }
    let task = t.value(3, cx);
    let mut body = panel()
        .p_4()
        .gap_3()
        .debug_selector(|| "memory-prompt-preview".into())
        .child(
            row()
                .child(action("escape", "‹ Back", cx).mr_2())
                .child(title("Prompt preview")),
        )
        .child(
            row()
                .justify_between()
                .child(badge(
                    format!("{} · One launch", provider_name(note.provider)),
                    color::accent(),
                ))
                .child(size_label(note, &task)),
        )
        .child(muted(note.directory.display().to_string()).font_family(FONT_FAMILY));
    if task.is_empty() || task.starts_with('-') {
        body = body.child(
            muted("Enter a task without a leading dash before launching.")
                .text_color(color::warning()),
        );
    } else if note.check_size(&task).is_err() {
        body = body.child(
            muted("Shorten the task or detach the note before launching.")
                .text_color(color::warning()),
        );
    }
    Some(
        body.child(
            div()
                .id("memory-prompt-text")
                .track_scroll(scroll)
                .max_h(px(275.))
                .overflow_y_scroll()
                .rounded_md()
                .bg(color::background())
                .p_3()
                .text_sm()
                .font_family(FONT_FAMILY)
                .child(note.combined(&task)),
        )
        .child(muted(
            "Launch sends this prompt as a command argument. Saved tasks exclude the note.",
        ))
        .child(
            row()
                .justify_between()
                .child(crate::keycap::pair("PgUp/PgDn", "Scroll"))
                .child(action("x", "Detach", cx)),
        ),
    )
}

pub(super) fn view(t: &Tools, cx: &Cx) -> Div {
    let e = t.memory.editor.as_ref().unwrap();
    let dirty = e.dirty(cx);
    let other = e.other.is_some();
    let current = e.current();
    let dir = current
        .map(|n| &n.folder.path)
        .or_else(|| e.folder.as_ref().map(|f| &f.path))
        .unwrap_or(&e.dir);
    let mut context = row().child(badge(
        if other {
            "Saved folder · Delete only"
        } else {
            "Launch folder"
        },
        color::accent(),
    ));
    #[cfg(unix)]
    if !other && let Some(Repository::Git { head, .. }) = &e.repository {
        let reference = if let Some(commit) = head.strip_prefix("detached ") {
            format!("Detached · {}", &commit[..8])
        } else {
            format!("Branch · {head}")
        };
        context = context.child(muted(reference).truncate().min_w_0().ml_auto());
    }
    let mut body = panel()
        .p_4()
        .gap_3()
        .child(
            row()
                .gap_3()
                .child(action("escape", "‹ Back", cx))
                .child(title("Project memory")),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(context)
                .child(div().text_sm().child(dir.display().to_string())),
        )
        .child(muted("Saved as plain text on this device. Keep secrets out.").text_xs());
    if other {
        body=body.child(muted("Open this folder in the launcher to edit its note. You can delete it here even if the folder has moved."));
    } else if e.folder.is_none() {
        body = body.child(muted(
            "Choose an existing project folder in Launch to save or attach a note.",
        ));
    } else {
        body = body
            .child(
                row()
                    .justify_between()
                    .child(action("e", "Edit", cx))
                    .child(crate::keycap::pair("Shift+Enter", "New line")),
            )
            .child(
                div()
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(color::selected_border())
                    .bg(color::background())
                    .child(e.field.clone()),
            )
            .child(
                muted(format!(
                    "{} / 4096 bytes · {}",
                    e.field.read(cx).value().len(),
                    if dirty {
                        "Unsaved changes"
                    } else if current.is_some() {
                        "Saved locally"
                    } else {
                        "No saved note"
                    }
                ))
                .text_xs(),
            );
    }
    let mut actions = row();
    if let Some(scroll) = &e.conflict {
        let mut review = div()
            .flex()
            .flex_col()
            .gap_2()
            .debug_selector(|| "memory-conflict".into())
            .child(
                row()
                    .child(badge(
                        if current.is_some() {
                            "Saved note changed"
                        } else {
                            "Saved note deleted"
                        },
                        color::warning(),
                    ))
                    .when(current.is_some(), |d| {
                        d.child(crate::keycap::pair("PgUp/PgDn", "Scroll").ml_auto())
                    }),
            );
        if let Some(saved) = current {
            review = review.child(
                div()
                    .id("memory-saved-version")
                    .track_scroll(scroll)
                    .max_h(px(128.))
                    .overflow_y_scroll()
                    .rounded_md()
                    .bg(color::background())
                    .p_3()
                    .text_sm()
                    .font_family(FONT_FAMILY)
                    .child(saved.text.clone()),
            );
        }
        body = body.child(review.child(muted(if current.is_some() {
            "Keep your draft to edit it before saving, or reload the saved note."
        } else {
            "Keep your draft to save it again, or reload to start with an empty note."
        })));
        actions = actions
            .child(action("r", "Reload…", cx))
            .child(action("k", "Keep draft", cx).ml_auto());
    } else if dirty {
        actions = actions.child(primary(action("s", "Save locally", cx)).py_1().ml_auto());
    } else {
        if current.is_some() {
            actions = actions.child(action("d", "Delete", cx).text_color(color::danger()));
        }
        if !other && current.is_some() {
            let provider = provider_name(t.provider);
            #[cfg(unix)]
            let verified = e.repository.is_some();
            #[cfg(not(unix))]
            let verified = true;
            if verified {
                body = body.child(div().flex().flex_col().gap_1().p_3().rounded_md().bg(color::background())
                    .child(title(format!("Share once with {provider}")).text_sm())
                    .child(muted("Launch appends this note to the prompt. It can appear in process listings and provider history.").text_sm()));
                actions = actions.child(primary(action("a", "Attach once", cx)).py_1().ml_auto());
            } else {
                body = body.child(
                    muted(
                        "Cannot verify the repository. Check the launch folder and reopen memory.",
                    )
                    .text_color(color::warning()),
                );
            }
        }
        if e.notes.iter().any(|n| Some(&n.folder) != e.folder.as_ref()) {
            body = body.child(row().child(action("left", "Previous", cx)).child(action(
                "right",
                "Next folder",
                cx,
            )));
        }
    }
    body.child(actions)
}

#[cfg(test)]
mod tests {
    use super::{Attachment, Change, Folder, change, load, validate};
    use std::fs;

    #[cfg(unix)]
    #[test]
    fn agent_memory_rechecks_repository_and_revision_at_launch() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path();
        let file = path.join("notes.json");
        let git = path.join(".git");
        fs::create_dir(&git)?;
        let head = git.join("HEAD");
        fs::write(&head, "ref: refs/heads/main")?;
        let folder = Folder::resolve(path)?;
        let save = || Change::Save(folder.clone(), None, "reviewed".into());
        let note = change(&file, path, save())?.1.remove(0);
        let attachment = Attachment {
            file: file.clone(),
            directory: path.into(),
            provider: 1,
            note: note.clone(),
            repository: super::Repository::inspect(path)?,
        };
        let mut memory = super::Memory::default();
        let permission = memory.begin_share(&attachment);
        let lock = attachment.authorize(path, 1, &permission)?;
        assert!(change(&file, path, Change::Delete(note.clone())).is_err());
        drop(lock);
        fs::write(&head, "ref: refs/heads/other")?;
        assert!(attachment.authorize(path, 1, &permission).is_err());
        fs::write(&head, "ref: refs/heads/main")?;
        attachment.authorize(path, 1, &permission)?;
        memory.finish();
        assert!(attachment.authorize(path, 1, &permission).is_err());
        let permission = memory.begin_share(&attachment);
        change(&file, path, Change::Delete(note.clone()))?;
        let recreated = change(&file, path, save())?.1.remove(0);
        assert_ne!(note.revision, recreated.revision);
        assert_eq!(
            attachment
                .authorize(path, 1, &permission)
                .err()
                .unwrap()
                .to_string(),
            "The attached project note changed."
        );
        assert!(change(&file, path, Change::Delete(note)).is_err());
        Ok(())
    }

    #[test]
    fn agent_memory_is_scoped_and_rejects_conflicting_edits() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("memory.json");
        let a = dir.path().join("one");
        let b = dir.path().join("two");
        fs::create_dir(&a)?;
        fs::create_dir(&b)?;
        let folder = Folder::resolve(&a)?;
        assert!(change(&file, &a, Change::Read)?.1.is_empty());
        assert!(!file.exists());
        let save = || Change::Save(folder.clone(), None, "first".into());
        let first = change(&file, &a, save())?.1.remove(0);
        // Old notes have no revision. An explicit save upgrades the record.
        let mut legacy = first.clone();
        legacy.revision = None;
        let bytes = serde_json::to_vec(&[legacy.clone()])?;
        fs::write(&file, &bytes)?;
        assert_eq!(load(&file)?, vec![legacy.clone()]);
        let first = change(
            &file,
            &a,
            Change::Save(folder.clone(), Some(legacy), "first".into()),
        )?
        .1
        .remove(0);
        assert!(first.revision.is_some());
        let attach = Attachment {
            #[cfg(unix)]
            repository: crate::git_context::Repository::inspect(&a)?,
            file: file.clone(),
            directory: a.clone(),
            provider: 0,
            note: first.clone(),
        };
        assert!(attach.prompt(&a, 0, "task")?.ends_with("first"));
        assert!(attach.prompt(&a, 1, "task").is_err());
        assert!(attach.prompt(&b, 0, "task").is_err());
        let task = format!(
            "é{}",
            "x".repeat(super::PROMPT_LIMIT - attach.prompt_size("é"))
        );
        let combined = attach.prompt(&a, 0, &task)?;
        assert_eq!(combined.len(), 8192);
        assert_eq!(combined, attach.combined(&task));
        assert!(attach.prompt(&a, 0, &format!("{task}x")).is_err());
        assert!(change(&file, &a, save()).is_err());
        change(
            &file,
            &b,
            Change::Save(Folder::resolve(&b)?, None, "unrelated".into()),
        )?;
        assert!(!attach.prompt(&a, 0, "task")?.contains("unrelated"));
        let edit = || Change::Save(folder.clone(), Some(first.clone()), "second".into());
        let second = change(&file, &a, edit())?.1.remove(0);
        assert!(attach.prompt(&a, 0, "task").is_err());
        assert!(change(&file, &a, edit()).is_err());
        assert!(change(&file, &a, Change::Delete(first)).is_err());
        fs::rename(&a, dir.path().join("moved"))?;
        assert!(
            change(
                &file,
                &a,
                Change::Save(folder.clone(), Some(second.clone()), "x".into())
            )
            .is_err()
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::create_dir(&a)?;
            assert_ne!(folder, Folder::resolve(&a)?);
            assert_eq!(fs::metadata(&file)?.permissions().mode() & 0o077, 0);
            let alias = dir.path().join("link");
            std::os::unix::fs::symlink(&file, &alias)?;
            assert!(load(&alias).is_err());
        }
        let notes = change(&file, &a, Change::Delete(second))?.1;
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].text, "unrelated");
        fs::write(&file, "{bad")?;
        assert!(change(&file, &b, Change::Delete(notes[0].clone())).is_err());
        assert_eq!(fs::read_to_string(&file)?, "{bad");
        for text in ["   ", "hello\0", "hide\u{202e}", "🦀".repeat(1025).as_str()] {
            assert!(validate(text).is_err());
        }
        Ok(())
    }

    #[cfg(all(unix, feature = "ui-tests"))]
    #[gpui::test]
    fn agent_memory_peer_deletes_during_launch(cx: &mut gpui::TestAppContext) {
        use crate::{
            Preferences,
            preferences::AppearanceBaseline,
            window_view::agent_ui_tests::{setup, workspace},
        };
        const PEER: &str = "RMUX_TEST_NOTE_PEER";
        const TEXT: &str = "Check the retry policy in the sandbox.";
        // A separate process uses the same store and lease, with no desktop
        // app activation or provider credentials.
        if let Some(mode) = std::env::var_os(PEER) {
            let dir = std::env::current_dir().unwrap();
            assert_eq!(
                fs::read(dir.join("memory-test-only")).unwrap(),
                b"temporary profile"
            );
            let file = Preferences::agent_test_profile(dir.join("config.json"))
                .agent_memory_path()
                .unwrap();
            let notes = load(&file).unwrap();
            assert_eq!(notes.len(), 1);
            let note = &notes[0];
            assert_eq!(note.folder, Folder::resolve(&dir).unwrap());
            assert_eq!(note.text, TEXT);
            let deletion = change(&file, &dir, Change::Delete(note.clone()));
            if mode == "busy" {
                assert!(deletion.err().unwrap().to_string().contains("busy"));
            } else {
                assert_eq!(mode, "delete");
                deletion.unwrap();
            }
            println!("peer completed");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        fs::write(dir.join("memory-test-only"), "temporary profile").unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.join("config.json"));
        prefs.agents_enabled = true;
        let file = prefs.agent_memory_path().unwrap();
        cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
        });
        let save = || {
            change(
                &file,
                &dir,
                Change::Save(Folder::resolve(&dir).unwrap(), None, TEXT.into()),
            )
            .unwrap()
        };
        save();
        let peer_dir = dir.clone();
        let peer = move |mode: &str| {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "agent_memory_peer_deletes_during_launch",
                    "--test-threads=1",
                    "--nocapture",
                ])
                .env(PEER, mode)
                .current_dir(&peer_dir)
                .output()
                .unwrap();
            assert!(
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout).contains("peer completed"),
                "{output:?}"
            );
        };
        let h = cx.add_window(workspace);
        let keys = |cx: &mut gpui::TestAppContext, key: &str| {
            cx.simulate_keystrokes(h.into(), key);
            cx.run_until_parked();
        };
        cx.run_until_parked();
        keys(cx, "ctrl-alt-a n");
        h.update(cx, |r, _, cx| {
            for (i, text) in [
                (0, dir.to_str().unwrap()),
                (3, "Review checkout retries."),
                (4, "Checkout"),
            ] {
                r.tool().fields[i].update(cx, |f, cx| f.replace_draft(text, cx));
            }
            r.tool().isolated = false;
            r.tool().split = false;
        })
        .unwrap();
        keys(cx, "enter m");
        keys(cx, "a p");
        peer("delete");
        cx.background_executor
            .advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
        h.update(cx, |r, _, _| assert!(r.tool().memory.stale.is_some()))
            .unwrap();
        save();
        keys(cx, "m");
        keys(cx, "a");
        let marker = dir.join("started");
        let dest = marker.clone();
        h.update(cx, |r, w, cx| {
            let attachment = r.tool().attachment(cx).unwrap().unwrap();
            let mut sharing = super::Memory::default();
            let permission = sharing.begin_share(&attachment);
            let guard = attachment.authorize(&dir, 0, &permission).unwrap();
            peer("busy");
            drop(guard);
            assert_eq!(load(&file).unwrap().len(), 1);
            r.launch_with(w, cx, None, move |_, prompt| {
                assert!(prompt.ends_with(TEXT));
                peer("delete");
                Ok(vec!["/usr/bin/touch".into(), dest.into_os_string()])
            });
        })
        .unwrap();
        cx.run_until_parked();
        assert!(load(&file).unwrap().is_empty());
        assert!(!marker.exists());
        h.update(cx, |r, _, _| {
            let t = r.tool();
            assert_eq!(t.message, "The attached project note was deleted.");
            assert!(t.memory.stale.is_some());
        })
        .unwrap();
        keys(cx, "enter");
        h.update(cx, |r, w, cx| {
            r.launch_with(w, cx, None, |_, _| panic!("retried without a note"));
            assert!(!r.tool().busy);
            assert_eq!(r.workspace_state.entries.len(), 2);
        })
        .unwrap();
        keys(cx, "x");
        h.update(cx, |r, _, cx| {
            assert!(r.tool().attachment(cx).unwrap().is_none());
            assert_eq!(r.tool().value(3, cx), "Review checkout retries.");
        })
        .unwrap();
    }

    #[cfg(all(unix, feature = "ui-tests"))]
    #[gpui::test]
    fn agent_memory_two_windows_revoke_and_compare(cx: &mut gpui::TestAppContext) {
        use crate::{
            Preferences,
            preferences::AppearanceBaseline,
            window_view::agent_ui_tests::{setup, workspace},
        };
        let tmp = tempfile::tempdir().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(tmp.path().join("config.json"));
        prefs.agents_enabled = true;
        let file = prefs.agent_memory_path().unwrap();
        cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
        });
        let dir = tmp.path();
        change(
            &file,
            dir,
            Change::Save(
                Folder::resolve(dir).unwrap(),
                None,
                "Run the checkout tests.".into(),
            ),
        )
        .unwrap();
        let h = cx.add_window(workspace);
        let peer = cx.add_window(workspace);
        let keys =
            |cx: &mut gpui::TestAppContext, handle: gpui::WindowHandle<super::Root>, key: &str| {
                cx.simulate_keystrokes(handle.into(), key);
                cx.run_until_parked();
            };
        let tick = |cx: &mut gpui::TestAppContext| {
            cx.background_executor
                .advance_clock(std::time::Duration::from_secs(2));
            cx.run_until_parked();
        };
        cx.run_until_parked();
        for window in [h, peer] {
            keys(cx, window, "ctrl-alt-a n");
            window
                .update(cx, |r, _, cx| {
                    r.tool().fields[0]
                        .update(cx, |f, cx| f.replace_draft(dir.to_str().unwrap(), cx));
                    r.tool().fields[3]
                        .update(cx, |f, cx| f.replace_draft("Review checkout retries.", cx));
                })
                .unwrap();
            keys(cx, window, "enter m");
        }
        keys(cx, h, "a p");
        let other = dir.join("other");
        fs::create_dir(&other).unwrap();
        change(
            &file,
            &other,
            Change::Save(Folder::resolve(&other).unwrap(), None, "Unrelated".into()),
        )
        .unwrap();
        tick(cx);
        h.update(cx, |r, _, _| assert!(r.tool().memory.preview.is_some()))
            .unwrap();
        keys(cx, peer, "d");
        cx.simulate_prompt_answer("Delete note");
        cx.run_until_parked();
        tick(cx);
        h.update(cx, |r, _, cx| {
            let t = r.tool();
            assert!(t.memory.attached.is_none() && t.memory.preview.is_none());
            assert!(t.attachment(cx).is_err());
            assert_eq!(t.memory.stale.as_ref().unwrap().1, "Project note deleted");
            assert_eq!(t.value(3, cx), "Review checkout retries.");
        })
        .unwrap();
        keys(cx, h, "enter u");
        assert!(
            gpui::VisualTestContext::from_window(h.into(), cx)
                .debug_bounds("memory-stale")
                .is_some()
        );
        keys(cx, h, "m");
        keys(cx, h, "e a enter");
        keys(cx, peer, "e b enter s");
        tick(cx);
        h.update(cx, |r, _, cx| {
            let e = r.tool().memory.editor.as_ref().unwrap();
            assert!(e.conflict.is_some());
            assert_eq!(e.field.read(cx).value(), "a");
            assert_eq!(e.current().unwrap().text, "b");
        })
        .unwrap();
        keys(cx, h, "k s");
        tick(cx);
        peer.update(cx, |r, _, _| {
            assert!(r.tool().memory.editor.is_none());
            assert!(r.tool().memory.stale.is_some());
        })
        .unwrap();
        keys(cx, peer, "x");
        peer.update(cx, |r, _, cx| {
            assert!(r.tool().attachment(cx).unwrap().is_none())
        })
        .unwrap();
        assert_eq!(
            load(&file)
                .unwrap()
                .iter()
                .find(|n| n.folder.path == dir.canonicalize().unwrap())
                .unwrap()
                .text,
            "a"
        );
    }

    #[cfg(all(unix, feature = "ui-tests"))]
    #[gpui::test]
    fn agent_memory_compare_concurrent_edits(cx: &mut gpui::TestAppContext) {
        use crate::{
            Preferences,
            preferences::AppearanceBaseline,
            window_view::agent_ui_tests::{setup, workspace},
        };
        let tmp = tempfile::tempdir().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(tmp.path().join("config.json"));
        prefs.agents_enabled = true;
        let file = prefs.agent_memory_path().unwrap();
        cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
        });
        let h = cx.add_window(workspace);
        let keys = |cx: &mut gpui::TestAppContext, key: &str| {
            cx.simulate_keystrokes(h.into(), key);
            cx.run_until_parked();
        };
        cx.run_until_parked();
        keys(cx, "ctrl-alt-a n");
        h.update(cx, |r, _, cx| {
            r.tool().fields[0].update(cx, |f, cx| {
                f.replace_draft(tmp.path().to_str().unwrap(), cx)
            });
        })
        .unwrap();
        keys(cx, "enter m");
        let draft = "Run checkout tests before changing the retry policy.";
        h.update(cx, |r, _, cx| {
            r.tool()
                .memory
                .editor
                .as_ref()
                .unwrap()
                .field
                .update(cx, |f, cx| f.replace_draft(draft, cx));
        })
        .unwrap();
        let folder = Folder::resolve(tmp.path()).unwrap();
        let save = |old, text: &str| {
            change(
                &file,
                tmp.path(),
                Change::Save(folder.clone(), old, text.into()),
            )
            .unwrap()
            .1
            .remove(0)
        };
        let first = save(
            None,
            "Use the sandbox payment gateway for checkout tests.\nKeep request IDs stable across retries.",
        );
        keys(cx, "s");
        assert!(
            gpui::VisualTestContext::from_window(h.into(), cx)
                .debug_bounds("memory-conflict")
                .is_some()
        );
        keys(cx, "s a d");
        assert_eq!(load(&file).unwrap(), vec![first.clone()]);
        let second = save(Some(first), &"An updated convention.\n".repeat(38));
        keys(cx, "k s");
        keys(cx, "pagedown");
        h.update(cx, |r, _, cx| {
            let e = r.tool().memory.editor.as_ref().unwrap();
            assert_eq!(e.field.read(cx).value(), draft);
            assert_eq!(e.current(), Some(&second));
            assert!(e.conflict.as_ref().unwrap().offset().y < gpui::px(0.));
        })
        .unwrap();
        change(&file, tmp.path(), Change::Delete(second)).unwrap();
        keys(cx, "k s");
        keys(cx, "s a");
        assert!(load(&file).unwrap().is_empty());
        h.update(cx, |r, _, cx| {
            let e = r.tool().memory.editor.as_ref().unwrap();
            assert!(e.current().is_none() && e.conflict.is_some());
            assert_eq!(e.field.read(cx).value(), draft);
        })
        .unwrap();
        keys(cx, "k");
        assert!(load(&file).unwrap().is_empty());
        keys(cx, "s");
        assert_eq!(load(&file).unwrap()[0].text, draft);
        h.update(cx, |r, _, cx| {
            assert!(r.tool().attachment(cx).unwrap().is_none())
        })
        .unwrap();
        let saved = load(&file).unwrap().remove(0);
        save(Some(saved), "Revised while editing.");
        keys(cx, "e z enter s");
        keys(cx, "r");
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        h.update(cx, |r, _, cx| {
            let e = r.tool().memory.editor.as_ref().unwrap();
            assert!(e.conflict.is_some() && e.field.read(cx).value().contains('z'));
        })
        .unwrap();
        keys(cx, "r");
        cx.simulate_prompt_answer("Reload");
        cx.run_until_parked();
        h.update(cx, |r, _, cx| {
            let e = r.tool().memory.editor.as_ref().unwrap();
            assert!(!e.dirty(cx));
            assert_eq!(e.field.read(cx).value(), "Revised while editing.");
        })
        .unwrap();
    }

    #[cfg(all(unix, feature = "ui-tests"))]
    #[gpui::test]
    fn agent_memory_edit_attach_revoke_and_delete(cx: &mut gpui::TestAppContext) {
        use crate::{
            Preferences,
            preferences::AppearanceBaseline,
            window_view::agent_ui_tests::{setup, workspace},
        };
        let tmp = tempfile::tempdir().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(tmp.path().join("config.json"));
        prefs.agents_enabled = true;
        let file = prefs.agent_memory_path().unwrap();
        cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs.clone()));
        });
        let h = cx.add_window(workspace);
        cx.run_until_parked();
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a n");
        h.update(cx, |r, _, cx| {
            let t = r.tool();
            t.fields[0].update(cx, |f, cx| {
                f.replace_draft(tmp.path().to_str().unwrap(), cx)
            });
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "enter u");
        h.update(cx, |r, _, _| assert!(r.tool().usage)).unwrap();
        cx.simulate_keystrokes(h.into(), "u m");
        cx.run_until_parked();
        cx.simulate_keystrokes(h.into(), "e a shift-enter s enter");
        assert!(!file.exists());
        cx.simulate_keystrokes(h.into(), "s");
        cx.run_until_parked();
        assert_eq!(load(&file).unwrap()[0].text, "a\ns");
        h.update(cx, |r, _, cx| {
            assert!(r.tool().attachment(cx).unwrap().is_none())
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "a");
        h.update(cx, |r, _, cx| {
            assert!(r.tool().attachment(cx).unwrap().is_some());
            assert_eq!(r.tool().spec(cx).task, "");
        })
        .unwrap();
        h.update(cx, |r, w, cx| {
            let original = r.tool().memory.attached.clone();
            r.tool().memory.attached.as_mut().unwrap().note.text = "n".repeat(4096);
            r.tool().fields[3].update(cx, |f, cx| f.replace_draft(&"x".repeat(4096), cx));
            r.tool().fields[4].update(cx, |f, cx| f.replace_draft("Fixture", cx));
            r.launch_with(w, cx, None, |_, _| panic!("Oversized prompt launched"));
            assert!(!r.tool().busy);
            assert!(
                r.tool().message.contains("8192-byte limit"),
                "{}",
                r.tool().message
            );
            assert!(r.tool().attachment(cx).unwrap().is_some());
            r.tool().memory.attached = original;
            r.tool().fields[3].update(cx, |f, cx| {
                f.replace_draft(&"Check integration tests.\n".repeat(50), cx)
            });
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "p");
        cx.run_until_parked();
        assert!(
            gpui::VisualTestContext::from_window(h.into(), cx)
                .debug_bounds("memory-prompt-preview")
                .is_some()
        );
        cx.simulate_keystrokes(h.into(), "pagedown");
        cx.run_until_parked();
        h.update(cx, |r, _, _| {
            assert!(r.tool().memory.preview.as_ref().unwrap().offset().y < gpui::px(0.))
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "enter u escape");
        h.update(cx, |r, _, cx| {
            assert!(!r.tool().usage);
            assert!(!r.tool().busy);
            assert!(r.tool().memory.preview.is_none());
            assert!(r.tool().attachment(cx).unwrap().is_some());
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "p x");
        h.update(cx, |r, _, cx| {
            assert!(r.tool().attachment(cx).unwrap().is_none())
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "m");
        cx.run_until_parked();
        cx.simulate_keystrokes(h.into(), "a");
        // Queue the launch and revoke permission before its background
        // preparation runs. No provider process should see the attachment.
        let marker = tmp.path().join("started");
        let dest = marker.clone();
        h.update(cx, |r, w, cx| {
            for (i, value) in [(3, "Check the tests"), (4, "Fixture")] {
                r.tool().fields[i].update(cx, |f, cx| f.replace_draft(value, cx));
            }
            r.launch_with(w, cx, None, move |_, prompt| {
                assert!(prompt.ends_with("a\ns"));
                Ok(vec!["/usr/bin/touch".into(), dest.into_os_string()])
            });
            assert!(r.tool().busy);
            prefs.agents_privacy = true;
            cx.set_global(prefs.clone());
        })
        .unwrap();
        cx.run_until_parked();
        h.update(cx, |r, _, _| {
            assert_eq!(r.workspace_state.entries.len(), 2);
            assert!(
                r.tool().message.contains("sharing was cancelled"),
                "{}",
                r.tool().message
            );
        })
        .unwrap();
        assert!(!marker.exists());
        h.update(cx, |r, _, cx| {
            assert!(r.tool().attachment(cx).ok().flatten().is_none())
        })
        .unwrap();
        cx.update(|cx| {
            prefs.agents_privacy = false;
            cx.set_global(prefs);
        });
        cx.run_until_parked();
        h.update(cx, |r, _, cx| {
            assert!(r.tool().attachment(cx).unwrap().is_none())
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "m");
        cx.run_until_parked();
        cx.simulate_keystrokes(h.into(), "d");
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert_eq!(load(&file).unwrap().len(), 1);
        cx.simulate_keystrokes(h.into(), "d");
        cx.simulate_prompt_answer("Delete note");
        cx.run_until_parked();
        assert!(load(&file).unwrap().is_empty());
    }
}
