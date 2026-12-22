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
fn origin(dir: &Path) -> Result<String> {
    ensure!(
        git::worktree_root(dir)? == dir.canonicalize()?,
        "Worktree changed. Refresh Worktrees."
    );
    identity(&git::origin(dir).context("Cannot read origin. Check the selected worktree.")?)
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
    repo: Option<String>,
    data: Option<Overview>,
    loading: bool,
    issues: bool,
    selected: usize,
    scroll: ScrollHandle,
}
impl Panel {
    fn entries(&self) -> Option<&Entries> {
        self.data.as_ref().map(|d| {
            if self.issues {
                &d.issues
            } else {
                &d.pull_requests
            }
        })
    }
    fn url(&self) -> Option<String> {
        let number = self.entries()?.nodes.get(self.selected)?.number;
        Some(format!(
            "https://github.com/{}/{}/{number}",
            self.repo.as_ref()?,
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
    expected: Option<String>,
    build: impl FnOnce(&str) -> Result<Command>,
) -> Result<(String, Option<Overview>)> {
    let repo = origin(&path)?;
    let Some(expected) = expected else {
        return Ok::<_, anyhow::Error>((repo, None));
    };
    ensure!(
        repo == expected,
        "Origin changed. Return to Worktrees and verify the new repository."
    );
    let bytes = crate::pull_request::capture(build(&repo)?, Duration::from_secs(10)).await?;
    ensure!(
        origin(&path)? == repo,
        "Origin changed during lookup. Return to Worktrees."
    );
    let data = parse(&bytes, &repo)?;
    Ok((repo, Some(data)))
}

impl Root {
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
        if p.loading {
            return;
        }
        match key {
            "g" | "r" => {
                let path = tree.path.clone();
                let expected = p.repo.clone();
                p.loading = true;
                t.message.clear();
                let job = cx
                    .background_executor()
                    .spawn(lookup(path, expected, command));
                t._scan = Some(cx.spawn(async move |root, cx| {
                    let result = job.await;
                    let _ = root.update(cx, |root, cx| {
                        let Some(b) = root.dashboard.as_mut() else {
                            return;
                        };
                        let t = &mut b.tools;
                        t.clear_private_github(cx);
                        let Some(p) = &mut t.github else { return };
                        p.loading = false;
                        p.selected = 0;
                        p.scroll = ScrollHandle::new();
                        match result {
                            Ok((repo, data)) => {
                                p.repo = Some(repo);
                                p.data = data;
                            }
                            Err(e) => {
                                p.data = None;
                                p.repo = None;
                                t.message = e.to_string();
                            }
                        }
                        cx.notify();
                    });
                }));
            }
            "1" | "2" | "tab" if p.data.is_some() => {
                p.issues = if key == "tab" { !p.issues } else { key == "2" };
                p.selected = 0;
                p.scroll = ScrollHandle::new();
            }
            "up" | "down" => {
                let last = p.entries().map_or(0, |e| e.nodes.len().saturating_sub(1));
                p.selected = if key == "up" {
                    p.selected.saturating_sub(1)
                } else {
                    (p.selected + 1).min(last)
                };
                p.scroll.scroll_to_item(p.selected);
            }
            "enter" => {
                if let Some(url) = p.url() {
                    cx.open_url(&url)
                }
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
            p.repo
                .clone()
                .unwrap_or_else(|| "Git remote · origin".into()),
        ))
        .child(badge("Read only", color::muted()).ml_3());
    if p.loading {
        return content.child(header).child(muted(if p.repo.is_some() {
            "Requesting GitHub status…"
        } else {
            "Checking local origin…"
        }));
    }
    let Some(data) = &p.data else {
        if p.repo.is_none() {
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
                format!("{label}  {count}"),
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
    for (i, item) in entries.nodes.iter().enumerate() {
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
                p.selected == i,
                cx,
                move |r, _, _| {
                    if let Some(p) = &mut r.tool().github {
                        p.selected = i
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
                    |r, w, cx| r.github_key("enter", w, cx),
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
            repo: Some(repo.into()),
            data: Some(parse(&bytes, repo)?),
            ..Default::default()
        };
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
        let changed =
            futures_lite::future::block_on(super::lookup(path.clone(), Some(preview.0), |repo| {
                set("other");
                fake(repo)
            }));
        assert!(changed.is_err());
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
            assert_eq!(p.repo.as_deref(), Some("northwind/atlas"));
            assert!(!p.loading && p.data.is_none());
            p.data =
                Some(parse(&serde_json::to_vec(&example()).unwrap(), "northwind/atlas").unwrap());
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "2 down");
        h.update(cx, |r, _, _| {
            assert!(
                r.tool()
                    .github
                    .as_ref()
                    .unwrap()
                    .url()
                    .unwrap()
                    .ends_with("/issues/239")
            )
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
        cx.simulate_keystrokes(h.into(), "r");
        cx.run_until_parked();
        h.update(cx, |r, _, _| {
            assert!(r.tool().message.contains("Origin changed"))
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "escape g");
        cx.run_until_parked();
        h.update(cx, |r, _, cx| {
            assert_eq!(
                r.tool().github.as_ref().unwrap().repo.as_deref(),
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
