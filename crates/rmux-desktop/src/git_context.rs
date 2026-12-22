//! Small, bounded Git HEAD discovery, called only on a background executor.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::{fs::File, io::Read, path::Path};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) enum Repository {
    Plain,
    Git {
        worktree: [u64; 2],
        common: [u64; 2],
        head: String,
    },
}

impl Repository {
    pub(crate) fn inspect(project: &Path) -> Result<Self> {
        #[cfg(unix)]
        {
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

fn small_text(path: &Path) -> Result<String> {
    ensure!(path.is_file(), "Missing Git metadata");
    let mut text = String::new();
    File::open(path)?.take(4097).read_to_string(&mut text)?;
    ensure!(text.len() <= 4096, "Git metadata too large");
    Ok(text)
}

// Recovery must distinguish a plain folder from a broken worktree link.
pub fn discover(directory: &Path) -> Result<Option<PathBuf>> {
    for (depth, ancestor) in directory.ancestors().enumerate() {
        ensure!(depth < 64, "Project exceeds Git search depth");
        let marker = ancestor.join(".git");
        match marker.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
            Ok(_) => {}
        }
        let git_dir = if marker.is_dir() {
            marker
        } else {
            let text = small_text(&marker)?;
            let target = text
                .trim_end_matches(['\n', '\r'])
                .strip_prefix("gitdir: ")
                .filter(|s| !s.is_empty())
                .context("Invalid Git worktree link")?;
            ancestor.join(target)
        };
        ensure!(git_dir.is_dir(), "Missing Git directory");
        return Ok(Some(git_dir.canonicalize()?));
    }
    Ok(None)
}

pub fn common_directory(git_dir: &Path) -> Result<PathBuf> {
    let marker = git_dir.join("commondir");
    match marker.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(git_dir.to_owned()),
        Err(e) => Err(e.into()),
        Ok(_) => {
            let text = small_text(&marker)?;
            let rel = text.trim_end_matches(['\n', '\r']);
            ensure!(!rel.is_empty(), "Invalid Git common directory");
            let dir = git_dir.join(rel);
            ensure!(dir.is_dir(), "Missing Git common directory");
            Ok(dir.canonicalize()?)
        }
    }
}

pub fn git_directory(directory: &Path) -> Option<PathBuf> {
    discover(directory).ok().flatten()
}
pub fn full_branch_at(git_dir: &Path) -> Option<String> {
    let head = small_text(&git_dir.join("HEAD")).ok()?;
    let head = head.trim_end_matches(['\n', '\r']);
    if let Some(name) = head.strip_prefix("ref: refs/heads/") {
        return (!name.is_empty()
            && name.len() <= 1024
            && !name.chars().any(|c| c.is_control() || c == ' '))
        .then(|| name.to_owned());
    }
    if matches!(head.len(), 40 | 64) && head.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Some(format!("detached {head}"));
    }
    None
}
pub fn branch_at(git_dir: &Path) -> Option<String> {
    let mut name = full_branch_at(git_dir)?;
    if name.starts_with("detached ") {
        name.truncate("detached ".len() + 8);
    }
    Some(name)
}
#[cfg(test)]
fn branch(directory: &Path) -> Option<String> {
    branch_at(&git_directory(directory)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn branch_nested_worktree_detached_and_bounds() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(repo.join("src/nested")).unwrap();
        std::fs::write(repo.join(".git/HEAD"), "ref: refs/heads/feature/世界\n").unwrap();
        assert_eq!(
            branch(&repo.join("src/nested")).as_deref(),
            Some("feature/世界")
        );
        let tree = root.path().join("worktree");
        std::fs::create_dir(&tree).unwrap();
        std::fs::write(tree.join(".git"), "gitdir: ../repo/.git\n").unwrap();
        assert_eq!(branch(&tree).as_deref(), Some("feature/世界"));
        std::fs::write(repo.join(".git/HEAD"), "a".repeat(40)).unwrap();
        assert_eq!(branch(&tree).as_deref(), Some("detached aaaaaaaa"));
        std::fs::write(repo.join(".git/HEAD"), "a".repeat(4097)).unwrap();
        assert_eq!(branch(&tree), None);
        assert_eq!(branch(root.path()), None);
    }
}
