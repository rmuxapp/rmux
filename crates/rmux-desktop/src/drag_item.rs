use super::*;

/// Stable entity IDs make a drop safe if rows/tabs change during the gesture.
/// Scope identifies the source workspace for tabs and source window for workspaces.
/// Drop receivers validate membership before moving a live entity.
#[derive(Clone)]
pub(super) struct DragItem {
    pub scope: EntityId,
    pub container: EntityId,
    pub item: EntityId,
    pub label: SharedString,
}
/// Source workspace and pane of the tab being dragged, if the active drag is a tab.
/// GPUI does not expose the active drag's value, so drag sources record what
/// they start; panes read it only while `has_active_drag` is true.
#[derive(Default)]
pub(super) struct ActiveTabDrag(Option<(EntityId, EntityId)>);
impl Global for ActiveTabDrag {}

pub(super) fn begin(item: &DragItem, tab: bool, cx: &mut App) -> Entity<DragItem> {
    cx.set_global(ActiveTabDrag(tab.then_some((item.scope, item.container))));
    cx.new(|_| item.clone())
}

/// The source pane of a tab drag in progress from workspace `scope`.
pub(super) fn active_tab_drag(scope: EntityId, cx: &App) -> Option<EntityId> {
    if !cx.has_active_drag() { return None; }
    cx.try_global::<ActiveTabDrag>()?.0.filter(|(source, _)| *source == scope).map(|(_, pane)| pane)
}

/// Where a dragged tab lands on a pane's terminal area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TabDropZone { Left, Right, Top, Bottom, Center }

impl TabDropZone {
    /// The outer quarter on each side splits; the middle moves the tab into the
    /// pane. `x` and `y` are fractions of the pane. Disallowed targets are None.
    pub(super) fn at(x: f32, y: f32, edges: bool, center: bool) -> Option<Self> {
        if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) { return None; }
        let zone = if x < 0.25 { Self::Left } else if x > 0.75 { Self::Right }
            else if y < 0.25 { Self::Top } else if y > 0.75 { Self::Bottom } else { Self::Center };
        match zone { Self::Center => center, _ => edges }.then_some(zone)
    }
    /// The area the tab will occupy: (left, top, width, height) as fractions.
    pub(super) fn preview(self) -> (f32, f32, f32, f32) {
        match self {
            Self::Left => (0.0, 0.0, 0.5, 1.0),
            Self::Right => (0.5, 0.0, 0.5, 1.0),
            Self::Top => (0.0, 0.0, 1.0, 0.5),
            Self::Bottom => (0.0, 0.5, 1.0, 0.5),
            Self::Center => (0.0, 0.0, 1.0, 1.0),
        }
    }
}

/// A tab may split its own pane only when another tab stays behind.
pub(super) fn can_split_with_tab(same_pane: bool, pane_tabs: usize) -> bool {
    !same_pane || pane_tabs > 1
}

impl Render for DragItem {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let preview = div();
        // Drag previews render outside the host's inherited text style.
        // The browser has bundled Inter, but no native system font.
        #[cfg(target_arch = "wasm32")]
        let preview = preview.font(crate::fonts::fallback(font("Inter")));
        preview
            .px_3()
            .py_1()
            .max_w(px(240.))
            .rounded_md()
            .bg(crate::chrome_style::elevated())
            .text_color(crate::chrome_style::foreground())
            .text_sm()
            .shadow_md()
            .truncate()
            .child(self.label.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::{TabDropZone, can_split_with_tab};

    #[test]
    fn drop_zones_split_at_edges_and_move_in_the_middle() {
        assert_eq!(TabDropZone::at(0.1, 0.5, true, true), Some(TabDropZone::Left));
        assert_eq!(TabDropZone::at(0.9, 0.1, true, true), Some(TabDropZone::Right));
        assert_eq!(TabDropZone::at(0.5, 0.1, true, true), Some(TabDropZone::Top));
        assert_eq!(TabDropZone::at(0.5, 0.9, true, true), Some(TabDropZone::Bottom));
        assert_eq!(TabDropZone::at(0.5, 0.5, true, true), Some(TabDropZone::Center));
        assert_eq!(TabDropZone::at(0.5, 0.5, true, false), None);
        assert_eq!(TabDropZone::at(0.1, 0.5, false, true), None);
        assert_eq!(TabDropZone::at(1.2, 0.5, true, true), None);
    }

    #[test]
    fn splitting_own_pane_requires_a_remaining_tab() {
        assert!(!can_split_with_tab(true, 1));
        assert!(can_split_with_tab(true, 2));
        assert!(can_split_with_tab(false, 1));
    }
}
