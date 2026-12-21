use super::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) fn task_badge(record: &rmux_terminal::program_status::Record) -> (&'static str, u32) {
    use rmux_terminal::program_status::{Kind, State};
    match record.state {
        State::Idle => ("Idle", 0xa0a0a0),
        State::Working => ("Working", 0x86b8f5),
        State::Done => ("Done", 0x8dd6a1),
        State::Error => ("Error", 0xf18a8a),
        State::Blocked => (
            match record.kind {
                Kind::Permission => "Approval",
                Kind::Question => "Question",
                Kind::Auth => "Login",
                Kind::None => "Blocked",
            },
            0xf0b85b,
        ),
    }
}

pub(super) fn prepare_terminal_launch(
    canceled: &AtomicBool,
    launch: impl FnOnce() -> Result<Session>,
    colors: [Option<Color>; 3],
    palette: Option<[Color; 256]>,
) -> Result<PreparedTerminal> {
    anyhow::ensure!(!canceled.load(Ordering::Relaxed), "terminal launch canceled");
    let session = launch()?;
    anyhow::ensure!(!canceled.load(Ordering::Relaxed), "terminal launch canceled");
    TerminalView::prepare(session, colors, palette)
}

// Metadata changes can alter result order or row details. Invalidate list
// measurements without jumping back to the first row on every title update.
pub(super) fn refresh_tab_picker_list(scroll: &ListState, count: usize) {
    let mut offset = scroll.logical_scroll_top();
    scroll.splice(0..scroll.item_count(), count);
    if offset.item_ix >= count {
        offset = ListOffset {
            item_ix: count.saturating_sub(1),
            offset_in_item: px(0.),
        };
    }
    scroll.scroll_to(offset);
}

pub(super) fn reveal_reordered_tab(scroll: &ListState, previous: &mut usize, row: usize) {
    if row != *previous {
        crate::list_navigation::reveal(scroll, row);
    }
    *previous = row;
}

pub(super) use rmux_core::tabs::{
    CloseScope as TabCloseScope, close_indices as other_tab_close_indices,
    drop_index as tab_drop_index,
};

#[cfg(test)]
mod tab_order_tests {
    use super::{TabCloseScope, other_tab_close_indices, tab_drop_index};
    #[test]
    fn picker_metadata_refresh_preserves_scroll_and_clamps_removed_results() {
        use super::{ListAlignment, ListOffset, ListState, px, refresh_tab_picker_list};
        let scroll = ListState::new(256, ListAlignment::Top, px(96.));
        scroll.scroll_to(ListOffset {
            item_ix: 200,
            offset_in_item: px(7.),
        });
        refresh_tab_picker_list(&scroll, 256);
        assert_eq!(scroll.logical_scroll_top().item_ix, 200);
        assert_eq!(scroll.logical_scroll_top().offset_in_item, px(7.));
        refresh_tab_picker_list(&scroll, 3);
        assert_eq!(scroll.item_count(), 3);
        assert_eq!(scroll.logical_scroll_top().item_ix, 2);
        assert_eq!(scroll.logical_scroll_top().offset_in_item, px(0.));
        refresh_tab_picker_list(&scroll, 0);
        assert_eq!(scroll.logical_scroll_top().item_ix, 0);
    }

    #[test]
    fn picker_reordered_selection_is_revealed_without_resetting_manual_scroll() {
        use super::{
            ListAlignment, ListOffset, ListState, px, refresh_tab_picker_list,
            reveal_reordered_tab,
        };
        let scroll = ListState::new(256, ListAlignment::Top, px(96.));
        let mut selected = 200;
        scroll.scroll_to(ListOffset {
            item_ix: 40,
            offset_in_item: px(7.),
        });
        refresh_tab_picker_list(&scroll, 256);
        reveal_reordered_tab(&scroll, &mut selected, 200);
        assert_eq!(scroll.logical_scroll_top().item_ix, 40);
        assert_eq!(scroll.logical_scroll_top().offset_in_item, px(7.));
        refresh_tab_picker_list(&scroll, 256);
        reveal_reordered_tab(&scroll, &mut selected, 250);
        assert_eq!(scroll.logical_scroll_top().item_ix, 250);
        assert_eq!(selected, 250);
    }

    #[test]
    fn right_close_scope_preserves_left_and_new_tabs_after_reordering() {
        let original = [10, 20, 30, 40];
        let targets: Vec<_> = original
            .iter()
            .enumerate()
            .filter(|(index, _)| TabCloseScope::Right.includes(*index, 1, false))
            .map(|(_, id)| *id)
            .collect();
        let mut current = vec![40, 10, 20, 30, 50];
        for index in other_tab_close_indices(&current, 20, &targets) {
            current.remove(index);
        }
        assert_eq!(current, vec![10, 20, 50]);
    }
    #[test]
    fn finished_close_scope_preserves_current_and_running_tabs() {
        let tabs = [(10, true), (20, true), (30, false), (40, true)];
        let targets: Vec<_> = tabs
            .iter()
            .enumerate()
            .filter(|(index, (_, exited))| TabCloseScope::Finished.includes(*index, 1, *exited))
            .map(|(_, (id, _))| *id)
            .collect();
        assert_eq!(targets, vec![10, 40]);
        let mut current = vec![40, 30, 20, 50, 10];
        for index in other_tab_close_indices(&current, 20, &targets) {
            current.remove(index);
        }
        assert_eq!(current, vec![30, 20, 50]);
    }
    #[test]
    fn batch_close_preserves_keeper_and_excludes_new_tabs_after_reordering() {
        assert_eq!(other_tab_close_indices(&[3, 4, 2, 1], 2, &[1, 3]), vec![3, 0]);
        assert!(other_tab_close_indices(&[3, 4, 1], 2, &[1, 3]).is_empty());
        assert_eq!(other_tab_close_indices(&[1, 2, 4], 2, &[1, 2, 3]), vec![0]);
    }

    #[test]
    fn drops_insert_before_target_from_either_direction() {
        for (from, target, expected) in [
            (0, 3, vec![1, 2, 0, 3]),
            (0, 4, vec![1, 2, 3, 0]),
            (3, 1, vec![0, 3, 1, 2]),
            (1, 2, vec![0, 1, 2, 3]),
            (2, 2, vec![0, 1, 2, 3]),
        ] {
            let mut tabs = vec![0, 1, 2, 3];
            let moved = tabs.remove(from);
            let selected = tab_drop_index(from, target);
            tabs.insert(selected, moved);
            assert_eq!(tabs, expected);
            assert_eq!(tabs[selected], from);
        }
    }
}

pub(super) use crate::control_hint::ControlHint;
pub(super) use crate::pane_presentation::control_button;

pub(super) fn pane_control(id: impl Into<ElementId>, hint: &'static str) -> Stateful<Div> {
    control_button(id).tooltip(move |_, cx| cx.new(|_| ControlHint(hint.into())).into())
}

/// Resolve on hover so settings reloads cannot leave an obsolete shortcut visible.
pub(super) fn action_control(
    id: &'static str,
    label: &'static str,
    action: impl Action,
    focus: Option<FocusHandle>,
) -> Stateful<Div> {
    crate::pane_presentation::action_control(
        id,
        label,
        Box::new(action),
        focus,
        cfg!(target_os = "macos"),
    )
}

pub(super) struct TerminalTransfer {
    pub terminal: Entity<TerminalView>,
    pub label: String,
}

pub(super) struct TabEmpty;
impl EventEmitter<TabEmpty> for TabView {}

pub(super) struct PaneMetadataChanged;
impl EventEmitter<PaneMetadataChanged> for TabView {}

/// Detach a split terminal out of this multi-pane tab into its own outer tab.
pub(super) struct BreakPaneToNewTab {
    pub terminal: EntityId,
}
impl EventEmitter<BreakPaneToNewTab> for TabView {}

/// Merge this outer tab's split layout into an adjacent outer tab.
pub(super) struct BreakOuterTab {
    pub axis: SplitAxis,
    pub before: bool,
}
impl EventEmitter<BreakOuterTab> for TabView {}

/// Merge a dragged outer tab onto an edge of `target_pane` in this tab.
pub(super) struct MergeTabIntoPane {
    pub source_tab: EntityId,
    pub target_pane: EntityId,
    pub axis: SplitAxis,
    pub before: bool,
}
impl EventEmitter<MergeTabIntoPane> for TabView {}

/// An outer tab inside a workspace. Owns a split tree of individual terminals;
/// splits never contain nested tab bars.
pub(super) struct TabView {
    pub workspace: EntityId,
    pub custom_title: Option<String>,
    title_editor: Option<(EntityId, Entity<text_field::TextField>)>,
    pub tab_color: Option<u32>,
    pub pane_state: rmux_core::pane_commands::State<Entity<TerminalView>, EntityId>,
    pub split_drag: Option<split_view::SplitDrag>,
    /// Kept strictly in depth-first `pane_state.layout` traversal order.
    pub terminals: Vec<Entity<TerminalView>>,
    pub labels: HashMap<EntityId, String>,
    pub next_number: usize,
    pub last_terminal: Option<EntityId>,
    subscriptions: HashMap<EntityId, Subscription>,
    pub spawning_split: Option<Task<()>>,
    split_launch_canceled: Option<Arc<AtomicBool>>,
    pub close_prompt: Option<EntityId>,
    drop_hint: Option<(EntityId, drag_item::TabDropZone)>,
    pub benchmark: bool,
    pub error: Option<String>,
}

impl Drop for TabView {
    fn drop(&mut self) {
        if let Some(cancel) = &self.split_launch_canceled {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl TabView {
    pub fn new(
        terminal: Entity<TerminalView>,
        label: Option<String>,
        benchmark: bool,
        workspace: EntityId,
        cx: &mut Context<Self>,
    ) -> Self {
        let id = terminal.entity_id();
        let mut this = Self {
            workspace,
            custom_title: None,
            tab_color: None,
            pane_state: rmux_core::pane_commands::State {
                layout: Some(PaneTree::Pane(terminal.clone())),
                zoomed: None,
            },
            split_drag: None,
            terminals: vec![terminal.clone()],
            labels: [(id, label.unwrap_or_else(|| "Terminal 1".into()))]
                .into_iter()
                .collect(),
            next_number: 2,
            last_terminal: Some(id),
            title_editor: None,
            subscriptions: HashMap::new(),
            spawning_split: None,
            split_launch_canceled: None,
            close_prompt: None,
            drop_hint: None,
            benchmark,
            error: None,
        };
        this.observe_terminal(&terminal, cx);
        this
    }

    pub fn from_transfer(
        transfer: TerminalTransfer,
        workspace: EntityId,
        cx: &mut Context<Self>,
    ) -> Self {
        events::publish(
            "surface.location_invalidated",
            transfer.terminal.entity_id(),
            None,
            cx,
        );
        Self::new(transfer.terminal, Some(transfer.label), false, workspace, cx)
    }

    pub fn restored(
        layout: PaneTree<Entity<TerminalView>>,
        labels: HashMap<EntityId, String>,
        active_pane: usize,
        zoomed_pane: Option<usize>,
        custom_title: Option<String>,
        tab_color: Option<u32>,
        workspace: EntityId,
        cx: &mut Context<Self>,
    ) -> Self {
        let terminals = layout.panes();
        let active_id = terminals
            .get(zoomed_pane.unwrap_or(active_pane))
            .or_else(|| terminals.first())
            .map(Entity::entity_id);
        let zoomed = zoomed_pane
            .filter(|_| terminals.len() >= 2)
            .and_then(|index| terminals.get(index).map(Entity::entity_id));
        let next_number = terminals.len() + 1;
        let mut this = Self {
            workspace,
            custom_title,
            tab_color,
            pane_state: rmux_core::pane_commands::State {
                layout: Some(layout),
                zoomed,
            },
            split_drag: None,
            terminals: terminals.clone(),
            labels,
            next_number,
            last_terminal: active_id,
            title_editor: None,
            subscriptions: HashMap::new(),
            spawning_split: None,
            split_launch_canceled: None,
            close_prompt: None,
            drop_hint: None,
            benchmark: false,
            error: None,
        };
        for terminal in &terminals {
            this.observe_terminal(terminal, cx);
        }
        this
    }

    pub(super) fn observe_terminal(
        &mut self,
        terminal: &Entity<TerminalView>,
        cx: &mut Context<Self>,
    ) {
        let id = terminal.entity_id();
        let sub = cx.subscribe(terminal, move |this, entity, _: &TabMetadataChanged, cx| {
            if entity.read(cx).input_focused {
                this.last_terminal = Some(id);
            }
            cx.emit(PaneMetadataChanged);
            cx.notify();
        });
        self.subscriptions.insert(id, sub);
    }

    pub(super) fn set_workspace_owner(&mut self, workspace: EntityId, cx: &mut Context<Self>) {
        if self.workspace == workspace {
            return;
        }
        self.workspace = workspace;
        for terminal in &self.terminals {
            events::publish("surface.location_invalidated", terminal.entity_id(), None, cx);
        }
        cx.notify();
    }

    pub fn request_process_close(&self, cx: &App) {
        if let Some(cancel) = &self.split_launch_canceled {
            cancel.store(true, Ordering::Relaxed);
        }
        for terminal in &self.terminals {
            terminal.read(cx).request_process_close();
        }
    }

    pub fn reset_window_editors(&mut self) {
        if let Some(cancel) = self.split_launch_canceled.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.spawning_split = None;
        self.split_drag = None;
        self.title_editor = None;
        self.close_prompt = None;
        self.drop_hint = None;
    }

    pub fn automation_busy(&self, cx: &App) -> bool {
        self.close_prompt.is_some()
            || self.title_editor.is_some()
            || self.spawning_split.is_some()
            || self.split_drag.is_some()
            || self.terminals.iter().any(|terminal| {
                let terminal = terminal.read(cx);
                terminal.terminal_menu.is_some()
                    || terminal.copy_mode.is_some()
                    || terminal.image_paste_pending()
            })
    }

    pub fn has_active_work(&self, cx: &App) -> bool {
        self.terminals
            .iter()
            .any(|terminal| terminal.read(cx).has_active_work())
    }

    pub fn all_finished(&self, cx: &App) -> bool {
        !self.terminals.is_empty()
            && self
                .terminals
                .iter()
                .all(|terminal| terminal.read(cx).process_exit.is_some())
    }

    pub fn focused_index(&self, window: &Window, cx: &App) -> Option<usize> {
        self.terminals
            .iter()
            .position(|terminal| terminal.read(cx).focus.contains_focused(window, cx))
    }

    pub fn active_index(&self) -> usize {
        self.pane_state
            .zoomed
            .and_then(|id| self.terminals.iter().position(|t| t.entity_id() == id))
            .or_else(|| {
                self.last_terminal
                    .and_then(|id| self.terminals.iter().position(|t| t.entity_id() == id))
            })
            .unwrap_or(0)
            .min(self.terminals.len().saturating_sub(1))
    }

    pub fn active_terminal(&self) -> Option<&Entity<TerminalView>> {
        if self.terminals.is_empty() {
            None
        } else {
            self.terminals.get(self.active_index())
        }
    }

    pub fn active_terminal_id(&self) -> Option<EntityId> {
        self.active_terminal().map(Entity::entity_id)
    }

    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(terminal) = self.active_terminal().cloned() {
            let id = terminal.entity_id();
            self.last_terminal = Some(id);
            terminal.read(cx).focus.focus(window);
        }
    }

    pub fn focus_terminal(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(terminal) = self.terminals.iter().find(|t| t.entity_id() == id).cloned() else {
            return false;
        };
        self.last_terminal = Some(id);
        self.pane_state.focus_changed(id);
        terminal.read(cx).focus.focus(window);
        cx.notify();
        true
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focused_index(window, cx).is_some()
    }

    pub fn terminal_label(&self, id: EntityId) -> String {
        self.labels
            .get(&id)
            .cloned()
            .unwrap_or_else(|| "Terminal".into())
    }

    fn rename_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.title_editor.is_some() || self.close_prompt.is_some() || self.benchmark {
            return;
        }
        let index = self.focused_index(window, cx).unwrap_or_else(|| self.active_index());
        let Some(terminal) = self.terminals.get(index) else { return };
        let id = terminal.entity_id();
        let name = terminal.read(cx).custom_title.clone().unwrap_or_default();
        let input = cx.new(|cx| text_field::TextField::title(&name, window, cx));
        cx.subscribe_in(&input, window, move |this, source, event: &text_field::EditEvent, window, cx| {
            if !this.title_editor.as_ref().is_some_and(|(_, input)| input == source) {
                return;
            }
            match event {
                text_field::EditEvent::Submitted { text, .. } => {
                    if rmux_core::tabs::custom_title_length(text) > rmux_core::tabs::CUSTOM_TITLE_LIMIT {
                        return;
                    }
                    // A split may have moved or closed while its editor was open.
                    let title = rmux_core::tabs::custom_title(text);
                    if let Some(terminal) = this.terminals.iter().find(|t| t.entity_id() == id)
                        && terminal.read(cx).custom_title != title
                    {
                        terminal.update(cx, |view, cx| {
                            view.custom_title = title;
                            cx.notify();
                        });
                        events::publish("surface.title_changed", id, None, cx);
                        cx.emit(PaneMetadataChanged);
                    }
                }
                text_field::EditEvent::Cancelled => {}
                text_field::EditEvent::Changed(_) => {
                    cx.notify();
                    return;
                }
            }
            this.title_editor = None;
            if source.read(cx).focus.is_focused(window) {
                this.focus_terminal(id, window, cx);
            }
            cx.notify();
        }).detach();
        input.read(cx).focus.focus(window);
        self.title_editor = Some((id, input));
        cx.notify();
    }

    pub fn pane_title(&self, index: usize, cx: &App) -> String {
        let Some(entity) = self.terminals.get(index) else {
            return "Terminal".into();
        };
        let id = entity.entity_id();
        let view = entity.read(cx);
        let base = view.custom_title.clone().unwrap_or_else(|| {
            if view.title.is_empty() {
                self.terminal_label(id)
            } else {
                view.title.clone()
            }
        });
        if view.saved_ssh_destination.is_some() {
            format!("Local · {base}")
        } else if view.session.remote_destination().is_some() && !base.starts_with("SSH · ") {
            format!("SSH · {base}")
        } else {
            base
        }
    }

    /// Title displayed on the workspace's outer tab pill.
    pub fn tab_title(&self, cx: &App) -> String {
        if let Some(custom) = &self.custom_title {
            let Some(active) = self.active_terminal() else {
                return custom.clone();
            };
            let view = active.read(cx);
            return if view.saved_ssh_destination.is_some() {
                format!("Local · {custom}")
            } else if view.session.remote_destination().is_some() && !custom.starts_with("SSH · ") {
                format!("SSH · {custom}")
            } else {
                custom.clone()
            };
        }
        if self.terminals.is_empty() {
            "Terminal".into()
        } else {
            self.pane_title(self.active_index(), cx)
        }
    }

    /// Title exposed in `surface.list` and global search for `terminals[index]`.
    pub fn surface_title(&self, index: usize, cx: &App) -> String {
        if self.terminals.len() == 1
            && self.terminals[0].read(cx).custom_title.is_none()
            && let Some(custom) = &self.custom_title
        {
            let view = self.terminals[0].read(cx);
            return if view.saved_ssh_destination.is_some() {
                format!("Local · {custom}")
            } else if view.session.remote_destination().is_some() && !custom.starts_with("SSH · ") {
                format!("SSH · {custom}")
            } else {
                custom.clone()
            };
        }
        self.pane_title(index, cx)
    }

    pub fn terminal_search_title(&self, index: usize, cx: &App) -> String {
        let title = self.surface_title(index, cx);
        let terminal = self.terminals[index].read(cx);
        let title = terminal
            .saved_ssh_destination
            .as_ref()
            .map(|destination| format!("{title} · Saved SSH: {destination} · Not connected"))
            .unwrap_or(title);
        let title = match terminal.session.remote_destination() {
            Some(destination) if title != format!("SSH · {destination}") => {
                format!("{title} · SSH · {destination}")
            }
            _ => title,
        };
        match &terminal.process_exit {
            Some(status) => format!("{title} · Finished · {status}"),
            None => title,
        }
    }

    pub fn tab_search_title(&self, cx: &App) -> String {
        if self.terminals.is_empty() {
            return self.tab_title(cx);
        }
        let base = self.terminal_search_title(self.active_index(), cx);
        if let Some(custom) = &self.custom_title
            && (self.terminals.len() > 1 || self.terminals[0].read(cx).custom_title.is_some())
        {
            format!("{custom} · {base}")
        } else {
            base
        }
    }

    pub fn active_cell_metrics(&self, cx: &App) -> CellMetrics {
        self.active_terminal()
            .map(|terminal| terminal.read(cx).cells)
            .unwrap_or_else(|| CellMetrics::new(cx.global::<Preferences>().font_size))
    }

    pub fn active_font_family(&self, cx: &App) -> SharedString {
        self.active_terminal()
            .map(|terminal| terminal.read(cx).font_family.clone())
            .unwrap_or_else(|| cx.global::<Preferences>().font_family.clone().into())
    }

    pub fn cached_directory(&self, cx: &App) -> Option<std::path::PathBuf> {
        self.active_terminal()?.read(cx).snapshot_directory.clone()
    }

    pub fn live_ssh_destination(&self, cx: &App) -> Option<String> {
        self.active_terminal()?
            .read(cx)
            .session
            .remote_destination()
            .map(str::to_owned)
    }

    pub fn ssh_destination(&self, cx: &App) -> Option<String> {
        let terminal = self.active_terminal()?.read(cx);
        terminal
            .session
            .remote_destination()
            .map(str::to_owned)
            .or_else(|| terminal.saved_ssh_destination.clone())
    }

    pub fn context_label(&self, cx: &App) -> Option<(Option<String>, Option<String>)> {
        let terminal = self.active_terminal()?.read(cx);
        if let Some(destination) = terminal.session.remote_destination() {
            let ended = terminal.process_exit.is_some();
            let status = if ended { "SSH ended" } else { "SSH" };
            let directory = match terminal.remote_directory_label.as_deref() {
                Some(path) if ended => format!("{status} · {destination} · Last: {path}"),
                Some(path) => format!("{status} · {destination} · {path}"),
                None => format!("{status} · {destination}"),
            };
            return Some((None, Some(directory)));
        }
        let directory = terminal.directory_label.clone().or_else(|| {
            terminal
                .snapshot_directory
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned())
        });
        (terminal.git_branch.is_some() || directory.is_some())
            .then(|| (terminal.git_branch.clone(), directory))
    }

    pub fn sidebar_details(&self, cx: &App) -> Vec<(String, Option<String>)> {
        let Some(terminal) = self.active_terminal() else {
            return Vec::new();
        };
        let terminal = terminal.read(cx);
        if terminal.session.remote_destination().is_some() {
            return Vec::new();
        }
        let pr = terminal
            .pull_request
            .as_ref()
            .map(|pr| (pr.label(), Some(pr.url.clone())))
            .or_else(|| {
                terminal
                    .pull_request_status
                    .clone()
                    .map(|status| (status, None))
            });
        let ports = terminal
            .process_exit
            .is_none()
            .then(|| terminal.ports.sidebar_label())
            .flatten()
            .map(|summary| (summary, None));
        pr.into_iter().chain(ports).collect()
    }

    pub fn needs_attention(&self, cx: &App) -> bool {
        self.terminals
            .iter()
            .any(|terminal| terminal.read(cx).attention.any())
    }

    pub fn pending_palette_operations(&self, cx: &App) -> (bool, bool, bool) {
        let paste = self.active_terminal().is_some_and(|terminal| {
            let terminal = terminal.read(cx);
            terminal.image_paste_pending() || terminal.session.paste_pending()
        });
        let (pr_loading, pr_available) = self
            .active_terminal()
            .map(|terminal| {
                let terminal = terminal.read(cx);
                (
                    terminal.pull_request_task.is_some(),
                    terminal.pull_request.is_some(),
                )
            })
            .unwrap_or_default();
        (paste, pr_loading, pr_available)
    }

    pub fn release_render_caches(&mut self, cx: &mut Context<Self>) {
        for terminal in &self.terminals {
            if terminal.read(cx).has_render_cache() {
                terminal.update(cx, |terminal, _| terminal.release_render_cache());
            }
        }
    }

    pub(super) fn automation_surfaces(
        &self,
        window_id: &str,
        workspace_id: &str,
        tab_index: usize,
        tab_selected: bool,
        history: bool,
        cx: &App,
    ) -> Vec<serde_json::Value> {
        let active_pane = self.active_index();
        self.terminals
            .iter()
            .enumerate()
            .map(|(index, entity)| {
                let id_str = entity.entity_id().to_string();
                let terminal = entity.read(cx);
                let visible_in_tab = self
                    .pane_state
                    .zoomed
                    .is_none_or(|zoomed| zoomed == entity.entity_id());
                let mut result = serde_json::json!({
                    "id": id_str,
                    "window_id": window_id,
                    "workspace_id": workspace_id,
                    "pane_id": entity.entity_id().to_string(),
                    "tab_index": tab_index,
                    "index": index,
                    "type": "terminal",
                    "title": self.surface_title(index, cx),
                    "selected": tab_selected && visible_in_tab && (self.terminals.len() == 1 || index == active_pane || self.pane_state.zoomed.is_none()),
                    "attention": terminal.attention.any(),
                    "input_focused": terminal.input_focused,
                    "bell_revision": terminal.bell_revision.to_string(),
                    "directory_label": terminal.directory_label,
                    "remote_directory": terminal.remote_directory_label,
                    "git_branch": terminal.git_branch,
                    "pull_request": terminal.pull_request,
                    "pull_request_status": terminal.pull_request_status,
                    "program_status": terminal.program_status.as_ref().map(|summary| {
                        let mut fields = workspace_status::agent_fields(summary);
                        fields["id"] = serde_json::json!(summary.record.id);
                        fields["title"] = serde_json::json!(summary.record.title);
                        fields["message"] = serde_json::json!(summary.record.message);
                        fields
                    }),
                    "progress": terminal.progress.map(|progress| {
                        use rmux_terminal::ProgressState;
                        serde_json::json!({
                            "state": match progress.state {
                                ProgressState::Running => "running",
                                ProgressState::Error => "error",
                                ProgressState::Indeterminate => "indeterminate",
                                ProgressState::Paused => "paused",
                            },
                            "percent": progress.percent,
                        })
                    }),
                    "notification": terminal.notifications.latest().map(|message| {
                        serde_json::json!({
                            "revision": message.revision,
                            "title": message.title,
                            "body": message.body,
                        })
                    }),
                    "notifications": terminal.notifications.iter().rev().take(if history { usize::MAX } else { 0 }).map(|record| {
                        serde_json::json!({
                            "revision": record.message.revision,
                            "title": record.message.title,
                            "body": record.message.body,
                            "unread": record.unread,
                        })
                    }).collect::<Vec<_>>(),
                    "process_id": terminal.session.process_id(),
                    "ssh_destination": terminal.session.remote_destination(),
                    "saved_ssh_destination": terminal.saved_ssh_destination,
                    "process_exited": terminal.session.process_exited(),
                });
                if let Some(metrics) = &terminal.metrics {
                    result["render_metrics"] = metrics.counters(terminal.session.output_bytes());
                }
                result
            })
            .collect()
    }

    pub fn snapshot(&self, cx: &App) -> Option<snapshot::WorkspaceTabSnapshot> {
        let layout = self.pane_state.layout.as_ref()?;
        let active_pane = self.active_index();
        let zoomed_pane = self.pane_state.zoomed.and_then(|id| {
            self.terminals
                .iter()
                .position(|terminal| terminal.entity_id() == id)
        });
        Some(snapshot::WorkspaceTabSnapshot {
            custom_title: self.custom_title.clone(),
            color: self.tab_color,
            active_pane,
            zoomed_pane,
            layout: self.snapshot_tree(layout, cx),
        })
    }

    fn snapshot_tree(&self, tree: &PaneTree<Entity<TerminalView>>, cx: &App) -> snapshot::Node {
        match tree {
            PaneTree::Pane(terminal) => {
                let id = terminal.entity_id();
                let view = terminal.read(cx);
                snapshot::Node::Pane {
                    terminal: snapshot::TabSnapshot {
                        shell_history_id: view.session.shell_history_id().map(str::to_owned),
                        label: self.terminal_label(id),
                        ssh_destination: view
                            .session
                            .remote_destination()
                            .map(str::to_owned)
                            .or_else(|| view.saved_ssh_destination.clone()),
                        custom_title: view.custom_title.clone(),
                        color: view.tab_color,
                        font_size: view.cells.font_size,
                        font_family: Some(view.font_family.to_string()),
                        directory: view.snapshot_directory.clone(),
                    },
                }
            }
            PaneTree::Split {
                axis,
                weights,
                children,
            } => snapshot::Node::Split {
                axis: *axis,
                weights: weights.clone(),
                children: children
                    .iter()
                    .map(|child| self.snapshot_tree(child, cx))
                    .collect(),
            },
        }
    }

    pub fn cancel_split(&mut self, cx: &mut Context<Self>) {
        if let Some(canceled) = &self.split_launch_canceled {
            canceled.store(true, Ordering::Relaxed);
            cx.notify();
        }
    }

    pub fn add_split(&mut self, axis: SplitAxis, window: &mut Window, cx: &mut Context<Self>) {
        self.add_split_positioned(axis, false, window, cx);
    }

    pub fn add_split_positioned(
        &mut self,
        axis: SplitAxis,
        before: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.benchmark {
            self.add_seed_at(None, axis, false, None, true, None, window, cx);
            return;
        }
        if self.spawning_split.is_some() || cx.global::<Shutdowns>().quitting {
            return;
        }
        let Some(index) = self
            .focused_index(window, cx)
            .or_else(|| (!self.terminals.is_empty()).then(|| self.active_index()))
        else {
            return;
        };
        let pane = &self.terminals[index];
        if self
            .pane_state
            .layout
            .as_ref()
            .is_some_and(|tree| !tree.can_split(pane))
        {
            self.error = Some(format!(
                "Cannot split this pane: maximum nesting is {}",
                layout::MAX_SPLIT_DEPTH
            ));
            cx.notify();
            return;
        }
        let target = pane.entity_id();
        let view = pane.read(cx);
        let destination = view.session.remote_destination().map(str::to_owned);
        let label = destination
            .as_ref()
            .map(|destination| format!("SSH · {destination}"));
        let cells = view.cells;
        let family = view.font_family.clone();
        let directory = view
            .snapshot_directory
            .clone()
            .or_else(|| cx.global::<InitialDirectory>().0.clone());
        let previous_default_size = cx.global::<Preferences>().font_size;
        let previous_default_family = cx.global::<Preferences>().font_family.clone();
        let scrollback = cx.global::<Preferences>().scrollback_bytes();
        let colors = cx.global::<Preferences>().terminal_colors();
        let palette = cx.global::<Preferences>().effective_palette();
        let origin = window.focused(cx);
        let executor = cx.background_executor().clone();
        self.error = None;
        let canceled = Arc::new(AtomicBool::new(false));
        self.split_launch_canceled = Some(canceled.clone());
        let launch_canceled = canceled.clone();
        self.spawning_split = Some(cx.spawn_in(window, async move |entity, cx| {
            let mut result = executor
                .spawn(async move {
                    prepare_terminal_launch(
                        &launch_canceled,
                        || {
                            ssh::launch_sibling(
                                destination.as_deref(),
                                directory.as_deref(),
                                scrollback,
                            )
                        },
                        colors,
                        palette,
                    )
                })
                .await;
            loop {
                if canceled.load(Ordering::Relaxed) {
                    break;
                }
                let refresh = cx
                    .update(|_, cx| {
                        let prepared = result.as_ref().ok()?;
                        let settings = cx.global::<Preferences>();
                        let current = (settings.terminal_colors(), settings.effective_palette());
                        ((prepared.colors, prepared.palette) != current).then_some(current)
                    })
                    .ok()
                    .flatten();
                let Some((colors, palette)) = refresh else {
                    break;
                };
                let session = result.expect("successful preparation checked above").session;
                result = executor
                    .spawn(async move { TerminalView::prepare(session, colors, palette) })
                    .await;
            }
            let _ = cx.update(|window, cx| {
                entity.update(cx, |this, cx| {
                    this.spawning_split = None;
                    this.split_launch_canceled = None;
                    cx.notify();
                    if canceled.load(Ordering::Relaxed)
                        || cx.global::<Shutdowns>().quitting
                        || !this.terminals.iter().any(|t| t.entity_id() == target)
                    {
                        return;
                    }
                    match result {
                        Ok(prepared) => {
                            let focus = origin.as_ref().is_some_and(|focus| focus.is_focused(window));
                            let (size, family) = preferences::updated_font(
                                cells.font_size,
                                &family,
                                previous_default_size,
                                &previous_default_family,
                                cx.global::<Preferences>(),
                            );
                            let cells = if size == cells.font_size {
                                cells
                            } else {
                                CellMetrics::new(size)
                            };
                            this.add_seed_at(
                                Some(target),
                                axis,
                                before,
                                None,
                                focus,
                                Some((
                                    TerminalSeed::Ready(prepared, cells, family.into()),
                                    label,
                                )),
                                window,
                                cx,
                            );
                        }
                        Err(error) => this.error = Some(format!("Start split terminal: {error}")),
                    }
                })
            });
        }));
        cx.notify();
    }

    pub(super) fn add_seed_at(
        &mut self,
        target: Option<EntityId>,
        axis: SplitAxis,
        before: bool,
        directory: Option<std::path::PathBuf>,
        focus: bool,
        prepared: Option<(TerminalSeed, Option<String>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<EntityId> {
        if cx.global::<Shutdowns>().quitting {
            return None;
        }
        let anchor = if let Some(target) = target {
            Some(self.terminals.iter().position(|t| t.entity_id() == target)?)
        } else {
            self.focused_index(window, cx)
                .or_else(|| (!self.terminals.is_empty()).then(|| self.active_index()))
        };
        let split_index = anchor.unwrap_or(self.terminals.len().saturating_sub(1));
        if !self.benchmark
            && self.pane_state.layout.as_ref().is_some_and(|tree| {
                self.terminals
                    .get(split_index)
                    .is_none_or(|pane| !tree.can_split(pane))
            })
        {
            self.error = Some(format!(
                "Cannot split this pane: maximum nesting is {}",
                layout::MAX_SPLIT_DEPTH
            ));
            cx.notify();
            return None;
        }
        let directory = directory
            .or_else(|| anchor.and_then(|index| self.terminals[index].read(cx).snapshot_directory.clone()));
        let mut cells = if self.benchmark {
            CellMetrics::new(14.)
        } else {
            anchor
                .map(|index| self.terminals[index].read(cx).cells)
                .unwrap_or_else(|| CellMetrics::new(cx.global::<Preferences>().font_size))
        };
        let (prepared, command_label) = match prepared.or_else(|| {
            cx.global_mut::<InitialCommand>()
                .0
                .take()
                .map(|(session, label)| (TerminalSeed::Session(session), label))
        }) {
            Some((session, label)) => (Some(session), label),
            None => (None, None),
        };
        let mut family: SharedString = if self.benchmark {
            FONT_FAMILY.into()
        } else {
            anchor
                .map(|index| self.terminals[index].read(cx).font_family.clone())
                .unwrap_or_else(|| cx.global::<Preferences>().font_family.clone().into())
        };
        let prepared = match prepared {
            Some(TerminalSeed::Ready(prepared, inherited_cells, inherited_family)) => {
                cells = inherited_cells;
                family = inherited_family;
                Ok(prepared)
            }
            seed => {
                let session = if let Some(TerminalSeed::Session(session)) = seed {
                    Ok(session)
                } else if self.benchmark {
                    Session::benchmark_shell(80, 24)
                } else {
                    shell_history::shell(
                        80,
                        24,
                        directory
                            .as_deref()
                            .or(cx.global::<InitialDirectory>().0.as_deref()),
                        cx.global::<Preferences>().scrollback_bytes(),
                        None,
                    )
                };
                let settings = cx.global::<Preferences>();
                session.and_then(|session| {
                    TerminalView::prepare(
                        session,
                        settings.terminal_colors(),
                        settings.effective_palette(),
                    )
                })
            }
        };
        let mut created = None;
        match prepared {
            Ok(prepared) => {
                self.error = None;
                self.split_drag = None;
                self.pane_state.zoomed = None;
                let terminal = cx.new(|cx| {
                    let mut terminal = TerminalView::from_prepared(prepared, window, cx);
                    terminal.cells = cells;
                    terminal.font_family = family;
                    terminal
                });
                let id = terminal.entity_id();
                let label = command_label.unwrap_or_else(|| format!("Terminal {}", self.next_number));
                if self.benchmark {
                    self.terminals.push(terminal.clone());
                    self.pane_state.layout = if self.terminals.len() == 1 {
                        Some(PaneTree::Pane(terminal.clone()))
                    } else {
                        Some(PaneTree::Split {
                            axis: SplitAxis::Columns,
                            children: self.terminals.iter().cloned().map(PaneTree::Pane).collect(),
                            weights: vec![1.; self.terminals.len()],
                        })
                    };
                } else {
                    let anchor_entity = self.terminals.get(split_index);
                    let Some(inserted) =
                        self.pane_state
                            .insert(anchor_entity, terminal.clone(), axis, before)
                    else {
                        self.error =
                            Some("Cannot insert terminal into the current layout".into());
                        cx.notify();
                        return None;
                    };
                    self.terminals.insert(inserted, terminal.clone());
                }
                self.next_number += 1;
                self.labels.insert(id, label);
                self.observe_terminal(&terminal, cx);
                created = Some(id);
                if focus {
                    self.last_terminal = Some(id);
                    terminal.read(cx).focus.focus(window);
                }
                cx.emit(PaneMetadataChanged);
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
        created
    }

    pub fn toggle_zoom(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.split_drag = None;
        let focused = self
            .focused_index(window, cx)
            .map(|index| self.terminals[index].entity_id())
            .or_else(|| self.active_terminal_id());
        self.pane_state.toggle_zoom(focused);
        cx.notify();
    }

    pub fn resize_pane(
        &mut self,
        direction: layout::Direction,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.spawning_split.is_some() || cx.global::<Shutdowns>().quitting {
            return;
        }
        let Some(index) = self.focused_index(window, cx) else {
            return;
        };
        if self.pane_state.resize(&self.terminals[index], direction) {
            self.split_drag = None;
            cx.notify();
        }
    }

    pub fn equalize_panes(&mut self, cx: &mut Context<Self>) {
        if self.pane_state.layout.is_some() {
            self.pane_state.equalize();
            self.split_drag = None;
            cx.notify();
        }
    }

    pub fn swap_panes(&mut self, current: usize, next: usize, cx: &mut Context<Self>) -> bool {
        if self
            .pane_state
            .swap(&self.terminals[current], &self.terminals[next])
        {
            self.terminals.swap(current, next);
            events::layout_reordered(cx);
            self.split_drag = None;
            cx.emit(PaneMetadataChanged);
            cx.notify();
            return true;
        }
        false
    }

    fn swap_target_index(
        &self,
        current: usize,
        direction: Option<layout::Direction>,
    ) -> Option<usize> {
        let next = self
            .pane_state
            .swap_target(self.terminals.get(current)?, direction)?;
        self.terminals.iter().position(|pane| *pane == next)
    }

    fn swap_pane_next(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.terminals.len() < 2 {
            return;
        }
        let Some(current) = self.focused_index(window, cx) else {
            return;
        };
        if let Some(next) = self.swap_target_index(current, None) {
            self.swap_panes(current, next, cx);
        }
    }

    fn swap_pane_direction(
        &mut self,
        direction: layout::Direction,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(current) = self.focused_index(window, cx) else {
            return;
        };
        if let Some(next) = self.swap_target_index(current, Some(direction)) {
            self.swap_panes(current, next, cx);
        }
    }

    pub fn select_pane_number(
        &mut self,
        number: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = number.checked_sub(1) else {
            return;
        };
        let Some(terminal) = self.terminals.get(index).cloned() else {
            return;
        };
        let id = terminal.entity_id();
        self.last_terminal = Some(id);
        self.pane_state.focus_changed(id);
        terminal.read(cx).focus.focus(window);
        cx.notify();
    }

    pub fn focus_direction(
        &mut self,
        direction: layout::Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(current) = self.focused_index(window, cx) else {
            return;
        };
        let Some(next_entity) = self
            .pane_state
            .layout
            .as_ref()
            .and_then(|tree| tree.neighbor(&self.terminals[current], direction))
        else {
            return;
        };
        let id = next_entity.entity_id();
        self.last_terminal = Some(id);
        self.pane_state.focus_changed(id);
        next_entity.read(cx).focus.focus(window);
        cx.notify();
    }

    pub fn cycle_pane(&mut self, direction: isize, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self
            .focused_index(window, cx)
            .and_then(|index| self.terminals.get(index));
        let Some(next) = self
            .pane_state
            .layout
            .as_ref()
            .and_then(|tree| rmux_core::pane_commands::cycle(tree, focused, direction))
        else {
            return;
        };
        let id = next.entity_id();
        self.last_terminal = Some(id);
        self.pane_state.focus_changed(id);
        next.read(cx).focus.focus(window);
        cx.notify();
    }

    /// Re-parent or swap a dragged split pane within this tab's split tree.
    fn move_split_within_tab(
        &mut self,
        source_id: EntityId,
        target_id: EntityId,
        zone: drag_item::TabDropZone,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if source_id == target_id
            || self.terminals.len() < 2
            || self.automation_busy(cx)
            || cx.global::<Shutdowns>().quitting
        {
            return;
        }
        let Some(source_index) = self.terminals.iter().position(|t| t.entity_id() == source_id)
        else {
            return;
        };
        let Some(target_index) = self.terminals.iter().position(|t| t.entity_id() == target_id)
        else {
            return;
        };
        if zone == drag_item::TabDropZone::Center {
            let source = self.terminals[source_index].clone();
            self.swap_panes(source_index, target_index, cx);
            self.last_terminal = Some(source_id);
            source.read(cx).focus.focus(window);
            return;
        }
        let (axis, before) = match zone {
            drag_item::TabDropZone::Left => (SplitAxis::Columns, true),
            drag_item::TabDropZone::Right => (SplitAxis::Columns, false),
            drag_item::TabDropZone::Top => (SplitAxis::Rows, true),
            drag_item::TabDropZone::Bottom => (SplitAxis::Rows, false),
            drag_item::TabDropZone::Center => unreachable!(),
        };
        let source = self.terminals[source_index].clone();
        let target = self.terminals[target_index].clone();
        let Some(current_tree) = self.pane_state.layout.clone() else {
            return;
        };
        let Some(mut without_source) = current_tree.remove(&source) else {
            return;
        };
        if !without_source.can_split(&target) {
            self.error = Some(format!(
                "Cannot split this pane: maximum nesting is {}",
                layout::MAX_SPLIT_DEPTH
            ));
            cx.notify();
            return;
        }
        if !without_source.split_positioned(&target, source.clone(), axis, before) {
            return;
        }
        self.error = None;
        self.split_drag = None;
        self.pane_state.zoomed = None;
        self.terminals = without_source.panes();
        self.pane_state.layout = Some(without_source);
        self.last_terminal = Some(source_id);
        source.read(cx).focus.focus(window);
        cx.emit(PaneMetadataChanged);
        cx.notify();
    }

    /// Detach a single terminal from this tab without stopping its process.
    /// Caller is responsible for closing this tab if `self.terminals.is_empty()` afterward.
    pub fn take_terminal(&mut self, id: EntityId, cx: &mut Context<Self>) -> Option<TerminalTransfer> {
        let index = self.terminals.iter().position(|t| t.entity_id() == id)?;
        let focused_survivor = self
            .pane_state
            .layout
            .as_ref()
            .and_then(|tree| rmux_core::pane_commands::focus_after_close(tree, &self.terminals[index], None))
            .map(|t| t.entity_id());
        if self.title_editor.as_ref().is_some_and(|(target, _)| *target == id) {
            self.title_editor = None;
        }
        let terminal = self.terminals.remove(index);
        self.subscriptions.remove(&id);
        self.pane_state.remove(&terminal);
        self.split_drag = None;
        self.drop_hint = None;
        let label = self
            .labels
            .remove(&id)
            .unwrap_or_else(|| "Terminal 1".into());
        if self.last_terminal == Some(id) {
            self.last_terminal = focused_survivor.or_else(|| self.terminals.first().map(Entity::entity_id));
        }
        cx.emit(PaneMetadataChanged);
        cx.notify();
        Some(TerminalTransfer { terminal, label })
    }

    /// Extract the entire split tree and metadata from this tab for merging into another tab.
    pub fn take_subtree(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(
        PaneTree<Entity<TerminalView>>,
        HashMap<EntityId, String>,
        Option<EntityId>,
    )> {
        let tree = self.pane_state.layout.take()?;
        self.pane_state.zoomed = None;
        self.split_drag = None;
        self.drop_hint = None;
        self.subscriptions.clear();
        self.terminals.clear();
        let labels = std::mem::take(&mut self.labels);
        let active = self.last_terminal.take();
        cx.notify();
        Some((tree, labels, active))
    }

    /// Merge another tab's split tree into this tab, either around a specific `target_pane`
    /// or at the root of this tab's layout.
    pub fn absorb_subtree(
        &mut self,
        target_pane: Option<EntityId>,
        incoming: PaneTree<Entity<TerminalView>>,
        labels: HashMap<EntityId, String>,
        focus_terminal: Option<EntityId>,
        axis: SplitAxis,
        before: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let Some(mut current) = self.pane_state.layout.clone() else {
            anyhow::bail!("Destination tab has no layout");
        };
        let incoming_panes = incoming.panes();
        if let Some(target_id) = target_pane {
            let target = self
                .terminals
                .iter()
                .find(|t| t.entity_id() == target_id)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("Split target no longer exists"))?;
            anyhow::ensure!(
                current.can_split_with_subtree(&target, &incoming),
                "Cannot split this pane: maximum nesting is {}",
                layout::MAX_SPLIT_DEPTH
            );
            anyhow::ensure!(
                current.split_subtree_positioned(&target, incoming, axis, before),
                "Cannot insert split into the current layout"
            );
        } else {
            anyhow::ensure!(
                current.can_merge(&incoming),
                "Merged layout would exceed the split nesting limit"
            );
            current = PaneTree::Split {
                axis,
                children: if before {
                    vec![incoming, current]
                } else {
                    vec![current, incoming]
                },
                weights: vec![1., 1.],
            };
        }
        for terminal in &incoming_panes {
            events::publish("surface.location_invalidated", terminal.entity_id(), None, cx);
            self.observe_terminal(terminal, cx);
        }
        self.labels.extend(labels);
        self.next_number = self.next_number.max(self.terminals.len() + incoming_panes.len() + 1);
        self.terminals = current.panes();
        self.pane_state.layout = Some(current);
        self.pane_state.zoomed = None;
        self.split_drag = None;
        self.error = None;
        if let Some(focus_id) = focus_terminal.or_else(|| incoming_panes.first().map(Entity::entity_id))
            && let Some(entity) = self.terminals.iter().find(|t| t.entity_id() == focus_id)
        {
            self.last_terminal = Some(focus_id);
            entity.read(cx).focus.focus(window);
        }
        cx.emit(PaneMetadataChanged);
        cx.notify();
        Ok(())
    }

    pub fn close_active_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self
            .focused_index(window, cx)
            .or_else(|| (!self.terminals.is_empty()).then(|| self.active_index()))
        else {
            return;
        };
        let id = self.terminals[index].entity_id();
        self.close_pane_by_id(id, window, cx);
    }

    pub fn close_pane_by_id(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.terminals.iter().position(|t| t.entity_id() == id) else {
            return;
        };
        let terminal = &self.terminals[index];
        let view = terminal.read(cx);
        if !cx
            .global::<ClosePolicy>()
            .confirms(true, || view.has_active_work())
        {
            self.close_pane_confirmed(id, window, cx);
            return;
        }
        if self.close_prompt.is_some() {
            return;
        }
        let focus = view.focus.clone();
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        self.close_prompt = Some(id);
        let title = format!(
            "Close “{}”?",
            crate::close_policy::display_name(&self.pane_title(index, cx))
        );
        let mut reports = ReportedWork::default();
        reports.include_terminal(view);
        let detail = reports.detail(if view.session.process_exited() {
            "This terminal has finished. Closing it discards its output history."
        } else {
            "Closing this terminal stops its owned process and discards its output history."
        });
        let answer = window.prompt(
            PromptLevel::Warning,
            &title,
            Some(&detail),
            &["Cancel", "Close Terminal"],
            cx,
        );
        cx.spawn_in(window, async move |entity, cx| {
            let confirmed = matches!(answer.await, Ok(1));
            drop(permit);
            let _ = cx.update(|window, cx| {
                entity.update(cx, |tab, cx| {
                    if tab.close_prompt != Some(id) {
                        return;
                    }
                    tab.close_prompt = None;
                    if confirmed
                        && tab
                            .terminals
                            .iter()
                            .any(|t| t.entity_id() == id && t.read(cx).focus == focus)
                    {
                        tab.close_pane_confirmed(id, window, cx);
                    }
                })
            });
        })
        .detach();
    }

    pub(super) fn close_pane_confirmed(
        &mut self,
        id: EntityId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.terminals.iter().position(|t| t.entity_id() == id) else {
            return;
        };
        let closing = self.terminals[index].clone();
        let editor_focused = self.title_editor.take_if(|(target, _)| *target == id)
            .is_some_and(|(_, input)| input.read(cx).focus.is_focused(window));
        let was_focused = editor_focused || closing.read(cx).focus.contains_focused(window, cx);
        let other_focused = self
            .terminals
            .iter()
            .find(|candidate| candidate.entity_id() != id && candidate.read(cx).focus.contains_focused(window, cx));
        let survivor = self.pane_state.layout.as_ref().and_then(|tree| {
            rmux_core::pane_commands::focus_after_close(tree, &closing, other_focused)
        });
        closing.read(cx).request_process_close();
        self.terminals.remove(index);
        self.subscriptions.remove(&id);
        self.labels.remove(&id);
        self.pane_state.remove(&closing);
        self.split_drag = None;
        self.drop_hint = None;
        if self.terminals.is_empty() {
            self.last_terminal = None;
            cx.emit(PaneMetadataChanged);
            cx.emit(TabEmpty);
        } else {
            if self.last_terminal == Some(id) {
                self.last_terminal = survivor
                    .as_ref()
                    .map(Entity::entity_id)
                    .or_else(|| self.terminals.first().map(Entity::entity_id));
            }
            if was_focused && let Some(survivor) = survivor {
                self.last_terminal = Some(survivor.entity_id());
                survivor.read(cx).focus.focus(window);
            }
            cx.emit(PaneMetadataChanged);
        }
        cx.notify();
    }

    fn pane_drop_zones(
        &self,
        target_pane: EntityId,
        active_drag: (drag_item::DragKind, EntityId, EntityId),
        current_hint: Option<drag_item::TabDropZone>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let scope = self.workspace;
        let this_tab = cx.entity_id();
        let (kind, source_container, source_item) = active_drag;
        let (edges, center) = match kind {
            // Dragging another outer tab onto this terminal's edge splits it with that tab.
            drag_item::DragKind::Tab => (source_item != this_tab, false),
            // Dragging another split pane in this tab onto edges re-splits; center swaps.
            drag_item::DragKind::Pane => (
                source_container == this_tab && source_item != target_pane && self.terminals.len() > 1,
                source_container == this_tab && source_item != target_pane && self.terminals.len() > 1,
            ),
            drag_item::DragKind::Workspace => (false, false),
        };
        if !edges && !center {
            return None;
        }
        Some(
            div()
                .id(("pane-drop-zones", target_pane))
                .absolute()
                .inset_0()
                .on_drag_move(cx.listener(
                    move |this, event: &DragMoveEvent<drag_item::DragItem>, _, cx| {
                        if !event.bounds.contains(&event.event.position) {
                            if this
                                .drop_hint
                                .is_some_and(|(pane, _)| pane == target_pane)
                            {
                                this.drop_hint = None;
                                cx.notify();
                            }
                            return;
                        }
                        let bounds = event.bounds;
                        let offset = event.event.position - bounds.origin;
                        let zone = (bounds.size.width > px(0.) && bounds.size.height > px(0.))
                            .then(|| {
                                drag_item::TabDropZone::at(
                                    offset.x / bounds.size.width,
                                    offset.y / bounds.size.height,
                                    edges,
                                    center,
                                )
                            })
                            .flatten();
                        let next = zone.map(|zone| (target_pane, zone));
                        if this.drop_hint != next {
                            this.drop_hint = next;
                            cx.notify();
                        }
                    },
                ))
                .can_drop(move |item, _, _| {
                    item.downcast_ref::<drag_item::DragItem>().is_some_and(|item| {
                        item.scope == scope
                            && item.kind == kind
                            && item.container == source_container
                            && item.item == source_item
                    })
                })
                .on_drop(cx.listener(move |this, item: &drag_item::DragItem, window, cx| {
                    let zone = this
                        .drop_hint
                        .take()
                        .filter(|(pane, _)| *pane == target_pane)
                        .map(|(_, zone)| zone);
                    let Some(zone) = zone else {
                        return;
                    };
                    if item.scope != this.workspace {
                        return;
                    }
                    match item.kind {
                        drag_item::DragKind::Pane if item.container == cx.entity_id() => {
                            this.move_split_within_tab(item.item, target_pane, zone, window, cx);
                        }
                        drag_item::DragKind::Tab if item.item != cx.entity_id() => {
                            let (axis, before) = match zone {
                                drag_item::TabDropZone::Left => (SplitAxis::Columns, true),
                                drag_item::TabDropZone::Right => (SplitAxis::Columns, false),
                                drag_item::TabDropZone::Top => (SplitAxis::Rows, true),
                                drag_item::TabDropZone::Bottom => (SplitAxis::Rows, false),
                                drag_item::TabDropZone::Center => return,
                            };
                            cx.emit(MergeTabIntoPane {
                                source_tab: item.item,
                                target_pane,
                                axis,
                                before,
                            });
                        }
                        _ => {}
                    }
                }))
                .when_some(current_hint, |root, zone| {
                    let (left, top, width, height) = zone.preview();
                    root.child(
                        div()
                            .absolute()
                            .left(relative(left))
                            .top(relative(top))
                            .w(relative(width))
                            .h(relative(height))
                            .border_2()
                            .rounded_sm()
                            .border_color(crate::chrome_style::accent())
                            .bg(Rgba {
                                a: 0.18,
                                ..crate::chrome_style::accent()
                            }),
                    )
                })
                .into_any_element(),
        )
    }

    fn render_pane_leaf(
        &self,
        terminal: &Entity<TerminalView>,
        show_header: bool,
        focused_pane: Option<EntityId>,
        window_active: bool,
        controls_on_hover: bool,
        active_drag: Option<(drag_item::DragKind, EntityId, EntityId)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = terminal.entity_id();
        let index = self
            .terminals
            .iter()
            .position(|t| t.entity_id() == id)
            .unwrap_or(0);
        let attention = terminal.read(cx).attention.any();
        let is_focused = window_active && focused_pane == Some(id);
        let current_hint = self
            .drop_hint
            .filter(|(pane, _)| *pane == id)
            .map(|(_, zone)| zone);
        let drop_overlay =
            active_drag.and_then(|drag| self.pane_drop_zones(id, drag, current_hint, cx));

        let header = show_header.then(|| {
            if let Some((target, input)) = &self.title_editor && *target == id {
                return div().id(("split-header", id)).flex_shrink_0().w_full().min_w_0().cursor_text()
                    .debug_selector(|| "inline-terminal-title".into())
                    .child(crate::tab_presentation::rename_editor(input.clone(), cx));
            }
            let view = terminal.read(cx);
            let scope = self.workspace;
            let container = cx.entity_id();
            let title: SharedString = self.pane_title(index, cx).into();
            let search_title: SharedString = self.terminal_search_title(index, cx).into();
            let drag_label = title.clone();
            let group_name: SharedString = format!("split-pane-{id}").into();
            let terminal_weak = terminal.downgrade();
            let menu_terminal = terminal.clone();
            let right_click_terminal = terminal.clone();
            let status_badge = view
                .program_status
                .as_ref()
                .filter(|_| view.process_exit.is_none())
                .map(|status| {
                    let record = &status.record;
                    let (label, tint) = task_badge(record);
                    let mut text = if record.app == "Claude" {
                        format!("Claude · {label}")
                    } else {
                        label.to_owned()
                    };
                    if let Some(percent) = record.progress {
                        text.push_str(&format!(" {percent}%"));
                    }
                    if status.count > 1 {
                        text.push_str(&format!(" +{}", status.count - 1));
                    }
                    let source = terminal_weak.clone();
                    div()
                        .id(("pane-program-status", id))
                        .text_xs()
                        .flex_shrink_0()
                        .text_color(rgb(tint))
                        .tooltip(move |_, cx| {
                            let detail = source
                                .upgrade()
                                .and_then(|t| {
                                    let t = t.read(cx);
                                    let record = &t.program_status.as_ref()?.record;
                                    let label = if t.process_exit.is_some() {
                                        "Last reported status"
                                    } else {
                                        task_badge(record).0
                                    };
                                    Some(format!(
                                        "{label} · {} · {}\n{}",
                                        record.app, record.title, record.message
                                    ))
                                })
                                .unwrap_or_else(|| "Task status unavailable".to_owned());
                            cx.new(|_| ControlHint(detail.into())).into()
                        })
                        .child(text)
                });
            let progress_badge = view
                .progress
                .filter(|_| view.process_exit.is_none())
                .map(|progress| {
                    use rmux_terminal::ProgressState;
                    let (label, tint) = match progress.state {
                        ProgressState::Running => ("", 0x86b8f5),
                        ProgressState::Error => ("Error", 0xf18a8a),
                        ProgressState::Indeterminate => ("Working", 0x86b8f5),
                        ProgressState::Paused => ("Paused", 0xf0b85b),
                    };
                    let text = match progress.percent {
                        Some(percent) if progress.state != ProgressState::Indeterminate => {
                            format!("{label} {percent}%").trim().to_owned()
                        }
                        _ if label.is_empty() => "Working".to_owned(),
                        _ => label.to_owned(),
                    };
                    div()
                        .text_xs()
                        .flex_shrink_0()
                        .text_color(rgb(tint))
                        .child(text)
                });
            let finished = view.process_exit.is_some();

            crate::pane_presentation::split_header(("split-header", id), is_focused)
                .debug_selector(move || format!("split-header-{index}"))
                .group(group_name.clone())
                .on_drag(
                    drag_item::DragItem {
                        kind: drag_item::DragKind::Pane,
                        scope,
                        container,
                        item: id,
                        label: drag_label,
                    },
                    |item, _, _, cx| drag_item::begin(item, cx),
                )
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    if !event.standard_click() {
                        return;
                    }
                    this.focus_terminal(id, window, cx);
                    if matches!(event, ClickEvent::Mouse(mouse) if mouse.down.click_count == 2) {
                        this.toggle_zoom(window, cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_pane_by_id(id, window, cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.focus_terminal(id, window, cx);
                        right_click_terminal.update(cx, |terminal, cx| {
                            terminal.show_terminal_menu(event.position, window, cx);
                        });
                    }),
                )
                .when(attention, |bar| {
                    bar.child(
                        div()
                            .w(px(6.))
                            .h(px(6.))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(crate::chrome_style::warning()),
                    )
                })
                .when_some(status_badge, |bar, badge| bar.child(badge))
                .when_some(progress_badge, |bar, badge| bar.child(badge))
                .when(finished, |bar| {
                    bar.child(
                        div()
                            .text_xs()
                            .flex_shrink_0()
                            .text_color(crate::chrome_style::muted())
                            .child("Finished"),
                    )
                })
                .child(
                    crate::tab_presentation::title_frame(("pane-title", id))
                        .tooltip(move |_, cx| cx.new(|_| ControlHint(search_title.clone())).into())
                        .child(crate::tab_presentation::tail_text(title)),
                )
                .child(
                    crate::pane_presentation::split_header_button(
                        ("pane-menu", id),
                        "Terminal Actions",
                    )
                    .when(controls_on_hover, {
                        let group_name = group_name.clone();
                        move |btn| btn.invisible().group_hover(group_name, |s| s.visible())
                    })
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        if !event.standard_click() {
                            return;
                        }
                        let pos = event.position();
                        this.focus_terminal(id, window, cx);
                        menu_terminal.update(cx, |terminal, cx| {
                            terminal.show_terminal_menu(pos, window, cx);
                        });
                    }))
                    .child("⋯"),
                )
                .child(
                    crate::pane_presentation::split_header_button(("close-pane", id), "Close Split")
                        .when(controls_on_hover, move |btn| {
                            btn.invisible().group_hover(group_name, |s| s.visible())
                        })
                        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            if event.standard_click() {
                                this.close_pane_by_id(id, window, cx);
                            }
                        }))
                        .child(icons::icon("close")),
                )
        });

        split_presentation::leaf(("pane", id))
            .child(
                crate::pane_presentation::frame(self.benchmark, attention)
                    .when_some(header, |frame, header| frame.child(header))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .relative()
                            .child(terminal.clone())
                            .when_some(drop_overlay, |body, overlay| body.child(overlay)),
                    ),
            )
            .into_any_element()
    }
}

impl crate::pane_actions::PaneCommandHost for TabView {
    fn select_pane_command(&mut self, number: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.select_pane_number(number, window, cx);
    }

    fn run_pane_command(
        &mut self,
        command: rmux_core::commands::CommandId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use rmux_core::commands::CommandId;
        match command {
            CommandId::Split => self.add_split(SplitAxis::Columns, window, cx),
            CommandId::SplitBelow => self.add_split(SplitAxis::Rows, window, cx),
            CommandId::SplitLeft => self.add_split_positioned(SplitAxis::Columns, true, window, cx),
            CommandId::SplitAbove => self.add_split_positioned(SplitAxis::Rows, true, window, cx),
            CommandId::TogglePaneZoom => self.toggle_zoom(window, cx),
            CommandId::EqualizePanes => self.equalize_panes(cx),
            CommandId::SwapPaneNext => self.swap_pane_next(window, cx),
            CommandId::MovePaneToNewTab => {
                if self.terminals.len() < 2 || self.automation_busy(cx) {
                    return;
                }
                if let Some(index) = self
                    .focused_index(window, cx)
                    .or_else(|| (!self.terminals.is_empty()).then(|| self.active_index()))
                {
                    cx.emit(BreakPaneToNewTab {
                        terminal: self.terminals[index].entity_id(),
                    });
                }
            }
            CommandId::BreakTabRight => cx.emit(BreakOuterTab {
                axis: SplitAxis::Columns,
                before: false,
            }),
            CommandId::BreakTabBelow => cx.emit(BreakOuterTab {
                axis: SplitAxis::Rows,
                before: false,
            }),
            CommandId::BreakTabLeft => cx.emit(BreakOuterTab {
                axis: SplitAxis::Columns,
                before: true,
            }),
            CommandId::BreakTabAbove => cx.emit(BreakOuterTab {
                axis: SplitAxis::Rows,
                before: true,
            }),
            CommandId::ResizePaneLeft => self.resize_pane(layout::Direction::Left, window, cx),
            CommandId::ResizePaneRight => self.resize_pane(layout::Direction::Right, window, cx),
            CommandId::ResizePaneUp => self.resize_pane(layout::Direction::Up, window, cx),
            CommandId::ResizePaneDown => self.resize_pane(layout::Direction::Down, window, cx),
            CommandId::SwapPaneLeft => self.swap_pane_direction(layout::Direction::Left, window, cx),
            CommandId::SwapPaneRight => {
                self.swap_pane_direction(layout::Direction::Right, window, cx)
            }
            CommandId::SwapPaneUp => self.swap_pane_direction(layout::Direction::Up, window, cx),
            CommandId::SwapPaneDown => self.swap_pane_direction(layout::Direction::Down, window, cx),
            CommandId::FocusLeft => self.focus_direction(layout::Direction::Left, window, cx),
            CommandId::FocusRight => self.focus_direction(layout::Direction::Right, window, cx),
            CommandId::FocusUp => self.focus_direction(layout::Direction::Up, window, cx),
            CommandId::FocusDown => self.focus_direction(layout::Direction::Down, window, cx),
            _ => {}
        }
    }

    fn cycle_pane_command(&mut self, direction: isize, window: &mut Window, cx: &mut Context<Self>) {
        self.cycle_pane(direction, window, cx);
    }
}

impl Render for TabView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active_drag = drag_item::active_drag(self.workspace, cx);
        if active_drag.is_none() {
            self.drop_hint = None;
        }
        if let Some(zoomed) = self.pane_state.zoomed {
            for terminal in &self.terminals {
                if terminal.entity_id() != zoomed && terminal.read(cx).has_render_cache() {
                    terminal.update(cx, |terminal, _| terminal.release_render_cache());
                }
            }
        }
        let focused_pane = self
            .focused_index(window, cx)
            .map(|index| self.terminals[index].entity_id());
        let window_active = window.is_window_active();
        let controls_on_hover = cx.global::<Preferences>().controls_on_hover;
        let show_headers =
            !self.benchmark && self.pane_state.zoomed.is_none() && self.terminals.len() >= 2;

        // Solo and zoomed terminals have no header. Overlay the editor so
        // editing a title does not resize the PTY or change zoom.
        let floating_editor = self.title_editor.as_ref().filter(|_| !show_headers);
        div()
            .size_full()
            .relative()
            .child(split_view::drag_capture(cx))
            .text_color(crate::chrome_style::foreground())
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .map(|root| crate::pane_actions::bind(root, cx))
            .on_action(cx.listener(|this, _: &CancelSplit, _, cx| this.cancel_split(cx)))
            .on_action(cx.listener(|this, _: &RenameTerminal, window, cx| this.rename_terminal(window, cx)))
            .when(self.pane_state.zoomed.is_some(), |root| {
                let focus = self
                    .terminals
                    .iter()
                    .find(|t| Some(t.entity_id()) == self.pane_state.zoomed)
                    .map(|t| t.read(cx).focus.clone());
                let shortcut = focus
                    .as_ref()
                    .and_then(|focus| shortcuts::hint(&TogglePaneZoom, focus, window));
                root.child(split_presentation::restore_layout(
                    self.terminals.len().saturating_sub(1),
                    shortcut,
                    cx,
                ))
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .when_some(self.pane_state.layout.clone(), |body, tree| {
                        if let Some(zoomed) = self
                            .terminals
                            .iter()
                            .find(|t| Some(t.entity_id()) == self.pane_state.zoomed)
                            .cloned()
                        {
                            let attention = zoomed.read(cx).attention.any();
                            return body.child(
                                crate::pane_presentation::frame(self.benchmark, attention).child(
                                    gpui::div()
                                        .size_full()
                                        .min_w_0()
                                        .min_h_0()
                                        .overflow_hidden()
                                        .child(zoomed),
                                ),
                            );
                        }
                        let view_ptr: *const TabView = self;
                        body.child(split_view::render_panes(
                            &tree,
                            Vec::new(),
                            self.benchmark,
                            cx,
                            &|terminal, cx| {
                                // SAFETY: `self` lives for the entire `TabView::render` call and
                                // `render_pane_leaf` only reads `self` fields without mutating `self`.
                                let view = unsafe { &*view_ptr };
                                view.render_pane_leaf(
                                    terminal,
                                    show_headers,
                                    focused_pane,
                                    window_active,
                                    controls_on_hover,
                                    active_drag,
                                    cx,
                                )
                            },
                        ))
                    }),
            )
            .when_some(self.error.clone(), |root, error| {
                root.child(div_error(
                    error,
                    cx.listener(|this, event: &ClickEvent, _, cx| {
                        if event.standard_click() {
                            this.error = None;
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }),
                ))
            })
            .when_some(floating_editor, |root, (_, input)| {
                root.child(div().id("terminal-title-editor").absolute().top(px(4.)).left(px(4.))
                    .w(px(360.)).max_w(relative(0.95)).occlude().shadow_md()
                    .debug_selector(|| "inline-terminal-title".into())
                    .child(crate::tab_presentation::rename_editor(input.clone(), cx)))
            })
            .when(self.spawning_split.is_some(), |root| {
                root.child(
                    // Out of flow: starting/canceling must not resize every live PTY.
                    div()
                        .id("split-launch-status")
                        .absolute()
                        .top(px(8.))
                        .right(px(8.))
                        .w(px(250.))
                        .max_w_full()
                        .h(px(32.))
                        .px_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .occlude()
                        .rounded_md()
                        .shadow_md()
                        .border_1()
                        .border_color(crate::chrome_style::border())
                        .text_xs()
                        .text_color(crate::chrome_style::foreground())
                        .bg(crate::chrome_style::elevated())
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
                        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                        .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
                        .child(
                            div().flex_1().min_w_0().truncate().child(
                                if self
                                    .split_launch_canceled
                                    .as_ref()
                                    .is_some_and(|canceled| canceled.load(Ordering::Relaxed))
                                {
                                    "Canceling split terminal…"
                                } else {
                                    "Starting split terminal…"
                                },
                            ),
                        )
                        .child(
                            pane_control("cancel-split", "Cancel Split Terminal")
                                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                                    if event.standard_click() {
                                        this.cancel_split(cx);
                                    }
                                    cx.stop_propagation();
                                }))
                                .child(icons::icon("close")),
                        ),
                )
            })
    }
}

#[cfg(test)]
mod launch_tests {
    use super::{AtomicBool, Ordering, Result, Session, prepare_terminal_launch};

    #[test]
    fn canceled_launch_never_invokes_the_launcher() {
        let canceled = AtomicBool::new(true);
        let result = prepare_terminal_launch(
            &canceled,
            || panic!("canceled launch spawned a session"),
            [None; 3],
            None,
        );
        assert!(result.is_err());
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_after_spawn_reaps_the_unattached_child() -> Result<()> {
        let canceled = AtomicBool::new(false);
        let mut shutdown = None;
        let result = prepare_terminal_launch(
            &canceled,
            || {
                let session = Session::command_in(
                    &[
                        "/bin/sh".into(),
                        "-c".into(),
                        "while read line; do :; done".into(),
                    ],
                    40,
                    4,
                    None,
                )?;
                shutdown = Some(session.shutdown_handle());
                canceled.store(true, Ordering::Relaxed);
                Ok(session)
            },
            [None; 3],
            None,
        );
        assert!(result.is_err());
        let shutdown = shutdown.expect("fixture launched a child");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !shutdown.is_finished() {
            anyhow::ensure!(
                std::time::Instant::now() < deadline,
                "canceled launch retained its child"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Ok(())
    }
}
