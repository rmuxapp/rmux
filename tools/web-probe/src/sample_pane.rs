//! Outer tab inside a browser demo workspace: owns a split tree of individual
//! sample terminals. Splits never contain nested tab bars.
use gpui::{prelude::*, *};
use rmux_core::{
    commands::CommandId,
    layout::{Axis, Direction, PaneTree},
};
use std::collections::HashMap;
use crate::{drag_item, split_interaction, split_presentation, terminal_sample::TerminalSample};

pub(crate) struct TabEmpty;
impl EventEmitter<TabEmpty> for SamplePane {}

pub(crate) struct BreakPaneToNewTab {
    pub terminal: EntityId,
}
impl EventEmitter<BreakPaneToNewTab> for SamplePane {}

pub(crate) struct BreakOuterTab {
    pub axis: Axis,
    pub before: bool,
}
impl EventEmitter<BreakOuterTab> for SamplePane {}

pub(crate) struct MergeTabIntoPane {
    pub source_tab: EntityId,
    pub target_pane: EntityId,
    pub axis: Axis,
    pub before: bool,
}
impl EventEmitter<MergeTabIntoPane> for SamplePane {}

pub(crate) struct TerminalTransfer {
    pub terminal: Entity<TerminalSample>,
    pub label: String,
}

pub(crate) struct MergedTabPayload {
    subtree: PaneTree<Entity<TerminalSample>>,
    terminals: Vec<Entity<TerminalSample>>,
    labels: HashMap<EntityId, String>,
    next_number: usize,
    incoming_focus: Option<EntityId>,
}

pub(crate) enum WorkspaceDropTransfer {
    Tab(Entity<SamplePane>),
    Pane(TerminalTransfer),
}

pub(crate) struct SamplePane {
    pub scope: Option<EntityId>,
    editor: Option<(EntityId, Entity<crate::text_field::TextField>)>,
    pub custom_title: Option<String>,
    pub pane_state: rmux_core::pane_commands::State<Entity<TerminalSample>, EntityId>,
    pub split_drag: Option<split_interaction::SplitDrag>,
    rendered_zoom: Option<EntityId>,
    pub terminals: Vec<Entity<TerminalSample>>,
    pub labels: HashMap<EntityId, String>,
    pub next_number: usize,
    last_terminal: Option<EntityId>,
    drop_hint: Option<(EntityId, drag_item::TabDropZone)>,
    pub feedback: Option<String>,
}

impl split_interaction::SplitHost for SamplePane {
    type Pane = Entity<TerminalSample>;
    fn split_state(
        &mut self,
    ) -> (
        &mut Option<PaneTree<Entity<TerminalSample>>>,
        &mut Option<split_interaction::SplitDrag>,
    ) {
        (&mut self.pane_state.layout, &mut self.split_drag)
    }
}

impl SamplePane {
    pub fn new(
        font_size: f32,
        directory: String,
        label: String,
        next_number: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let terminal = cx.new(|cx| TerminalSample::new(font_size, directory, window, cx));
        Self::from_terminal(terminal, label, next_number, cx)
    }

    pub fn from_terminal(
        terminal: Entity<TerminalSample>,
        label: String,
        next_number: usize,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&terminal, |_, _, cx| cx.notify()).detach();
        let id = terminal.entity_id();
        let labels = [(id, label)].into_iter().collect();
        Self {
            scope: None,
            editor: None,
            custom_title: None,
            pane_state: rmux_core::pane_commands::State {
                layout: Some(PaneTree::Pane(terminal.clone())),
                ..Default::default()
            },
            split_drag: None,
            rendered_zoom: None,
            terminals: vec![terminal],
            labels,
            next_number,
            last_terminal: Some(id),
            drop_hint: None,
            feedback: None,
        }
    }

    fn sync_terminals(&mut self) {
        self.terminals = self
            .pane_state
            .layout
            .as_ref()
            .map(PaneTree::panes)
            .unwrap_or_default();
        if let Some(zoomed) = self.pane_state.zoomed {
            if !self.terminals.iter().any(|t| t.entity_id() == zoomed) {
                self.pane_state.zoomed = None;
            }
        }
        if let Some(last) = self.last_terminal {
            if !self.terminals.iter().any(|t| t.entity_id() == last) {
                self.last_terminal = self.terminals.first().map(Entity::entity_id);
            }
        } else {
            self.last_terminal = self.terminals.first().map(Entity::entity_id);
        }
    }

    pub fn pane_count(&self) -> usize {
        self.terminals.len()
    }

    pub fn focused_index(&self, window: &Window, cx: &App) -> Option<usize> {
        self.terminals
            .iter()
            .position(|terminal| terminal.read(cx).is_focused(window))
    }

    pub fn active_index(&self) -> usize {
        self.last_terminal
            .and_then(|id| self.terminals.iter().position(|t| t.entity_id() == id))
            .unwrap_or(0)
    }

    pub fn active_terminal(&self, window: Option<&Window>, cx: &App) -> Option<&Entity<TerminalSample>> {
        if let Some(window) = window {
            if let Some(index) = self.focused_index(window, cx) {
                return self.terminals.get(index);
            }
        }
        self.terminals.get(self.active_index())
    }

    pub fn tab_title(&self, cx: &App) -> String {
        if let Some(custom) = &self.custom_title {
            return custom.clone();
        }
        if let Some(terminal) = self.terminals.get(self.active_index()) {
            if let Some(custom) = &terminal.read(cx).custom_title {
                return custom.clone();
            }
            if let Some(label) = self.labels.get(&terminal.entity_id()) {
                return label.clone();
            }
        }
        "Terminal".into()
    }

    fn rename_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(terminal) = self.active_terminal(Some(window),cx) else { return };
        let id = terminal.entity_id();
        let title = terminal.read(cx).custom_title.clone().unwrap_or_default();
        let input=cx.new(|cx|crate::text_field::TextField::title(&title,window,cx));
        cx.subscribe_in(&input,window,move |this,source,event:&crate::text_field::EditEvent,w,cx|{
            if !this.editor.as_ref().is_some_and(|(_,e)|e==source){return;}
            match event {
                crate::text_field::EditEvent::Submitted{text,..}=>{
                    if rmux_core::tabs::custom_title_length(text)>rmux_core::tabs::CUSTOM_TITLE_LIMIT{return;}
                    if let Some(t)=this.terminals.iter().find(|t|t.entity_id()==id){
                        t.update(cx,|t,cx|{t.custom_title=rmux_core::tabs::custom_title(text);cx.notify();});
                    }
                }
                crate::text_field::EditEvent::Changed(_)=>{cx.notify();return;}
                crate::text_field::EditEvent::Cancelled=>{}
            }
            this.editor=None;
            if source.read(cx).focus.is_focused(w){this.focus_terminal(id,w,cx);}
            cx.notify();
        }).detach();
        input.read(cx).focus.clone().focus(window,cx);
        self.editor=Some((id,input));
        cx.notify();
    }
    pub fn pane_title(&self, id: EntityId, cx: &App) -> String {
        self.terminals
            .iter()
            .find(|t| t.entity_id() == id)
            .and_then(|t| t.read(cx).custom_title.clone())
            .or_else(|| self.labels.get(&id).cloned())
            .unwrap_or_else(|| "Terminal".into())
    }

    pub fn active_directory(&self, cx: &App) -> Option<String> {
        self.terminals
            .get(self.active_index())
            .map(|terminal| terminal.read(cx).directory().to_owned())
    }

    pub fn active_font_size(&self, cx: &App) -> f32 {
        self.terminals
            .get(self.active_index())
            .map_or(14., |terminal| terminal.read(cx).font_size)
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focused_index(window, cx).is_some()
    }

    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(terminal) = self.terminals.get(self.active_index()).cloned() {
            let id = terminal.entity_id();
            self.last_terminal = Some(id);
            self.pane_state.focus_changed(id);
            terminal.update(cx, |terminal, cx| terminal.focus(window, cx));
        }
    }

    pub fn focus_terminal(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(terminal) = self.terminals.iter().find(|t| t.entity_id() == id).cloned() else {
            return;
        };
        if self.pane_state.zoomed.is_some_and(|zoomed| zoomed != id) {
            self.pane_state.zoomed = Some(id);
        }
        self.last_terminal = Some(id);
        self.pane_state.focus_changed(id);
        terminal.update(cx, |terminal, cx| terminal.focus(window, cx));
        cx.notify();
    }

    pub fn scroll(&self, scroll: rmux_core::scroll::Scroll, window: &Window, cx: &mut App) {
        if let Some(terminal) = self.active_terminal(Some(window), cx).cloned() {
            terminal.update(cx, |terminal, cx| terminal.scroll(scroll, cx));
        }
    }

    pub fn release_render_caches(&mut self, cx: &mut Context<Self>) {
        for terminal in &self.terminals {
            terminal.update(cx, |terminal, cx| terminal.release_render_cache(cx));
        }
    }

    pub fn contains_transferable_pane(&self, id: EntityId) -> bool {
        self.terminals.iter().any(|t| t.entity_id() == id)
    }

    pub fn take_pane(&mut self, id: EntityId, cx: &mut Context<Self>) -> Option<TerminalTransfer> {
        let terminal = self.terminals.iter().find(|t| t.entity_id() == id)?.clone();
        let next = self.pane_state.layout.as_ref().and_then(|tree| {
            let current = self
                .last_terminal
                .and_then(|cur| self.terminals.iter().find(|t| t.entity_id() == cur));
            rmux_core::pane_commands::focus_after_close(tree, &terminal, current)
                .map(|t| t.entity_id())
        });
        self.pane_state.remove(&terminal);
        terminal.update(cx, |t, cx| t.release_render_cache(cx));
        let label = self
            .labels
            .remove(&id)
            .unwrap_or_else(|| "Terminal".into());
        self.split_drag = None;
        self.drop_hint = None;
        self.last_terminal = next;
        self.sync_terminals();
        if let Some(next) = self.last_terminal {
            self.pane_state.focus_changed(next);
        }
        cx.notify();
        Some(TerminalTransfer { terminal, label })
    }

    pub fn can_merge_tab(&self, source: &SamplePane, target_pane: Option<EntityId>) -> bool {
        if self.terminals.len() + source.terminals.len() > 16 {
            return false;
        }
        let Some(tree) = &self.pane_state.layout else {
            return false;
        };
        let Some(sub) = &source.pane_state.layout else {
            return false;
        };
        let Some(target_id) = target_pane
            .or(self.last_terminal)
            .or_else(|| self.terminals.first().map(Entity::entity_id))
        else {
            return false;
        };
        let Some(target) = self.terminals.iter().find(|t| t.entity_id() == target_id) else {
            return false;
        };
        tree.can_split_with_subtree(target, sub)
    }

    pub fn extract_for_merge(&mut self, cx: &mut Context<Self>) -> Option<MergedTabPayload> {
        let subtree = self.pane_state.layout.take()?;
        let incoming_focus = self
            .last_terminal
            .or_else(|| self.terminals.first().map(Entity::entity_id));
        let terminals: Vec<_> = self.terminals.drain(..).collect();
        for terminal in &terminals {
            terminal.update(cx, |t, cx| t.release_render_cache(cx));
        }
        let labels = std::mem::take(&mut self.labels);
        Some(MergedTabPayload {
            subtree,
            terminals,
            labels,
            next_number: self.next_number,
            incoming_focus,
        })
    }

    pub fn absorb_merged_tab(
        &mut self,
        payload: MergedTabPayload,
        target_pane: Option<EntityId>,
        axis: Axis,
        before: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target_id) = target_pane
            .or(self.last_terminal)
            .or_else(|| self.terminals.first().map(Entity::entity_id))
        else {
            return;
        };
        let Some(target) = self
            .terminals
            .iter()
            .find(|t| t.entity_id() == target_id)
            .cloned()
        else {
            return;
        };
        for terminal in &payload.terminals {
            cx.observe(terminal, |_, _, cx| cx.notify()).detach();
        }
        self.labels.extend(payload.labels);
        self.next_number = self.next_number.max(payload.next_number);
        if let Some(tree) = &mut self.pane_state.layout {
            let _ = tree.split_subtree_positioned(&target, payload.subtree, axis, before);
        }
        self.pane_state.zoomed = None;
        self.split_drag = None;
        self.drop_hint = None;
        self.sync_terminals();
        if let Some(focus_id) = payload.incoming_focus {
            self.focus_terminal(focus_id, window, cx);
        } else {
            self.focus(window, cx);
        }
        cx.notify();
    }

    pub fn add_split(
        &mut self,
        axis: Axis,
        before: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.feedback = None;
        if self.terminals.len() >= 16 {
            self.feedback = Some("Demo limit: 16 split panes per tab".into());
            cx.notify();
            return;
        }
        let anchor_index = self
            .focused_index(window, cx)
            .unwrap_or_else(|| self.active_index());
        let anchor = self.terminals.get(anchor_index).cloned();
        let font_size = anchor.as_ref().map_or(14., |t| t.read(cx).font_size);
        let directory = anchor
            .as_ref()
            .map(|t| t.read(cx).directory().to_owned())
            .unwrap_or_else(|| "/home/demo".into());
        if let (Some(tree), Some(anchor_ref)) = (&self.pane_state.layout, anchor.as_ref()) {
            if !tree.can_split(anchor_ref) {
                self.feedback = Some("Cannot add another split at this nesting depth.".into());
                cx.notify();
                return;
            }
        }
        let terminal = cx.new(|cx| TerminalSample::new(font_size, directory, window, cx));
        let id = terminal.entity_id();
        if self
            .pane_state
            .insert(anchor.as_ref(), terminal.clone(), axis, before)
            .is_none()
        {
            self.feedback = Some("Cannot add another split at this nesting depth.".into());
            cx.notify();
            return;
        }
        cx.observe(&terminal, |_, _, cx| cx.notify()).detach();
        self.labels
            .insert(id, format!("Terminal {}", self.next_number));
        self.next_number += 1;
        self.pane_state.zoomed = None;
        self.split_drag = None;
        self.sync_terminals();
        self.focus_terminal(id, window, cx);
    }

    pub fn close_active_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let index = self
            .focused_index(window, cx)
            .unwrap_or_else(|| self.active_index());
        if let Some(id) = self.terminals.get(index).map(Entity::entity_id) {
            self.close_pane_by_id(id, window, cx);
        }
    }

    pub fn close_pane_by_id(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(terminal) = self.terminals.iter().find(|t| t.entity_id() == id).cloned() else {
            return;
        };
        let was_focused = terminal.read(cx).is_focused(window);
        let current = self
            .focused_index(window, cx)
            .map(|i| &self.terminals[i])
            .or_else(|| self.terminals.get(self.active_index()));
        let next = self
            .pane_state
            .layout
            .as_ref()
            .and_then(|tree| rmux_core::pane_commands::focus_after_close(tree, &terminal, current))
            .map(|t| t.entity_id());
        self.pane_state.remove(&terminal);
        self.labels.remove(&id);
        self.split_drag = None;
        self.drop_hint = None;
        self.last_terminal = next;
        self.sync_terminals();
        if self.terminals.is_empty() {
            cx.emit(TabEmpty);
        } else if let Some(next_id) = next {
            if was_focused {
                self.focus_terminal(next_id, window, cx);
            } else {
                self.pane_state.focus_changed(next_id);
            }
        }
        cx.notify();
    }

    fn toggle_zoom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self
            .focused_index(window, cx)
            .or_else(|| (!self.terminals.is_empty()).then(|| self.active_index()))
            .and_then(|index| self.terminals.get(index).map(Entity::entity_id));
        self.pane_state.toggle_zoom(target);
        self.split_drag = None;
        cx.notify();
    }

    fn cycle_pane(&mut self, direction: isize, window: &mut Window, cx: &mut Context<Self>) {
        let current = self
            .focused_index(window, cx)
            .or_else(|| (!self.terminals.is_empty()).then(|| self.active_index()))
            .and_then(|i| self.terminals.get(i));
        if let Some(next) = self
            .pane_state
            .layout
            .as_ref()
            .and_then(|tree| rmux_core::pane_commands::cycle(tree, current, direction))
            .map(|t| t.entity_id())
        {
            self.focus_terminal(next, window, cx);
        }
    }

    fn focus_direction(
        &mut self,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(current) = self
            .focused_index(window, cx)
            .or_else(|| (!self.terminals.is_empty()).then(|| self.active_index()))
            .and_then(|i| self.terminals.get(i))
        else {
            return;
        };
        if let Some(next) = self
            .pane_state
            .layout
            .as_ref()
            .and_then(|tree| tree.neighbor(current, direction))
            .map(|t| t.entity_id())
        {
            self.focus_terminal(next, window, cx);
        }
    }

    fn move_split_within_tab(
        &mut self,
        source_id: EntityId,
        target_id: EntityId,
        zone: drag_item::TabDropZone,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if source_id == target_id {
            return;
        }
        let Some(source) = self.terminals.iter().find(|t| t.entity_id() == source_id).cloned()
        else {
            return;
        };
        let Some(target) = self.terminals.iter().find(|t| t.entity_id() == target_id).cloned()
        else {
            return;
        };
        if zone == drag_item::TabDropZone::Center {
            if let Some(tree) = &mut self.pane_state.layout {
                if tree.swap(&source, &target) {
                    self.split_drag = None;
                    self.sync_terminals();
                    self.focus_terminal(source_id, window, cx);
                }
            }
            return;
        }
        let (axis, before) = match zone {
            drag_item::TabDropZone::Left => (Axis::Columns, true),
            drag_item::TabDropZone::Right => (Axis::Columns, false),
            drag_item::TabDropZone::Top => (Axis::Rows, true),
            drag_item::TabDropZone::Bottom => (Axis::Rows, false),
            drag_item::TabDropZone::Center => return,
        };
        let Some(mut probe) = self
            .pane_state
            .layout
            .clone()
            .and_then(|tree| tree.remove(&source))
        else {
            return;
        };
        if !probe.can_split(&target) {
            self.feedback = Some("Cannot move split to that nesting depth.".into());
            cx.notify();
            return;
        }
        let _ = probe.split_positioned(&target, source, axis, before);
        self.pane_state.layout = Some(probe);
        self.pane_state.zoomed = None;
        self.split_drag = None;
        self.sync_terminals();
        self.focus_terminal(source_id, window, cx);
    }

    fn pane_drop_zones(
        &self,
        target_pane: EntityId,
        active_drag: (drag_item::DragKind, EntityId, EntityId),
        current_hint: Option<drag_item::TabDropZone>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let scope = self.scope?;
        let (kind, source_container, source_item) = active_drag;
        let (edges, center) = match kind {
            drag_item::DragKind::Pane => {
                if source_container != cx.entity_id() || source_item == target_pane {
                    return None;
                }
                (self.terminals.len() >= 2, self.terminals.len() >= 2)
            }
            drag_item::DragKind::Tab => {
                if source_item == cx.entity_id() {
                    return None;
                }
                let can_split = self
                    .pane_state
                    .layout
                    .as_ref()
                    .zip(self.terminals.iter().find(|t| t.entity_id() == target_pane))
                    .is_some_and(|(tree, pane)| tree.can_split(pane));
                (can_split && self.terminals.len() < 16, false)
            }
            drag_item::DragKind::Workspace => return None,
        };
        if !edges && !center {
            return None;
        }
        Some(
            div()
                .id(("pane-drop-zone", target_pane))
                .absolute()
                .inset_0()
                .on_drag_move(cx.listener(
                    move |this, event: &DragMoveEvent<drag_item::DragItem>, _, cx| {
                        let item = event.drag(cx);
                        if Some(item.scope) != this.scope
                            || item.kind != kind
                            || item.container != source_container
                            || item.item != source_item
                        {
                            if this.drop_hint.is_some_and(|(pane, _)| pane == target_pane) {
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
                    if Some(item.scope) != this.scope {
                        return;
                    }
                    match item.kind {
                        drag_item::DragKind::Pane if item.container == cx.entity_id() => {
                            this.move_split_within_tab(item.item, target_pane, zone, window, cx);
                        }
                        drag_item::DragKind::Tab if item.item != cx.entity_id() => {
                            let (axis, before) = match zone {
                                drag_item::TabDropZone::Left => (Axis::Columns, true),
                                drag_item::TabDropZone::Right => (Axis::Columns, false),
                                drag_item::TabDropZone::Top => (Axis::Rows, true),
                                drag_item::TabDropZone::Bottom => (Axis::Rows, false),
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
                            .bg(rgba(0x4a90e22e)),
                    )
                })
                .into_any_element(),
        )
    }

    fn render_pane_leaf(
        &self,
        terminal: &Entity<TerminalSample>,
        show_header: bool,
        focused_pane: Option<EntityId>,
        active_drag: Option<(drag_item::DragKind, EntityId, EntityId)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = terminal.entity_id();
        let is_focused = focused_pane == Some(id);
        let current_hint = self
            .drop_hint
            .filter(|(pane, _)| *pane == id)
            .map(|(_, zone)| zone);
        let drop_overlay =
            active_drag.and_then(|drag| self.pane_drop_zones(id, drag, current_hint, cx));

        let header = show_header.then(|| {
            if let Some((target,input))=&self.editor && *target==id {
                return div().id(("edit-header",id)).w_full().flex_shrink_0().cursor_text()
                    .child(crate::tab_presentation::rename_editor(input.clone(),cx));
            }
            let container = cx.entity_id();
            let scope = self.scope.unwrap_or(container);
            let title: SharedString = self.pane_title(id, cx).into();
            let tooltip_title = title.clone();
            let drag_label = title.clone();
            let menu_terminal = terminal.clone();
            let right_click_terminal = terminal.clone();

            crate::pane_presentation::split_header(("split-header", id), is_focused)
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
                            terminal.show_menu(event.position, window, cx);
                        });
                    }),
                )
                .child(
                    crate::tab_presentation::title_frame(("pane-title", id))
                        .tooltip(move |_, cx| {
                            cx.new(|_| crate::control_hint::ControlHint(tooltip_title.clone()))
                                .into()
                        })
                        .child(crate::tab_presentation::tail_text(title)),
                )
                .child(
                    crate::pane_presentation::split_header_button(
                        ("pane-menu", id),
                        "Terminal Actions",
                    )
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        if !event.standard_click() {
                            return;
                        }
                        let pos = event.position();
                        this.focus_terminal(id, window, cx);
                        menu_terminal.update(cx, |terminal, cx| {
                            terminal.show_menu(pos, window, cx);
                        });
                    }))
                    .child("⋯"),
                )
                .child(
                    crate::pane_presentation::split_header_button(("close-pane", id), "Close Split")
                        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            if event.standard_click() {
                                this.close_pane_by_id(id, window, cx);
                            }
                        }))
                        .child(crate::icons::icon("close")),
                )
        });

        split_presentation::leaf(("pane", id))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, _cx| {
                    this.last_terminal = Some(id);
                    this.pane_state.focus_changed(id);
                }),
            )
            .child(
                crate::pane_presentation::frame(false, false)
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

impl crate::pane_actions::PaneCommandHost for SamplePane {
    fn select_pane_command(&mut self, number: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = number
            .checked_sub(1)
            .and_then(|index| self.pane_state.layout.as_ref()?.pane_at(index))
            .map(Entity::entity_id)
        else {
            return;
        };
        self.focus_terminal(target, window, cx);
    }

    fn run_pane_command(&mut self, command: CommandId, window: &mut Window, cx: &mut Context<Self>) {
        self.split_drag = None;
        self.feedback = None;
        let active_pane = self
            .focused_index(window, cx)
            .or_else(|| (!self.terminals.is_empty()).then(|| self.active_index()))
            .and_then(|i| self.terminals.get(i).cloned());
        match command {
            CommandId::Split => self.add_split(Axis::Columns, false, window, cx),
            CommandId::SplitBelow => self.add_split(Axis::Rows, false, window, cx),
            CommandId::SplitLeft => self.add_split(Axis::Columns, true, window, cx),
            CommandId::SplitAbove => self.add_split(Axis::Rows, true, window, cx),
            CommandId::TogglePaneZoom => self.toggle_zoom(window, cx),
            CommandId::EqualizePanes => {
                self.pane_state.equalize();
                cx.notify();
            }
            CommandId::MovePaneToNewTab => {
                if self.terminals.len() < 2 {
                    self.feedback = Some("This tab only has one terminal.".into());
                    cx.notify();
                    return;
                }
                if let Some(pane) = active_pane {
                    cx.emit(BreakPaneToNewTab {
                        terminal: pane.entity_id(),
                    });
                }
            }
            command @ (CommandId::BreakTabRight
            | CommandId::BreakTabBelow
            | CommandId::BreakTabLeft
            | CommandId::BreakTabAbove) => {
                let axis = if matches!(command, CommandId::BreakTabRight | CommandId::BreakTabLeft)
                {
                    Axis::Columns
                } else {
                    Axis::Rows
                };
                let before =
                    matches!(command, CommandId::BreakTabLeft | CommandId::BreakTabAbove);
                cx.emit(BreakOuterTab { axis, before });
            }
            command @ (CommandId::FocusLeft
            | CommandId::FocusRight
            | CommandId::FocusUp
            | CommandId::FocusDown) => {
                let direction = match command {
                    CommandId::FocusLeft => Direction::Left,
                    CommandId::FocusRight => Direction::Right,
                    CommandId::FocusUp => Direction::Up,
                    _ => Direction::Down,
                };
                self.focus_direction(direction, window, cx);
            }
            command @ (CommandId::SwapPaneNext
            | CommandId::SwapPaneLeft
            | CommandId::SwapPaneRight
            | CommandId::SwapPaneUp
            | CommandId::SwapPaneDown) => {
                if let Some(pane) = active_pane {
                    let direction = match command {
                        CommandId::SwapPaneLeft => Some(Direction::Left),
                        CommandId::SwapPaneRight => Some(Direction::Right),
                        CommandId::SwapPaneUp => Some(Direction::Up),
                        CommandId::SwapPaneDown => Some(Direction::Down),
                        _ => None,
                    };
                    self.pane_state.swap_direction(&pane, direction);
                    self.sync_terminals();
                    cx.notify();
                }
            }
            command @ (CommandId::ResizePaneLeft
            | CommandId::ResizePaneRight
            | CommandId::ResizePaneUp
            | CommandId::ResizePaneDown) => {
                if let Some(pane) = active_pane {
                    let direction = match command {
                        CommandId::ResizePaneLeft => Direction::Left,
                        CommandId::ResizePaneRight => Direction::Right,
                        CommandId::ResizePaneUp => Direction::Up,
                        _ => Direction::Down,
                    };
                    self.pane_state.resize(&pane, direction);
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    fn cycle_pane_command(&mut self, direction: isize, window: &mut Window, cx: &mut Context<Self>) {
        self.cycle_pane(direction, window, cx);
    }
}

impl Render for SamplePane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active_drag = self.scope.and_then(|scope| drag_item::active_drag(scope, cx));
        if active_drag.is_none() {
            self.drop_hint = None;
        }
        let current_zoom = self.pane_state.zoomed;
        if self.rendered_zoom != current_zoom {
            if let Some(visible) = current_zoom {
                for terminal in &self.terminals {
                    if terminal.entity_id() != visible {
                        terminal.update(cx, |terminal, cx| terminal.release_render_cache(cx));
                    }
                }
            }
            self.rendered_zoom = current_zoom;
        }

        let focused_pane = self
            .focused_index(window, cx)
            .map(|i| self.terminals[i].entity_id());
        let show_headers = self.pane_state.zoomed.is_none() && self.terminals.len() >= 2;
        let body = if let Some(tree) = self.pane_state.layout.clone() {
            if let Some(zoomed) = self
                .terminals
                .iter()
                .find(|t| Some(t.entity_id()) == self.pane_state.zoomed)
                .cloned()
            {
                crate::pane_presentation::frame(false, false)
                    .child(div().flex_1().min_h_0().overflow_hidden().child(zoomed))
                    .into_any_element()
            } else {
                let view_ptr: *const SamplePane = self;
                split_interaction::render_panes(&tree, vec![], false, cx, &|terminal, cx| {
                    // SAFETY: `self` lives for the entire `SamplePane::render` call and
                    // `render_pane_leaf` only reads `self` fields without mutating `self`.
                    let view = unsafe { &*view_ptr };
                    view.render_pane_leaf(terminal, show_headers, focused_pane, active_drag, cx)
                })
            }
        } else {
            div().size_full().into_any_element()
        };

        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .map(|root| crate::pane_actions::bind(root, cx))
            .on_action(cx.listener(|this,_:&crate::RenameTerminal,w,cx|this.rename_terminal(w,cx)))
            .on_action(cx.listener(|this, _: &crate::ClosePane, window, cx| {
                this.close_active_pane(window, cx);
            }))
            .when(self.pane_state.zoomed.is_some(), |root| {
                let shortcut = window
                    .focused(cx)
                    .and_then(|focus| {
                        window.highest_precedence_binding_for_action_in(&crate::TogglePaneZoom, &focus)
                    })
                    .map(|binding| {
                        binding
                            .keystrokes()
                            .iter()
                            .map(|key| {
                                crate::shortcut_label::format_key_parts(
                                    key.key(),
                                    *key.modifiers(),
                                    crate::terminal_engine::is_mac(),
                                )
                            })
                            .collect::<Vec<_>>()
                            .join(" ")
                    });
                root.child(split_presentation::restore_layout(
                    self.terminals.len().saturating_sub(1),
                    shortcut,
                    cx,
                ))
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(split_interaction::drag_capture(cx))
                    .child(body)
            .when_some(self.editor.as_ref().filter(|_|!show_headers),|root,(_,input)|root.child(
                div().absolute().top(px(4.)).left(px(4.)).w(px(320.)).max_w(relative(0.95)).occlude()
                    .child(crate::tab_presentation::rename_editor(input.clone(),cx)))),
            )
            .when_some(self.feedback.clone(), |root, message| {
                root.child(
                    div()
                        .flex_shrink_0()
                        .px_3()
                        .py_2()
                        .text_sm()
                        .text_color(rgb(0xf0b85b))
                        .child(message),
                )
            })
    }
}
