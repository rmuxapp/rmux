//! Read-only workspace overview. Snapshots contain identities, never live PTY handles.
use super::*;
use crate::chrome_style as color;
use std::collections::HashMap;
use std::rc::Rc;

#[path = "mission_layout.rs"]
mod geometry;
#[path = "mission_view.rs"]
mod view;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Map,
    Rows,
    Focus,
}
impl Global for Mode {}

impl Mode {
    const ALL: [Self; 3] = [Self::Map, Self::Rows, Self::Focus];
    fn name(self) -> &'static str {
        match self {
            Self::Map => "Map",
            Self::Rows => "Rows",
            Self::Focus => "Focus",
        }
    }
    fn last(cx: &App) -> Self {
        if let Some(last) = cx.try_global::<Self>() {
            return *last;
        }
        cx.global::<Preferences>()
            .mission_view_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| Self::ALL.into_iter().find(|m| m.name() == s.trim()))
            .unwrap_or_default()
    }
    // Keep transient UI state out of the settings draft and its undo history.
    fn remember(self, cx: &mut App) {
        use std::io::Write;
        cx.set_global(self);
        let Some(path) = cx.global::<Preferences>().mission_view_path() else {
            return;
        };
        let save = || -> std::io::Result<()> {
            let Some(parent) = path.parent() else {
                return Ok(());
            };
            std::fs::create_dir_all(parent)?;
            let mut temp = tempfile::NamedTempFile::new_in(parent)?;
            temp.write_all(self.name().as_bytes())?;
            temp.persist(&path)?;
            Ok(())
        };
        if let Err(error) = save() {
            eprintln!("rmux: could not remember Mission Control view: {error}");
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Target {
    window: Option<AnyWindowHandle>,
    workspace: EntityId,
    tab: EntityId,
    pane: EntityId,
}

#[derive(PartialEq)]
struct Pane {
    target: Target,
    title: String,
    badge: Option<&'static str>,
    waiting: bool,
    bytes: Option<u64>,
    lines: Rc<Vec<String>>,
}
#[derive(PartialEq)]
struct Tab {
    name: String,
    tree: PaneTree<EntityId>,
    panes: Vec<Pane>,
}
#[derive(PartialEq)]
struct Project {
    id: EntityId,
    name: String,
    context: Option<String>,
    color: Option<u32>,
    tabs: Vec<Tab>,
}
impl Project {
    fn panes(&self) -> impl Iterator<Item = &Pane> {
        self.tabs.iter().flat_map(|t| &t.panes)
    }
}

pub(super) struct Overview {
    projects: Vec<Project>,
    pub(super) selected: Option<EntityId>,
    pub(super) mode: Mode,
    temporary: Option<Mode>,
    pub(super) stale: bool,
    local: bool,
    attention: bool,
    query: String,
    input: Entity<text_field::TextField>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    reveal: bool,
    nav: Vec<(EntityId, geometry::Rect)>,
    _refresh: Task<()>,
    _edit: Subscription,
}

fn filter_tree(tree: &PaneTree<Entity<TerminalView>>, keep: &[Pane]) -> Option<PaneTree<EntityId>> {
    match tree {
        PaneTree::Pane(view) => keep
            .iter()
            .any(|p| p.target.pane == view.entity_id())
            .then(|| PaneTree::Pane(view.entity_id())),
        PaneTree::Split {
            axis,
            children,
            weights,
        } => {
            let (mut children, weights): (Vec<_>, Vec<_>) = children
                .iter()
                .zip(weights)
                .filter_map(|(node, w)| Some((filter_tree(node, keep)?, *w)))
                .unzip();
            match children.len() {
                0 => None,
                1 => children.pop(),
                _ => Some(PaneTree::Split {
                    axis: *axis,
                    children,
                    weights,
                }),
            }
        }
    }
}

impl Overview {
    fn panes(&self) -> impl Iterator<Item = &Pane> {
        self.projects.iter().flat_map(Project::panes)
    }
    fn target(&self) -> Option<Target> {
        self.panes()
            .find(|p| Some(p.target.pane) == self.selected)
            .map(|p| p.target)
    }
    fn choose(&mut self, id: EntityId) {
        self.selected = Some(id);
        self.stale = false;
        self.reveal = true;
    }
    fn change_mode(&mut self, mode: Mode, temporary: bool, cx: &mut App) {
        if temporary {
            if self.mode == Mode::Focus {
                self.mode = self.temporary.take().unwrap_or(Mode::Map);
            } else {
                self.temporary = Some(self.mode);
                self.mode = Mode::Focus;
            }
        } else {
            self.temporary = None;
            self.mode = mode;
            mode.remember(cx);
        }
        self.reveal = true;
    }

    fn snapshot(
        &self,
        owner: &WorkspaceWindow,
        current: AnyWindowHandle,
        cx: &App,
    ) -> Vec<Project> {
        let prefs = cx.global::<Preferences>();
        let previews = prefs.mission_control_previews && !prefs.agents_privacy;
        let old: HashMap<_, _> = self.panes().map(|p| (p.target.pane, p)).collect();
        // Sample previews near the viewport. Preserve other cached excerpts until
        // scrolled back into view, keeping busy background PTYs out of this path.
        let top = -f32::from(self.scroll.offset().y);
        let bottom = top + f32::from(self.scroll.bounds().size.height);
        let visible: std::collections::HashSet<_> = self
            .nav
            .iter()
            .filter(|(_, r)| r.1 + r.3 >= top - 200. && r.1 <= bottom + 200.)
            .map(|(id, _)| *id)
            .collect();
        let mut initial_budget = if self.nav.is_empty() { 32 } else { 0 };
        let mut projects = Vec::new();
        let mut windows = cx.windows();
        windows.retain(|h| *h != current);
        windows.sort_by_key(|h| h.window_id().as_u64());
        windows.insert(0, current);
        for (number, handle) in windows.into_iter().enumerate() {
            let window = (handle != current).then_some(handle);
            let root = if window.is_none() {
                owner
            } else {
                if self.local {
                    continue;
                }
                let Some(h) = handle.downcast::<WorkspaceWindow>() else {
                    continue;
                };
                let Ok(root) = h.read(cx) else { continue };
                if root.benchmark {
                    continue;
                }
                root
            };
            for pos in root.workspace_order(true) {
                let entry = &root.workspace_state.entries[pos];
                let workspace = entry.workspace.entity_id();
                let ws = entry.workspace.read(cx);
                let branch = ws
                    .active_tab()
                    .and_then(|tab| tab.read(cx).active_terminal())
                    .and_then(|t| t.read(cx).git_branch.clone());
                let mut tabs = Vec::new();
                for (tab_no, entity) in ws.tabs.iter().enumerate() {
                    let tab = entity.read(cx);
                    let name = tab
                        .custom_title
                        .clone()
                        .unwrap_or_else(|| format!("Tab {}", tab_no + 1));
                    let mut panes = Vec::new();
                    for (index, terminal) in tab.terminals.iter().enumerate() {
                        let id = terminal.entity_id();
                        let view = terminal.read(cx);
                        let exited = view.process_exit.is_some();
                        let report = view.program_status.as_ref().filter(|_| !exited);
                        let waiting = report.is_some() && view.agent_needs_attention();
                        if self.attention && !waiting {
                            continue;
                        }
                        let badge = if exited {
                            Some("Exited")
                        } else if view.agent_quiet() {
                            Some("Quiet")
                        } else {
                            report.map(|s| pane_view::task_badge(&s.record).0)
                        };
                        let title = tab.pane_title(index, cx);
                        let app = report.map_or("", |s| s.record.app.as_str());
                        if !self.query.is_empty()
                            && ![
                                entry.name.as_str(),
                                branch.as_deref().unwrap_or(""),
                                name.as_str(),
                                title.as_str(),
                                app,
                                badge.unwrap_or(""),
                            ]
                            .iter()
                            .any(|v| v.to_lowercase().contains(&self.query))
                        {
                            continue;
                        }
                        let mut pane = Pane {
                            target: Target {
                                window,
                                workspace,
                                tab: entity.entity_id(),
                                pane: id,
                            },
                            title: if !app.is_empty() && !title.contains(app) {
                                format!("{app} · {title}")
                            } else {
                                title
                            },
                            badge,
                            waiting,
                            bytes: None,
                            lines: Rc::default(),
                        };
                        if previews {
                            if let Some(prev) = old.get(&id) {
                                pane.bytes = prev.bytes;
                                pane.lines = prev.lines.clone();
                            }
                            let initial = pane.bytes.is_none() && initial_budget > 0;
                            if initial {
                                initial_budget -= 1;
                            }
                            if initial || visible.contains(&id) || self.selected == Some(id) {
                                let bytes = view.session.output_bytes();
                                if pane.bytes != Some(bytes)
                                    && let Ok(Some(frame)) = view.session.try_frame()
                                {
                                    pane.bytes = Some(bytes);
                                    pane.lines = Rc::new(agent_dashboard::preview(
                                        &frame.text_with_limit(32768).0,
                                    ));
                                }
                            }
                        }
                        panes.push(pane);
                    }
                    if panes.is_empty() {
                        continue;
                    }
                    let tree = tab
                        .pane_state
                        .layout
                        .as_ref()
                        .and_then(|t| filter_tree(t, &panes))
                        .filter(|t| t.pane_count() == panes.len())
                        .unwrap_or_else(|| PaneTree::Split {
                            axis: SplitAxis::Columns,
                            weights: vec![1.; panes.len()],
                            children: panes
                                .iter()
                                .map(|p| PaneTree::Pane(p.target.pane))
                                .collect(),
                        });
                    tabs.push(Tab { name, tree, panes });
                }
                if !tabs.is_empty() {
                    let context = if window.is_some() {
                        Some(format!("Window {}", number + 1))
                    } else {
                        branch
                    };
                    projects.push(Project {
                        id: workspace,
                        name: entry.name.clone(),
                        context,
                        color: entry.color,
                        tabs,
                    });
                }
            }
        }
        projects
    }
}

impl WorkspaceWindow {
    fn refresh_mission(
        &mut self,
        current: AnyWindowHandle,
        filter_changed: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(board) = &self.mission else {
            return false;
        };
        let before = board.target();
        let projects = board.snapshot(self, current, cx);
        let board = self.mission.as_mut().unwrap();
        if board.projects != projects || filter_changed {
            board.projects = projects;
            if board.target().is_none() {
                let first = board.panes().next().map(|p| p.target.pane);
                board.selected = first;
                board.reveal = true;
            }
            if filter_changed {
                board.stale = false;
            } else if before.is_some() && before != board.target() {
                board.stale = true;
            }
            cx.notify();
        }
        true
    }

    pub(super) fn toggle_mission(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.automation_available(cx).is_err() {
            return;
        }
        self.close_inspectors(w, cx);
        if self.mission.take().is_some() {
            self.select(self.workspace_state.active, w, cx);
            cx.notify();
            return;
        }
        self.dashboard = None;
        self.remember_focus(w, cx);
        let selected = self
            .workspace_state
            .entries
            .get(self.workspace_state.active)
            .and_then(|e| e.workspace.read(cx).active_tab())
            .and_then(|t| t.read(cx).active_terminal_id());
        let current = w.window_handle();
        let focus = cx.focus_handle();
        focus.focus(w);
        let input = cx.new(|cx| {
            let mut field = text_field::TextField::new("", cx);
            field.placeholder = Some("Find workspace, tab or pane");
            field
        });
        let edit = cx.subscribe_in(
            &input,
            w,
            |root, _, event: &text_field::EditEvent, w, cx| {
                let Some(board) = root.mission.as_mut() else {
                    return;
                };
                match event {
                    text_field::EditEvent::Changed(text) => {
                        board.query = text.trim().to_lowercase();
                        root.refresh_mission(w.window_handle(), true, cx);
                    }
                    text_field::EditEvent::Cancelled => {
                        board.focus.focus(w);
                        board.input.update(cx, |f, cx| f.replace_draft("", cx));
                        board.query.clear();
                        root.refresh_mission(w.window_handle(), true, cx);
                    }
                    text_field::EditEvent::Submitted { .. } => root.mission_enter(w, cx),
                }
            },
        );
        let refresh = cx.spawn(async move |owner, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(500))
                    .await;
                if !owner
                    .update(cx, |root, cx| root.refresh_mission(current, false, cx))
                    .unwrap_or(false)
                {
                    break;
                }
            }
        });
        self.mission = Some(Overview {
            projects: Vec::new(),
            mode: Mode::last(cx),
            temporary: None,
            selected,
            stale: false,
            local: false,
            attention: false,
            query: String::new(),
            input,
            focus,
            scroll: ScrollHandle::new(),
            reveal: true,
            nav: vec![],
            _refresh: refresh,
            _edit: edit,
        });
        self.refresh_mission(current, true, cx);
        cx.notify();
    }

    fn mission_enter(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(board) = self.mission.as_mut() else {
            return;
        };
        if board.stale {
            board.stale = false;
            cx.notify();
            return;
        }
        if let Some(target) = board.target() {
            self.mission_open(target, w, cx)
        }
    }

    fn mission_open(&mut self, target: Target, w: &mut Window, cx: &mut Context<Self>) {
        if self.mission.is_none() {
            return;
        }
        let open = |root: &mut Self, w: &mut Window, cx: &mut Context<Self>| -> Result<()> {
            root.automation_available(cx)
                .map_err(|e| anyhow::anyhow!(e.message))?;
            let found = root
                .workspace_state
                .entries
                .iter()
                .find(|e| e.workspace.entity_id() == target.workspace)
                .is_some_and(|e| {
                    e.workspace.read(cx).tabs.iter().any(|tab| {
                        tab.entity_id() == target.tab
                            && tab
                                .read(cx)
                                .terminals
                                .iter()
                                .any(|p| p.entity_id() == target.pane)
                    })
                });
            anyhow::ensure!(found, "Pane moved or closed");
            root.focus_terminal(target.workspace, target.pane, w, cx);
            Ok(())
        };
        let result = if let Some(dest) = target.window {
            dest.downcast::<Self>()
                .ok_or_else(|| anyhow::anyhow!("Window closed"))
                .and_then(|h| {
                    h.update(cx, |root, w, cx| -> Result<()> {
                        open(root, w, cx)?;
                        activate_destination(w, cx);
                        Ok(())
                    })?
                })
        } else {
            open(self, w, cx)
        };
        if let Err(error) = result {
            self.notice = Some(format!("Mission Control — {error}"));
            self.refresh_mission(w.window_handle(), false, cx);
            cx.notify();
        }
    }

    fn mission_key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(board) = self.mission.as_mut() else {
            return;
        };
        let key = &event.keystroke;
        let m = key.modifiers;
        if m.platform || m.alt || m.control {
            return;
        }
        let editing = board.input.read(cx).focus.is_focused(w);
        if editing && !matches!(key.key.as_str(), "up" | "down" | "tab") {
            return;
        }
        match key.key.as_str() {
            "escape" if board.temporary.is_some() => board.change_mode(Mode::Focus, true, cx),
            "escape" if !board.query.is_empty() || board.attention => {
                board.attention = false;
                board.query.clear();
                board.input.update(cx, |f, cx| f.replace_draft("", cx));
                self.refresh_mission(w.window_handle(), true, cx);
            }
            "escape" => self.toggle_mission(w, cx),
            "enter" => self.mission_enter(w, cx),
            "/" | "slash" => board.input.read(cx).focus.focus(w),
            "space" => board.change_mode(Mode::Focus, true, cx),
            "1" | "2" | "3" | "tab" => {
                let index = match key.key.as_str() {
                    "1" => 0,
                    "2" => 1,
                    "3" => 2,
                    _ => (board.mode as usize + if m.shift { 2 } else { 1 }) % 3,
                };
                board.change_mode(Mode::ALL[index], false, cx);
                board.focus.focus(w);
            }
            "pageup" | "pagedown" => {
                if let Some(target) = board.target()
                    && let Some(i) = board.projects.iter().position(|p| p.id == target.workspace)
                {
                    let n = board.projects.len();
                    let next = (i + if key.key == "pageup" { n - 1 } else { 1 }) % n;
                    let id = board.projects[next].panes().next().map(|p| p.target.pane);
                    if let Some(id) = id {
                        board.choose(id);
                    }
                }
            }
            "left" | "right" | "up" | "down" | "home" | "end" => {
                board.focus.focus(w);
                board.navigate(&key.key);
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

#[cfg(all(test, unix, feature = "ui-tests"))]
impl Overview {
    pub(super) fn has_cached_preview(&self) -> bool {
        self.panes()
            .any(|pane| pane.bytes.is_some() || !pane.lines.is_empty())
    }
}
