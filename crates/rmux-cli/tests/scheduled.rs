#![cfg(unix)]
use rmux_protocol::{SCHEDULED_LAUNCH, scheduled_identity};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process::Command,
};

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn current_window() -> [String; 2] {
    let start = now();
    [start.to_string(), (start + 60).to_string()]
}

fn executable(path: &Path, text: &str) {
    fs::write(path, format!("#!/bin/sh\n{text}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn scheduled_provider_uses_reviewed_alias_and_never_falls_back() {
    for provider in ["codex", "claude"] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let reviewed = root.join("reviewed folder");
        fs::create_dir(&reviewed).unwrap();
        let alias = reviewed.join(provider);
        let target = reviewed.join("provider binary");
        executable(&target, r#"printf '%s\n' "$0" "$@""#);
        symlink(&target, &alias).unwrap();
        let id = scheduled_identity(&alias.metadata().unwrap());
        executable(&root.join(provider), "echo unexpected > fallback");
        let invoke = |args: &[&str]| {
            Command::new(env!("CARGO_BIN_EXE_rmuxctl"))
                .env_clear()
                .env("PATH", root)
                .current_dir(root)
                .args([SCHEDULED_LAUNCH, provider])
                .arg(&alias)
                .arg(&id)
                .args(current_window())
                .args(args)
                .output()
                .unwrap()
        };
        let literal = invoke(&["resume"]);
        assert!(literal.status.success(), "{literal:?}");
        assert_eq!(
            String::from_utf8(literal.stdout).unwrap(),
            format!("{}\n--\nresume\n", alias.display())
        );
        let reviewed_args = ["--model", "test-1", "Review $(false) and 'quotes'"];
        let ok = invoke(&reviewed_args);
        assert!(ok.status.success(), "{ok:?}");
        assert_eq!(
            String::from_utf8(ok.stdout).unwrap(),
            format!(
                "{}\n--model\ntest-1\n--\nReview $(false) and 'quotes'\n",
                alias.display()
            )
        );
        let reject = || {
            let out = invoke(&reviewed_args);
            assert_eq!(out.status.code(), Some(2), "{out:?}");
            assert!(String::from_utf8_lossy(&out.stderr).contains("changed"));
            assert!(!root.join("fallback").exists());
        };
        fs::remove_file(&alias).unwrap();
        reject();
        symlink(root.join(provider), &alias).unwrap();
        reject();
        fs::remove_file(&alias).unwrap();
        symlink(&target, &alias).unwrap();
        executable(&target, "echo changed > fallback");
        reject();
    }
}

#[test]
fn scheduled_provider_rejects_unreviewed_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("codex");
    executable(&path, "echo unexpected > fallback");
    let id = scheduled_identity(&path.metadata().unwrap());
    for args in [
        vec![],
        vec!["--help"],
        vec![" --version"],
        vec!["--settings", "x", "prompt"],
        vec!["--model", "--help", "prompt"],
        vec!["--model", "", "prompt"],
        vec!["a", "b"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_rmuxctl"))
            .env_clear()
            .current_dir(dir.path())
            .args([SCHEDULED_LAUNCH, "codex"])
            .arg(&path)
            .arg(&id)
            .args(current_window())
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(!dir.path().join("fallback").exists());
    }
}

#[test]
fn scheduled_provider_rejects_expired_future_and_invalid_windows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("codex");
    executable(&path, "echo unexpected > started");
    let id = scheduled_identity(&path.metadata().unwrap());
    let at = now();
    for (start, end) in [
        (at - 60, at),
        (at + 600, at + 660),
        (at, at),
        (at + 1, at),
        (at, at + 86_401),
        (0, u64::MAX),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_rmuxctl"))
            .env_clear()
            .current_dir(dir.path())
            .args([SCHEDULED_LAUNCH, "codex"])
            .arg(&path)
            .arg(&id)
            .args([start.to_string(), end.to_string()])
            .arg("private task")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains("launch window") && !error.contains("private task"));
        assert!(!dir.path().join("started").exists());
    }
}
