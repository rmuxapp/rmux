//! Shortcut presentation shared by the desktop and browser hosts.
//! Keep resolved bindings intact, including platform glyphs, aliases and chords.
//! Only pass explicit keys here. Counts, statuses and user text stay plain.
use crate::chrome_style as color;
use gpui::{prelude::*, *};

// Match AppKit's monospacedSystemFont. The browser bundles Fira Mono.
const KEY_FONT: &str = if cfg!(target_os = "macos") {
    ".AppleSystemUIFontMonospaced"
} else if cfg!(target_arch = "wasm32") {
    "Fira Mono"
} else {
    crate::FONT_FAMILY
};

pub(crate) fn cap(key: impl Into<SharedString>) -> Div {
    let key = key.into();
    let cap = div()
        .flex_shrink_0()
        .min_w(px(18.))
        .h(px(19.))
        .px(px(4.))
        .border_1()
        .border_b_2()
        .rounded(px(4.))
        .border_color(color::border())
        .bg(color::surface())
        .text_color(color::foreground())
        .font_family(KEY_FONT)
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(11.))
        .line_height(px(16.))
        .text_center()
        .truncate();

    // Use a small visual gap instead of full-width spaces in the shortcut text.
    // Keep multi-stroke bindings in one text run for normal ellipsis handling.
    let suffix = key.trim_start_matches(['⌃', '⌥', '⇧', '⌘']);
    if suffix.len() == key.len() || suffix.is_empty() || key.contains(char::is_whitespace) {
        return cap.child(key);
    }
    let modifiers = &key[..key.len() - suffix.len()];
    cap.flex()
        .justify_center()
        .gap(px(2.5))
        // Bundled Fira Mono lacks Command, Control and Option. Keep the
        // letter in mono and use the bundled UI glyphs for web modifiers.
        .children(modifiers.chars().map(|c| div().flex_shrink_0()
            .when(cfg!(target_arch = "wasm32"), |d| d.font_family("Inter"))
            .child(c.to_string())))
        .child(div().min_w_0().truncate().child(suffix.to_owned()))
}

/// Bounded menu, palette and sidebar labels keep the full binding on hover.
pub(crate) fn binding(id: impl Into<ElementId>, key: String) -> Stateful<Div> {
    cap(key.clone())
        .id(id)
        .max_w(px(120.))
        .tooltip(move |_, cx| tooltip("", Some(key.clone()), cx))
}

pub(crate) fn strip() -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x_3()
        .gap_y_1()
        .text_xs()
        .text_color(color::muted())
}

pub(crate) fn pair(key: impl Into<SharedString>, label: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(cap(key))
        .child(label)
}

pub(crate) fn guide(items: &[(&'static str, &'static str)]) -> Div {
    strip().children(items.iter().map(|&(key, label)| {
        if key.is_empty() {
            div().child(label)
        } else {
            pair(key, label)
        }
    }))
}

struct ShortcutHint {
    label: &'static str,
    key: Option<String>,
    items: Vec<(&'static str, &'static str)>,
}

pub(crate) fn tooltip(label: &'static str, key: Option<String>, cx: &mut App) -> AnyView {
    combined(label, key, &[], cx)
}

pub(crate) fn combined(
    label: &'static str,
    key: Option<String>,
    items: &[(&'static str, &'static str)],
    cx: &mut App,
) -> AnyView {
    cx.new(|_| ShortcutHint {
        label,
        key,
        items: items.to_vec(),
    })
    .into()
}

pub(crate) fn help(items: &[(&'static str, &'static str)], cx: &mut App) -> AnyView {
    combined("", None, items, cx)
}

impl Render for ShortcutHint {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let width = px(420.).min((window.viewport_size().width - px(24.)).max(px(32.)));
        guide(&self.items)
            .font_family(crate::FONT_FAMILY)
            .max_w(width)
            .rounded_md()
            .px_2()
            .py_1()
            .bg(color::elevated())
            .border_1()
            .border_color(color::border())
            .text_color(color::foreground())
            .when(!self.label.is_empty(), |d| d.child(self.label))
            .when_some(self.key.clone(), |d, key| {
                d.child(cap(key).max_w(width - px(20.)))
            })
    }
}
