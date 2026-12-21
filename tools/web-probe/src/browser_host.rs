//! Browser service host; workspace presentation comes from native sources.
use gpui::{prelude::*, *};
use crate::{InputProbe, WorkspaceCommand, PaletteRequest, CommandId, sidebar_presentation};
#[derive(Clone, Copy)]
enum WorkspaceField { Name, GroupName, Description, Color, GroupColor, Icon, GroupIcon }
#[derive(Default)]
struct WorkspaceMetadata { description: String, color: Option<u32>, icon: Option<String> }
include!("browser_workspace_menu.rs");
#[path = "overview.rs"]
mod overview;
pub(crate) struct BrowserHost {
    overview: Option<overview::Overview>,
    menu: Option<WorkspaceMenu>,
    menu_blur: Option<Subscription>,
    rename: Option<(EntityId, Entity<crate::text_field::TextField>)>,
    workspace_state: rmux_core::workspace_lifecycle::State<(String, Entity<InputProbe>, bool, WorkspaceMetadata), EntityId>,
    editor_hint: String,
    editor_presets: Option<bool>,
    sidebar: Option<bool>,
    sidebar_width: f32,
    sidebar_drag: Option<(Pixels, f32)>,
    empty_focus: FocusHandle,
    workspace_scroll: ScrollHandle,
}
impl BrowserHost {
    fn accepts_tab_drop(&self, item: &crate::drag_item::DragItem, target: EntityId, cx: &App) -> bool {
        if item.scope == target { return false; }
        let source = self.workspace_state.entries.iter().find(|entry| entry.1.entity_id() == item.scope);
        let destination = self.workspace_state.entries.iter().find(|entry| entry.1.entity_id() == target);
        source.is_some_and(|entry| entry.1.read(cx).owns_dragged_tab(item, cx))
            && destination.is_some_and(|entry| entry.1.read(cx).accepts_workspace_tab(cx))
    }
    fn drop_workspace_tab(&mut self, item: &crate::drag_item::DragItem, target: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.accepts_tab_drop(item, target, cx) { return; }
        let from = self.workspace_state.entries.iter().position(|entry| entry.1.entity_id() == item.scope).unwrap();
        let source = self.workspace_state.entries[from].1.clone();
        let destination = self.workspace_state.entries.iter().find(|entry| entry.1.entity_id() == target).unwrap().1.clone();
        // Validation and ownership transfer happen without an event-loop yield.
        let Some( transfer) = source.update(cx, |workspace, cx| workspace.take_workspace_tab(item, cx)) else { return; };
        destination.update(cx, |workspace, cx| workspace.receive_workspace_tab(transfer, window, cx));
        if source.read(cx).tabs.is_empty() {
            self.workspace_state.close(from, |entry| (entry.1.entity_id(), entry.2));
        }
        if let Some(index) = self.workspace_state.entries.iter().position(|entry| entry.1.entity_id() == target) {
            self.workspace_state.groups.reveal(target);
            self.select(index, window, cx);
        }
    }
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let workspaces = ["Storefront", "Payments API", "Documentation", "Infrastructure"].into_iter().map(|name|
            (name.to_owned(), Self::new_workspace_view(name.to_owned(), window, cx), false, WorkspaceMetadata::default())).collect();
        let mut host = Self { overview: None, menu: None, menu_blur: None, rename: None, editor_hint: String::new(), editor_presets: None, workspace_state: rmux_core::workspace_lifecycle::State { entries: workspaces, ..Default::default() }, sidebar: None, sidebar_width: if crate::terminal_engine::is_mac() {crate::sidebar_interaction::DEFAULT_WIDTH} else {224.}, sidebar_drag: None, empty_focus: cx.focus_handle(), workspace_scroll: ScrollHandle::new() };
        host.seed_projects(window,cx);
        host.select(0,window,cx);
        host.toggle_overview(false,window,cx);
        host
    }
    fn new_workspace_view(name: String, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputProbe> {
        let entity = cx.new(|cx| InputProbe::new(name, window, cx));
        cx.observe(&entity, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&entity, window, |this, _, command: &WorkspaceCommand, window, cx| {
            crate::workspace_actions::WorkspaceCommandHost::run_workspace_command(this, command.0, window, cx);
        }).detach();
        cx.subscribe_in(&entity, window, |this, source, request: &PaletteRequest, window, cx| {
            match request {
                PaletteRequest::Open => {
                    let workspaces = this.workspace_order(true).into_iter().enumerate().map(|(position, index)| {
                        let (name, entity, _, metadata) = &this.workspace_state.entries[index];
                        let mut context = Vec::new();
                        if index == this.workspace_state.active { context.push("Current workspace".to_owned()); }
                        if let Some(group) = this.workspace_state.groups.containing(entity.entity_id()) {
                            context.push(format!("Group: {}", group.name));
                        }
                        if !metadata.description.is_empty() { context.push(metadata.description.clone()); }
                        (entity.entity_id(), format!("Switch to Workspace {}: {name}", position + 1), context.join(" · "))
                    }).collect();
                    let active_group = this.workspace_state.groups.containing(source.entity_id()).map(|group| group.id);
                    let group_context = (active_group.is_some(), this.workspace_state.sidebar_selection.len());
                    let groups = this.workspace_state.groups.entries().iter().filter(|group| Some(group.id) != active_group).map(|group|
                        (group.id, format!("Move Workspace to Group: {} (#{})", group.name, group.id))).collect();
                    source.update(cx, |workspace, cx| workspace.set_workspace_results(workspaces, groups, group_context, window, cx));
                }
                PaletteRequest::SelectWorkspace(id) => {
                    if let Some(index) = this.workspace_state.entries.iter().position(|(_, entity, _, _)| entity.entity_id() == *id) {
                        this.select(index, window, cx);
                    }
                }
            }
        }).detach();
        entity
    }
    fn rename_workspace(&mut self, field: WorkspaceField, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((target, input)) = self.rename.clone() {
            self.workspace_state.groups.reveal(target);
            self.sidebar = Some(true);
            self.scroll_to_workspace();
            input.read(cx).focus.clone().focus(window, cx);
            cx.notify();
            return;
        }
        let Some((name, workspace, _, metadata)) = self.workspace_state.entries.get(self.workspace_state.active) else { return; };
        let group = if matches!(field, WorkspaceField::GroupName | WorkspaceField::GroupColor | WorkspaceField::GroupIcon) {
            let Some(group) = self.workspace_state.groups.containing(workspace.entity_id()) else { return; };
            Some(group)
        } else { None };
        let target = group.map_or(workspace.entity_id(), |group| group.members[0]);
        let name = match field {
            WorkspaceField::Description => metadata.description.clone(),
            WorkspaceField::Icon | WorkspaceField::GroupIcon => group.map_or(metadata.icon.as_ref(), |group| group.icon.as_ref()).cloned().unwrap_or_default(),
            WorkspaceField::Color | WorkspaceField::GroupColor => group.map_or(metadata.color, |group| group.color).map(|color| format!("#{color:06X}")).unwrap_or_default(),
            _ => group.map_or(name, |group| &group.name).clone(),
        };
        let group_id = group.map(|group| group.id);
        let input = cx.new(|cx| crate::text_field::TextField::new(&name, cx));
        cx.subscribe_in(&input, window, move |this, _, event: &crate::text_field::EditEvent, window, cx| {
            match event {
                crate::text_field::EditEvent::Submitted { text, .. } => {
                    if matches!(field, WorkspaceField::Icon | WorkspaceField::GroupIcon) {
                        let text = text.trim();
                        if !text.is_empty() && !rmux_core::workspace_groups::valid_workspace_icon(text) {
                            this.editor_hint = "Use one symbol or emoji (up to 64 bytes), or leave it empty to clear.".into();
                            cx.notify();
                            return;
                        }
                        let icon = (!text.is_empty()).then(|| text.to_owned());
                        if let Some(id) = group_id {
                            if let Some(group) = this.workspace_state.groups.get_mut(id) { group.icon = icon; }
                        } else if let Some(entry) = this.workspace_state.entries.iter_mut().find(|(_, workspace, _, _)| workspace.entity_id() == target) { entry.3.icon = icon; }
                    } else if matches!(field, WorkspaceField::Color | WorkspaceField::GroupColor) {
                        let color = match rmux_core::workspace_lifecycle::parse_workspace_color(text) {
                            Ok(color) => color,
                            Err(error) => { this.editor_hint = error.into(); cx.notify(); return; }
                        };
                        if let Some(id) = group_id {
                            if let Some(group) = this.workspace_state.groups.get_mut(id) { group.color = color; }
                        } else if let Some(entry) = this.workspace_state.entries.iter_mut().find(|(_, workspace, _, _)| workspace.entity_id() == target) { entry.3.color = color; }
                    } else if matches!(field, WorkspaceField::Description) {
                        if let Some(entry) = this.workspace_state.entries.iter_mut().find(|(_, workspace, _, _)| workspace.entity_id() == target) {
                            entry.3.description = rmux_core::workspace_lifecycle::normalized_description(text);
                        }
                    } else if let Some(name) = rmux_core::workspace_lifecycle::normalized_name(text) {
                        if let Some(id) = group_id {
                            if let Some(group) = this.workspace_state.groups.get_mut(id) { group.name = name; }
                        } else if let Some((label, workspace, _, _)) = this.workspace_state.entries.iter_mut().find(|(_, workspace, _, _)| workspace.entity_id() == target) {
                            *label = name.clone();
                            workspace.update(cx, |workspace, cx| { workspace.name = name; cx.notify(); });
                        }
                    }
                }
                crate::text_field::EditEvent::Cancelled => {},
                crate::text_field::EditEvent::Changed(text) => { crate::fonts::ensure(text, cx); cx.notify(); return; },
            }
            this.rename = None;
            this.select(this.workspace_state.active, window, cx);
        }).detach();
        self.workspace_state.groups.reveal(target);
        self.sidebar = Some(true);
        self.scroll_to_workspace();
        input.read(cx).focus.clone().focus(window, cx);
        self.editor_hint = match field {
            WorkspaceField::Icon | WorkspaceField::GroupIcon => "Icon: one symbol or emoji; empty clears",
            WorkspaceField::Color | WorkspaceField::GroupColor => "Color: #RRGGBB; empty clears",
            _ => "Edit workspace or group",
        }.into();
        self.editor_presets = match field {
            WorkspaceField::Color | WorkspaceField::GroupColor => Some(false),
            WorkspaceField::Icon | WorkspaceField::GroupIcon => Some(true),
            _ => None,
        };
        if self.editor_presets == Some(true) {
            for (_, icon) in crate::metadata_presets::WORKSPACE_ICONS {
                if let Some(icon) = icon { crate::fonts::ensure(icon, cx); }
            }
        }
        self.rename = Some((target, input));
        cx.notify();
    }
    fn close_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rename = None;
        let index = self.workspace_state.active;
        let Some(_closed) = self.workspace_state.close(index, |(_, entity, pinned, _)| (entity.entity_id(), *pinned),
        ) else { return; };
        if self.workspace_state.entries.is_empty() { self.empty_focus.focus(window, cx); cx.notify(); }
        else { self.select(self.workspace_state.active, window, cx); }
    }
    fn close_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, workspace, _, _)) = self.workspace_state.entries.get(self.workspace_state.active) else { return; };
        let Some(group) = self.workspace_state.groups.containing(workspace.entity_id()) else { return; };
        let id = group.id;
        let members = group.members.clone();
        self.rename = None;
        // Sample sessions have no external processes or unsaved local files.
        // Resolve each captured identity after the preceding close changes slots.
        for member in members.into_iter().rev() {
            if let Some(index) = self.workspace_state.group_close_index(id, member, |(_, entity, _, _)| entity.entity_id()) {
                self.workspace_state.close(index, |(_, entity, pinned, _)| (entity.entity_id(), *pinned));
            }
        }
        if self.workspace_state.entries.is_empty() { self.empty_focus.focus(window, cx); cx.notify(); }
        else { self.select(self.workspace_state.active, window, cx); }
    }
    fn ungroup(&mut self, cx: &mut Context<Self>) {
        let Some((_, selected, _, _)) = self.workspace_state.entries.get(self.workspace_state.active) else { return; };
        let Some(group) = self.workspace_state.groups.containing(selected.entity_id()).map(|group| group.id) else { return; };
        if !self.workspace_state.ungroup(group,
            |(_, entity, pinned, _)| (entity.entity_id(), *pinned),
        ) { return; }
        self.scroll_to_workspace();
        cx.notify();
    }
    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.workspace_state.entries.len() { return; }
        self.overview = None;
        self.menu = None;
        self.menu_blur = None;
        self.rename = None;
        self.workspace_state.entries[self.workspace_state.active].1.update(cx, |workspace,cx| {
            for tab in &workspace.tabs {
                tab.update(cx, |tab,cx| {
                    tab.split_drag = None;
                    tab.release_render_caches(cx);
                });
            }
        });
        self.workspace_state.select(index, |(_, entity, _, _)| entity.entity_id(),
        );
        self.scroll_to_workspace();
        self.workspace_state.entries[index].1.update(cx, |workspace,cx| workspace.close_palette(window,cx));
        cx.notify();
    }
    fn toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar = Some(!self.sidebar.unwrap_or(window.viewport_size().width >= px(620.)));
        if self.overview.is_some() {cx.notify();return;}
        self.sidebar_drag = None;
        if let Some((_, workspace, _, _)) = self.workspace_state.entries.get(self.workspace_state.active) {
            workspace.update(cx, |workspace, cx| workspace.close_palette(window, cx));
        } else { self.empty_focus.focus(window, cx); }
        cx.notify();
    }
    fn last_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.workspace_state.navigation_target(rmux_core::workspace_lifecycle::Navigation::Previous, |(_, entity, pinned, _)| (entity.entity_id(), *pinned)) {
            self.select(index, window, cx);
        }
    }
    fn scroll_to_workspace(&self) {
        if let Some(row) = self.workspace_state.sidebar_row(self.workspace_state.active, |(_, entity, pinned, _)| (entity.entity_id(), *pinned)) {
            self.workspace_scroll.scroll_to_item(row);
        }
    }
    fn workspace_order(&self, include_collapsed: bool) -> Vec<usize> {
        self.workspace_state.order(include_collapsed, |(_, entity, pinned, _)| (entity.entity_id(), *pinned))
    }
    fn cycle(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.workspace_state.navigation_target(rmux_core::workspace_lifecycle::Navigation::Cycle(delta), |(_, entity, pinned, _)| (entity.entity_id(), *pinned)) {
            self.select(index, window, cx);
        }
    }
    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.add_workspace(true, window, cx);
    }
    fn add_workspace(&mut self, inherit_group: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.workspace_state.entries.len() >= 16 { return false; }
        let current = self.workspace_state.entries.get(self.workspace_state.active).map(|(_, entity, _, _)| entity.entity_id());
        let name = (1..).map(|number| format!("Workspace {number}"))
            .find(|name| !self.workspace_state.entries.iter().any(|(existing, _, _, _)| existing == name)).unwrap();
        let entity = Self::new_workspace_view(name.clone(), window, cx);
        let Ok(index) = self.workspace_state.insert((name, entity, false, WorkspaceMetadata::default()),
            rmux_core::workspace_lifecycle::Insertion {
                origin: current, inherit_group, placement: Default::default(),
            }, |(_, entity, pinned, _)| (entity.entity_id(), *pinned),
        ) else { return false; };
        self.select(index,window,cx);
        true
    }
    fn create_group(&mut self, empty: bool, window: &mut Window, cx: &mut Context<Self>) {
        if empty && !self.add_workspace(false, window, cx) { return; }
        if self.workspace_state.entries.get(self.workspace_state.active).is_none() { return; }
        self.workspace_state.create_group(self.workspace_state.active, empty, |(_, entity, _, _)| entity.entity_id())
            .expect("new workspace is a valid group anchor");
        self.sidebar = Some(true);
        self.scroll_to_workspace();
        cx.notify();
    }

}
impl crate::workspace_actions::WorkspaceCommandHost for BrowserHost {
    fn move_workspace_to_group(&mut self, group: u64, cx: &mut Context<Self>) {
        if self.workspace_state.move_to_group(self.workspace_state.active, group, |(_, entity, _, _)| entity.entity_id()).is_ok() {
            self.scroll_to_workspace();
            cx.notify();
        }
    }
    fn run_workspace_command(&mut self, command: CommandId, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            CommandId::CloseWorkspaceGroup => self.close_group(window, cx),
            CommandId::CloseWorkspace => self.close_workspace(window, cx),
            CommandId::ToggleWorkspacePin => {
                if let Some((_, _, pinned, _)) = self.workspace_state.entries.get_mut(self.workspace_state.active) {
                    *pinned = !*pinned;
                    self.scroll_to_workspace();
                    cx.notify();
                }
            }
            CommandId::ShowWorkspaceMenu => {
                if let Some(entry) = self.workspace_state.entries.get(self.workspace_state.active) {
                    let target = entry.1.entity_id();
                    let bounds = self.workspace_scroll.bounds();
                    self.show_workspace_menu(target, None, point(bounds.left(), bounds.top()), window, cx);
                }
            }
            CommandId::EditWorkspaceIcon => self.rename_workspace(WorkspaceField::Icon, window, cx),
            CommandId::EditGroupIcon => self.rename_workspace(WorkspaceField::GroupIcon, window, cx),
            CommandId::EditWorkspaceColor => self.rename_workspace(WorkspaceField::Color, window, cx),
            CommandId::EditGroupColor => self.rename_workspace(WorkspaceField::GroupColor, window, cx),
            CommandId::EditWorkspaceDescription => self.rename_workspace(WorkspaceField::Description, window, cx),
            CommandId::RenameWorkspace => self.rename_workspace(WorkspaceField::Name, window, cx),
            CommandId::RenameWorkspaceGroup => self.rename_workspace(WorkspaceField::GroupName, window, cx),
            CommandId::NewWorkspace => self.add(window, cx),
            CommandId::NewWorkspaceGroup => self.create_group(true, window, cx),
            CommandId::GroupCurrentWorkspace => self.create_group(false, window, cx),
            CommandId::GroupSelectedWorkspaces => {
                match self.workspace_state.group_sidebar_selection(|(_, entity, pinned, _)| (entity.entity_id(), *pinned)) {
                    Ok(Some(_)) => { self.sidebar = Some(true); self.scroll_to_workspace(); cx.notify(); }
                    Ok(None) => cx.propagate(),
                    Err(error) => eprintln!("Could not group workspaces: {error}"),
                }
            }
            CommandId::ToggleSidebar => self.toggle_sidebar(window, cx),
            CommandId::LastWorkspace => self.last_workspace(window, cx),
            CommandId::NextWorkspace => self.cycle(1, window, cx),
            CommandId::PreviousWorkspace => self.cycle(-1, window, cx),
            command @ (CommandId::ToggleGroupPin | CommandId::RemoveWorkspaceFromGroup | CommandId::SetGroupAnchor) => {
                use rmux_core::workspace_lifecycle::GroupEdit;
                let edit = match command {
                    CommandId::ToggleGroupPin => GroupEdit::TogglePin,
                    CommandId::SetGroupAnchor => GroupEdit::SetAnchor,
                    _ => GroupEdit::Remove,
                };
                if self.workspace_state.edit_group(self.workspace_state.active, edit, |(_, entity, _, _)| entity.entity_id()).unwrap_or(false) {
                    self.scroll_to_workspace();
                    cx.notify();
                }
            }
            command @ (CommandId::MoveWorkspaceUp | CommandId::MoveWorkspaceDown) => {
                let delta = if command == CommandId::MoveWorkspaceUp { -1 } else { 1 };
                if self.workspace_state.reorder(delta, |(_, entity, pinned, _)| (entity.entity_id(), *pinned)) {
                    self.scroll_to_workspace();
                    cx.notify();
                }
            }
            CommandId::UngroupWorkspaces => self.ungroup(cx),
            _ => {}
        }
    }
    fn select_workspace_number(&mut self, number: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.workspace_state.navigation_target(rmux_core::workspace_lifecycle::Navigation::Number(number), |(_, entity, pinned, _)| (entity.entity_id(), *pinned)) {
            self.select(index, window, cx);
        }
    }
}
impl Render for BrowserHost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = crate::sidebar_interaction::visible_width(self.sidebar_width, window);
        let sidebar = self.sidebar.unwrap_or(window.viewport_size().width >= px(620.)) && width >= 150.;
        let compact = !sidebar;
        let waiting = self.waiting(cx);
        let order = self.workspace_order(true);
        let panel_width = f32::from(window.viewport_size().width) - if sidebar {width} else {0.};
        div().size_full().relative().flex().track_focus(&self.empty_focus).font(crate::fonts::fallback(font("Inter"))).text_color(rgb(0xe2e3e7))
            .child(crate::sidebar_interaction::drag_capture(cx))
            .map(|root| crate::workspace_actions::bind(root, cx))
            .on_action(cx.listener(|this,_:&crate::ToggleMissionControl,w,cx|this.toggle_overview(false,w,cx)))
            .on_action(cx.listener(|this,_:&crate::ToggleAgentDashboard,w,cx|this.toggle_overview(true,w,cx)))
            // Sidebar clicks focus this host, outside the workspace action path.
            // Resolve palette commands here too, restoring the active terminal
            // context without changing sidebar selection.
            .on_action(cx.listener(|this, _: &crate::CommandPalette, window, cx| {
                this.overview=None;
                cx.notify();
                if let Some((_, workspace, _, _)) = this.workspace_state.entries.get(this.workspace_state.active) {
                    workspace.update(cx, |workspace, cx| {
                        workspace.focus_terminal(window, cx);
                        workspace.open_palette(window, cx);
                    });
                }
            }))
            .when(sidebar, |root| root.child(sidebar_presentation::sidebar(width)
                .child(self.destinations(false,waiting,cx))
                .child(sidebar_presentation::header()
                    .child(div().flex_1().text_xs().text_color(rgb(0xa0a0a0)).child(if self.workspace_state.sidebar_selection.len() > 1 { format!("{} selected", self.workspace_state.sidebar_selection.len()) } else { "Workspaces".into() }))
                    .child(crate::pane_presentation::action_control("new-workspace", "New Workspace", Box::new(crate::NewWorkspace), None, crate::terminal_engine::is_mac()).child(crate::icons::icon("plus"))
                        .on_click(cx.listener(|this,event: &ClickEvent,window,cx| { if event.standard_click() { this.add(window,cx); } }))))
                .child(div().id("workspace-list").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.workspace_scroll).py_2()
                    .children(self.workspace_order(false).into_iter().map(|index| {
                        let (name, entity, pinned, metadata) = &self.workspace_state.entries[index];
                        let group = self.workspace_state.groups.containing(entity.entity_id());
                        let header = group.filter(|group| group.members.first() == Some(&entity.entity_id()));
                        let shortcut = order.iter().position(|i|*i==index).and_then(|pos| {
                            if pos<8 {Some(pos+1)} else if pos+1==order.len() {Some(9)} else {None}
                        });
                        let marked = self.workspace_state.sidebar_selection.contains(&entity.entity_id());
                        let selected = self.overview.is_none() && self.workspace_state.groups.visible_workspace(
                            self.workspace_state.entries[self.workspace_state.active].1.entity_id()) == entity.entity_id();
                        let target = entity.entity_id();
                        let container = cx.entity_id();
                        let menu_group = header.map(|group| group.id);
                        let drop_owner = cx.weak_entity();
                        sidebar_presentation::row(("workspace",target),selected,marked)
                            .when(self.rename.is_none(), |row| row
                                .on_drag(crate::drag_item::DragItem { kind: crate::drag_item::DragKind::Workspace, scope: container, container, item: target, label: header.map_or_else(|| name.clone(), |group| group.name.clone()).into() }, |item, _, _, cx| crate::drag_item::begin(item, cx))
                                .can_drop(move |item, _, cx| item.downcast_ref::<crate::drag_item::DragItem>().is_some_and(|item| drop_owner.upgrade().is_some_and(|owner| {
                                    let owner = owner.read(cx);
                                    if item.kind == crate::drag_item::DragKind::Workspace && item.container == container { owner.workspace_state.can_drop_workspace(item.item, target, |entry| (entry.1.entity_id(), entry.2)) }
                                    else { owner.accepts_tab_drop(item, target, cx) }
                                })))
                                .drag_over(|style, _: &crate::drag_item::DragItem, _, _| style.bg(rgb(0x435a7b)))
                                .on_drop(cx.listener(move |this, item: &crate::drag_item::DragItem, window, cx| {
                                    if item.kind != crate::drag_item::DragKind::Workspace || item.container != cx.entity_id() { this.drop_workspace_tab(item, target, window, cx); return; }
                                    if let Ok(Some(index)) = this.workspace_state.drop_workspace(item.item, target, |entry| (entry.1.entity_id(), entry.2)) {
                                        this.select(index, window, cx);
                                    }
                                })))
                            .on_mouse_down(MouseButton::Right, cx.listener(move |this,event: &MouseDownEvent,window,cx| {
                                cx.stop_propagation();
                                this.show_workspace_menu(target, menu_group, event.position, window, cx);
                            }))
                            .when(group.is_some() && header.is_none(), |row| row.ml(px(20.)))
                            .child(div().min_h(px(24.)).min_w_0().flex().items_center().gap_1()
                                .when_some(header, |row, group| {
                                    let id = group.id;
                                    row.child(sidebar_presentation::group_toggle(("group-collapse", entity.entity_id()), group.collapsed)
                                        .on_click(cx.listener(move |this,event: &ClickEvent,_,cx| {
                                            if !event.standard_click() { return; }
                                            cx.stop_propagation();
                                            if let Some(group) = this.workspace_state.groups.get_mut(id) { group.collapsed = !group.collapsed; }
                                            cx.notify();
                                        })))
                                })
                                .when_some(sidebar_presentation::workspace_icon(header.map(|group| group.icon.clone()).unwrap_or_else(|| metadata.icon.clone()), header.is_some(), selected), |row, icon| row.child(icon))
                                .when_some(header.map_or(metadata.color, |group| group.color), |row, color| row.child(sidebar_presentation::color_dot(color)))
                                .child(sidebar_presentation::title(("workspace-name", target), header.map(|group| group.name.clone()).unwrap_or_else(|| name.clone()).into(), selected))
                                .when(header.map_or(*pinned, |group| group.pinned), |row| row.child(
                                    sidebar_presentation::pin(("workspace-pin", entity.entity_id()), selected, header.is_some())))
                                .when_some(shortcut.filter(|_|width>=175.),|row,n|row.child(crate::keycap::cap(
                                    format!("{}{n}",if crate::terminal_engine::is_mac() {"⌘"} else {"Ctrl+Alt+"}))))
                                .when(header.is_some(), |row| row.child(sidebar_presentation::group_add(("group-add", target))
                                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                                        cx.stop_propagation();
                                        if !event.standard_click() || this.workspace_state.entries.len() >= 16 { return; }
                                        if let Some(index) = this.workspace_state.entries.iter().position(|entry| entry.1.entity_id() == target) {
                                            this.select(index, window, cx);
                                            this.add_workspace(true, window, cx);
                                        }
                                    })))))
                            .when_some(header, |row, group| {
                                let count = group.members.len();
                                row.child(div().text_xs().text_color(if selected { crate::chrome_style::selected_detail() } else { crate::chrome_style::muted() })
                                    .truncate().child(format!("{count} {}", if count == 1 { "workspace" } else { "workspaces" })))
                            })
                            .when(!metadata.description.is_empty(), |row| row.child(div().text_xs().text_color(if selected { crate::chrome_style::selected_detail() } else { crate::chrome_style::muted() }).truncate().child(metadata.description.clone())))
                            .when_some(self.workspace_status(index,cx),|row,(text,tint)|row.child(div().truncate().text_xs().text_color(tint).child(text)))
                            .child(sidebar_presentation::context_row(("workspace-context", target), Some("main".into()),
                                Some(entity.read(cx).context_directory(cx)), selected))
                            .when_some(self.rename.as_ref().filter(|(target, _)| *target == entity.entity_id()), |row, (_, input)| row.child(
                                crate::metadata_presets::editor(input, self.editor_hint.clone(), self.editor_presets, cx)))
                            .on_click(cx.listener(move |this,event: &ClickEvent,window,cx| {
                                if !event.standard_click() { return; }
                                let Some(index) = this.workspace_state.entries.iter().position(|entry| entry.1.entity_id() == target) else { return; };
                                if this.rename.as_ref().is_some_and(|(id, _)| *id == target) { return; }
                                if let ClickEvent::Mouse(mouse) = event {
                                    let modifiers = mouse.down.modifiers;
                                    let toggle = if crate::terminal_engine::is_mac() { modifiers.platform } else { modifiers.control };
                                    if toggle || modifiers.shift {
                                        this.workspace_state.extend_sidebar_selection(target, modifiers.shift, |(_, entity, pinned, _)| (entity.entity_id(), *pinned));
                                        cx.notify();
                                        return;
                                    }
                                }
                                this.workspace_state.sidebar_selection.clear();
                                this.workspace_state.sidebar_selection_anchor = Some(target);
                                this.select(index,window,cx);
                                if matches!(event, ClickEvent::Mouse(mouse) if mouse.down.click_count == 2) { let is_anchor = this.workspace_state.groups.containing(target).is_some_and(|group| group.members.first() == Some(&target));
                                    this.rename_workspace(if is_anchor { WorkspaceField::GroupName } else { WorkspaceField::Name }, window, cx); }
                            }))
                    })) )).child(crate::sidebar_interaction::divider(width, cx)))

             .child(div().flex_1().min_w_0().h_full().flex().flex_col()
                .when(compact, |root|root.child(self.destinations(true,waiting,cx)))
                .child(div().flex_1().min_h_0().min_w_0().child(
                if self.overview.is_some() {
                    self.overview_view(panel_width,compact,window,cx).into_any_element()
                } else if let Some((_, workspace, _, _)) = self.workspace_state.entries.get(self.workspace_state.active) {
                    workspace.clone().into_any_element()
                } else {
                    div().size_full().bg(rgb(0x151517)).flex().flex_col().items_center().justify_center().gap_3()
                        .child("No workspaces open")
                        .child(div().id("empty-new-workspace").px_4().py_2().rounded_md().bg(rgb(0x303030)).cursor_pointer()
                            .child("New Workspace").on_click(cx.listener(|this,event: &ClickEvent,window,cx| { if event.standard_click() { this.add(window,cx); } })))
                        .into_any_element()
                })))
            .when_some(self.menu.clone(), |root, menu| root.child(self.workspace_menu_element(menu, window, cx)))
    }
}

impl crate::sidebar_interaction::SidebarHost for BrowserHost {
    fn sidebar_state(&mut self) -> (&mut f32, &mut Option<(Pixels, f32)>) {
        (&mut self.sidebar_width, &mut self.sidebar_drag)
    }
}
