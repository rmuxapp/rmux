//! Local Git operations for explicitly selected repositories. Never run on the UI thread.
use crate::agent_tasks::Checkout;
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeSet,
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Clone, Default, Debug)]
pub(super) struct Tree {
    pub base_index: usize,
    pub path: PathBuf,
    pub branch: String,
    pub changes: Option<Changes>,
    pub files: BTreeSet<String>,
    pub comparison: String,
    pub clean: bool,
    pub merged: bool,
    pub locked: bool,
}

pub(super) fn git(dir: &Path, args: &[&str]) -> Result<String> {
    git_with_input(dir, args, Stdio::null())
}

fn git_with_input(dir: &Path, args: &[&str], input: Stdio) -> Result<String> {
    Ok(String::from_utf8(git_output(dir, args, input)?)?)
}

pub(super) fn git_bytes(dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
    git_output(dir, args, Stdio::null())
}

fn git_command(dir: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    command
        .current_dir(dir)
        .args([
            "--no-pager",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=",
        ])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stderr(Stdio::null());
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
    ] {
        command.env_remove(key);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}

fn git_output(dir: &Path, args: &[&str], input: Stdio) -> Result<Vec<u8>> {
    let mut file = tempfile::tempfile()?;
    let mut child = git_command(dir, args)
        .stdin(input)
        .stdout(file.try_clone()?)
        .spawn()
        .context("Cannot start Git")?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(
                status.success(),
                "Git {} failed. Check repository, branch and permissions.",
                args[0]
            );
            break;
        }
        if start.elapsed() > Duration::from_secs(15) || file.metadata()?.len() > 4_194_304 {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!(
                "Git exceeded the time or output limit. Refresh to check the repository."
            );
        }
        std::thread::sleep(Duration::from_millis(12));
    }
    file.rewind()?;
    let mut data = Vec::new();
    file.take(4_194_305).read_to_end(&mut data)?;
    ensure!(data.len() <= 4_194_304, "Git output too large");
    Ok(data)
}

// Review tests fingerprint the entire tracked checkout, even when the user
// selected just one file. Keep large patches out of the preview buffer and
// avoid writing them to disk. A partial stream must never count as evidence.
#[cfg(unix)]
pub(super) fn patch_digest(dir: &Path, args: &[&str], limit: usize) -> Result<[u8; 32]> {
    use std::{io::ErrorKind, os::fd::OwnedFd, os::unix::net::UnixStream};
    let (mut reader, writer) = UnixStream::pair()?;
    reader.set_read_timeout(Some(Duration::from_millis(100)))?;
    let mut child = git_command(dir, args)
        .stdin(Stdio::null())
        .stdout(OwnedFd::from(writer))
        .spawn()
        .context("Cannot start Git")?;
    let start = Instant::now();
    let result = (|| {
        let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
        let mut remaining = limit;
        let mut chunk = [0; 32768];
        loop {
            ensure!(
                start.elapsed() < Duration::from_secs(15),
                "Git diff timed out."
            );
            match reader.read(&mut chunk) {
                Ok(0) => {
                    if let Some(status) = child.try_wait()? {
                        ensure!(status.success(), "Git diff failed.");
                        return Ok(digest.finish().as_ref().try_into().unwrap());
                    }
                    std::thread::sleep(Duration::from_millis(12));
                }
                Ok(n) => {
                    remaining = remaining
                        .checked_sub(n)
                        .context("Git diff exceeds the verification limit.")?;
                    digest.update(&chunk[..n]);
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::Interrupted | ErrorKind::WouldBlock | ErrorKind::TimedOut
                    ) => {}
                Err(e) => return Err(e.into()),
            }
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WorktreePlan {
    pub source: PathBuf,
    pub common: PathBuf,
    pub base: String,
    pub branch: String,
    pub commit: String,
    pub path: PathBuf,
}

pub(super) fn plan_task(spec: &crate::agent_tasks::Spec, branch: &str) -> Result<WorktreePlan> {
    verify_handoff(spec)?;
    let base = spec.isolation_base()?;
    let tree = plan(&spec.directory, base, branch)?;
    ensure!(
        spec.review_source.is_none() || tree.commit == base,
        "Cannot resolve the reviewed commit. Save a new handoff."
    );
    Ok(tree)
}

pub(super) fn plan(dir: &Path, base: &str, branch: &str) -> Result<WorktreePlan> {
    ensure!(
        dir.is_absolute()
            && !branch.is_empty()
            && !branch.starts_with('-')
            && !branch.contains('@')
            && !base.starts_with('-'),
        "Choose an absolute folder and a new branch name"
    );
    git(dir, &["check-ref-format", &format!("refs/heads/{branch}")])?;
    let root =
        PathBuf::from(git(dir, &["rev-parse", "--show-toplevel"])?.trim_end_matches(['\r', '\n']));
    let path = destination(&root, branch)?;
    ensure!(!path.try_exists()?, "Worktree folder already exists");
    let base = if base.is_empty() { "HEAD" } else { base };
    let commit = git(
        dir,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{base}^{{commit}}"),
        ],
    )?;
    ensure!(
        git(dir, &["branch", "--list", "--format=%(refname)", branch])?.is_empty(),
        "Branch already exists. Choose a new branch."
    );
    let common = git(
        dir,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    Ok(WorktreePlan {
        source: dir.canonicalize()?,
        common: PathBuf::from(common.trim_end_matches(['\r', '\n'])).canonicalize()?,
        base: base.into(),
        branch: branch.into(),
        commit: commit.trim().into(),
        path,
    })
}

impl WorktreePlan {
    pub fn check(&self) -> Result<()> {
        ensure!(
            &plan(&self.source, &self.base, &self.branch)? == self,
            "Repository or base commit changed. Review the team again."
        );
        Ok(())
    }

    #[cfg(unix)]
    pub fn verify_checkout(&self) -> Result<()> {
        let root = git(&self.path, &["rev-parse", "--show-toplevel"])?;
        let common = git(
            &self.path,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?;
        ensure!(
            self.path.canonicalize()? == self.path
                && Path::new(root.trim_end_matches(['\r', '\n'])).canonicalize()? == self.path
                && Path::new(common.trim_end_matches(['\r', '\n'])).canonicalize()? == self.common
                && git(&self.path, &["rev-parse", "HEAD"])?.trim() == self.commit
                && git(&self.path, &["symbolic-ref", "HEAD"])?.trim()
                    == format!("refs/heads/{}", self.branch),
            "Created worktree does not match the reviewed target."
        );
        Ok(())
    }

    pub fn create(&self) -> Result<PathBuf> {
        ensure!(!self.path.try_exists()?, "Worktree folder already exists");
        git(
            &self.source,
            &[
                "worktree",
                "add",
                "-b",
                &self.branch,
                "--",
                self.path.to_str().context("Invalid worktree path")?,
                &self.commit,
            ],
        )?;
        Ok(self.path.clone())
    }
}

#[cfg(test)]
pub(super) fn create(dir: &Path, base: &str, branch: &str) -> Result<PathBuf> {
    plan(dir, base, branch)?.create()
}
pub(super) fn destination(root: &Path, branch: &str) -> Result<PathBuf> {
    let name = root
        .file_name()
        .and_then(|x| x.to_str())
        .context("Choose a repository folder")?;
    Ok(root.with_file_name(format!("{name}-{}", branch.replace('/', "-"))))
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Changes {
    pub files: usize,
    pub added: usize,
    pub removed: usize,
}

pub(super) fn changes(path: &Path, base: &str) -> Result<(BTreeSet<String>, Changes)> {
    let (files, total) = file_changes(path, base)?;
    Ok((files.into_iter().map(|file| file.path).collect(), total))
}

pub(super) struct FileChange {
    pub path: String,
    pub counts: Option<(usize, usize)>,
    pub untracked: bool,
}
pub(super) fn file_changes(path: &Path, base: &str) -> Result<(Vec<FileChange>, Changes)> {
    let mut files = Vec::new();
    let (mut add, mut del) = (0usize, 0usize);
    let output = git(
        path,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--numstat",
            "-z",
            base,
            "--",
        ],
    )?;
    for item in output.split_terminator('\0') {
        let mut parts = item.splitn(3, '\t');
        let counts = parts
            .next()
            .and_then(|n| n.parse::<usize>().ok())
            .zip(parts.next().and_then(|n| n.parse::<usize>().ok()));
        if let Some(file) = parts.next() {
            if let Some((a, d)) = counts {
                add += a;
                del += d;
            }
            files.push(FileChange {
                path: file.to_owned(),
                counts,
                untracked: false,
            });
        }
    }
    let untracked = git(path, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    files.extend(untracked.split_terminator('\0').map(|name| FileChange {
        path: name.to_owned(),
        counts: None,
        untracked: true,
    }));
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files.dedup_by(|a, b| a.path == b.path);
    let label = Changes {
        files: files.len(),
        added: add,
        removed: del,
    };
    Ok((files, label))
}
pub(super) fn worktree_root(dir: &Path) -> Result<PathBuf> {
    ensure!(dir.is_absolute(), "Select a local project folder.");
    let root = git(dir, &["rev-parse", "--show-toplevel"])?;
    Ok(Path::new(root.trim_end_matches(['\r', '\n'])).canonicalize()?)
}

/// Match the concrete checkout even if a different repository later occupies
/// the same path. Commits may advance while the agent is working.
pub(super) fn task_checkout(dir: &Path) -> Result<Checkout> {
    let root = worktree_root(dir)?;
    let git_dir = git(&root, &["rev-parse", "--absolute-git-dir"])?;
    let git_dir = Path::new(git_dir.trim_end_matches(['\r', '\n'])).canonicalize()?;
    let mut branch = git(&root, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if branch.trim() == "HEAD" {
        branch = format!("Detached · {}", git(&root, &["rev-parse", "HEAD"])?.trim());
    }
    #[cfg(unix)]
    let filesystem_id = {
        use std::os::unix::fs::MetadataExt;
        let meta = git_dir.metadata()?;
        Some((meta.dev(), meta.ino()))
    };
    #[cfg(not(unix))]
    let filesystem_id = None;
    Ok(Checkout {
        root,
        git_dir,
        branch: branch.trim().to_owned(),
        filesystem_id,
    })
}

/// Handoffs follow live edits and new commits, but stay on the reviewed branch.
pub(super) fn verify_handoff(spec: &crate::agent_tasks::Spec) -> Result<()> {
    let Some(source) = &spec.review_source else {
        return Ok(());
    };
    let current =
        task_checkout(&spec.directory).context("Review checkout unavailable. Reopen Worktrees.")?;
    ensure!(
        &current == source && !current.git_dir.join("locked").try_exists()?,
        "Review checkout changed or locked. Restore the original branch and checkout or create a new handoff."
    );
    Ok(())
}

pub(super) fn stats(path: &Path) -> Result<Changes> {
    Ok(changes(path, "HEAD")?.1)
}

// Git typically reports physical paths, even when the user opened a
// symlink. Resolve these off the UI thread, and never silently select main.
pub(super) fn selected_worktree(dir: &Path, trees: &[Tree]) -> Result<usize> {
    let root = worktree_root(dir)?;
    trees
        .iter()
        .position(|tree| tree.path == root || tree.path.canonicalize().as_ref().ok() == Some(&root))
        .context("The selected worktree is no longer available. Refresh the repository.")
}

pub(super) fn inspect(dir: &Path) -> Result<Vec<Tree>> {
    ensure!(dir.is_absolute(), "Use an absolute repository path");
    let output = git(dir, &["worktree", "list", "--porcelain", "-z"])?;
    let mut trees = Vec::new();
    for item in output.split("\0\0").filter(|s| !s.is_empty()) {
        // Git retains registrations for missing checkouts. Leave cleanup to Git.
        if item
            .split_terminator('\0')
            .any(|f| f == "prunable" || f.starts_with("prunable "))
        {
            continue;
        }
        let mut t = Tree::default();
        for field in item.split_terminator('\0') {
            if let Some(p) = field.strip_prefix("worktree ") {
                t.path = p.into();
            }
            if let Some(b) = field.strip_prefix("branch refs/heads/") {
                t.branch = b.to_string();
            }
            if field.starts_with("locked") {
                t.locked = true;
            }
        }
        if t.branch.is_empty() {
            let head = item
                .split_terminator('\0')
                .find_map(|f| f.strip_prefix("HEAD "));
            t.branch = head
                .and_then(|h| h.get(..8))
                .map_or_else(|| "Detached".into(), |id| format!("Detached · {id}"));
            t.locked = true;
        }
        trees.push(t);
    }
    ensure!(
        !trees.is_empty() && trees.len() <= 32,
        "Expected 1–32 local worktrees"
    );
    let main = git(&trees[0].path, &["rev-parse", "--verify", "HEAD"])
        .context("Make an initial commit first")?;
    for t in &mut trees {
        let result = (|| -> Result<()> {
            let base = git(&t.path, &["merge-base", "HEAD", main.trim()])?;
            let counts = git(
                &t.path,
                &[
                    "rev-list",
                    "--left-right",
                    "--count",
                    &format!("HEAD...{}", main.trim()),
                ],
            )?;
            let mut parts = counts.split_whitespace();
            let ahead = parts.next().context("Missing revision count")?;
            let behind = parts.next().context("Missing revision count")?;
            t.comparison = format!("{ahead} ahead · {behind} behind");
            t.merged = ahead == "0";
            t.clean = git(
                &t.path,
                &["status", "--porcelain", "--untracked-files=normal"],
            )?
            .is_empty();
            let (paths, counts) = changes(&t.path, base.trim())?;
            t.files = paths;
            t.changes = Some(counts);
            Ok(())
        })();
        if result.is_err() {
            t.locked = true;
            t.changes = None;
        }
    }
    Ok(trees)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum ReviewScope {
    #[default]
    Branch,
    Staged,
    Unstaged,
}

const REVIEW_LINE_LIMIT: usize = 2048;

// A patch is untrusted text. Keep ordinary tabs and CRLF line endings, but
// never let terminal controls or bidi overrides affect the displayed code.
pub(super) fn review_control(c: char) -> bool {
    (c.is_control() && c != '\t')
        || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

// Count the eight visible characters of each [U+XXXX] escape against
// the same budget as ordinary text. Check controls beyond the cutoff too.
pub(super) fn preview_line(line: &str) -> (&str, bool) {
    let mut remaining = REVIEW_LINE_LIMIT;
    let mut controls = false;
    for (offset, c) in line.char_indices() {
        let escape = review_control(c);
        controls |= escape;
        let cost = if escape { 8 } else { 1 };
        if remaining < cost {
            return (
                &line[..offset],
                controls || line[offset..].chars().any(review_control),
            );
        }
        remaining -= cost;
    }
    (line, controls)
}

#[derive(Default)]
pub(super) struct Preview {
    pub lines: usize,
    pub first_warning: Option<usize>,
    pub clipped: usize,
    pub controls: usize,
}

impl Preview {
    pub fn inspect(diff: &str) -> Self {
        let mut preview = Self::default();
        for (i, line) in diff.lines().enumerate() {
            preview.lines += 1;
            let (visible, controls) = preview_line(line);
            let clipped = visible.len() != line.len();
            if controls || clipped {
                preview.first_warning.get_or_insert(i);
                preview.controls += usize::from(controls);
                preview.clipped += usize::from(clipped);
            }
        }
        preview
    }
}

pub(super) struct Review {
    pub checkout: Checkout,
    pub locked: bool,
    pub scope: ReviewScope,
    pub paths: Vec<String>,
    pub selected: Option<usize>,
    pub diff: Result<String>,
    pub preview: Preview,
    pub head: String,
}

impl Review {
    pub fn file(&self) -> Option<&str> {
        self.selected.map(|i| self.paths[i].as_str())
    }
}

pub(super) fn review(
    path: &Path,
    main: &Path,
    scope: ReviewScope,
    file: Option<&str>,
) -> Result<Review> {
    read_review(path, main, scope, file, false)
}

// A path removed during navigation can fall back to the scope overview.
// Confirmation must always fail if the selected path has disappeared.
pub(super) fn read_review(
    path: &Path,
    main: &Path,
    scope: ReviewScope,
    file: Option<&str>,
    allow_missing: bool,
) -> Result<Review> {
    let checkout = task_checkout(path).context("Checkout unavailable. Reopen Worktrees.")?;
    ensure!(
        checkout.root == path.canonicalize()?,
        "The repository moved. Reopen Worktrees."
    );
    let mut args = vec![
        "--literal-pathspecs",
        "-c",
        "diff.submodule=short",
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-renames",
    ];
    let head = git(path, &["rev-parse", "--verify", "HEAD"])?;
    let base;
    match scope {
        ReviewScope::Branch => {
            let head = git(main, &["rev-parse", "--verify", "HEAD"])?;
            base = git(path, &["merge-base", "HEAD", head.trim()])?;
            args.push(base.trim());
        }
        ReviewScope::Staged => args.push("--cached"),
        ReviewScope::Unstaged => {}
    }
    // A staged edit can be cancelled by an unstaged edit in the working
    // copy. Query each scope independently, including when Branch is empty.
    let mut names = args.clone();
    names.extend(["--name-only", "-z", "--"]);
    let paths: Vec<_> = git(path, &names)?
        .split_terminator('\0')
        .map(str::to_owned)
        .collect();
    let selected = file.and_then(|name| paths.iter().position(|p| p == name));
    ensure!(
        allow_missing || file.is_none() || selected.is_some(),
        "This path has changed. Refresh the review."
    );
    args.extend(["--src-prefix=a/", "--dst-prefix=b/", "--full-index", "--"]);

    if let Some(i) = selected {
        args.push(&paths[i]);
    }
    // Keep the path list available even if the combined diff exceeds the
    // output limit or one file contains non-UTF-8 data.
    let diff = git(path, &args);
    let locked = checkout.branch.starts_with("Detached · ")
        || checkout.git_dir.join("locked").try_exists()?;
    Ok(Review {
        checkout,
        locked,
        scope,
        paths,
        selected,
        preview: diff.as_deref().map(Preview::inspect).unwrap_or_default(),
        diff,
        head,
    })
}

#[derive(Clone, PartialEq)]
pub(super) struct IndexChange {
    checkout: Checkout,
    scope: ReviewScope,
    head: String,
    name: String,
    patch: String,
}

impl Review {
    pub fn binary_file(&self) -> bool {
        self.selected.is_some()
            && self.diff.as_ref().is_ok_and(|diff| {
                diff.contains("\nBinary files ") && !diff.contains("\ndiff --git ")
            })
    }

    pub fn action(&self) -> Option<&'static str> {
        let diff = self.diff.as_deref().ok()?;
        self.file()?;
        if self.locked
            || !diff.starts_with("diff --git ")
            || self.binary_file()
            || diff.contains("\ndiff --git ")
            || self.preview.first_warning.is_some()
        {
            return None;
        }
        match self.scope {
            ReviewScope::Staged => Some("Unstage"),
            ReviewScope::Unstaged => Some("Stage"),
            ReviewScope::Branch => None,
        }
    }

    pub fn index_change(&self) -> Option<IndexChange> {
        self.action()?;
        Some(IndexChange {
            checkout: self.checkout.clone(),
            scope: self.scope,
            head: self.head.clone(),
            name: self.file()?.to_owned(),
            patch: self.diff.as_ref().ok()?.clone(),
        })
    }
}

pub(super) fn matches_branch(dir: &Path, branch: &str) -> Result<bool> {
    Ok(
        git(dir, &["symbolic-ref", "--quiet", "HEAD"])?.trim_end()
            == format!("refs/heads/{branch}"),
    )
}

impl IndexChange {
    pub fn apply(&self, dir: &Path, branch: &str) -> Result<()> {
        let current = review(dir, dir, self.scope, Some(&self.name))?;
        ensure!(
            !current.locked,
            "Worktree locked. Return to Worktrees and refresh."
        );
        ensure!(
            current.index_change().as_ref() == Some(self) && matches_branch(dir, branch)?,
            "The branch or changes moved. Refresh and review the file again."
        );
        // Apply only the confirmed bytes to the index. Never add the live
        // working file, which may have changed since the preview.
        let mut input = tempfile::tempfile()?;
        input.write_all(self.patch.as_bytes())?;
        input.rewind()?;
        let mut args = vec!["apply", "--cached", "--whitespace=nowarn"];
        if self.scope == ReviewScope::Staged {
            args.push("--reverse");
        }
        git_with_input(dir, &args, input.into())?;
        Ok(())
    }
}

#[cfg(test)]
fn review_patch(
    path: &Path,
    main: &Path,
    scope: ReviewScope,
    file: Option<&str>,
) -> Result<String> {
    review(path, main, scope, file)?.diff
}
#[cfg(test)]
pub(super) fn fixture() -> Result<(tempfile::TempDir, PathBuf)> {
    let dir = tempfile::tempdir()?;
    let repo = dir.path().canonicalize()?.join("store front");
    std::fs::create_dir(&repo)?;
    git(&repo, &["init", "-b", "main"])?;
    std::fs::write(repo.join("shared file"), "base\n")?;
    git(&repo, &["add", "."])?;
    git(
        &repo,
        &[
            "-c",
            "user.email=example@example.org",
            "-c",
            "user.name=Example",
            "commit",
            "--no-gpg-sign",
            "-m",
            "Base",
        ],
    )?;
    Ok((dir, repo))
}
#[cfg(all(test, unix))]
pub(super) fn replace_fixture(dir: &Path, repo: &Path) -> Result<PathBuf> {
    let old = dir.join("original");
    std::fs::rename(repo, &old)?;
    git(dir, &["clone", "--no-hardlinks", "original", "store front"])?;
    std::fs::copy(old.join("shared file"), repo.join("shared file"))?;
    Ok(old)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agent_git_review_index_preview_guards() -> Result<()> {
        let (_dir, repo) = fixture()?;
        let name = "shared file";
        let read = || review(&repo, &repo, ReviewScope::Unstaged, Some(name));
        let write = |content: &str| std::fs::write(repo.join(name), content);
        write("ordinary\ttext\n")?;
        let pending = read()?.index_change().unwrap();
        write("cost\u{202e}only\u{202c}\n")?;
        let controls = read()?;
        assert_eq!(
            (controls.preview.controls, controls.preview.clipped),
            (1, 0)
        );
        assert!(controls.index_change().is_none());
        assert!(pending.apply(&repo, "main").is_err());
        write(&"名".repeat(REVIEW_LINE_LIMIT))?;
        let clipped = read()?;
        assert_eq!((clipped.preview.controls, clipped.preview.clipped), (0, 1));
        assert!(clipped.index_change().is_none());
        // The leading plus is part of the displayed line.
        write(&"名".repeat(REVIEW_LINE_LIMIT - 1))?;
        assert_eq!(read()?.action(), Some("Stage"));
        assert!(git(&repo, &["diff", "--cached"])?.is_empty());
        Ok(())
    }

    #[test]
    fn agent_git_review_locked_and_removed_file() -> Result<()> {
        let (_dir, repo) = fixture()?;
        let tree = create(&repo, "HEAD", "review")?;
        let file = Some("shared file");
        let scope = ReviewScope::Unstaged;
        std::fs::write(tree.join("shared file"), "preview\n")?;
        let pending = review(&tree, &repo, scope, file)?.index_change().unwrap();
        git(&repo, &["worktree", "lock", tree.to_str().unwrap()])?;
        assert!(pending.apply(&tree, "review").is_err());
        let locked = review(&tree, &repo, scope, file)?;
        assert!(locked.locked && locked.action().is_none());
        assert!(git(&tree, &["diff", "--cached"])?.is_empty());
        git(&repo, &["worktree", "unlock", tree.to_str().unwrap()])?;
        std::fs::write(tree.join("shared file"), "base\n")?;
        assert!(pending.apply(&tree, "review").is_err());
        let refreshed = read_review(&tree, &repo, scope, file, true)?;
        assert!(refreshed.paths.is_empty() && refreshed.selected.is_none());
        assert!(refreshed.action().is_none());
        std::fs::create_dir(tree.join("nested"))?;
        assert!(review(&tree.join("nested"), &repo, scope, None).is_err());
        git(&tree, &["checkout", "--detach"])?;
        std::fs::write(tree.join("shared file"), "preview\n")?;
        assert!(review(&tree, &repo, scope, file)?.action().is_none());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn agent_git_review_replaced_checkout() -> Result<()> {
        let (dir, repo) = fixture()?;
        let read = || review(&repo, &repo, ReviewScope::Unstaged, Some("shared file"));
        std::fs::write(repo.join("shared file"), "preview\n")?;
        let pending = read()?.index_change().unwrap();
        replace_fixture(dir.path(), &repo)?;
        let replacement = read()?.index_change().unwrap();
        assert_eq!(pending.head, replacement.head);
        assert_eq!(pending.patch, replacement.patch);
        assert_ne!(pending.checkout, replacement.checkout);
        assert!(pending.apply(&repo, "main").is_err());
        assert!(git(&repo, &["diff", "--cached"])?.is_empty());
        replacement.apply(&repo, "main")?;
        assert!(git(&repo, &["diff", "--cached"])?.contains("+preview"));
        Ok(())
    }

    #[test]
    fn agent_git_inspector_file_counts() -> Result<()> {
        let (_d, repo) = fixture()?;
        std::fs::write(repo.join("shared file"), "updated\ntext\n")?;
        std::fs::write(repo.join("binary"), [0, 1, 2])?;
        git(&repo, &["add", "binary"])?;
        std::fs::write(repo.join("extra"), "untracked")?;
        let (files, total) = file_changes(&repo, "HEAD")?;
        assert_eq!((total.files, total.added, total.removed), (3, 2, 1));
        assert!(files[0].counts.is_none() && !files[0].untracked);
        assert!(files[1].untracked);
        assert_eq!(files[2].counts, Some((2, 1)));
        Ok(())
    }
    #[test]
    fn agent_git_skip_prunable_keep_live_detached() -> Result<()> {
        let (_dir, repo) = fixture()?;
        git(
            &repo,
            &["worktree", "add", "--detach", "../scratch", "HEAD"],
        )?;
        let trees = inspect(&repo)?;
        assert_eq!(trees.len(), 2);
        assert!(trees[1].branch.starts_with("Detached · "));
        assert!(trees[1].locked && trees[1].changes.is_some());
        std::fs::remove_dir_all(repo.parent().unwrap().join("scratch"))?;
        assert_eq!(inspect(&repo)?.len(), 1);
        assert!(git(&repo, &["worktree", "list", "--porcelain"])?.contains("prunable"));
        Ok(())
    }
    #[test]
    fn agent_git_isolation_overlaps_and_patch() -> Result<()> {
        let (_dir, repo) = super::fixture()?;
        let a = create(&repo, "main", "feat/one")?;
        let b = create(&repo, "HEAD", "feat/two")?;
        ensure!(create(&repo, "main", "feat/one").is_err());
        ensure!(create(&repo, "main", "-bogus").is_err());
        ensure!(create(&repo, "main", "../invalid").is_err());
        std::fs::write(a.join("shared file"), "from first\n")?;
        std::fs::write(b.join("shared file"), "from second\n")?;
        git(&b, &["add", "."])?;
        std::fs::write(a.join("new"), "new")?;
        let trees = inspect(&a)?;
        assert_eq!(trees.len(), 3);
        #[cfg(unix)]
        {
            let alias = _dir.path().join("checkout alias");
            std::os::unix::fs::symlink(&b, &alias)?;
            std::fs::create_dir(b.join("nested"))?;
            let index = selected_worktree(&alias.join("nested"), &trees)?;
            assert_eq!(trees[index].branch, "feat/two");
            std::fs::remove_file(&alias)?;
            assert!(selected_worktree(&alias, &trees).is_err());
            assert!(review(&alias, &repo, ReviewScope::Branch, None).is_err());
        }
        let first = trees.iter().find(|t| t.path == a).unwrap();
        let second = trees.iter().find(|t| t.path == b).unwrap();
        assert_eq!(first.files.intersection(&second.files).count(), 1);
        assert_eq!(
            first.changes,
            Some(Changes {
                files: 2,
                added: 1,
                removed: 1
            })
        );
        assert!(review_patch(&a, &repo, ReviewScope::Branch, None)?.contains("+from first"));
        let file = Some("shared file");
        assert!(review_patch(&b, &repo, ReviewScope::Staged, file)?.contains("+from second"));
        assert!(
            review(&b, &repo, ReviewScope::Unstaged, None)?
                .paths
                .is_empty()
        );
        std::fs::write(b.join("shared file"), "later edit\n")?;
        let local = review_patch(&b, &repo, ReviewScope::Unstaged, file)?;
        assert!(local.contains("-from second") && local.contains("+later edit"));
        assert!(!review_patch(&b, &repo, ReviewScope::Staged, file)?.contains("later edit"));
        assert!(review_patch(&b, &repo, ReviewScope::Branch, Some("../outside")).is_err());
        assert!(review_patch(&b, &repo, ReviewScope::Branch, Some("*")).is_err());
        std::fs::write(b.join("shared file"), "base\n")?;
        assert!(
            review(&b, &repo, ReviewScope::Branch, None)?
                .paths
                .is_empty()
        );
        for scope in [ReviewScope::Staged, ReviewScope::Unstaged] {
            assert_eq!(review(&b, &repo, scope, None)?.paths, ["shared file"]);
        }
        let stage = review(&b, &repo, ReviewScope::Unstaged, file)?
            .index_change()
            .unwrap();
        std::fs::write(b.join("shared file"), "concurrent edit\n")?;
        assert!(stage.apply(&b, "feat/two").is_err());
        std::fs::write(b.join("shared file"), "base\n")?;
        assert!(stage.apply(&b, "wrong").is_err());
        stage.apply(&b, "feat/two")?;
        assert!(
            review(&b, &repo, ReviewScope::Staged, None)?
                .paths
                .is_empty()
        );
        std::fs::write(b.join("shared file"), "from second\n")?;
        review(&b, &repo, ReviewScope::Unstaged, file)?
            .index_change()
            .unwrap()
            .apply(&b, "feat/two")?;
        std::fs::write(b.join("shared file"), "keep this edit\n")?;
        review(&b, &repo, ReviewScope::Staged, file)?
            .index_change()
            .unwrap()
            .apply(&b, "feat/two")?;
        assert_eq!(
            std::fs::read_to_string(b.join("shared file"))?,
            "keep this edit\n"
        );
        assert!(
            review(&b, &repo, ReviewScope::Staged, None)?
                .paths
                .is_empty()
        );
        std::fs::write(b.join("shared file"), "from second\n")?;
        git(&b, &["add", "shared file"])?;
        std::fs::write(b.join("image.bin"), [0, 1, 2])?;
        git(&b, &["add", "image.bin"])?;
        let binary = review_patch(&b, &repo, ReviewScope::Staged, Some("image.bin"))?;
        assert!(binary.contains("Binary files") && !binary.contains("shared file"));
        std::fs::write(b.join("large"), "a".repeat(4_200_000))?;
        git(&b, &["add", "large"])?;
        let large = review(&b, &repo, ReviewScope::Staged, None)?;
        assert!(large.diff.is_err());
        assert!(large.paths.iter().any(|p| p == "large"));
        assert!(review_patch(&b, &repo, ReviewScope::Staged, file)?.contains("+from second"));
        assert!(trees[0].clean);
        assert!(!first.clean);
        Ok(())
    }
}

pub(super) fn origin(dir: &Path) -> Result<String> {
    git(dir, &["remote", "get-url", "--all", "origin"])
}
