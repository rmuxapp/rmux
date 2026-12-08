use super::*;

pub(super) use crate::split_interaction::{SplitDrag, drag_capture};
impl crate::split_interaction::SplitHost for pane_view::TabView {
    type Pane = Entity<TerminalView>;
    fn split_state(&mut self) -> (&mut Option<PaneTree<Self::Pane>>, &mut Option<SplitDrag>) {
        (&mut self.pane_state.layout, &mut self.split_drag)
    }
}

pub(super) fn render_panes(
    tree: &PaneTree<Entity<TerminalView>>,
    path: Vec<usize>,
    benchmark: bool,
    cx: &mut Context<pane_view::TabView>,
    leaf: &impl Fn(&Entity<TerminalView>, &mut Context<pane_view::TabView>) -> AnyElement,
) -> AnyElement {
    crate::split_interaction::render_panes(tree, path, benchmark, cx, leaf)
}
