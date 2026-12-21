//! Compile the actual desktop text input against a candidate web backend.
//! This is a compatibility probe, not a replacement demo or second UI.
use gpui::{prelude::*, *};
use std::ops::Range;
const FONT_FAMILY: &str = "Inter";
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = rmuxHelp, js_name = open)]
    fn open_help_link(url: &str, label: &str);
}
#[path = "../../../crates/rmux-desktop/src/control_hint.rs"]
mod control_hint;
#[path = "../../../crates/rmux-desktop/src/menu_navigation.rs"]
mod menu_navigation;
#[path = "../../../crates/rmux-desktop/src/scrollbar_view.rs"]
mod scrollbar_view;
mod pane_view { pub(crate) use crate::control_hint::ControlHint; }

#[path = "../../../crates/rmux-desktop/src/composition.rs"]
mod composition;
#[path = "../../../crates/rmux-desktop/src/preedit_view.rs"]
mod preedit_view;
#[path = "../../../crates/rmux-desktop/src/edit_history.rs"]
mod edit_history;
#[path = "../../../crates/rmux-desktop/src/text_field.rs"]
mod text_field;
mod text_layout;
mod fonts;
mod browser_find;
mod browser_clipboard;
#[path = "../../../crates/rmux-desktop/src/find_presentation.rs"]
mod find_presentation;
#[path = "../../../crates/rmux-desktop/src/pane_actions.rs"]
mod pane_actions;
#[path = "../../../crates/rmux-desktop/src/workspace_actions.rs"]
mod workspace_actions;
#[path = "../../../crates/rmux-desktop/src/tab_actions.rs"]
mod tab_actions;
#[path = "../../../crates/rmux-desktop/src/terminal_actions.rs"]
mod terminal_actions;
#[path = "../../../crates/rmux-desktop/src/palette_view.rs"]
mod palette_view;
use rmux_core::{palette_match, commands::CommandId, layout::Axis};
#[path = "../../../crates/rmux-desktop/src/split_presentation.rs"]
mod split_presentation;
// Keep supported commands in the same default order as the native palette.
const COMMANDS: &[CommandId] = &[
    CommandId::NewWorkspace,
    CommandId::NewTab,
    CommandId::CopySelection,
    CommandId::Paste,
    CommandId::NextPane,
    CommandId::PreviousPane,
    CommandId::MoveTabLeft,
    CommandId::MoveTabRight,
    CommandId::Split,
    CommandId::SplitBelow,
    CommandId::TogglePaneZoom,
    CommandId::Find,
    CommandId::ShowKeyboardShortcuts,
    CommandId::OpenUserGuide,
    CommandId::ReportIssue,
    CommandId::OpenWebsite,
    CommandId::NewWorkspaceGroup,
    CommandId::GroupCurrentWorkspace,
    CommandId::GroupSelectedWorkspaces,
    CommandId::RenameWorkspaceGroup,
    CommandId::EditGroupColor,
    CommandId::EditGroupIcon,
    CommandId::UngroupWorkspaces,
    CommandId::CloseWorkspaceGroup,
    CommandId::ToggleGroupPin,
    CommandId::RemoveWorkspaceFromGroup,
    CommandId::SetGroupAnchor,
    CommandId::SplitLeft,
    CommandId::SplitAbove,
    CommandId::EqualizePanes,
    CommandId::ResizePaneLeft,
    CommandId::ResizePaneRight,
    CommandId::ResizePaneUp,
    CommandId::ResizePaneDown,
    CommandId::SwapPaneNext,
    CommandId::SwapPaneLeft,
    CommandId::SwapPaneRight,
    CommandId::SwapPaneUp,
    CommandId::SwapPaneDown,
    CommandId::BreakTabRight,
    CommandId::BreakTabBelow,
    CommandId::BreakTabLeft,
    CommandId::BreakTabAbove,
    CommandId::MovePaneToNewTab,
    CommandId::ToggleSidebar,
    CommandId::RenameWorkspace,
    CommandId::EditWorkspaceIcon,
    CommandId::EditWorkspaceColor,
    CommandId::EditWorkspaceDescription,
    CommandId::NextWorkspace,
    CommandId::LastWorkspace,
    CommandId::ToggleMissionControl,
    CommandId::ToggleAgentDashboard,
    CommandId::RenameTerminal,
    CommandId::RenameTab,
    CommandId::NextTab,
    CommandId::ShowTabPicker,
    CommandId::ShowTabMenu,
    CommandId::ShowWorkspaceMenu,
    CommandId::PreviousTab,
    CommandId::ToggleWorkspacePin,
    CommandId::PreviousWorkspace,
    CommandId::FindOlder,
    CommandId::FindNewer,
    CommandId::EditorSelectAll,
    CommandId::ShowTerminalMenu,
    CommandId::CopySelectionWithLineBreaks,
    CommandId::ClearScrollback,
    CommandId::MoveToLineStart,
    CommandId::MoveToLineEnd,
    CommandId::DeleteToLineStart,
    CommandId::ScrollToTop,
    CommandId::ScrollToBottom,
    CommandId::IncreaseFontSize,
    CommandId::DecreaseFontSize,
    CommandId::ResetFontSize,
    CommandId::FocusLeft,
    CommandId::FocusRight,
    CommandId::FocusUp,
    CommandId::FocusDown,
    CommandId::MoveWorkspaceUp,
    CommandId::MoveWorkspaceDown,
    CommandId::ClosePane,
    CommandId::CloseOtherTabs,
    CommandId::CloseTabsToRight,
    CommandId::CloseWorkspace,
];
struct WorkspaceCommand(CommandId);
impl EventEmitter<WorkspaceCommand> for InputProbe {}
enum PaletteRequest { Open, SelectWorkspace(EntityId) }
impl EventEmitter<PaletteRequest> for InputProbe {}


actions!(rmux, [ToggleMissionControl, ToggleAgentDashboard, RenameTerminal, MoveToLineStart, MoveToLineEnd, DeleteToLineStart, IncreaseFontSize, DecreaseFontSize, ResetFontSize, ShowWorkspaceMenu, EditWorkspaceIcon, EditGroupIcon, EditWorkspaceColor, EditGroupColor, EditWorkspaceDescription, CloseWorkspaceGroup, ToggleWorkspacePin, RenameWorkspaceGroup, RenameWorkspace, ShowTerminalMenu, CopySelectionWithLineBreaks, ClearScrollback, ShowTabPicker, ShowTabMenu, Find, FindOlder, FindNewer, CloseWorkspace, UngroupWorkspaces, EditorUndo, EditorRedo, Paste, CopySelection, EditorCut, EditorSelectAll, CommandPalette, NextPane, PreviousPane, NewTab, RenameTab, CloseOtherTabs, CloseTabsToRight, NextTab, PreviousTab, MoveTabLeft, MoveTabRight, ClosePane, NewWorkspaceGroup, GroupCurrentWorkspace, GroupSelectedWorkspaces, ToggleGroupPin, RemoveWorkspaceFromGroup, SetGroupAnchor, MoveWorkspaceUp, MoveWorkspaceDown, NewWorkspace, ToggleSidebar, NextWorkspace, PreviousWorkspace, LastWorkspace, FocusLeft, FocusRight, FocusUp, FocusDown, Split, SplitBelow, TogglePaneZoom, SplitLeft, SplitAbove, EqualizePanes, ResizePaneLeft, ResizePaneRight, ResizePaneUp, ResizePaneDown, SwapPaneNext, SwapPaneLeft, SwapPaneRight, SwapPaneUp, SwapPaneDown, MovePaneToNewTab, BreakTabRight, BreakTabBelow, BreakTabLeft, BreakTabAbove]);
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct SelectWorkspaceNumber { number: usize }
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct MoveWorkspaceToGroup { group: u64 }
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct SelectTabNumber { number: usize }
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct SelectPaneNumber { number: usize }
mod clipboard {
    pub fn write(item: gpui::ClipboardItem, cx: &mut gpui::App) {
        cx.write_to_clipboard(item);
    }
}
include!("sample_tab_menu.rs");
include!("sample_tab_picker.rs");

struct InputProbe {
    name: String,
    project_directory: String,
    empty_focus: FocusHandle,
    input: Entity<text_field::TextField>,
    search: palette_match::RankedSearch,
    workspace_results: Vec<(EntityId, String, String)>,
    group_results: Vec<(u64, String)>,
    group_context: (bool, usize),
    selected: usize,
    scroll: ListState,
    feedback: Option<String>,
    palette_open: bool,
    shortcuts_only: bool,
    palette_origin: Option<FocusHandle>,
    result_hints: Vec<Option<String>>,
    tabs: rmux_core::tabs::Tabs<Entity<sample_pane::SamplePane>>,
    tab_scroll: ScrollHandle,
    menu: Option<SampleTabMenu>,
    menu_blur: Option<Subscription>,
    picker: Option<SampleTabPicker>,
    picker_blur: Option<Subscription>,
    rename: Option<Entity<text_field::TextField>>,
    next_terminal: usize,
}
impl InputProbe {
    fn accepts_workspace_tab(&self, _cx: &App) -> bool {
        self.rename.is_none() && self.tabs.len() < 16
    }
    fn owns_dragged_tab(&self, item: &drag_item::DragItem, cx: &App) -> bool {
        if self.rename.is_some() {
            return false;
        }
        match item.kind {
            drag_item::DragKind::Tab => self.tabs.iter().any(|tab| tab.entity_id() == item.item),
            drag_item::DragKind::Pane => self.tabs.iter().any(|tab| {
                tab.entity_id() == item.container
                    && tab.read(cx).contains_transferable_pane(item.item)
            }),
            drag_item::DragKind::Workspace => false,
        }
    }
    fn take_workspace_tab(
        &mut self,
        item: &drag_item::DragItem,
        cx: &mut Context<Self>,
    ) -> Option<sample_pane::WorkspaceDropTransfer> {
        if self.rename.is_some() {
            return None;
        }
        self.menu = None;
        self.menu_blur = None;
        self.picker = None;
        self.picker_blur = None;
        match item.kind {
            drag_item::DragKind::Tab => {
                let index = self.tabs.iter().position(|tab| tab.entity_id() == item.item)?;
                let tab = self.tabs.remove(index);
                tab.update(cx, |tab, cx| {
                    tab.split_drag = None;
                    tab.release_render_caches(cx);
                });
                self.tab_scroll.scroll_to_item(self.tabs.active_index());
                cx.notify();
                Some(sample_pane::WorkspaceDropTransfer::Tab(tab))
            }
            drag_item::DragKind::Pane => {
                let index = self
                    .tabs
                    .iter()
                    .position(|tab| tab.entity_id() == item.container)?;
                let tab = self.tabs[index].clone();
                if tab.read(cx).pane_count() <= 1 {
                    let tab = self.tabs.remove(index);
                    tab.update(cx, |tab, cx| {
                        tab.split_drag = None;
                        tab.release_render_caches(cx);
                    });
                    self.tab_scroll.scroll_to_item(self.tabs.active_index());
                    cx.notify();
                    Some(sample_pane::WorkspaceDropTransfer::Tab(tab))
                } else {
                    let transfer = tab.update(cx, |tab, cx| tab.take_pane(item.item, cx))?;
                    cx.notify();
                    Some(sample_pane::WorkspaceDropTransfer::Pane(transfer))
                }
            }
            drag_item::DragKind::Workspace => None,
        }
    }
    fn receive_workspace_tab(
        &mut self,
        transfer: sample_pane::WorkspaceDropTransfer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = match transfer {
            sample_pane::WorkspaceDropTransfer::Tab(tab) => tab,
            sample_pane::WorkspaceDropTransfer::Pane(pane) => {
                let next_number = self.next_terminal;
                self.next_terminal += 1;
                cx.new(|cx| {
                    sample_pane::SamplePane::from_terminal(
                        pane.terminal,
                        pane.label,
                        next_number,
                        cx,
                    )
                })
            }
        };
        self.register_tab(&tab, window, cx);
        self.tabs.push(tab);
        let index = self.tabs.len() - 1;
        self.select_tab(index, window, cx);
        self.close_palette(window, cx);
    }
    fn new(name: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| text_field::TextField::new("", cx));
        input.update(cx, |input, cx| {
            input.placeholder = Some("Type a command or workspace name…");
            input.focus.focus(window, cx);
        });
        cx.subscribe_in(
            &input,
            window,
            |this: &mut InputProbe, _, event: &text_field::EditEvent, window, cx| {
                match event {
                    text_field::EditEvent::Changed(query) => {
                        this.filter_shortcuts(query);
                        this.scroll.reset(this.search.matches.len());
                        this.selected = 0;
                        this.feedback = None;
                    }
                    text_field::EditEvent::Submitted { .. } => this.choose(window, cx),
                    text_field::EditEvent::Cancelled => this.dismiss_palette(window, cx),
                }
                cx.notify();
            },
        )
        .detach();
        let mut host = InputProbe {
            project_directory: rmux_core::sample_session::SampleSession::project_directory(&name),
            name,
            empty_focus: cx.focus_handle(),
            palette_origin: None,
            result_hints: Vec::new(),
            scroll: ListState::new(COMMANDS.len(), ListAlignment::Top, px(96.)),
            workspace_results: Vec::new(),
            group_results: Vec::new(),
            group_context: (false, 0),
            input,
            search: palette_match::RankedSearch::new(
                COMMANDS
                    .iter()
                    .map(|title| title.title().to_lowercase())
                    .collect(),
            ),
            selected: 0,
            feedback: None,
            shortcuts_only: false,
            palette_open: false,
            tabs: rmux_core::tabs::Tabs::new(Vec::new(), 0),
            tab_scroll: ScrollHandle::new(),
            menu: None,
            menu_blur: None,
            picker: None,
            picker_blur: None,
            rename: None,
            next_terminal: 1,
        };
        host.add_tab(window, cx);
        host
    }

    fn context_directory(&self, cx: &App) -> String {
        self.tabs
            .active()
            .and_then(|tab| tab.read(cx).active_directory(cx))
            .unwrap_or_else(|| self.project_directory.clone())
    }

    fn add_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() >= 16 {
            self.feedback = Some("Demo limit: 16 tabs per workspace".into());
            cx.notify();
            return;
        }
        let font_size = self
            .tabs
            .active()
            .map_or(14., |tab| tab.read(cx).active_font_size(cx));
        let directory = self.context_directory(cx);
        let number = self.next_terminal;
        self.next_terminal += 1;
        let label = format!("Terminal {number}");
        let next_number = self.next_terminal;
        let tab = cx.new(|cx| {
            sample_pane::SamplePane::new(font_size, directory, label, next_number, window, cx)
        });
        self.register_tab(&tab, window, cx);
        self.tabs.push(tab);
        self.select_tab(self.tabs.len() - 1, window, cx);
    }

    fn register_tab(
        &mut self,
        tab: &Entity<sample_pane::SamplePane>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.observe(tab, |_, _, cx| cx.notify()).detach();
        let scope = cx.entity_id();
        tab.update(cx, |tab, _| tab.scope = Some(scope));
        cx.subscribe_in(
            tab,
            window,
            |this, source, _: &sample_pane::TabEmpty, window, cx| {
                if let Some(index) = this
                    .tabs
                    .iter()
                    .position(|t| t.entity_id() == source.entity_id())
                {
                    this.remove_tab_at(index, window, cx);
                }
            },
        )
        .detach();
        cx.subscribe_in(
            tab,
            window,
            |this, source, event: &sample_pane::BreakPaneToNewTab, window, cx| {
                this.break_pane_to_new_tab(source.entity_id(), event.terminal, None, window, cx);
            },
        )
        .detach();
        cx.subscribe_in(
            tab,
            window,
            |this, source, event: &sample_pane::BreakOuterTab, window, cx| {
                this.break_outer_tab(source.entity_id(), event.axis, event.before, window, cx);
            },
        )
        .detach();
        cx.subscribe_in(
            tab,
            window,
            |this, destination, event: &sample_pane::MergeTabIntoPane, window, cx| {
                this.merge_tab_into_pane(
                    event.source_tab,
                    destination.entity_id(),
                    Some(event.target_pane),
                    event.axis,
                    event.before,
                    window,
                    cx,
                );
            },
        )
        .detach();
    }

    fn remove_tab_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        let closing_editor = index == self.tabs.active_index() && self.rename.is_some();
        let editor_focused = closing_editor
            && self
                .rename
                .as_ref()
                .is_some_and(|input| input.read(cx).focus.is_focused(window));
        let replace_focus = self.tabs[index].read(cx).is_focused(window, cx) || editor_focused;
        if closing_editor {
            self.rename = None;
        }
        self.picker = None;
        self.picker_blur = None;
        self.menu = None;
        self.menu_blur = None;
        let _ = self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.empty_focus.focus(window, cx);
        } else {
            self.tab_scroll.scroll_to_item(self.tabs.active_index());
            if replace_focus {
                self.focus_terminal(window, cx);
            }
        }
        cx.notify();
    }

    fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.remove_tab_at(index, window, cx);
    }

    fn close_tabs(
        &mut self,
        scope: rmux_core::tabs::CloseScope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((keep, targets)) = self.tabs.close_targets(scope, Entity::entity_id, |_| false)
        else {
            return;
        };
        let current: Vec<_> = self.tabs.iter().map(Entity::entity_id).collect();
        for index in rmux_core::tabs::close_indices(&current, keep, &targets) {
            self.close_tab(index, window, cx);
        }
    }

    fn select_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        if self.tabs.active_index() != index {
            let prev = self.tabs.active_index();
            if let Some(tab) = self.tabs.get(prev).cloned() {
                tab.update(cx, |tab, cx| {
                    tab.split_drag = None;
                    tab.release_render_caches(cx);
                });
            }
        }
        self.rename = None;
        self.picker = None;
        self.picker_blur = None;
        self.tabs.select(index);
        self.tab_scroll.scroll_to_item(index);
        self.focus_terminal(window, cx);
        cx.notify();
    }

    fn cycle_tab(&mut self, direction: isize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(next) = self.tabs.cycle_target(direction) {
            self.select_tab(next, window, cx);
        }
    }

    fn reorder_tab(&mut self, delta: isize, cx: &mut Context<Self>) {
        if let Some((_, next)) = self.tabs.move_active(delta) {
            self.tab_scroll.scroll_to_item(next);
            cx.notify();
        }
    }

    fn rename_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = &self.rename {
            input.read(cx).focus.clone().focus(window, cx);
            return;
        }
        let Some(tab) = self.tabs.active().cloned() else {
            return;
        };
        let id = tab.entity_id();
        let name = tab.read(cx).custom_title.clone().unwrap_or_default();
        let input = cx.new(|cx| text_field::TextField::title(&name, window, cx));
        cx.subscribe_in(
            &input,
            window,
            move |this, source, event: &text_field::EditEvent, window, cx| {
                if this.rename.as_ref() != Some(source) { return; }
                match event {
                    text_field::EditEvent::Submitted { text, .. } => {
                        if rmux_core::tabs::custom_title_length(text)
                            > rmux_core::tabs::CUSTOM_TITLE_LIMIT
                        {
                            return;
                        }
                        if let Some(tab) = this.tabs.iter().find(|tab| tab.entity_id() == id) {
                            tab.update(cx, |tab, cx| {
                                tab.custom_title = rmux_core::tabs::custom_title(text);
                                cx.notify();
                            });
                        }
                    }
                    text_field::EditEvent::Cancelled => {}
                    text_field::EditEvent::Changed(_) => {
                        cx.notify();
                        return;
                    }
                }
                let focused = source.read(cx).focus.is_focused(window);
                this.rename = None;
                this.tab_scroll.scroll_to_item(this.tabs.active_index());
                if focused { this.focus_terminal(window, cx); }
                cx.notify();
            },
        )
        .detach();
        input.read(cx).focus.clone().focus(window, cx);
        self.rename = Some(input);
        cx.notify();
    }

    fn break_pane_to_new_tab(
        &mut self,
        source_tab_id: EntityId,
        terminal_id: EntityId,
        insert_before: Option<EntityId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tabs.len() >= 16 {
            self.feedback = Some("Demo limit: 16 tabs per workspace".into());
            cx.notify();
            return;
        }
        let Some(source_index) = self
            .tabs
            .iter()
            .position(|tab| tab.entity_id() == source_tab_id)
        else {
            return;
        };
        let source_tab = self.tabs[source_index].clone();
        if source_tab.read(cx).pane_count() < 2 {
            return;
        }
        let Some(transfer) = source_tab.update(cx, |tab, cx| tab.take_pane(terminal_id, cx))
        else {
            return;
        };
        let next_number = self.next_terminal;
        self.next_terminal += 1;
        let new_tab = cx.new(|cx| {
            sample_pane::SamplePane::from_terminal(
                transfer.terminal,
                transfer.label,
                next_number,
                cx,
            )
        });
        self.register_tab(&new_tab, window, cx);
        let insert_at = insert_before
            .and_then(|target| self.tabs.iter().position(|t| t.entity_id() == target))
            .unwrap_or_else(|| (source_index + 1).min(self.tabs.len()));
        self.tabs.insert(insert_at, new_tab);
        self.select_tab(insert_at, window, cx);
    }

    fn break_outer_tab(
        &mut self,
        source_tab_id: EntityId,
        axis: Axis,
        before: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tabs.len() < 2 {
            self.feedback = Some("Open another tab first to merge tabs into a split.".into());
            cx.notify();
            return;
        }
        let Some(source_index) = self
            .tabs
            .iter()
            .position(|tab| tab.entity_id() == source_tab_id)
        else {
            return;
        };
        let dest_index = if before && source_index > 0 {
            source_index - 1
        } else if !before && source_index + 1 < self.tabs.len() {
            source_index + 1
        } else if source_index > 0 {
            source_index - 1
        } else {
            1
        };
        let dest_id = self.tabs[dest_index].entity_id();
        self.merge_tab_into_pane(source_tab_id, dest_id, None, axis, before, window, cx);
    }

    fn merge_tab_into_pane(
        &mut self,
        source_tab_id: EntityId,
        dest_tab_id: EntityId,
        target_pane: Option<EntityId>,
        axis: Axis,
        before: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if source_tab_id == dest_tab_id {
            return;
        }
        let Some(source_index) = self
            .tabs
            .iter()
            .position(|tab| tab.entity_id() == source_tab_id)
        else {
            return;
        };
        let Some(dest_index) = self
            .tabs
            .iter()
            .position(|tab| tab.entity_id() == dest_tab_id)
        else {
            return;
        };
        let source_tab = self.tabs[source_index].clone();
        let dest_tab = self.tabs[dest_index].clone();
        if !dest_tab.read(cx).can_merge_tab(source_tab.read(cx), target_pane) {
            self.feedback = Some("Cannot merge tab at this split depth or limit.".into());
            cx.notify();
            return;
        }
        let Some(extracted) = source_tab.update(cx, |src, cx| src.extract_for_merge(cx)) else {
            return;
        };
        dest_tab.update(cx, |dest, cx| {
            dest.absorb_merged_tab(extracted, target_pane, axis, before, window, cx);
        });
        let _ = self.tabs.remove(source_index);
        if let Some(new_dest) = self
            .tabs
            .iter()
            .position(|tab| tab.entity_id() == dest_tab_id)
        {
            self.select_tab(new_dest, window, cx);
        }
    }

    fn drop_on_tab_strip(
        &mut self,
        item: &drag_item::DragItem,
        target: Option<EntityId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if item.scope != cx.entity_id() || self.rename.is_some() {
            return;
        }
        match item.kind {
            drag_item::DragKind::Tab => {
                if Some(item.item) == target {
                    return;
                }
                let Some(from) = self
                    .tabs
                    .iter()
                    .position(|tab| tab.entity_id() == item.item)
                else {
                    return;
                };
                let target_index = match target {
                    Some(target) => {
                        let Some(index) = self.tabs.iter().position(|tab| tab.entity_id() == target)
                        else {
                            return;
                        };
                        index
                    }
                    None => self.tabs.len(),
                };
                let to = rmux_core::tabs::drop_index(from, target_index);
                let tab = self.tabs.remove(from);
                self.tabs.insert(to, tab);
                self.select_tab(to, window, cx);
            }
            drag_item::DragKind::Pane => {
                self.break_pane_to_new_tab(item.container, item.item, target, window, cx);
            }
            drag_item::DragKind::Workspace => {}
        }
    }

    fn start_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.add_tab(window, cx);
        self.close_palette(window, cx);
    }

    fn dismiss_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.palette_open {
            return;
        }
        self.palette_open = false;
        if let Some(origin) = self.palette_origin.take() {
            origin.focus(window, cx);
        } else {
            self.focus_terminal(window, cx);
        }
        cx.notify();
    }
    // Executing a command or changing the layout targets the current terminal.
    // Dismissal instead restores the field that opened the palette (e.g. Find).
    fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette_origin = None;
        self.palette_open = false;
        self.focus_terminal(window, cx);
        cx.notify();
    }
    fn focus_terminal(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.active().cloned() {
            tab.update(cx, |tab, cx| tab.focus(window, cx));
        } else {
            self.empty_focus.focus(window, cx);
        }
    }
    fn set_workspace_results(&mut self, workspaces: Vec<(EntityId, String, String)>, groups: Vec<(u64, String)>, group_context: (bool, usize), window: &Window, cx: &mut Context<Self>) {
        self.workspace_results = workspaces;
        self.group_results = groups;
        self.group_context = group_context;
        // Like the native palette, resolve bindings once from the originating
        // focus path, before later frames replace it with the palette input.
        self.result_hints = (0..COMMANDS.len() + self.workspace_results.len())
            .map(|index| self.result_hint(index, window, cx)).collect();
        self.search = self.ranked_palette_search();
        self.filter_shortcuts("");
        self.selected = 0;
        self.scroll.reset(self.search.matches.len());
        cx.notify();
    }
    fn result_hint(&self, index: usize, window: &Window, _cx: &App) -> Option<String> {
        let action: Box<dyn Action> = if let Some(command) = COMMANDS.get(index) {
            if let Some(action) = tab_actions::action(*command).or_else(|| terminal_actions::action(*command)).or_else(|| pane_actions::action(*command)).or_else(|| workspace_actions::action(*command)).or_else(|| find_presentation::action(*command)) { action } else { match command {
                CommandId::ToggleMissionControl => Box::new(ToggleMissionControl),
                CommandId::ToggleAgentDashboard => Box::new(ToggleAgentDashboard),
                CommandId::RenameTerminal => Box::new(RenameTerminal),
                CommandId::ToggleSidebar => Box::new(ToggleSidebar),
                CommandId::NewWorkspace => Box::new(NewWorkspace),
                CommandId::NewWorkspaceGroup => Box::new(NewWorkspaceGroup),
                CommandId::LastWorkspace => Box::new(LastWorkspace),
                CommandId::NextWorkspace => Box::new(NextWorkspace),
                CommandId::PreviousWorkspace => Box::new(PreviousWorkspace),
                _ => return None,
            } }
        } else {
            let position = index.checked_sub(COMMANDS.len())?;
            if position >= self.workspace_results.len() { return None; }
            let number = if position < 8 { position + 1 }
                else if position + 1 == self.workspace_results.len() { 9 }
                else { return None; };
            Box::new(SelectWorkspaceNumber { number })
        };
        let focus = self.palette_origin.as_ref()?;
        if self.shortcuts_only {
            shortcut_label::binding_aliases(action.as_ref(), focus, window, terminal_engine::is_mac())
        } else {
            shortcut_label::binding_hint(action.as_ref(), focus, window, terminal_engine::is_mac())
        }
    }
    fn result_title(&self, index: usize) -> &str {
        if let Some(command) = COMMANDS.get(index) { command.title() }
        else if index < COMMANDS.len() + self.workspace_results.len() { &self.workspace_results[index - COMMANDS.len()].1 }
        else { &self.group_results[index - COMMANDS.len() - self.workspace_results.len()].1 }
    }
    fn result_subtitle(&self, index: usize) -> Option<&str> {
        index.checked_sub(COMMANDS.len()).and_then(|index| self.workspace_results.get(index))
            .map(|(_, _, subtitle)| subtitle.as_str()).filter(|subtitle| !subtitle.is_empty())
    }
    fn ranked_palette_search(&self) -> palette_match::RankedSearch {
        let count = COMMANDS.len() + self.workspace_results.len() + self.group_results.len();
        palette_match::RankedSearch::with_details(
            (0..count).map(|index| self.result_title(index).to_lowercase()).collect(),
            (0..count).map(|index| self.result_subtitle(index).unwrap_or_default().to_lowercase()).collect(),
            (0..count).map(|index| self.result_hints.get(index).and_then(|hint| hint.as_deref())
                .map(shortcut_label::search_terms).unwrap_or_default()).collect())
    }
    fn result_height(&self, index: usize) -> f32 {
        palette_view::result_row_height(self.result_subtitle(index).is_some())
    }
    fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette_open { self.dismiss_palette(window, cx); return; }
        self.palette_origin = window.focused(cx);
        self.shortcuts_only = false;
        self.palette_open = true;
        self.input.update(cx, |input, _| input.placeholder = Some("Type a command or workspace name…"));
        cx.emit(PaletteRequest::Open);
        self.input.update(cx, |input, cx| { input.replace_draft("", cx); input.focus.focus(window, cx); });
        cx.notify();
    }

    fn filter_shortcuts(&mut self, query: &str) {
        if !self.shortcuts_only {
            let (grouped, selected) = self.group_context;
            self.search.update_filtered(query, |index| COMMANDS.get(index)
                .is_none_or(|command| workspace_actions::palette_available(*command, grouped, selected)));
            return;
        }
        let filter = shortcut_label::ShortcutQuery::new(query);
        let (grouped, selected) = self.group_context;
        self.search.update_filtered(query, |index| COMMANDS.get(index)
            .is_some_and(|command| workspace_actions::palette_available(*command, grouped, selected)) && self.result_hints.get(index)
            .and_then(|hint| hint.as_deref()).is_some_and(|hint| filter.matches(hint)));
        if query.trim().is_empty() { self.search.matches.sort_by_key(|index| COMMANDS[*index].title()); }
    }
    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(&index) = self.search.matches.get(self.selected) else { return; };
        if index >= COMMANDS.len() + self.workspace_results.len() {
            let Some((group, _)) = self.group_results.get(index - COMMANDS.len() - self.workspace_results.len()) else { return; };
            let action = MoveWorkspaceToGroup { group: *group };
            self.close_palette(window, cx);
            window.dispatch_action(Box::new(action), cx);
            return;
        }
        if index >= COMMANDS.len() {
            let Some((id, _, _)) = self.workspace_results.get(index - COMMANDS.len()) else { return; };
            let id = *id;
            self.close_palette(window, cx);
            cx.emit(PaletteRequest::SelectWorkspace(id));
            return;
        }
        let command = COMMANDS[index];
        if let Some(url) = command.help_url() {
            self.close_palette(window, cx);
            open_help_link(url, command.title());
            return;
        }
        if command == CommandId::ShowKeyboardShortcuts {
            self.shortcuts_only = true;
            self.result_hints = (0..COMMANDS.len() + self.workspace_results.len())
                .map(|index| self.result_hint(index, window, cx)).collect();
            self.search = self.ranked_palette_search();
            self.input.update(cx, |input, cx| {
                input.placeholder = Some("Search commands or keys, e.g. cmd shift…");
                input.replace_draft("", cx);
            });
            self.search.update("");
            self.filter_shortcuts("");
            self.selected = 0;
            self.scroll.reset(self.search.matches.len());
            cx.notify();
            return;
        }
        if matches!(
            command,
            CommandId::NewTab
                | CommandId::Split
                | CommandId::SplitBelow
                | CommandId::SplitLeft
                | CommandId::SplitAbove
        ) && self.tabs.is_empty()
        {
            self.start_terminal(window, cx);
            return;
        }
        if let Some(action) = (match command {
            CommandId::ToggleMissionControl => Some(Box::new(ToggleMissionControl) as Box<dyn Action>),
            CommandId::ToggleAgentDashboard => Some(Box::new(ToggleAgentDashboard) as Box<dyn Action>),
            CommandId::RenameTerminal => Some(Box::new(RenameTerminal) as Box<dyn Action>),
            _ => None,
        }).or_else(|| pane_actions::action(command))
            .or_else(|| workspace_actions::action(command))
            .or_else(|| find_presentation::action(command))
        {
            self.close_palette(window, cx);
            window.dispatch_action(action, cx);
        } else {
            self.execute(command, window, cx);
        }
    }
    fn execute(&mut self, command: CommandId, window: &mut Window, cx: &mut Context<Self>) {
        self.feedback = None;
        if let Some(action) =
            tab_actions::action(command).or_else(|| terminal_actions::action(command))
        {
            // Restore terminal focus before dispatching, just like the native
            // palette. Actions then use the same handlers as keyboard input.
            self.close_palette(window, cx);
            if command == CommandId::NewTab && self.tabs.is_empty() {
                self.start_terminal(window, cx);
            } else {
                window.dispatch_action(action, cx);
            }
            return;
        }
        if let Some(action) = pane_actions::action(command) {
            self.close_palette(window, cx);
            if self.tabs.is_empty() {
                if matches!(
                    command,
                    CommandId::Split
                        | CommandId::SplitBelow
                        | CommandId::SplitLeft
                        | CommandId::SplitAbove
                ) {
                    self.start_terminal(window, cx);
                }
            } else {
                window.dispatch_action(action, cx);
            }
            return;
        }
        match command {
            CommandId::ShowTabPicker => {
                self.close_palette(window, cx);
                self.show_picker(window, cx);
                return;
            }
            CommandId::ShowTerminalMenu => {
                self.close_palette(window, cx);
                window.dispatch_action(Box::new(ShowTerminalMenu), cx);
                return;
            }
            CommandId::ScrollToTop | CommandId::ScrollToBottom => {
                let scroll = if command == CommandId::ScrollToTop {
                    rmux_core::scroll::Scroll::Top
                } else {
                    rmux_core::scroll::Scroll::Bottom
                };
                if let Some(tab) = self.tabs.active().cloned() {
                    tab.update(cx, |tab, cx| tab.scroll(scroll, window, cx));
                }
            }
            command @ (CommandId::ToggleSidebar
            | CommandId::CloseWorkspace
            | CommandId::NewWorkspace
            | CommandId::NewWorkspaceGroup
            | CommandId::MoveWorkspaceUp
            | CommandId::MoveWorkspaceDown
            | CommandId::ToggleGroupPin
            | CommandId::RemoveWorkspaceFromGroup
            | CommandId::SetGroupAnchor
            | CommandId::GroupCurrentWorkspace
            | CommandId::GroupSelectedWorkspaces
            | CommandId::LastWorkspace
            | CommandId::NextWorkspace
            | CommandId::PreviousWorkspace
            | CommandId::UngroupWorkspaces) => {
                self.close_palette(window, cx);
                cx.emit(WorkspaceCommand(command));
                return;
            }
            _ => return,
        }
        self.close_palette(window, cx);
    }
}
impl tab_actions::TabCommandHost for InputProbe {
    fn select_tab_number(&mut self, number: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = number.checked_sub(1) {
            self.select_tab(index, window, cx);
        }
    }
    fn run_tab_command(&mut self, command: CommandId, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            CommandId::ShowTabMenu => {
                let bounds = self.tab_scroll.bounds();
                self.show_menu(
                    self.tabs.active_index(),
                    point(bounds.left(), bounds.bottom()),
                    window,
                    cx,
                );
            }
            CommandId::NewTab => self.add_tab(window, cx),
            CommandId::RenameTab => self.rename_tab(window, cx),
            CommandId::CloseOtherTabs => {
                self.close_tabs(rmux_core::tabs::CloseScope::Others, window, cx)
            }
            CommandId::CloseTabsToRight => {
                self.close_tabs(rmux_core::tabs::CloseScope::Right, window, cx)
            }
            CommandId::NextTab => self.cycle_tab(1, window, cx),
            CommandId::PreviousTab => self.cycle_tab(-1, window, cx),
            CommandId::MoveTabLeft => self.reorder_tab(-1, cx),
            CommandId::MoveTabRight => self.reorder_tab(1, cx),
            CommandId::ClosePane => {
                if let Some(tab) = self.tabs.active().cloned() {
                    tab.update(cx, |tab, cx| tab.close_active_pane(window, cx));
                }
            }
            _ => {}
        }
    }
}
impl Render for InputProbe {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = f32::from(window.viewport_size().height);
        let mac = terminal_engine::is_mac();
        let scope = cx.entity_id();
        let focused = self
            .tabs
            .active()
            .is_some_and(|tab| tab.read(cx).is_focused(window, cx));
        let control_focus = self
            .tabs
            .active()
            .and_then(|tab| tab.read(cx).active_terminal(Some(window), cx))
            .map(|t| t.read(cx).focus_handle().clone());
        let accepts_strip_drop = self.tabs.len() < 16 && self.rename.is_none();

        let body = if let Some(active_tab) = self.tabs.active().cloned() {
            active_tab.into_any_element()
        } else {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .track_focus(&self.empty_focus)
                .key_context("Terminal")
                .child(
                    div()
                        .id("restart-terminal")
                        .px_4()
                        .py_2()
                        .rounded_md()
                        .bg(rgb(0x303030))
                        .cursor_pointer()
                        .child("New Terminal")
                        .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                            if event.standard_click() {
                                this.start_terminal(window, cx);
                            }
                        })),
                )
                .into_any_element()
        };

        div()
            .font_family(FONT_FAMILY)
            .size_full()
            .bg(rgb(0x151517))
            .text_color(rgb(0xe2e3e7))
            .relative()
            .flex()
            .flex_col()
            .map(|root| tab_actions::bind(root, cx))
            .on_action(
                cx.listener(|this, _: &ShowTabPicker, window, cx| this.show_picker(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &CommandPalette, window, cx| this.open_palette(window, cx)),
            )
            .child(
                workspace_presentation::toolbar()
                    .child(workspace_presentation::sidebar_toggle(mac))
                    .child(workspace_presentation::title(
                        "workspace-title",
                        self.name.clone(),
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(0x9b9ba3))
                            .child("Sample sessions"),
                    )
                    .child(
                        div()
                            .id("open-commands")
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .text_size(px(13.))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(0x353535)))
                            .child("Commands")
                            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                                if !event.standard_click() {
                                    return;
                                }
                                this.open_palette(window, cx);
                            })),
                    ),
            )
            .when(!self.tabs.is_empty(), |root| {
                root.child(
                    tab_presentation::strip()
                        .child(
                            tab_presentation::tab_row("sample-tabs")
                                .overflow_x_scroll()
                                .track_scroll(&self.tab_scroll)
                                .can_drop(move |item, _, _| {
                                    item.downcast_ref::<drag_item::DragItem>().is_some_and(|item| {
                                        item.scope == scope
                                            && match item.kind {
                                                drag_item::DragKind::Tab => true,
                                                drag_item::DragKind::Pane => accepts_strip_drop,
                                                drag_item::DragKind::Workspace => false,
                                            }
                                    })
                                })
                                .on_drop(cx.listener(|this, item, window, cx| {
                                    this.drop_on_tab_strip(item, None, window, cx)
                                }))
                                .children(self.tabs.iter().enumerate().map(|(index, tab)| {
                                    let target = tab.entity_id();
                                    if index == self.tabs.active_index() && let Some(input) = &self.rename {
                                        return tab_presentation::editing_tab(("sample-tab", target), input.clone(), cx);
                                    }
                                    let title: SharedString = tab.read(cx).tab_title(cx).into();
                                    tab_presentation::tab(
                                        ("sample-tab", target),
                                        index == self.tabs.active_index(),
                                        focused,
                                        None,
                                    )
                                    .when(self.rename.is_none(), |chip| {
                                        chip.on_drag(
                                            drag_item::DragItem {
                                                kind: drag_item::DragKind::Tab,
                                                scope,
                                                container: scope,
                                                item: target,
                                                label: title.clone(),
                                            },
                                            |item, _, _, cx| drag_item::begin(item, cx),
                                        )
                                        .can_drop(move |item, _, _| {
                                            item.downcast_ref::<drag_item::DragItem>().is_some_and(
                                                |item| {
                                                    item.scope == scope
                                                        && match item.kind {
                                                            drag_item::DragKind::Tab => {
                                                                item.item != target
                                                            }
                                                            drag_item::DragKind::Pane => {
                                                                accepts_strip_drop
                                                            }
                                                            drag_item::DragKind::Workspace => false,
                                                        }
                                                },
                                            )
                                        })
                                        .drag_over(|style, _: &drag_item::DragItem, _, _| {
                                            style.bg(rgb(0x435a7b))
                                        })
                                        .on_drop(cx.listener(move |this, item, window, cx| {
                                            this.drop_on_tab_strip(item, Some(target), window, cx)
                                        }))
                                    })
                                    .child(tab_presentation::title(
                                        ("tab-title", target),
                                        title.clone(),
                                        title,
                                    ))
                                    .child(
                                        tab_presentation::close_button(("close-sample-tab", target))
                                            .on_click(cx.listener(
                                                move |this, event: &ClickEvent, window, cx| {
                                                    cx.stop_propagation();
                                                    if event.standard_click() {
                                                        if let Some(index) = this
                                                            .tabs
                                                            .iter()
                                                            .position(|tab| tab.entity_id() == target)
                                                        {
                                                            this.close_tab(index, window, cx);
                                                        }
                                                    }
                                                },
                                            )),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Middle,
                                        cx.listener(move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            if let Some(index) = this
                                                .tabs
                                                .iter()
                                                .position(|tab| tab.entity_id() == target)
                                            {
                                                this.close_tab(index, window, cx);
                                            }
                                        }),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(
                                            move |this, event: &MouseDownEvent, window, cx| {
                                                cx.stop_propagation();
                                                if let Some(index) = this
                                                    .tabs
                                                    .iter()
                                                    .position(|tab| tab.entity_id() == target)
                                                {
                                                    this.show_menu(
                                                        index,
                                                        event.position,
                                                        window,
                                                        cx,
                                                    );
                                                }
                                            },
                                        ),
                                    )
                                    .on_click(cx.listener(
                                        move |this, event: &ClickEvent, window, cx| {
                                            if !event.standard_click() {
                                                return;
                                            }
                                            let Some(index) = this
                                                .tabs
                                                .iter()
                                                .position(|tab| tab.entity_id() == target)
                                            else {
                                                return;
                                            };
                                            this.select_tab(index, window, cx);
                                            if matches!(event, ClickEvent::Mouse(mouse) if mouse.down.click_count == 2)
                                            {
                                                this.rename_tab(window, cx);
                                            }
                                        },
                                    ))
                                })),
                        )
                        .when(self.tabs.len() > 1, |strip| {
                            strip.child(
                                pane_presentation::action_control(
                                    "tab-picker",
                                    "Choose Terminal Tab",
                                    Box::new(ShowTabPicker),
                                    control_focus.clone(),
                                    mac,
                                )
                                .child(icons::icon("chevron-down"))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(
                                    |this, event: &ClickEvent, window, cx| {
                                        if event.standard_click() {
                                            this.show_picker(window, cx);
                                        }
                                    },
                                )),
                            )
                        })
                        .child(
                            pane_presentation::action_control(
                                "add-tab",
                                "New Terminal Tab",
                                Box::new(NewTab),
                                control_focus.clone(),
                                mac,
                            )
                            .child(icons::icon("plus"))
                            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                                if event.standard_click() {
                                    this.add_tab(window, cx);
                                }
                            })),
                        )
                        .children(
                            [
                                (
                                    "split-right",
                                    "Split Right",
                                    Box::new(Split) as Box<dyn Action>,
                                ),
                                (
                                    "split-down",
                                    "Split Below",
                                    Box::new(SplitBelow) as Box<dyn Action>,
                                ),
                                (
                                    "expand",
                                    "Toggle Pane Zoom",
                                    Box::new(TogglePaneZoom) as Box<dyn Action>,
                                ),
                            ]
                            .into_iter()
                            .map(|(icon, label, action)| {
                                pane_presentation::action_control(
                                    icon,
                                    label,
                                    action.boxed_clone(),
                                    control_focus.clone(),
                                    mac,
                                )
                                .child(icons::icon(icon))
                                .on_click(cx.listener(
                                    move |this, event: &ClickEvent, window, cx| {
                                        if !event.standard_click() {
                                            return;
                                        }
                                        this.focus_terminal(window, cx);
                                        window.dispatch_action(action.boxed_clone(), cx);
                                    },
                                ))
                            }),
                        ),
                )
            })
            .child(div().flex_1().min_h_0().relative().child(body))
            .when_some(self.picker.clone(), |root, picker| {
                root.child(self.picker_element(picker, cx))
            })
            .when_some(self.menu.clone(), |root, menu| {
                root.child(self.menu_element(menu, window, cx))
            })
            .when_some(self.feedback.clone().filter(|_| !self.palette_open), |root, message|
                root.child(div().flex_shrink_0().px_3().py_2().text_sm().text_color(rgb(0xf0b85b)).child(message)))
            .when(self.palette_open, |root| root.child(div().absolute().inset_0().bg(rgba(0x00000066))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.dismiss_palette(window, cx);
                }))
                .flex().items_start().justify_center().pt(px(palette_view::top_inset(height)))
                .child(palette_view::panel(height)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    if this.input.read(cx).is_composing() { return; }
                    let Some(key) = palette_view::navigation_key(&event.keystroke) else { return; };
                    cx.stop_propagation();
                    let next = if matches!(key, "pageup" | "pagedown") {
                        palette_view::paged_result(this.selected, this.search.matches.len(), key == "pageup",
                            f32::from(this.scroll.viewport_bounds().size.height), |row| this.result_height(this.search.matches[row]))
                    } else { palette_view::navigated_result(this.selected, this.search.matches.len(), key) };
                    if let Some(next) = next {
                        this.selected = next;
                        list_navigation::reveal(&this.scroll, next);
                        this.feedback = None; cx.notify(); cx.stop_propagation();
                    }
                }))
                .child(palette_view::header(if self.shortcuts_only { "Keyboard shortcuts · Current context" } else { "Search commands and workspaces" }, palette_view::close_button()
                    .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                        if event.standard_click() { this.dismiss_palette(window, cx); }
                        cx.stop_propagation();
                    }))))
                .child(palette_view::search(self.input.clone(), cx))
                .child({
                    let entity = cx.entity();
                    list(self.scroll.clone(), move |row, _window, cx| {
                        entity.update(cx, |this, cx| {
                            let index = this.search.matches[row];
                            palette_view::result(index, this.result_height(index), row == this.selected)
                                .child(div().flex_1().min_w_0().flex().flex_col()
                                .child(div().truncate().child({
                                    let title = this.result_title(index).to_owned();
                                    let matches = palette_match::fuzzy_highlights(&title, this.input.read(cx).value());
                                    StyledText::new(title).with_highlights(matches.into_iter().map(|range| (range,
                                        HighlightStyle { color: Some(rgb_to_hsla(rgb(0xffffff))), background_color: Some(rgb_to_hsla(rgb(0x41638c))), ..Default::default() })))
                                }))
                                .when_some(this.result_subtitle(index), |column, subtitle| column.child(
                                    div().truncate().text_xs().line_height(px(16.)).text_color(rgb(0xa0a0a0)).child(
                                        StyledText::new(subtitle.to_owned()).with_highlights(
                                            palette_match::highlights(subtitle, this.input.read(cx).value()).into_iter().map(|range| (range,
                                                HighlightStyle { color: Some(rgb_to_hsla(rgb(0xffffff))), background_color: Some(rgb_to_hsla(rgb(0x41638c))), ..Default::default() })))))))
                                .when_some(this.result_hints.get(index).cloned().flatten(), |row, hint| row.child(
                                    crate::keycap::cap(hint).max_w(relative(0.4))))
                                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                                    if event.standard_click() { this.selected = row; this.choose(window, cx); }
                                })).into_any_element()
                        })
                    }).with_sizing_behavior(ListSizingBehavior::Auto).w_full().min_h_0()
                        .h(px(self.search.matches.iter().map(|index| self.result_height(*index)).sum::<f32>().min(320.)))
                })
                .when(self.search.matches.is_empty(), |panel| panel.child(palette_view::empty_state(if self.shortcuts_only { "No matching bound commands" } else { "No matching commands or workspaces" })))
                .child(palette_view::footer().justify_between().child(if let Some(feedback) = self.feedback.clone() {
                    div().child(feedback).into_any_element()
                } else { palette_view::navigation_hints().into_any_element() })
                    .when(self.feedback.is_none(), |footer| footer.child(palette_view::result_position(self.selected, self.search.matches.len())))))))
    }
}
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    #[cfg(target_family = "wasm")]
    gpui_platform::web_init();
    gpui_platform::application().with_assets(icons::Assets).run(|cx| {
        cx.set_global(fonts::Fonts::default());
        cx.text_system().add_fonts(vec![
            std::borrow::Cow::Borrowed(include_bytes!("../assets/Inter-Regular.ttf").as_slice()),
            std::borrow::Cow::Borrowed(include_bytes!("../assets/FiraMono-Medium.ttf").as_slice()),
        ]).expect("bundled UI and terminal fonts");
        let mac = terminal_engine::is_mac();
        if mac {
            cx.bind_keys([
                KeyBinding::new("cmd-left", MoveToLineStart, Some("Terminal")),
                KeyBinding::new("cmd-right", MoveToLineEnd, Some("Terminal")),
                KeyBinding::new("cmd-backspace", DeleteToLineStart, Some("Terminal")),
            ]);
        }
        cx.bind_keys(workspace_shortcuts::bindings(mac));
        // Leave Cmd+R to the browser. The palette and context menus work on all platforms.
        cx.bind_keys([
            KeyBinding::new(if mac {"cmd-shift-m"} else {"ctrl-alt-o"}, ToggleMissionControl,None),
            KeyBinding::new(if mac {"cmd-shift-a"} else {"ctrl-alt-a"}, ToggleAgentDashboard,None),
        ]);
        if mac {
            cx.bind_keys([KeyBinding::new("cmd-alt-r", RenameTerminal, Some("Terminal"))]);
        } else {
            cx.bind_keys([
                KeyBinding::new("ctrl-f2", RenameTab, Some("Terminal")),
                KeyBinding::new("ctrl-shift-f2", RenameTerminal, Some("Terminal")),
            ]);
        }
        cx.bind_keys(find_presentation::bindings(mac));
        cx.bind_keys(pane_shortcuts::tab_numbers(mac));
        cx.bind_keys(pane_shortcuts::pane_numbers(mac));
        cx.bind_keys(pane_shortcuts::directions(mac));
        cx.bind_keys(pane_shortcuts::splits(mac));
        cx.bind_keys(pane_shortcuts::tab_reordering());
        cx.bind_keys([
            KeyBinding::new(if mac { "cmd-=" } else { "ctrl-=" }, IncreaseFontSize, Some("Terminal")),
            KeyBinding::new(if mac { "cmd--" } else { "ctrl--" }, DecreaseFontSize, Some("Terminal")),
            KeyBinding::new(if mac { "cmd-0" } else { "ctrl-0" }, ResetFontSize, Some("Terminal")),
            KeyBinding::new(if mac { "cmd-c" } else { "ctrl-shift-c" }, CopySelection, Some("Terminal")),
            KeyBinding::new("ctrl-tab", NextPane, Some("Terminal")),
            KeyBinding::new("ctrl-shift-tab", PreviousPane, Some("Terminal")),
        ]);
        if mac {
            cx.bind_keys(pane_shortcuts::brackets());
            cx.bind_keys(pane_shortcuts::tabs());
            cx.bind_keys([
                KeyBinding::new("cmd-shift-{", PreviousTab, Some("Terminal")),
                KeyBinding::new("cmd-shift-}", NextTab, Some("Terminal")),
            ]);
        } else {
            cx.bind_keys([
                KeyBinding::new("ctrl-pageup", PreviousTab, Some("Terminal")),
                KeyBinding::new("ctrl-pagedown", NextTab, Some("Terminal")),
                KeyBinding::new("ctrl-y", EditorRedo, Some("TextInput")),
            ]);
        }
        cx.bind_keys([
            KeyBinding::new(if mac { "cmd-p" } else { "ctrl-shift-p" }, CommandPalette, None),
            KeyBinding::new(if mac { "cmd-a" } else { "ctrl-shift-a" }, EditorSelectAll, Some("Terminal")),
            KeyBinding::new(if mac { "cmd-shift-r" } else { "ctrl-shift-r" }, RenameWorkspace, None),
            KeyBinding::new("shift-f10", ShowTabMenu, Some("Terminal")),
            KeyBinding::new(if mac { "cmd-t" } else { "ctrl-shift-t" }, NewTab, Some("Terminal")),
            KeyBinding::new(if mac { "cmd-w" } else { "ctrl-shift-w" }, ClosePane, Some("Terminal")),
            KeyBinding::new(if mac { "cmd-a" } else { "ctrl-a" }, EditorSelectAll, Some("TextInput")),
            KeyBinding::new(if mac { "cmd-z" } else { "ctrl-z" }, EditorUndo, Some("TextInput")),
            KeyBinding::new(if mac { "cmd-shift-z" } else { "ctrl-shift-z" }, EditorRedo, Some("TextInput")),
            KeyBinding::new(if mac { "cmd-v" } else { "ctrl-v" }, Paste, Some("TextInput")),
            KeyBinding::new(if mac { "cmd-c" } else { "ctrl-c" }, CopySelection, Some("TextInput")),
            KeyBinding::new(if mac { "cmd-x" } else { "ctrl-x" }, EditorCut, Some("TextInput")),
        ]);
        cx.open_window(WindowOptions::default(), |window, cx| cx.new(|cx| browser_host::BrowserHost::new(window, cx))).expect("open probe window");
    });
}

#[path = "../../../crates/rmux-desktop/src/row_cache.rs"]
mod row_cache;
#[path = "../../../crates/rmux-desktop/src/cell_metrics.rs"]
mod cell_metrics;
mod row_host;
mod terminal_sample;

mod terminal_engine;
#[path = "../../../crates/rmux-desktop/src/cursor_view.rs"]
mod cursor_view;

#[path = "../../../crates/rmux-desktop/src/pane_shortcuts.rs"]
mod pane_shortcuts;

#[path = "../../../crates/rmux-desktop/src/tab_presentation.rs"]
mod tab_presentation;
mod sample_pane;

mod key_adapter;

#[path = "../../../crates/rmux-desktop/src/chrome_style.rs"]
mod chrome_style;
#[path = "../../../crates/rmux-desktop/src/sidebar_presentation.rs"]
mod sidebar_presentation;
#[path = "../../../crates/rmux-desktop/src/metadata_presets.rs"]
mod metadata_presets;
#[path = "../../../crates/rmux-desktop/src/workspace_menu_view.rs"]
mod workspace_menu_view;
#[path = "../../../crates/rmux-desktop/src/drag_item.rs"]
mod drag_item;
#[path = "../../../crates/rmux-desktop/src/sidebar_interaction.rs"]
mod sidebar_interaction;
#[path = "../../../crates/rmux-desktop/src/workspace_presentation.rs"]
mod workspace_presentation;
mod browser_host;

#[path = "../../../crates/rmux-desktop/src/workspace_shortcuts.rs"]
mod workspace_shortcuts;

#[path = "../../../crates/rmux-desktop/src/list_navigation.rs"]
mod list_navigation;

#[path = "../../../crates/rmux-desktop/src/split_interaction.rs"]
mod split_interaction;

#[path = "../../../crates/rmux-desktop/src/keycap.rs"]
mod keycap;
#[path = "../../../crates/rmux-desktop/src/shortcut_label.rs"]
mod shortcut_label;

#[path = "../../../crates/rmux-desktop/src/pane_presentation.rs"]
mod pane_presentation;
#[path = "../../../crates/rmux-desktop/src/icons.rs"]
mod icons;
