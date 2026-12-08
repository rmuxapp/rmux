//! Native pane framing and control hit areas shared with the browser host.
use gpui::{prelude::*, *};

/// Resolve on hover from the target pane, including remapped or disabled keys.
pub(crate) fn action_control(id: impl Into<ElementId>, label: &'static str, action: Box<dyn Action>, focus: Option<FocusHandle>, mac: bool) -> Stateful<Div> {
    control_button(id).tooltip(move |window, cx| {
        let focus = focus.clone().or_else(|| window.focused(cx));
        let hint = focus.as_ref().and_then(|focus|
            crate::shortcut_label::binding_hint(action.as_ref(), focus, window, mac));
        let text = hint.map_or_else(|| label.to_owned(), |hint| format!("{label}  {hint}"));
        cx.new(|_| crate::control_hint::ControlHint(text.into())).into()
    })
}
pub(crate) fn frame(benchmark: bool, attention: bool) -> Div {
    div().relative().size_full().flex().flex_col().min_w_0().min_h_0()
        .when(!benchmark, |pane| pane.border_1().border_color(gpui::transparent_black()).when(attention, |pane| pane.border_color(crate::chrome_style::warning())))
}
/// Slim per-pane title bar rendered only when a tab is subdivided into 2+ splits.
pub(crate) fn split_header(id: impl Into<ElementId>, focused: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .w_full()
        .min_w_0()
        .h(px(24.))
        .flex_shrink_0()
        .items_center()
        .px_2()
        .gap_1()
        .text_size(px(12.))
        .cursor_pointer()
        .border_b_1()
        .border_color(if focused { crate::chrome_style::selected_border() } else { crate::chrome_style::border() })
        .bg(if focused { crate::chrome_style::selected() } else { crate::chrome_style::surface() })
        .text_color(if focused { crate::chrome_style::foreground() } else { crate::chrome_style::muted() })
        .hover(|style| style.bg(crate::chrome_style::hover()))
}
pub(crate) fn split_header_button(id: impl Into<ElementId>, hint: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(px(20.))
        .h(px(20.))
        .flex_shrink_0()
        .rounded_sm()
        .text_color(crate::chrome_style::muted())
        .cursor_pointer()
        .tooltip(move |_, cx| cx.new(|_| crate::control_hint::ControlHint(hint.into())).into())
        .hover(|style| style.bg(crate::chrome_style::hover_strong()).text_color(crate::chrome_style::foreground()))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}
pub(crate) fn control_button(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(px(28.))
        .h(px(28.))
        .flex_shrink_0()
        .rounded_sm()
        .text_color(crate::chrome_style::muted())
        .cursor_pointer()
        .hover(|style| style.bg(crate::chrome_style::hover_strong()).text_color(crate::chrome_style::foreground()))

}

