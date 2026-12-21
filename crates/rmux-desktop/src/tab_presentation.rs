//! Tab strip appearance shared by native and browser hosts.
use gpui::{prelude::*, *};
pub(crate) fn menu_frame(window: &Window) -> Stateful<Div> {
    div().id("tab-context-menu")
        .w(px(340.).min((window.viewport_size().width - px(16.)).max(px(1.))))
        .py_1().bg(crate::chrome_style::elevated()).border_1().border_color(crate::chrome_style::border())
        .rounded_md().shadow_md().occlude()
}
pub(crate) fn menu_row(index: usize, section: bool) -> Stateful<Div> {
    div().id(("tab-menu-item", index)).mx_1().px_3().py_2().rounded_sm()
        .text_size(px(13.)).line_height(px(20.)).flex().items_center().gap_3()
        .when(section, |row| row.mt_2().relative().child(crate::workspace_menu_view::separator()))
}
pub(crate) fn strip() -> Div {
    div().flex().w_full().min_w_0().max_w_full().overflow_hidden()
        .h(px(30.)).flex_shrink_0().items_center()
        .border_b_1().border_color(crate::chrome_style::border()).bg(crate::chrome_style::surface())
}
pub(crate) fn close_button(id: impl Into<ElementId>) -> Stateful<Div> {
    div().id(id).flex().items_center().justify_center().w(px(22.)).h(px(22.))
        .flex_shrink_0().rounded_sm().cursor_pointer()
        .tooltip(|_, cx| cx.new(|_| crate::control_hint::ControlHint("Close Terminal Tab".into())).into())
        .hover(|style| style.bg(crate::chrome_style::hover_strong()).text_color(crate::chrome_style::foreground()))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(crate::icons::icon("close"))
}
/// Tabs share the strip width equally and scroll once each would drop below
/// `TAB_MIN_WIDTH`, so long titles such as paths stay readable.
pub(crate) const TAB_MIN_WIDTH: f32 = 120.;
pub(crate) fn tab(id: impl Into<ElementId>, active: bool, focused: bool, color: Option<u32>) -> Stateful<Div> {
    div().id(id).h(px(24.)).flex_1().min_w(px(TAB_MIN_WIDTH))
        .flex().items_center().px_2().gap_1().rounded_md()
        .text_size(px(12.)).border_1().border_color(gpui::transparent_black())
        .cursor_pointer().text_color(crate::chrome_style::muted())
        .hover(move |style| style.bg(color.map(|color| crate::chrome_style::custom_fill(color, active, true)).unwrap_or_else(crate::chrome_style::hover)))
        .when(active, |tab| tab.bg(if focused {crate::chrome_style::selected_hover()} else {crate::chrome_style::hover()})
            .text_color(if focused {crate::chrome_style::foreground()} else {crate::chrome_style::muted()})
            .border_color(if focused {crate::chrome_style::selected_border()} else {crate::chrome_style::border()}))
        .when_some(color, |tab, color| tab.bg(crate::chrome_style::custom_fill(color, active, false))
            .when(active, |tab| tab.border_color(crate::chrome_style::custom_border(color))))
}
/// Inset row that holds the rounded tabs with a small gap between them.
pub(crate) fn tab_row(id: impl Into<ElementId>) -> Stateful<Div> {
    div().id(id).flex().flex_1().h_full().min_w_0().items_center().gap_1().px_1()
}

pub(crate) fn rename_editor(input: Entity<crate::text_field::TextField>, cx: &App) -> Div {
    let count = rmux_core::tabs::custom_title_length(input.read(cx).value());
    let too_long = count > rmux_core::tabs::CUSTOM_TITLE_LIMIT;
    let save = input.clone();
    let cancel = input.clone();
    div().flex().flex_col().gap_2().px_3().py_2().bg(crate::chrome_style::elevated()).min_w_0()
        .border_b_1().border_color(crate::chrome_style::border())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(div().flex().items_center().justify_between().gap_2().text_xs()
            .child(div().text_color(crate::chrome_style::muted()).child("Rename tab"))
            .child(div().text_color(if too_long { crate::chrome_style::danger() } else { crate::chrome_style::muted() })
                .child(format!("{count}/{}", rmux_core::tabs::CUSTOM_TITLE_LIMIT))))
        .child(div().flex().flex_wrap().items_center().gap_2().min_w_0()
            .child(div().flex_1().min_w(px(80.)).max_w_full().px_2().py_1().rounded_sm()
                .border_1().border_color(crate::chrome_style::selected_border()).bg(crate::chrome_style::background()).child(input))
            .child(div().id("cancel-tab-rename").px_2().py_1().rounded_sm().text_xs().cursor_pointer()
                .hover(|style| style.bg(crate::chrome_style::border()))
                .on_click(move |event, _, cx| {
                    cx.stop_propagation();
                    if event.standard_click() { cancel.update(cx, |input, cx| input.cancel(cx)); }
                }).child("Cancel"))
            .child(div().id("save-tab-rename").when(too_long, |button| button.opacity(0.45)).px_2().py_1().rounded_sm().text_xs().cursor_pointer()
                .bg(crate::chrome_style::selected()).border_1().border_color(crate::chrome_style::selected_border())
                .hover(|style| style.bg(crate::chrome_style::selected_hover()))
                .on_click(move |event, _, cx| {
                    cx.stop_propagation();
                    if event.standard_click() && !too_long { save.update(cx, |input, cx| input.submit(false, cx)); }
                }).child("Save")))
        .child(div().text_xs().text_color(crate::chrome_style::muted()).child(if too_long { div().child("Name is too long. Shorten it to 128 characters to save.") } else { crate::keycap::guide(&[("", "Leave empty for automatic title"), ("Enter", "Save"), ("Esc", "Cancel")]) }))
}

pub(crate) fn title_frame(id: impl Into<ElementId>) -> Stateful<Div> {
    div().id(id).flex_1().min_w_0().truncate()
}

/// Single-line tab title that keeps its end visible. Titles are usually paths
/// or `user@host:path`, where the distinguishing part is at the end, so an
/// overflowing title drops leading text behind `…` instead of trailing text.
/// The browser preview's gpui has native start truncation; the desktop gpui
/// does not, so native builds measure and elide in [`TailText`].
#[cfg(not(target_family = "wasm"))]
pub(crate) struct TailText(SharedString);
#[cfg(not(target_family = "wasm"))]
pub(crate) fn tail_text(text: impl Into<SharedString>) -> TailText { TailText(text.into()) }
#[cfg(target_family = "wasm")]
pub(crate) fn tail_text(text: impl Into<SharedString>) -> Div { div().w_full().overflow_hidden().whitespace_nowrap().text_ellipsis_start().child(text.into()) }
#[cfg(not(target_family = "wasm"))]
const LEADING_ELLIPSIS: &str = "…";

/// Byte offset where the visible tail of `text` starts, or `None` when the
/// whole text fits. `width_from(i)` is the rendered width of `text[i..]`, which
/// never grows as `i` increases, so the cut point is found by binary search.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn tail_start(text: &str, available: f32, ellipsis: f32, width_from: impl Fn(usize) -> f32) -> Option<usize> {
    if width_from(0) <= available { return None; }
    let budget = available - ellipsis;
    let boundaries: Vec<usize> = text.char_indices().map(|(index, _)| index).skip(1).chain([text.len()]).collect();
    let first_fit = boundaries.partition_point(|&index| width_from(index) > budget);
    Some(boundaries.get(first_fit).copied().unwrap_or(text.len()))
}

#[cfg(not(target_family = "wasm"))]
impl IntoElement for TailText {
    type Element = Self;
    fn into_element(self) -> Self { self }
}
#[cfg(not(target_family = "wasm"))]
impl Element for TailText {
    type RequestLayoutState = ();
    type PrepaintState = Option<ShapedLine>;
    fn id(&self) -> Option<ElementId> { None }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> { None }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, _: &mut App) -> Option<ShapedLine> {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let shape = |text: SharedString, window: &mut Window| {
            let run = style.to_run(text.len());
            window.text_system().shape_line(text, font_size, &[run], None)
        };
        let full = shape(self.0.clone(), window);
        let available = f32::from(bounds.size.width);
        let total = f32::from(full.width);
        let ellipsis = f32::from(shape(LEADING_ELLIPSIS.into(), window).width);
        match tail_start(&self.0, available, ellipsis, |index| total - f32::from(full.x_for_index(index))) {
            None => Some(full),
            Some(start) => Some(shape(format!("{LEADING_ELLIPSIS}{}", &self.0[start..]).into(), window)),
        }
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), line: &mut Option<ShapedLine>, window: &mut Window, cx: &mut App) {
        let Some(line) = line.take() else { return };
        let line_height = window.line_height();
        let origin = point(bounds.origin.x, bounds.origin.y + (bounds.size.height - line_height) / 2.);
        let _ = line.paint(origin, line_height, window, cx);
    }
}

#[cfg(test)]
mod tail_tests {
    use super::tail_start;
    // Monospace stand-in: every character is 1 unit wide.
    fn width(text: &str) -> impl Fn(usize) -> f32 + '_ { move |index| text[index..].chars().count() as f32 }

    #[test]
    fn short_titles_are_untouched() {
        assert_eq!(tail_start("~/src", 10., 1., width("~/src")), None);
        assert_eq!(tail_start("exactly10!", 10., 1., width("exactly10!")), None);
    }
    #[test]
    fn long_paths_keep_their_end() {
        let text = "rob@mac:~/Workarea/rmux-issue-19";
        let start = tail_start(text, 12., 1., width(text)).unwrap();
        assert_eq!(&text[start..], "ux-issue-19");
        assert!(text[start..].chars().count() as f32 + 1. <= 12.);
    }
    #[test]
    fn cuts_on_character_boundaries() {
        let text = "~/プロジェクト/ログ";
        let start = tail_start(text, 4., 1., width(text)).unwrap();
        assert!(text.is_char_boundary(start));
        assert_eq!(&text[start..], "/ログ");
    }
    #[test]
    fn no_room_shows_only_the_ellipsis() {
        let text = "/a/very/long/path";
        assert_eq!(tail_start(text, 0.5, 1., width(text)), Some(text.len()));
    }
}
// Browser preview uses plain titles; native tabs compose their own title content.
#[cfg(target_family = "wasm")]
pub(crate) fn title(id: impl Into<ElementId>, title: SharedString, hint: SharedString) -> Stateful<Div> {
    title_frame(id)
        .tooltip(move |_, cx| cx.new(|_| crate::control_hint::ControlHint(hint.clone())).into())
        .child(tail_text(title))
}
