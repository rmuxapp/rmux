//! Shared modal chrome. GPUI keeps prompts in a separate focus root and restores
//! the previously focused control when the response is emitted.
use super::*;
use crate::chrome_style as color;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Role {
    Quiet,
    Secondary,
    Primary,
    Danger,
}

pub(super) fn button(id: impl Into<ElementId>, role: Role, selected: bool) -> Stateful<Div> {
    let (fill, ink) = if role == Role::Danger {
        (color::danger(), color::on_danger())
    } else {
        (color::accent(), color::on_accent())
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(34.))
        .px_3()
        .rounded_md()
        .cursor_pointer()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .border_1()
        .border_color(transparent_black())
        .text_color(color::muted())
        .when(role == Role::Quiet, |b| {
            b.hover(|s| s.bg(color::hover()).text_color(color::foreground()))
        })
        .when(role == Role::Secondary, |b| {
            b.bg(color::hover())
                .text_color(color::foreground())
                .hover(|s| s.bg(color::hover_strong()))
        })
        .when(matches!(role, Role::Primary | Role::Danger), |b| {
            b.bg(fill)
                .text_color(ink)
                .font_weight(FontWeight::SEMIBOLD)
                .hover(|s| s.bg(fill).text_color(ink).opacity(0.85))
        })
        .when(selected, |b| b.border_color(color::foreground()))
}

pub(super) fn content(icon: &'static str, title: impl Into<SharedString>, warning: bool) -> Div {
    let title = title.into();
    let (tint, tile) = if warning {
        let mut tile = color::warning();
        tile.a = 0.14;
        (color::warning(), tile)
    } else {
        (color::accent(), color::selected())
    };
    let heading = div()
        .flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .size(px(40.))
                .flex_shrink_0()
                .rounded_lg()
                .flex()
                .justify_center()
                .items_center()
                .bg(tile)
                .child(icons::icon(icon).size(px(22.)).text_color(tint)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        );
    div().p_6().flex().flex_col().gap_3().child(heading)
}

pub(super) fn panel(width: f32, content: Div, actions: Div) -> Stateful<Div> {
    let footer = div()
        .rounded_b(px(11.))
        .bg(color::surface())
        .border_t_1()
        .border_color(color::border())
        .p_4()
        .child(actions);
    div()
        .id("dialog-panel")
        .w(px(width))
        .max_w_full()
        .max_h_full()
        .overflow_y_scroll()
        .rounded_xl()
        .bg(color::elevated())
        .border_1()
        .border_color(color::border())
        .shadow_xl()
        .text_color(color::foreground())
        .child(content)
        .child(footer)
}

pub(super) fn backdrop() -> Div {
    div()
        .size_full()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .p_3()
        .bg(rgba(0x00000080))
}

pub(super) fn install(cx: &mut App) {
    cx.set_prompt_builder(|level, title, detail, buttons, handle, w, cx| {
        let view = cx.new(|cx| Dialog {
            focus: cx.focus_handle(),
            selected: None,
            cancel: buttons
                .iter()
                .position(|b| matches!(b, PromptButton::Cancel(_)))
                .unwrap_or(0),
            warning: matches!(level, PromptLevel::Warning | PromptLevel::Critical),
            title: title.to_owned(),
            detail: detail.unwrap_or_default().to_owned(),
            buttons: buttons.to_vec(),
        });
        handle.with_view(view, w, cx)
    });
}

struct Dialog {
    focus: FocusHandle,
    selected: Option<usize>,
    cancel: usize,
    warning: bool,
    title: String,
    detail: String,
    buttons: Vec<PromptButton>,
}
impl EventEmitter<PromptResponse> for Dialog {}
impl Focusable for Dialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Dialog {
    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let key = &event.keystroke;
        match key.key.as_str() {
            "escape" => cx.emit(PromptResponse(self.cancel)),
            "enter" | "space" => cx.emit(PromptResponse(self.selected.unwrap_or(self.cancel))),
            "tab" | "left" | "right" | "up" | "down" => {
                let backwards = key.modifiers.shift || matches!(key.key.as_str(), "left" | "up");
                let count = self.buttons.len();
                self.selected = Some(if backwards {
                    (self.selected.unwrap_or(0) + count - 1) % count
                } else {
                    (self.selected.unwrap_or(count - 1) + 1) % count
                });
                cx.notify();
            }
            _ => {}
        }
    }
}

impl Render for Dialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = window.viewport_size().width < px(460.);
        let mut actions = div()
            .flex()
            .gap_2()
            .when(narrow, |s| s.flex_col())
            .when(!narrow, |s| s.items_center());
        for (ix, action) in self.buttons.iter().enumerate() {
            let role = if ix == self.cancel {
                if !narrow {
                    actions = actions.child(div().flex_1());
                }
                Role::Secondary
            } else if ix + 1 == self.buttons.len() {
                if self.warning {
                    Role::Danger
                } else {
                    Role::Primary
                }
            } else {
                Role::Quiet
            };
            actions = actions.child(
                button(("dialog-action", ix), role, self.selected == Some(ix))
                    .child(action.label().clone())
                    .on_click(cx.listener(move |_, e: &ClickEvent, _, cx| {
                        if e.standard_click() {
                            cx.emit(PromptResponse(ix));
                        }
                    })),
            );
        }
        let icon = if self.warning { "warning" } else { "agents" };
        let mut body = content(icon, self.title.clone(), self.warning);
        for (ix, paragraph) in self
            .detail
            .split("\n\n")
            .filter(|p| !p.is_empty())
            .enumerate()
        {
            body = body.child(
                div()
                    .text_size(px(14.))
                    .line_height(px(21.))
                    .when(ix > 0 && !self.warning, |s| {
                        s.text_size(px(13.)).text_color(color::muted())
                    })
                    .child(paragraph.to_owned()),
            );
        }
        backdrop()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(panel(454., body, actions))
    }
}
