//! Freeze the local provider inputs and verify the actual policy files in
//! each new checkout, including files that Git status would ignore.
use super::{Path, PathBuf, Result, ensure, git};
use anyhow::Context as _;
use std::{collections::BTreeMap, fs, os::unix::fs::PermissionsExt};

const MAX_FILES: usize = 1024;
const MAX_BYTES: u64 = 32 * 1024 * 1024;

/// Git resolves system, user, repository, worktree and conditional includes
/// itself. Keep the order of origins, without collecting setting values or
/// retaining key names (which can themselves contain URLs).
#[derive(Clone, PartialEq, Eq)]
pub(super) struct GitConfig {
    pub(super) files: Vec<PathBuf>,
    order: Vec<u16>,
    fingerprint: [u8; 32],
}

impl GitConfig {
    pub(super) fn read(dir: &Path) -> Result<Self> {
        let root = git::git(dir, &["rev-parse", "--show-toplevel"])?;
        let root = Path::new(root.trim_end_matches(['\r', '\n']));
        ensure!(root.is_absolute(), "Missing Git configuration root.");
        let listing = git::git(
            root,
            &[
                "config",
                "--includes",
                "--show-origin",
                "--null",
                "--name-only",
                "--list",
            ],
        )?;
        let mut fields = listing.split_terminator('\0');
        let mut indices = BTreeMap::new();
        let mut files = Vec::new();
        let mut order = Vec::new();
        let mut bytes = 0u64;
        while let Some(origin) = fields.next() {
            fields.next().context("Missing Git configuration key.")?;
            // Includes the fixed -c overrides in agent_git.
            if origin == "command line:" {
                continue;
            }
            let path = origin
                .strip_prefix("file:")
                .context("Unknown Git configuration source.")?;
            ensure!(
                !path.is_empty() && !path.chars().any(char::is_control),
                "Unsupported Git configuration path."
            );
            let index = if let Some(&index) = indices.get(path) {
                index
            } else {
                let file = root.join(path);
                let meta = file.metadata()?;
                bytes = bytes.saturating_add(meta.len());
                ensure!(
                    meta.is_file() && files.len() < MAX_FILES && bytes <= MAX_BYTES,
                    "Git configuration exceeds the review limit. Launch manually."
                );
                let index = u16::try_from(files.len())?;
                indices.insert(path, index);
                files.push(file);
                index
            };
            order.push(index);
        }
        let fingerprint = super::fingerprint(&files)?;
        Ok(Self {
            files,
            order,
            fingerprint,
        })
    }
}

fn project_roots(provider: usize) -> &'static [&'static str] {
    if provider == 0 {
        &[
            ".codex",
            ".agents",
            "AGENTS.md",
            "AGENTS.override.md",
            ".mcp.json",
        ]
    } else {
        &[".claude", "CLAUDE.md", "CLAUDE.local.md", ".mcp.json"]
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Project(BTreeMap<String, (String, bool)>);
impl Project {
    pub(super) fn read(tree: &git::WorktreePlan, provider: usize) -> Result<Self> {
        let mut args = vec![
            "--no-replace-objects",
            "ls-tree",
            "--full-tree",
            "-rz",
            &tree.commit,
            "--",
        ];
        args.extend(project_roots(provider));
        let listing = git::git(&tree.source, &args)?;
        let mut files = BTreeMap::new();
        for row in listing.split_terminator('\0') {
            let (meta, name) = row.split_once('\t').context("Invalid policy tree.")?;
            let mut fields = meta.split_whitespace();
            let mode = fields.next();
            ensure!(
                matches!(mode, Some("100644" | "100755")) && fields.next() == Some("blob"),
                "Auto-start requires ordinary files in project policy folders. Review {name} manually."
            );
            let hash = fields.next().context("Missing policy file ID.")?;
            ensure!(
                files.len() < MAX_FILES && !name.chars().any(char::is_control),
                "Unsupported project policy file list. Launch manually."
            );
            files.insert(name.to_string(), (hash.to_owned(), mode == Some("100755")));
        }
        Ok(Self(files))
    }

    pub(super) fn paths(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    pub(super) fn verify(&self, root: &Path, provider: usize) -> Result<()> {
        let mut actual = Files::default();
        for name in project_roots(provider) {
            actual.walk(&root.join(name), 0)?;
        }
        ensure!(
            actual.paths.len() == self.0.len(),
            "Project policy files added or removed. Inspect the worktree."
        );
        let mut names = Vec::new();
        for path in &actual.paths {
            let name = path
                .strip_prefix(root)?
                .to_str()
                .context("Invalid project policy path.")?;
            let (_, executable) = self
                .0
                .get(name)
                .context("Unexpected project policy file.")?;
            let meta = path.symlink_metadata()?;
            ensure!(
                meta.is_file() && (meta.permissions().mode() & 0o100 != 0) == *executable,
                "Project policy file type or permissions changed."
            );
            names.push(name);
        }
        for batch in names.chunks(24) {
            let mut args = vec!["hash-object", "--no-filters", "--"];
            args.extend_from_slice(batch);
            let ids = git::git(root, &args)?;
            ensure!(
                ids.lines()
                    .eq(batch.iter().map(|name| self.0[*name].0.as_str())),
                "Project settings or instructions differ from the reviewed commit. Inspect the worktree."
            );
        }
        Ok(())
    }
}

#[derive(Default)]
struct Files {
    paths: Vec<PathBuf>,
    entries: usize,
    bytes: u64,
}

impl Files {
    fn walk(&mut self, path: &Path, depth: usize) -> Result<()> {
        let meta = match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && depth == 0 => return Ok(()),
            other => other?,
        };
        self.entries += 1;
        ensure!(
            self.entries <= MAX_FILES * 2 && depth <= 16,
            "Too many provider inputs to check. Launch manually."
        );
        if meta.is_dir() {
            for child in fs::read_dir(path)? {
                self.walk(&child?.path(), depth + 1)?;
            }
        } else {
            ensure!(
                meta.is_file(),
                "Linked or special policy file at {}. Launch manually.",
                path.display()
            );
            self.bytes = self.bytes.saturating_add(meta.len());
            ensure!(
                self.bytes <= MAX_BYTES && self.paths.len() < MAX_FILES,
                "Provider policy exceeds the review limit. Launch manually."
            );
            self.paths.push(path.to_owned());
        }
        Ok(())
    }
}

pub(super) fn local(
    provider: usize,
    config: &Path,
    system: &Path,
    home: &Path,
    parent: &Path,
) -> Result<Vec<PathBuf>> {
    ensure!(
        config.is_absolute() && home.is_absolute(),
        "Provider configuration path must be absolute."
    );
    let (folder, names, managed): (&str, &[&str], &[&str]) = if provider == 0 {
        (
            ".codex",
            &[
                "config.toml",
                "hooks.json",
                "rules",
                "agents",
                "hooks",
                "skills",
                "AGENTS.md",
                "AGENTS.override.md",
            ],
            &[
                "config.toml",
                "requirements.toml",
                "managed_config.toml",
                "rules",
                "hooks.json",
            ],
        )
    } else {
        (
            ".claude",
            &[
                "settings.json",
                "settings.local.json",
                ".claude.json",
                "CLAUDE.md",
                "rules",
                "agents",
                "commands",
                "hooks",
                "skills",
            ],
            &[
                "managed-settings.json",
                "managed-settings.d",
                "managed-mcp.json",
                "CLAUDE.md",
            ],
        )
    };
    let mut list = Files::default();
    for name in managed {
        list.walk(&system.join(name), 0)?;
    }
    for name in names {
        list.walk(&config.join(name), 0)?;
    }
    if provider == 1 {
        list.walk(&home.join(".claude.json"), 0)?;
    }
    for dir in parent.ancestors() {
        let ancestor = dir.join(folder);
        if ancestor != config {
            for name in names {
                list.walk(&ancestor.join(name), 0)?;
            }
        }
        if provider == 0 {
            list.walk(&dir.join(".agents/skills"), 0)?;
        }
        for name in project_roots(provider)
            .iter()
            .filter(|n| !matches!(**n, ".claude" | ".codex" | ".agents"))
        {
            list.walk(&dir.join(name), 0)?;
        }
    }
    list.paths.sort();
    list.paths.dedup();
    Ok(list.paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    #[test]
    fn agent_schedule_policy_local_changes() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let config = tmp.path().join("profile");
        let system = tmp.path().join("managed");
        let parent = tmp.path().join("work");
        let home = tmp.path().join("home");
        let snapshot = |provider| {
            super::super::fingerprint(&local(provider, &config, &system, &home, &parent)?)
        };
        for (provider, folder, name) in
            [(0, "rules", "shell.rules"), (1, "commands", "checkout.md")]
        {
            fs::create_dir_all(config.join(folder))?;
            let before = snapshot(provider)?;
            let file = config.join(folder).join(name);
            fs::write(&file, "alpha")?;
            let created = snapshot(provider)?;
            assert_ne!(before, created);
            fs::write(&file, "bravo")?;
            assert_ne!(created, snapshot(provider)?);
            fs::remove_file(&file)?;
            assert_eq!(before, snapshot(provider)?);
            symlink("/dev/null", &file)?;
            assert!(snapshot(provider).is_err());
            fs::remove_file(&file)?;
        }
        fs::create_dir_all(system.join("managed-settings.d"))?;
        let a = snapshot(1)?;
        fs::write(system.join("managed-settings.d/approval.json"), "{}")?;
        assert_ne!(a, snapshot(1)?);
        let a = snapshot(0)?;
        fs::write(system.join("requirements.toml"), "example = true")?;
        assert_ne!(a, snapshot(0)?);
        Ok(())
    }
    #[test]
    fn agent_schedule_policy_worktree_includes_ignored_changes() -> Result<()> {
        let (_dir, repo) = git::fixture()?;
        fs::create_dir_all(repo.join(".codex/rules"))?;
        fs::create_dir_all(repo.join(".claude"))?;
        fs::write(repo.join(".gitignore"), ".claude/settings.local.json\n")?;
        fs::write(repo.join(".codex/rules/task rules.rules"), "example")?;
        fs::write(repo.join(".claude/settings.json"), "{}")?;
        fs::write(repo.join("AGENTS.md"), "hello")?;
        git::git(
            &repo,
            &["add", "-f", ".gitignore", ".codex", ".claude", "AGENTS.md"],
        )?;
        git::git(
            &repo,
            &[
                "-c",
                "user.email=test@example.org",
                "-c",
                "user.name=Test",
                "commit",
                "--no-gpg-sign",
                "-m",
                "policy",
            ],
        )?;
        let tree = git::plan(&repo, "HEAD", "review")?;
        let codex = Project::read(&tree, 0)?;
        let claude = Project::read(&tree, 1)?;
        assert_eq!(codex.paths().count(), 2);
        assert_eq!(claude.paths().count(), 1);
        let root = tree.create()?;
        codex.verify(&root, 0)?;
        claude.verify(&root, 1)?;
        let local = root.join(".claude/settings.local.json");
        fs::write(&local, "{}")?;
        assert!(git::git(&root, &["status", "--porcelain"])?.is_empty());
        assert!(claude.verify(&root, 1).is_err());
        fs::remove_file(local)?;
        fs::write(root.join("AGENTS.md"), "other")?;
        assert!(codex.verify(&root, 0).is_err());
        fs::remove_file(root.join("AGENTS.md"))?;
        symlink(repo.join("AGENTS.md"), root.join("AGENTS.md"))?;
        assert!(codex.verify(&root, 0).is_err());
        fs::remove_file(root.join(".claude/settings.json"))?;
        assert!(claude.verify(&root, 1).is_err());
        Ok(())
    }
}
