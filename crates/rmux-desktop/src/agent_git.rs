//! Local Git operations for explicitly selected repositories. Never run on the UI thread.
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeSet,
    io::{Read, Seek},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Clone, Default, Debug)]
pub(super) struct Tree {
    pub path: PathBuf,
    pub branch: String,
    pub changes: Option<Changes>,
    pub files: BTreeSet<String>,
    pub comparison: String,
    pub clean: bool,
    pub merged: bool,
    pub locked: bool,
}

fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let mut file = tempfile::tempfile()?;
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
        .stdin(Stdio::null())
        .stdout(file.try_clone()?)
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
    let mut child = command.spawn().context("Cannot start Git")?;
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
    let mut data = String::new();
    file.take(4_194_305).read_to_string(&mut data)?;
    ensure!(data.len() <= 4_194_304, "Git output too large");
    Ok(data)
}

pub(super) fn create(dir: &Path, base: &str, branch: &str) -> Result<PathBuf> {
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
    git(
        dir,
        &[
            "worktree",
            "add",
            "-b",
            branch,
            "--",
            path.to_str().context("Invalid worktree path")?,
            commit.trim(),
        ],
    )?;
    Ok(path)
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

fn changes(path: &Path, base: &str) -> Result<(BTreeSet<String>, Changes)> {
    let mut files = BTreeSet::new();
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
        add += parts
            .next()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or_default();
        del += parts
            .next()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or_default();
        if let Some(file) = parts.next() {
            files.insert(file.to_owned());
        }
    }
    let untracked = git(path, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    files.extend(untracked.split_terminator('\0').map(str::to_owned));
    let label = Changes {
        files: files.len(),
        added: add,
        removed: del,
    };
    Ok((files, label))
}
pub(super) fn stats(path: &Path) -> Result<Changes> {
    Ok(changes(path, "HEAD")?.1)
}

pub(super) fn inspect(dir: &Path) -> Result<Vec<Tree>> {
    ensure!(dir.is_absolute(), "Use an absolute repository path");
    let output = git(dir, &["worktree", "list", "--porcelain", "-z"])?;
    let mut trees = Vec::new();
    for item in output.split("\0\0").filter(|s| !s.is_empty()) {
        let mut t = Tree::default();
        for field in item.split_terminator('\0') {
            if let Some(p) = field.strip_prefix("worktree ") {
                t.path = p.into();
            }
            if let Some(b) = field.strip_prefix("branch refs/heads/") {
                t.branch = b.to_string();
            }
            if field.starts_with("locked") || field.starts_with("prunable") {
                t.locked = true;
            }
        }
        if t.branch.is_empty() {
            t.branch = "Detached".into();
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
pub(super) fn patch(path: &Path, main: &Path) -> Result<String> {
    let head = git(main, &["rev-parse", "--verify", "HEAD"])?;
    let base = git(path, &["merge-base", "HEAD", head.trim()])?;
    let patch = git(
        path,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            base.trim(),
            "--",
        ],
    )?;
    Ok(if patch.is_empty() {
        "No tracked changes.".into()
    } else {
        patch
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agent_git_isolation_overlaps_and_patch() -> Result<()> {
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
        assert!(patch(&a, &repo)?.contains("+from first"));
        assert!(trees[0].clean);
        assert!(!first.clean);
        Ok(())
    }
}
