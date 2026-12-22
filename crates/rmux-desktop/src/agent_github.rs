//! A repository preview is local until the user explicitly loads the displayed origin.
use super::*;
use serde::Deserialize;
use std::process::{Command, Stdio};

const QUERY: &str = r#"query RmuxOverview($owner:String!, $repo:String!) {
  repository(owner:$owner,name:$repo) {
    nameWithOwner viewerPermission
    defaultBranchRef { name target { ... on Commit { statusCheckRollup { state } } } }
    pullRequests(states:[OPEN],first:10,orderBy:{field:UPDATED_AT,direction:DESC}) {
      totalCount nodes { number title isDraft headRefName statusCheckRollup { state } }
    }
    issues(states:[OPEN],first:10,orderBy:{field:UPDATED_AT,direction:DESC}) {
      totalCount nodes { number title }
    }
  }
}"#;

fn identity(url: &str) -> Result<String> {
    let url = url.strip_suffix('\n').unwrap_or(url);
    let url = url.strip_suffix('\r').unwrap_or(url);
    let path = [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
    ]
    .iter()
    .find_map(|prefix| url.strip_prefix(prefix))
    .context("Use a GitHub.com HTTPS or SSH origin without embedded credentials.")?;
    let path = path.strip_suffix('/').unwrap_or(path);
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/').context("Invalid GitHub origin.")?;
    ensure!(
        (1..=39).contains(&owner.len())
            && owner
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !owner.starts_with('-')
            && !owner.ends_with('-')
            && (1..=100).contains(&name.len())
            && !matches!(name, "." | "..")
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
        "Expected a single GitHub.com origin."
    );
    Ok(path.to_owned())
}
#[derive(Clone, PartialEq, Eq)]
struct Remote {
    repo: String,
    root: PathBuf,
    git_dir: PathBuf,
    #[cfg(unix)]
    id: (u64, u64),
}
fn origin(dir: &Path) -> Result<Remote> {
    let root = git::worktree_root(dir)?;
    ensure!(
        root == dir.canonicalize()?,
        "Worktree changed. Refresh Worktrees."
    );
    let git_dir = git::git(&root, &["rev-parse", "--absolute-git-dir"])?;
    let git_dir = Path::new(git_dir.trim_end_matches(['\r', '\n'])).canonicalize()?;
    #[cfg(unix)]
    let id = {
        use std::os::unix::fs::MetadataExt;
        let meta = git_dir.metadata()?;
        (meta.dev(), meta.ino())
    };
    let repo =
        identity(&git::origin(&root).context("Cannot read origin. Check the selected worktree.")?)?;
    Ok(Remote {
        repo,
        root,
        git_dir,
        #[cfg(unix)]
        id,
    })
}
fn command(repo: &str) -> Result<Command> {
    let (owner, name) = repo.split_once('/').context("Invalid repository.")?;
    let mut cmd = Command::new("gh");
    cmd.args(["api", "--hostname", "github.com", "graphql", "-f"])
        .arg(format!("query={QUERY}"))
        .arg("-f")
        .arg(format!("owner={owner}"))
        .arg("-f")
        .arg(format!("repo={name}"))
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("GH_PAGER", "cat")
        .env_remove("GH_REPO")
        .env_remove("GH_HOST")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    Ok(cmd)
}
#[derive(Deserialize)]
struct Check {
    state: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Target {
    status_check_rollup: Option<Check>,
}
#[derive(Deserialize)]
struct Branch {
    name: String,
    target: Target,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    number: u64,
    title: String,
    is_draft: Option<bool>,
    head_ref_name: Option<String>,
    status_check_rollup: Option<Check>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entries {
    total_count: usize,
    nodes: Vec<Entry>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Overview {
    name_with_owner: String,
    viewer_permission: Option<String>,
    default_branch_ref: Option<Branch>,
    pull_requests: Entries,
    issues: Entries,
}
fn parse(raw: &[u8], repo: &str) -> Result<Overview> {
    let mut obj: serde_json::Value =
        serde_json::from_slice(raw).context("Invalid GitHub response.")?;
    ensure!(
        obj.get("errors").is_none(),
        "GitHub returned incomplete data. Check access and rate limits."
    );
    let data: Overview = serde_json::from_value(
        obj.pointer_mut("/data/repository")
            .context("Missing repository data.")?
            .take(),
    )
    .context("Repository unavailable. Check GitHub access.")?;
    ensure!(
        data.name_with_owner.eq_ignore_ascii_case(repo),
        "Repository identity changed. Verify origin before retrying."
    );
    ensure!(
        matches!(
            data.viewer_permission.as_deref(),
            Some("READ" | "TRIAGE" | "WRITE" | "MAINTAIN" | "ADMIN")
        ),
        "Cannot verify GitHub repository access."
    );
    for group in [&data.pull_requests, &data.issues] {
        ensure!(
            group.nodes.len() == group.total_count.min(10)
                && group.nodes.iter().all(|n| n.number > 0),
            "Incomplete GitHub results."
        );
    }
    Ok(data)
}
fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .take(240)
        .collect()
}
fn check(state: Option<&Check>) -> Div {
    let (label, tint) = match state.map(|c| c.state.as_str()) {
        Some("SUCCESS") => ("Checks passed", color::success()),
        Some("ERROR" | "FAILURE") => ("Checks failed", color::danger()),
        Some("PENDING" | "EXPECTED") => ("Checks pending", color::warning()),
        _ => ("No check data", color::muted()),
    };
    badge(label, tint)
}
#[derive(Default)]
pub(super) struct Panel {
    profile: PathBuf,
    remote: Option<Remote>,
    checked: Option<String>,
    permission: std::sync::Arc<()>,
    data: Option<Overview>,
    loading: Option<&'static str>,
    issues: bool,
    numbers: [Option<u64>; 2],
    scroll: ScrollHandle,
}
impl Panel {
    pub(super) fn guide(&self) -> &'static [(&'static str, &'static str)] {
        if self.loading.is_some() {
            &[("Esc", "Worktrees")]
        } else if self.remote.is_none() {
            &[("R", "Check origin"), ("Esc", "Worktrees")]
        } else if self.data.is_none() {
            &[("R", "Load from GitHub"), ("Esc", "Worktrees")]
        } else if self.entries().is_some_and(|e| e.nodes.is_empty()) {
            &[("Tab", "View"), ("R", "Refresh"), ("Esc", "Worktrees")]
        } else if self.url().is_none() {
            &[
                ("Tab", "View"),
                ("↑↓", "Select"),
                ("R", "Refresh"),
                ("Esc", "Worktrees"),
            ]
        } else {
            &[
                ("Tab", "View"),
                ("↑↓", "Select"),
                ("Enter", "Browser"),
                ("R", "Refresh"),
                ("Esc", "Worktrees"),
            ]
        }
    }
    fn repo(&self) -> Option<&str> {
        Some(&self.remote.as_ref()?.repo)
    }
    fn entries(&self) -> Option<&Entries> {
        self.data.as_ref().map(|d| {
            if self.issues {
                &d.issues
            } else {
                &d.pull_requests
            }
        })
    }
    fn install(&mut self, data: Option<Overview>) {
        if let Some(d) = &data {
            for (number, list) in self.numbers.iter_mut().zip([&d.pull_requests, &d.issues]) {
                if number.is_none() {
                    *number = list.nodes.first().map(|item| item.number);
                }
            }
        } else {
            self.numbers = [None; 2];
        }
        self.data = data;
        self.restore_scroll();
    }
    fn selected(&self) -> Option<usize> {
        let number = self.numbers[usize::from(self.issues)]?;
        self.entries()?
            .nodes
            .iter()
            .position(|item| item.number == number)
    }
    fn restore_scroll(&mut self) {
        self.scroll = ScrollHandle::new();
        if let Some(index) = self.selected() {
            self.scroll.scroll_to_item(index);
        }
    }
    fn url(&self) -> Option<String> {
        let number = self.entries()?.nodes.get(self.selected()?)?.number;
        Some(format!(
            "https://github.com/{}/{}/{number}",
            self.repo()?,
            if self.issues { "issues" } else { "pull" }
        ))
    }
}
impl Tools {
    pub(in crate::window_view::agent_dashboard) fn clear_private_github(&mut self, cx: &App) {
        if self
            .github
            .as_ref()
            .is_some_and(|p| agent_tasks::path(cx).as_ref() != Some(&p.profile))
        {
            self.close_github();
        }
    }
    fn close_github(&mut self) {
        self.github = None;
        self._scan = None;
        self.message.clear();
    }
}
async fn lookup(
    path: PathBuf,
    expected: Option<Remote>,
    build: impl FnOnce(&str) -> Result<Command>,
) -> Result<(Remote, Option<Overview>)> {
    let repo = origin(&path)?;
    let Some(expected) = expected else {
        return Ok::<_, anyhow::Error>((repo, None));
    };
    ensure!(
        repo.repo == expected.repo,
        "Origin changed. Return to Worktrees and verify the new repository."
    );
    ensure!(
        repo == expected,
        "Worktree replaced. Return to Worktrees and verify the checkout."
    );
    let bytes = crate::pull_request::capture(build(&repo.repo)?, Duration::from_secs(10)).await?;
    ensure!(
        origin(&path)? == repo,
        "Origin changed during lookup. Return to Worktrees."
    );
    let data = parse(&bytes, &repo.repo)?;
    Ok((repo, Some(data)))
}

impl Root {
    pub(in crate::window_view) fn enforce_github_settings(&mut self, cx: &App) {
        if let Some(b) = &mut self.dashboard {
            b.tools.clear_private_github(cx);
        }
    }
    pub(super) fn github_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) {
        let Some(b) = self.dashboard.as_mut() else {
            return;
        };
        let t = &mut b.tools;
        t.clear_private_github(cx);
        let Some(profile) = agent_tasks::path(cx) else {
            return;
        };
        if t.page != Page::Trees || t.patch.is_some() {
            return;
        }
        b.focus.focus(w);
        if key == "escape" {
            t.close_github();
            return;
        }
        let Some(tree) = t.trees.get(t.index) else {
            return;
        };
        if key == "g" {
            if t.github.is_some() {
                return;
            }
            t.github = Some(Panel {
                profile,
                ..Default::default()
            });
        }
        let Some(p) = t.github.as_mut() else { return };
        if p.loading.is_some() {
            return;
        }
        match key {
            "g" | "r" => {
                let path = tree.path.clone();
                let expected = p.remote.clone();
                let permission = std::sync::Arc::downgrade(&p.permission);
                p.loading = Some(if expected.is_some() {
                    "Requesting GitHub status…"
                } else {
                    "Checking local origin…"
                });
                t.message.clear();
                let job = cx
                    .background_executor()
                    .spawn(lookup(path, expected, move |repo| {
                        ensure!(permission.upgrade().is_some(), "GitHub lookup cancelled.");
                        command(repo)
                    }));
                t._scan = Some(cx.spawn(async move |root, cx| {
                    let result = job.await;
                    let _ = root.update(cx, |root, cx| {
                        let Some(b) = root.dashboard.as_mut() else {
                            return;
                        };
                        let t = &mut b.tools;
                        t.clear_private_github(cx);
                        let Some(p) = &mut t.github else { return };
                        p.loading = None;
                        match result {
                            Ok((repo, data)) => {
                                p.remote = Some(repo);
                                p.checked = data.as_ref().map(|_| {
                                    use agent_tasks::schedules::time;
                                    time::display(&time::local(), time::now())
                                });
                                p.install(data);
                            }
                            Err(e) => {
                                p.install(None);
                                p.remote = None;
                                p.checked = None;
                                t.message = e.to_string();
                            }
                        }
                        cx.notify();
                    });
                }));
            }
            "1" | "2" | "tab" if p.data.is_some() => {
                p.issues = if key == "tab" { !p.issues } else { key == "2" };
                p.restore_scroll();
            }
            "up" | "down" => {
                let Some(entries) = p.entries() else { return };
                let Some(last) = entries.nodes.len().checked_sub(1) else {
                    return;
                };
                let index = match (p.selected(), key) {
                    (Some(i), "up") => i.saturating_sub(1),
                    (Some(i), _) => (i + 1).min(last),
                    (None, "up") => last,
                    (None, _) => 0,
                };
                p.numbers[usize::from(p.issues)] = Some(entries.nodes[index].number);
                p.scroll.scroll_to_item(index);
            }
            "enter" => {
                let (Some(url), Some(expected)) = (p.url(), p.remote.clone()) else {
                    return;
                };
                let path = tree.path.clone();
                p.loading = Some("Verifying the local checkout…");
                let job = cx
                    .background_executor()
                    .spawn(async move { origin(&path).is_ok_and(|now| now == expected) });
                t._scan = Some(cx.spawn(async move |root, cx| {
                    let matches = job.await;
                    let _ = root.update(cx, |root, cx| {
                        let Some(b) = root.dashboard.as_mut() else {
                            return;
                        };
                        let t = &mut b.tools;
                        t.clear_private_github(cx);
                        let Some(p) = &mut t.github else { return };
                        p.loading = None;
                        if matches && p.url().as_ref() == Some(&url) {
                            cx.open_url(&url);
                        } else {
                            p.install(None);
                            p.checked = None;
                            p.remote = None;
                            t.message =
                                "Origin or worktree changed. Verify the repository again.".into();
                        }
                        cx.notify();
                    });
                }));
            }
            _ => {}
        }
    }
}
fn control(key: &'static str, label: &'static str, active: bool, cx: &Cx) -> Stateful<Div> {
    button(key, label, active, cx, move |r, w, cx| {
        r.github_key(key, w, cx)
    })
    .child(crate::keycap::cap(key.to_uppercase()))
}
pub(super) fn view(p: &Panel, cx: &Cx) -> Div {
    let mut content = div().flex().flex_col().gap_3().w_full();
    let mut header = row()
        .child(title(
            p.repo()
                .map(str::to_owned)
                .unwrap_or_else(|| "Git remote · origin".into()),
        ))
        .child(badge("Read only", color::muted()).ml_3());
    if let Some(status) = p.loading {
        return content.child(header).child(muted(status));
    }
    let Some(data) = &p.data else {
        if p.repo().is_none() {
            return content.child(header).child(row().child(control(
                "r",
                "Check origin",
                false,
                cx,
            )));
        }
        return content.child(panel().p_5().gap_3().child(header)
            .child(muted("Load open pull requests, issues and check status from github.com using your signed-in GitHub CLI account."))
            .child(muted("Only the repository owner and name are sent with the query. No local files or prompts are included."))
            .child(row().child(primary(control("r","Load from GitHub",true,cx)))));
    };
    if let Some(access) = &data.viewer_permission
        && access != "READ"
    {
        header = header.child(muted(format!("Account · {}", clean(access).to_lowercase())).ml_3());
    }
    content = content.child(header.child(control("r", "Refresh", false, cx).ml_auto()));
    if let Some(checked) = &p.checked {
        content = content.child(muted(format!("Snapshot · {checked}")).text_xs());
    }
    if let Some(branch) = &data.default_branch_ref {
        content = content.child(
            row()
                .child(muted("Default branch"))
                .child(clean(&branch.name))
                .child(check(branch.target.status_check_rollup.as_ref())),
        );
    }
    let mut tabs = row().border_b_1().border_color(color::border());
    for (key, label, count, active) in [
        (
            "1",
            "Pull requests",
            data.pull_requests.total_count,
            !p.issues,
        ),
        ("2", "Issues", data.issues.total_count, p.issues),
    ] {
        tabs = tabs.child(tab(
            button(
                key,
                format!("{label} ({count})"),
                active,
                cx,
                move |r, w, cx| r.github_key(key, w, cx),
            )
            .child(crate::keycap::cap(key)),
            active,
        ));
    }
    content = content.child(tabs);
    let entries = p.entries().unwrap();
    if entries.nodes.is_empty() {
        return content.child(muted(if p.issues {
            "No open issues."
        } else {
            "No open pull requests."
        }));
    }
    let mut list = div()
        .id("github-list")
        .max_h(px(370.))
        .overflow_y_scroll()
        .track_scroll(&p.scroll)
        .flex()
        .flex_col()
        .gap_2();
    let selected = p.selected();
    let issues = p.issues;
    for (i, item) in entries.nodes.iter().enumerate() {
        let number = item.number;
        let mut line = row().child(muted(format!("#{}", item.number)));
        if item.is_draft == Some(true) {
            line = line.child(badge("Draft", color::muted()));
        }
        if !p.issues {
            line = line.child(check(item.status_check_rollup.as_ref()));
        }
        list = list.child(
            button(
                ("github-item", i),
                "",
                selected == Some(i),
                cx,
                move |r, _, _| {
                    if let Some(p) = &mut r.tool().github
                        && p.loading.is_none()
                        && p.issues == issues
                        && p.entries()
                            .and_then(|e| e.nodes.get(i))
                            .is_some_and(|e| e.number == number)
                    {
                        p.numbers[usize::from(issues)] = Some(number);
                    }
                },
            )
            .flex_col()
            .flex_none()
            .items_start()
            .p_3()
            .child(line)
            .child(
                div()
                    .w_full()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(clean(&item.title)),
            )
            .when_some(item.head_ref_name.as_ref(), |d, s| {
                d.child(muted(clean(s)).truncate().w_full())
            }),
        );
    }
    let Some(url) = p.url() else {
        let number = p.numbers[usize::from(issues)].unwrap_or_default();
        return content.child(list).child(muted(format!(
            "#{number} is no longer in these results. Use ↑↓ or click to select another item."
        )));
    };
    content.child(list).child(
        row()
            .child(muted(format!(
                "{} most recently updated",
                entries.nodes.len()
            )))
            .child(
                button(
                    "github-open",
                    "Open on GitHub ↗",
                    false,
                    cx,
                    move |r, w, cx| {
                        if r.tool().github.as_ref().and_then(Panel::url).as_ref() == Some(&url) {
                            r.github_key("enter", w, cx);
                        }
                    },
                )
                .child(crate::keycap::cap("↵"))
                .ml_auto(),
            ),
    )
}

#[cfg(test)]
fn example() -> serde_json::Value {
    serde_json::json!({"data":{"repository":{
        "nameWithOwner":"northwind/atlas","viewerPermission":"READ",
        "defaultBranchRef":{"name":"main","target":{"statusCheckRollup":{"state":"SUCCESS"}}},
        "pullRequests":{"totalCount":3,"nodes":[
            {"number":241,"title":"Prevent duplicate payments on checkout retry","headRefName":"checkout/retry","isDraft":false,"statusCheckRollup":{"state":"FAILURE"}},
            {"number":238,"title":"Handle expired payment tokens","headRefName":"checkout/tokens","isDraft":true,"statusCheckRollup":{"state":"PENDING"}},
            {"number":235,"title":"Add mobile checkout coverage","headRefName":"tests/mobile","isDraft":false,"statusCheckRollup":{"state":"SUCCESS"}}]},
        "issues":{"totalCount":2,"nodes":[{"number":240,"title":"Receipt missing after network reconnect"},{"number":239,"title":"Improve shipping address validation"}]}
    }}})
}
#[cfg(test)]
mod tests {
    use super::{
        Command, Panel, Preferences, Result, clean, command, example, git, identity, origin, parse,
    };
    #[core::prelude::v1::test]
    fn agent_github_destinations_and_data() -> Result<()> {
        for url in [
            "https://github.com/northwind/atlas.git\n",
            "git@github.com:northwind/atlas.git",
            "ssh://git@github.com/northwind/atlas/",
        ] {
            assert_eq!(identity(url)?, "northwind/atlas");
        }
        for bad in [
            "https://github.com@other.test/a/b",
            "https://token@github.com/a/b",
            "git@github.com:a/../b",
            "https://github.com/a/b?secret",
            "https://github.com/a/b\nhttps://github.com/c/d",
            "file:///etc",
            "https://github.com/a/..",
        ] {
            assert!(identity(bad).is_err());
        }
        let repo = "northwind/atlas";
        let cmd = command(repo)?;
        let args: Vec<_> = cmd.get_args().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(args[0..4], ["api", "--hostname", "github.com", "graphql"]);
        assert!(args.contains(&"owner=northwind") && args.contains(&"repo=atlas"));
        let mut value = example();
        let bytes = serde_json::to_vec(&value)?;
        let mut panel = Panel {
            remote: Some(super::Remote {
                repo: repo.into(),
                root: Default::default(),
                git_dir: Default::default(),
                #[cfg(unix)]
                id: (0, 0),
            }),

            ..Default::default()
        };
        panel.install(Some(parse(&bytes, repo)?));
        assert!(panel.guide().iter().any(|(key, _)| *key == "Enter"));
        panel.loading = Some("Loading");
        assert_eq!(panel.guide(), &[("Esc", "Worktrees")]);
        panel.loading = None;
        assert_eq!(
            panel.url().unwrap(),
            "https://github.com/northwind/atlas/pull/241"
        );
        panel.issues = true;
        assert_eq!(
            panel.url().unwrap(),
            "https://github.com/northwind/atlas/issues/240"
        );
        assert!(parse(&bytes, "wrong/atlas").is_err());
        value["errors"] = serde_json::json!([{"message":"private"}]);
        assert!(parse(&serde_json::to_vec(&value)?, repo).is_err());
        for bad in ["{}", "[]", r#"{"data":false}"#] {
            assert!(parse(bad.as_bytes(), repo).is_err());
        }
        let mut denied = example();
        denied["data"]["repository"]["viewerPermission"] = serde_json::Value::Null;
        assert!(parse(&serde_json::to_vec(&denied)?, repo).is_err());
        assert_eq!(clean("bad\n\u{202e}name"), "badname");
        Ok(())
    }
    #[cfg(unix)]
    #[test]
    fn agent_github_read_only_transport() -> Result<()> {
        let (_dir, path) = git::fixture()?;
        let set = |owner: &str| {
            assert!(
                Command::new("git")
                    .current_dir(&path)
                    .args([
                        "config",
                        "remote.origin.url",
                        &format!("https://github.com/{owner}/atlas.git")
                    ])
                    .status()
                    .unwrap()
                    .success()
            );
        };
        set("northwind");
        let preview = futures_lite::future::block_on(super::lookup(path.clone(), None, |_| {
            panic!("preview must stay local")
        }))?;
        assert!(preview.1.is_none());
        let fake = |repo: &str| {
            assert_eq!(repo, "northwind/atlas");
            let mut cmd = Command::new("/usr/bin/printf");
            cmd.arg("%s").arg(example().to_string());
            Ok(cmd)
        };
        let (_, results) = futures_lite::future::block_on(super::lookup(
            path.clone(),
            Some(preview.0.clone()),
            fake,
        ))?;
        assert_eq!(results.unwrap().pull_requests.nodes.len(), 3);
        let stale = preview.0.clone();
        set("other");
        assert!(
            futures_lite::future::block_on(super::lookup(path.clone(), Some(stale), |_| panic!(
                "changed origin must stay local"
            )))
            .is_err()
        );
        set("northwind");
        let changed =
            futures_lite::future::block_on(super::lookup(path.clone(), Some(preview.0), |repo| {
                set("other");
                fake(repo)
            }));
        assert!(changed.is_err());
        set("northwind");
        let expected = origin(&path)?;
        let backup = path.join(".git-old");
        std::fs::rename(path.join(".git"), &backup)?;
        assert!(
            Command::new("git")
                .current_dir(&path)
                .arg("init")
                .arg("--quiet")
                .status()?
                .success()
        );
        set("northwind");
        assert!(
            futures_lite::future::block_on(super::lookup(
                path.clone(),
                Some(expected),
                |_| panic!("replaced worktree must stay local")
            ))
            .is_err()
        );
        Ok(())
    }

    #[gpui::test]
    fn agent_github_local_preview_navigation_privacy(cx: &mut gpui::TestAppContext) {
        use crate::{
            preferences::AppearanceBaseline,
            window_view::agent_ui_tests::{setup, workspace},
        };
        setup(cx);
        let (_tmp, path) = git::fixture().unwrap();
        let mut prefs = Preferences::agent_test_profile(path.join("prefs.json"));
        prefs.agents_enabled = true;
        cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs.clone()));
        });
        assert!(origin(&path).is_err());
        assert!(
            Command::new("git")
                .current_dir(&path)
                .args([
                    "remote",
                    "add",
                    "origin",
                    "https://github.com/northwind/atlas.git"
                ])
                .status()
                .unwrap()
                .success()
        );
        let h = cx.add_window(workspace);
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a");
        h.update(cx, |r, w, cx| {
            r.show_agent_tools("g", Some(path.clone()), w, cx)
        })
        .unwrap();
        cx.run_until_parked();
        cx.simulate_keystrokes(h.into(), "g");
        cx.run_until_parked();
        h.update(cx, |r, _, _| {
            let t = r.tool();
            assert!(t.message.is_empty(), "{}", t.message);
            let p = t.github.as_mut().unwrap();
            assert_eq!(p.repo(), Some("northwind/atlas"));
            assert!(p.loading.is_none() && p.data.is_none());
            assert_eq!(p.guide()[0], ("R", "Load from GitHub"));
            p.install(Some(
                parse(&serde_json::to_vec(&example()).unwrap(), "northwind/atlas").unwrap(),
            ));
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "2 down");
        h.update(cx, |r, _, _| {
            let p = r.tool().github.as_mut().unwrap();
            let mut data = p.data.take().unwrap();
            data.issues.nodes.reverse();
            data.pull_requests.nodes.reverse();
            p.install(Some(data));
            assert_eq!(p.selected(), Some(0));
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "tab");
        h.update(cx, |r, _, _| {
            assert!(
                r.tool()
                    .github
                    .as_ref()
                    .unwrap()
                    .url()
                    .unwrap()
                    .ends_with("/pull/241")
            );
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "tab");
        cx.simulate_keystrokes(h.into(), "enter");
        cx.run_until_parked();
        assert_eq!(
            cx.opened_url().as_deref(),
            Some("https://github.com/northwind/atlas/issues/239")
        );
        h.update(cx, |r, _, cx| {
            let p = r.tool().github.as_mut().unwrap();
            let mut data = p.data.take().unwrap();
            data.issues.nodes.remove(0);
            data.issues.total_count -= 1;
            p.install(Some(data));
            assert!(p.url().is_none());
            assert!(!p.guide().iter().any(|(k, _)| *k == "Enter"));
            cx.notify();
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "enter");
        cx.run_until_parked();
        assert_eq!(
            cx.opened_url().as_deref(),
            Some("https://github.com/northwind/atlas/issues/239")
        );
        cx.simulate_keystrokes(h.into(), "up");
        h.update(cx, |r, _, _| {
            assert!(
                r.tool()
                    .github
                    .as_ref()
                    .unwrap()
                    .url()
                    .unwrap()
                    .ends_with("/issues/240")
            );
        })
        .unwrap();
        assert!(
            Command::new("git")
                .current_dir(&path)
                .args([
                    "remote",
                    "set-url",
                    "origin",
                    "https://github.com/other/atlas.git"
                ])
                .status()
                .unwrap()
                .success()
        );
        cx.simulate_keystrokes(h.into(), "enter");
        cx.run_until_parked();
        assert_eq!(
            cx.opened_url().as_deref(),
            Some("https://github.com/northwind/atlas/issues/239")
        );
        h.update(cx, |r, _, _| {
            assert!(r.tool().message.contains("Origin or worktree changed"));
            assert!(r.tool().github.as_ref().unwrap().url().is_none());
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "escape g");
        cx.run_until_parked();
        h.update(cx, |r, _, cx| {
            assert_eq!(
                r.tool().github.as_ref().unwrap().repo(),
                Some("other/atlas")
            );
            prefs.agents_privacy = true;
            cx.set_global(prefs);
            cx.notify();
        })
        .unwrap();
        cx.run_until_parked();
        h.update(cx, |r, _, _| assert!(r.tool().github.is_none()))
            .unwrap();
    }
}
