//! Wrapped painting and hit testing for the agent prompt. Editing and IME
//! composition still belong to TextField, whose selections are UTF-16 offsets.
use super::*;
const LINE: Pixels = px(21.);

struct Layout(Vec<WrappedLine>);
impl Layout {
    fn new(input: &TextField, w: &Window) -> Self {
        let text: SharedString = input.text.text.clone().into();
        let run = TextRun {
            len: text.len(),
            font: w.text_style().font(),
            color: chrome_style::foreground().into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        Self(
            w.text_system()
                .shape_text(
                    text,
                    px(14.),
                    &[run],
                    Some((input.bounds.size.width - px(3.)).max(px(1.))),
                    None,
                )
                .unwrap_or_default()
                .into_vec(),
        )
    }
    fn pos(&self, mut byte: usize) -> Point<Pixels> {
        let mut top = px(0.);
        for line in &self.0 {
            if byte <= line.len() {
                return line.position_for_index(byte, LINE).unwrap_or_default() + point(px(0.), top);
            }
            byte -= line.len() + 1;
            top += line.size(LINE).height;
        }
        point(px(0.), top)
    }
    fn hit(&self, mut p: Point<Pixels>) -> usize {
        let mut start = 0;
        if p.y < px(0.) {
            return 0;
        }
        for line in &self.0 {
            let height = line.size(LINE).height;
            if p.y < height {
                return start
                    + line
                        .closest_index_for_position(p, LINE)
                        .unwrap_or_else(|i| i);
            }
            start += line.len() + 1;
            p.y -= height;
        }
        start.saturating_sub(1)
    }
}
impl TextField {
    pub fn project_note(text: &str, cx: &mut Context<Self>) -> Self {
        let mut input = Self::new(text, cx);
        input.multiline = true;
        input.placeholder = Some("Build commands, conventions, project decisions…");
        input
    }
    pub fn task(cx: &mut Context<Self>) -> Self {
        let mut input = Self::new("", cx);
        input.multiline = true;
        input.placeholder = Some("Describe the task for this agent…");
        input
    }
    pub(super) fn task_hit(&self, p: Point<Pixels>, w: &Window) -> usize {
        self.text.utf16_offset(
            Layout::new(self, w).hit(p - self.bounds.origin + point(px(0.), self.scroll_y)),
        )
    }
    pub(super) fn task_bounds(&self, range: Range<usize>, w: &Window) -> Bounds<Pixels> {
        let layout = Layout::new(self, w);
        let bytes = self.text.byte_range(range);
        let (a, b) = (layout.pos(bytes.start), layout.pos(bytes.end));
        Bounds::new(
            self.bounds.origin + a - point(px(0.), self.scroll_y),
            size((b.x - a.x).max(px(2.)), LINE),
        )
    }
    pub(super) fn task_vertical(&mut self, key: &Keystroke, w: &Window, cx: &mut Context<Self>) {
        let layout = Layout::new(self, w);
        let selection = &self.text.selected;
        let (cursor, anchor) = if self.reversed {
            (selection.start, selection.end)
        } else {
            (selection.end, selection.start)
        };
        let mut p = layout.pos(self.text.byte_range(cursor..cursor).start);
        p.y += if key.key == "up" { -LINE } else { LINE };
        let next = self.text.utf16_offset(layout.hit(p));
        let anchor = if key.modifiers.shift { anchor } else { next };
        self.text.selected = anchor.min(next)..anchor.max(next);
        self.reversed = next < anchor;
        cx.notify();
        cx.stop_propagation();
    }
    pub(super) fn task_canvas(cx: &Context<Self>) -> AnyElement {
        let pre = cx.entity();
        let paint = pre.clone();
        canvas(
            move |bounds, w, cx| {
                pre.update(cx, |input, _| {
                    input.bounds = bounds;
                    let layout = Layout::new(input, w);
                    let range = input.text.byte_range(input.text.selected.clone());
                    let caret = layout.pos(if input.reversed {
                        range.start
                    } else {
                        range.end
                    });
                    let last = layout.pos(input.text.text.len()).y;
                    input.scroll_y = input
                        .scroll_y
                        .min(caret.y)
                        .max(caret.y + LINE - bounds.size.height)
                        .min(last + LINE - bounds.size.height)
                        .max(px(0.));
                    (layout, caret)
                })
            },
            move |bounds, (layout, caret), w, cx| {
                let input = paint.read(cx);
                let origin = bounds.origin - point(px(0.), input.scroll_y);
                let focused = input.focus.is_focused(w);
                let range = input.text.byte_range(input.text.selected.clone());
                let placeholder = input.placeholder.filter(|_| input.text.text.is_empty());
                w.handle_input(
                    &input.focus,
                    ElementInputHandler::new(bounds, paint.clone()),
                    cx,
                );
                w.with_content_mask(Some(text_layout::mask(bounds)), |w| {
                    if focused && !range.is_empty() {
                        let (a, b) = (layout.pos(range.start), layout.pos(range.end));
                        let mut y = a.y;
                        while y <= b.y {
                            let x = if y == a.y { a.x } else { px(0.) };
                            let end = if y == b.y { b.x } else { bounds.size.width };
                            w.paint_quad(fill(
                                Bounds::new(
                                    origin + point(x, y),
                                    size((end - x).max(px(0.)), LINE),
                                ),
                                chrome_style::selected(),
                            ));
                            y += LINE;
                        }
                    }
                    let mut p = origin;
                    for line in layout.0 {
                        let _ = line.paint(p, LINE, TextAlign::Left, None, w, cx);
                        p.y += line.size(LINE).height;
                    }
                    if let Some(hint) = placeholder {
                        text_layout::shape(
                            w,
                            hint.into(),
                            w.text_style().font(),
                            chrome_style::muted_rgb(),
                        )
                        .paint(origin, LINE, w, cx);
                    }
                    if focused {
                        w.paint_quad(fill(
                            Bounds::new(origin + caret, size(px(1.), LINE)),
                            chrome_style::foreground(),
                        ));
                    }
                });
            },
        )
        .size_full()
        .into_any_element()
    }
}
