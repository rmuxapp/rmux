//! Explicit local checkout sources. Never infer an agent from a highlighted default card.
use super::*;

#[derive(Clone)]
struct Source {
    label: String,
    path: PathBuf,
    agent: Option<EntityId>,
}

#[derive(Default)]
pub(super) struct Sources {
    entries: Vec<Source>,
    cursor: usize,
    scroll: ScrollHandle,
    pub picking: bool,
    pub grouped: bool,
    pub origin: Option<String>,
}

impl Root {
    pub(super) fn tree_sources(
        &self,
        path: Option<PathBuf>,
        cx: &App,
    ) -> (Sources, Option<PathBuf>) {
        let board = self.dashboard.as_ref().unwrap();
        let mut entries = vec![];
        if !cx.global::<Preferences>().agents_privacy {
            for c in &board.cards {
                if board.local && c.window.is_some() {
                    continue;
                }
                if let Some(dir) = &c.directory {
                    entries.push(Source {
                        label: format!(
                            "{} · {} · {}",
                            c.app,
                            c.name,
                            c.branch.as_deref().unwrap_or(&c.location)
                        ),
                        path: dir.clone(),
                        agent: Some(c.id),
                    });
                }
            }
        }
        let selected = entries.iter().position(|s| s.agent == board.selected);
        let direct = selected.filter(|_| board.explicit_selection && !board.stale);
        let path = path.or_else(|| direct.map(|i| entries[i].path.clone()));
        let origin = direct
            .map(|i| &entries[i])
            .filter(|s| Some(&s.path) == path.as_ref())
            .or_else(|| entries.iter().find(|s| Some(&s.path) == path.as_ref()))
            .map(|s| s.label.clone());
        if let Some(tab) = self
            .workspace_state
            .entries
            .get(self.workspace_state.active)
            .and_then(|e| e.workspace.read(cx).active_tab())
            && tab.read(cx).live_ssh_destination(cx).is_none()
            && let Some(path) = tab.read(cx).cached_directory(cx)
        {
            entries.push(Source {
                label: "Current terminal".into(),
                path,
                agent: None,
            });
        }
        (
            Sources {
                entries,
                cursor: selected.unwrap_or(0),
                picking: path.is_none(),
                origin,
                ..Default::default()
            },
            path,
        )
    }

    pub(super) fn switch_source(&mut self, w: &mut Window, cx: &mut Cx) {
        let (mut sources, _) = self.tree_sources(None, cx);
        sources.picking = true;
        sources.origin = None;
        sources.scroll.scroll_to_item(sources.cursor);
        let b = self.dashboard.as_mut().unwrap();
        b.focus.focus(w);
        let t = &mut b.tools;
        t._scan = None;
        t.message.clear();
        t.task_return = None;
        t.sources = sources;
        t.trees.clear();
        t.tree_source = None;
        t.fields[0].update(cx, |f, cx| f.replace_draft("", cx));
        cx.notify();
    }

    fn choose_source(&mut self, i: usize, w: &mut Window, cx: &mut Cx) {
        let t = self.tool();
        if let Some(source) = t.sources.entries.get(i).cloned() {
            self.show_agent_tools("g", Some(source.path), w, cx);
            self.tool().sources.origin = Some(source.label);
        } else if i == t.sources.entries.len() && i > 0 {
            t.sources.grouped = true;
            t.sources.picking = false;
            t.sources.origin = None;
            self.scan_trees(w, cx);
        } else {
            self.choose_repo(w, cx);
        }
    }

    pub(super) fn source_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) -> bool {
        let s = &mut self.tool().sources;
        let n = s.entries.len();
        let last = n + usize::from(n > 0);
        let i = s.cursor;
        match key {
            "up" => s.cursor = i.saturating_sub(1),
            "down" => s.cursor = (i + 1).min(last),
            "home" => s.cursor = 0,
            "end" => s.cursor = last,
            "enter" => {
                self.choose_source(i, w, cx);
                return true;
            }
            _ => return false,
        }
        s.scroll.scroll_to_item(s.cursor);
        true
    }
}

impl Sources {
    pub(super) fn paths(&self) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        for source in &self.entries {
            if !paths.contains(&source.path) {
                paths.push(source.path.clone());
            }
        }
        paths
    }
    pub(super) fn agents(&self, t: &Tools, tree: &git::Tree) -> Option<String> {
        let mut names = self.entries.iter().filter(|s| {
            s.agent.is_some() && t.tree_aliases.get(&s.path).unwrap_or(&s.path) == &tree.path
        });
        let first = names.next()?;
        let more = names.count();
        Some(if more == 0 {
            first.label.clone()
        } else {
            format!("{} +{more}", first.label)
        })
    }
}

pub(super) fn picker(t: &Tools, cx: &Cx) -> Div {
    let s = &t.sources;
    let mut list = div()
        .id("tree-sources")
        .flex()
        .flex_col()
        .min_h_0()
        .gap_2()
        .overflow_y_scroll()
        .track_scroll(&s.scroll);
    let n = s.entries.len();
    for i in 0..=n + usize::from(n > 0) {
        let (label, info) = if let Some(item) = s.entries.get(i) {
            (item.label.clone(), item.path.display().to_string())
        } else if i == n && n > 0 {
            (
                "All repositories".into(),
                "Group worktrees from these local sources by repository".into(),
            )
        } else {
            (
                "Browse folder…".into(),
                "Choose a local Git repository".into(),
            )
        };
        list = list.child(
            button(
                ("tree-source", i),
                "",
                i == s.cursor,
                cx,
                move |r, w, cx| r.choose_source(i, w, cx),
            )
            .flex_shrink_0()
            .p_3()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label),
                    )
                    .child(muted(info).truncate()),
            )
            .when(i == s.cursor, |d| d.child(crate::keycap::cap("↵"))),
        );
    }
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap_3()
        .max_w(px(790.))
        .w_full()
        .mx_auto()
        .child(title("Choose a worktree source"))
        .child(muted(
            "Open an agent’s checkout, use a terminal or choose another repository.",
        ))
        .child(list)
        .child(
            field(t, 0, "Or enter a repository path")
                .flex_none()
                .w_full(),
        )
}

// Resolve directories in the background. Several agents may share a checkout or a Git repository.
pub(super) fn scan(paths: Vec<PathBuf>, grouped: bool) -> anyhow::Result<Scan> {
    let mut scan = Scan::default();
    for path in paths {
        let result = (|| -> anyhow::Result<()> {
            let root = git::worktree_root(&path)?;
            if let Some(existing) = scan.trees.iter().find(|tree| tree.path == root) {
                scan.aliases.insert(path, existing.path.clone());
                return Ok(());
            }
            let mut trees = git::inspect(&path)?;
            let index = git::selected_worktree(&path, &trees)?;
            let base = scan.trees.len();
            scan.aliases.insert(path, trees[index].path.clone());
            if base == 0 {
                scan.index = index;
            }
            for tree in &mut trees {
                tree.base_index = base;
            }
            scan.trees.extend(trees);
            Ok(())
        })();
        if let Err(e) = result {
            if !grouped {
                return Err(e);
            }
            scan.skipped += 1;
        }
    }
    ensure!(
        !scan.trees.is_empty(),
        "No available local Git repositories. Switch source to choose a folder."
    );
    Ok(scan)
}

#[derive(Default)]
pub(super) struct Scan {
    pub trees: Vec<git::Tree>,
    pub index: usize,
    pub aliases: HashMap<PathBuf, PathBuf>,
    pub skipped: usize,
}

#[cfg(test)]
mod tests {
    use super::{git, scan};
    #[test]
    fn agent_worktree_grouped_repositories() -> anyhow::Result<()> {
        let (_a, a) = git::fixture()?;
        let (_b, b) = git::fixture()?;
        let aa = git::create(&a, "main", "fix/one")?;
        let bb = git::create(&b, "main", "fix/two")?;
        let scan = scan(
            vec![
                aa.clone(),
                a.clone(),
                b.clone(),
                bb.clone(),
                a.join("missing"),
            ],
            true,
        )?;
        assert_eq!(scan.skipped, 1);
        assert_eq!(scan.trees.len(), 4);
        assert_eq!(scan.trees[scan.index].path, aa);
        assert_eq!(scan.trees[scan.trees[scan.index].base_index].path, a);
        let other = scan.trees.iter().find(|t| t.path == bb).unwrap();
        assert_eq!(scan.trees[other.base_index].path, b);
        assert_eq!(scan.aliases.len(), 4);
        Ok(())
    }
}

#[cfg(all(test, unix, feature = "ui-tests"))]
mod ui {
    use super::{State, git, px};
    #[gpui::test]
    fn agent_worktree_source_navigation(cx: &mut gpui::TestAppContext) {
        use crate::window_view::agent_ui_tests::{pane, report, setup, workspace};
        let (_a, a) = git::fixture().unwrap();
        let (_b, b) = git::fixture().unwrap();
        setup(cx);
        let (root, cx) = cx.add_window_view(workspace);
        cx.simulate_resize(gpui::size(px(1280.), px(740.)));
        cx.run_until_parked();
        cx.update(|_, cx| {
            for (i, path) in [a, b].into_iter().enumerate() {
                let term = pane(root.read(cx), i, cx);
                report(term.clone(), "Codex", State::Working, cx);
                term.update(cx, |v, _| v.agent_directory = Some(path));
            }
        });
        cx.simulate_keystrokes("ctrl-alt-a");
        cx.run_until_parked();
        let title = cx.debug_bounds("agents-heading").unwrap();
        let scope = cx.debug_bounds("agent-scope").unwrap();
        assert!(scope.left() >= title.right() && scope.left() - title.right() < px(12.));
        cx.simulate_keystrokes("g");
        cx.update(|_, cx| {
            assert!(
                root.read(cx)
                    .dashboard
                    .as_ref()
                    .unwrap()
                    .tools
                    .sources
                    .picking
            )
        });
        cx.simulate_keystrokes("end up enter");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let t = &root.read(cx).dashboard.as_ref().unwrap().tools;
            assert!(t.sources.grouped);
            assert_eq!(t.trees.len(), 2, "{}", t.message);
        });
        cx.simulate_keystrokes("down r");
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(root.read(cx).dashboard.as_ref().unwrap().tools.index, 1));
        cx.simulate_keystrokes("escape home enter");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let t = &root.read(cx).dashboard.as_ref().unwrap().tools;
            assert!(!t.sources.grouped && !t.sources.picking);
            assert_eq!(t.trees.len(), 1);
        });
        cx.simulate_keystrokes("escape escape right g");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let b = root.read(cx).dashboard.as_ref().unwrap();
            assert!(b.explicit_selection && !b.tools.sources.picking);
            assert_eq!(b.tools.tree_source, b.cards[1].directory);
            assert_eq!(b.tools.trees.len(), 1);
        });
    }
}
