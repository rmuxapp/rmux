//! Review renders a bounded page of a local Git snapshot at a time.
#[path = "agent_review_check.rs"]
pub(super) mod check;
#[path = "agent_handoff.rs"]
mod handoff;
use super::*;
use git::ReviewScope::{Branch, Staged, Unstaged};
const FILES: usize = 16;
const LINES: usize = 120;
const SCOPES: [(git::ReviewScope, &str); 3] = [
    (Branch, "Branch"),
    (Staged, "Staged"),
    (Unstaged, "Unstaged"),
];

pub(super) struct Review {
    draft: Option<handoff::Draft>,
    paused_handoff: Option<handoff::Draft>,
    check: check::Check,
    pub(super) data: git::Review,
    files: usize,
    scroll: ScrollHandle,
    file_row: Option<usize>,
    layout: std::cell::Cell<Option<(f32, gpui::Pixels)>>,
    diff_scroll: ScrollHandle,
    warning_jump: std::cell::Cell<Option<usize>>,
    page: usize,
    lines: usize,
    action: Option<&'static str>,
}
impl Review {
    pub(super) fn new(data: git::Review) -> Self {
        let files = data.selected.unwrap_or(0) / FILES;
        let mut file_row = None;
        if let Some(selected) = data.selected {
            let mut parent = "";
            let mut row = 0;
            for (i, file) in data
                .paths
                .iter()
                .enumerate()
                .skip(files * FILES)
                .take(FILES)
            {
                let folder = file.rsplit_once('/').map_or("", |p| p.0);
                if folder != parent {
                    parent = folder;
                    row += 1;
                }
                if i == selected {
                    file_row = Some(row);
                    break;
                }
                row += 1;
            }
        }
        let lines = data.preview.lines;
        Self {
            draft: None,
            paused_handoff: None,
            check: Default::default(),
            action: data.action(),
            data,
            files,
            scroll: ScrollHandle::new(),
            file_row,
            layout: Default::default(),
            diff_scroll: ScrollHandle::new(),
            warning_jump: Default::default(),
            page: 0,
            lines,
        }
    }
    pub(super) fn keep_file_scroll(&mut self, previous: &Self) {
        if self.data.selected.is_some()
            && self.data.scope == previous.data.scope
            && self.files == previous.files
        {
            self.scroll = previous.scroll.clone();
        }
    }
    fn pages(&self) -> usize {
        self.lines.div_ceil(LINES).max(1)
    }
    fn move_page(&mut self, next: bool) {
        let target = if next {
            (self.page + 1).min(self.pages() - 1)
        } else {
            self.page.saturating_sub(1)
        };
        if self.page != target {
            self.page = target;
            self.diff_scroll = ScrollHandle::new();
        }
    }
    fn jump_to_warning(&mut self) {
        if let Some(line) = self.data.preview.first_warning {
            self.page = line / LINES;
            self.diff_scroll = ScrollHandle::new();
            self.warning_jump.set(Some(line % LINES));
        }
    }
    fn file_page(&self, next: bool) -> Option<String> {
        let page = if next {
            self.files + 1
        } else {
            self.files.checked_sub(1)?
        };
        self.data.paths.get(page * FILES).cloned()
    }
    fn next_file(&self, down: bool) -> Option<String> {
        let n = self.data.paths.len() + 1;
        let pos = self.data.selected.map_or(0, |i| i + 1);
        let next = (pos + if down { 1 } else { n - 1 }) % n;
        next.checked_sub(1).map(|i| self.data.paths[i].clone())
    }
}

impl Root {
    fn confirm_index(&mut self, w: &mut Window, cx: &mut Cx) {
        let tools = self.tool();
        if tools.busy || !tools.message.is_empty() {
            return;
        }
        let Some(review) = &tools.patch else { return };
        let tree = &tools.trees[tools.index];
        if tree.locked {
            return;
        }
        let Some(action) = review.action else { return };
        let Some(change) = review.data.index_change() else {
            return;
        };
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        let path = tree.path.clone();
        let branch = tree.branch.clone();
        let scope = review.data.scope;
        let title = format!("{action} this file?");
        let detail = format!(
            "{} on {}\n{:?}\n\nThis updates the Git index for the entire file. Your working copy stays unchanged.",
            path.display(),
            branch,
            review.data.file().unwrap()
        );
        let answer = w.prompt(
            PromptLevel::Warning,
            &title,
            Some(&detail),
            &["Cancel", action],
            cx,
        );
        tools.busy = true;
        let executor = cx.background_executor().clone();
        cx.spawn(async move |root, cx| {
            let confirmed = matches!(answer.await, Ok(1));
            drop(permit);
            let result = if confirmed {
                let dir = path.clone();
                Some(
                    executor
                        .spawn(async move { change.apply(&dir, &branch) })
                        .await,
                )
            } else {
                None
            };
            let _ = root.update(cx, |r, cx| {
                let Some(board) = &mut r.dashboard else {
                    return;
                };
                let t = &mut board.tools;
                if !t.busy
                    || t.patch.is_none()
                    || t.trees.get(t.index).is_none_or(|tree| tree.path != path)
                {
                    return;
                }
                t.busy = false;
                match result {
                    Some(Ok(())) => r.inspect_patch(scope, None, cx),
                    Some(Err(e)) => t.message = e.to_string(),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn review_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) -> bool {
        let Some(review) = &mut self.tool().patch else {
            return false;
        };
        let scope = review.data.scope;
        match key {
            "1" | "2" | "3" => {
                self.inspect_patch(SCOPES[(key.as_bytes()[0] - b'1') as usize].0, None, cx)
            }
            "up" | "down" => {
                let file = review.next_file(key == "down");
                self.inspect_patch(scope, file, cx);
            }
            "[" | "]" => {
                if let Some(file) = review.file_page(key == "]") {
                    self.inspect_patch(scope, Some(file), cx);
                }
            }
            "left" | "right" => review.move_page(key == "right"),
            "pageup" | "pagedown" => {
                let scroll = &review.diff_scroll;
                let mut offset = scroll.offset();
                let page = scroll.bounds().size.height * 0.9;
                offset.y = (offset.y + if key == "pageup" { page } else { -page })
                    .clamp(-scroll.max_offset().height, px(0.));
                scroll.set_offset(offset);
            }
            "j" => review.jump_to_warning(),
            "s" => self.confirm_index(w, cx),
            "t" => self.open_check(w, cx),
            "h" => self.begin_handoff(w, cx),
            "r" => {
                let file = review.data.file().map(str::to_owned);
                self.inspect_patch(scope, file, cx);
            }
            _ => return false,
        }
        true
    }
}

pub(super) fn view(
    review: &Review,
    tree: &git::Tree,
    board: &Dashboard,
    width: f32,
    w: &Window,
    cx: &mut Cx,
) -> Div {
    if let Some(field) = &review.check.field {
        return check::view(review, field, w, cx);
    }
    if let Some(draft) = &review.draft {
        return handoff::view(review, draft, tree, w, cx);
    }
    let data = &review.data;
    let scope = data.scope;
    let stacked = width < 650.;
    // A new ScrollHandle only knows the viewport after its first prepaint.
    // Recheck on resize, but leave manual scrolling alone between changes.
    let layout = (width, w.viewport_size().height);
    if let Some(row) = review.file_row
        && review.layout.replace(Some(layout)) != Some(layout)
    {
        let scroll = review.scroll.clone();
        cx.defer_in(w, move |_, _, cx| {
            scroll.scroll_to_item(row);
            cx.notify();
        });
    }
    if let Some(line) = review.warning_jump.take() {
        // The new page has no viewport bounds until the first prepaint.
        let scroll = review.diff_scroll.clone();
        cx.defer_in(w, move |_, _, cx| {
            scroll.scroll_to_top_of_item(line);
            cx.notify();
        });
    }
    let mut controls = row()
        .child(
            button("patch-back", "‹ Worktrees", false, cx, |r, _, _| {
                let t = r.tool();
                t._scan = None;
                t.message.clear();
                t.patch = None;
            })
            .child(crate::keycap::cap("Esc")),
        )
        .child(title(tree.branch.clone()).mx_2().min_w_0().truncate());
    // Wrap the scope selector as a unit before wrapping its own tabs.
    let mut scopes = row().when(width >= 410., |d| d.flex_none());
    for (i, (kind, label)) in SCOPES.into_iter().enumerate() {
        scopes = scopes.child(tab(
            button(
                ("review-scope", i),
                label,
                scope == kind,
                cx,
                move |r, _, cx| r.inspect_patch(kind, None, cx),
            )
            .child(crate::keycap::cap((i + 1).to_string())),
            scope == kind,
        ));
    }
    controls = controls.child(scopes);
    if !tree.locked
        && !data.locked
        && board.tools.message.is_empty()
        && agent_tasks::path(cx).is_some()
        && let Ok(diff) = &data.diff
    {
        let tests = check::available(cx);
        if tests || !diff.is_empty() {
            let mut actions = row().ml_auto();
            if tests {
                actions = actions.child(
                    button("review-tests", "Tests", false, cx, Root::open_check)
                        .child(crate::keycap::cap("T")),
                );
            }
            if !diff.is_empty() && review.paused_handoff.is_none() {
                actions = actions.child(
                    button("review-handoff", "Hand off", false, cx, Root::begin_handoff)
                        .child(crate::keycap::cap("H")),
                );
            }
            controls = controls.child(actions);
        }
    }
    let mut files = panel()
        .when(!stacked, |d| {
            d.w(px((width * 0.3).clamp(176., 246.))).flex_none()
        })
        .when(stacked, |d| d.w_full())
        .child(button(
            "review-all",
            format!("All tracked files · {}", data.paths.len()),
            data.selected.is_none(),
            cx,
            move |r, _, cx| r.inspect_patch(scope, None, cx),
        ));
    let mut list = div()
        .id(("review-files", review.files))
        .debug_selector(|| "review-file-list".into())
        .track_scroll(&review.scroll)
        .overflow_y_scroll()
        .max_h(px(if stacked { 115. } else { 490. }))
        .flex()
        .flex_col()
        .gap_1();
    let mut parent = "";
    for (i, name) in data
        .paths
        .iter()
        .enumerate()
        .skip(review.files * FILES)
        .take(FILES)
    {
        let (folder, leaf) = name.rsplit_once('/').unwrap_or(("", name));
        if folder != parent {
            parent = folder;
            list = list.child(
                muted(if folder.is_empty() {
                    "./".into()
                } else {
                    format!("{}/", display_path(folder))
                })
                .text_xs()
                .flex_none()
                .line_clamp(2)
                .overflow_hidden(),
            );
        }
        let file = name.clone();
        let hint = display_path(name);
        list = list.child(
            button(
                ("review-file", i),
                "",
                data.selected == Some(i),
                cx,
                move |r, _, cx| r.inspect_patch(scope, Some(file.clone()), cx),
            )
            .when(data.selected == Some(i), |b| {
                b.debug_selector(|| "review-selected-file".into())
            })
            .tooltip(move |_, cx| {
                cx.new(|_| crate::control_hint::ControlHint(hint.clone().into()))
                    .into()
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(crate::tab_presentation::tail_text(display_path(leaf))),
            )
            .when(!folder.is_empty(), |d| d.ml_2())
            .flex_none()
            .overflow_hidden(),
        );
    }
    files = files.child(list);
    let pages = data.paths.len().div_ceil(FILES);
    if pages > 1 {
        let mut nav = row().child(muted(format!("{} / {pages}", review.files + 1)));
        for (i, next) in [false, true].into_iter().enumerate() {
            if let Some(file) = review.file_page(next) {
                nav = nav.child(
                    button(
                        ("more-files", i),
                        if next { "Next" } else { "Prev" },
                        false,
                        cx,
                        move |r, _, cx| r.inspect_patch(scope, Some(file.clone()), cx),
                    )
                    .child(crate::keycap::cap(if next { "]" } else { "[" })),
                );
            }
        }
        files = files.child(nav);
    }
    let mut log = panel()
        .when(!stacked, |d| d.flex_1())
        .when(stacked, |d| d.w_full());
    if let Some(path) = data.file() {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        log = log.child(title(display_path(name)).text_base());
        if !folder.is_empty() {
            log = log.child(muted(format!("{}/", display_path(folder))).text_xs());
        }
    } else {
        log = log.child(title("All tracked changes").text_base());
    }
    if !tree.locked
        && !data.locked
        && board.tools.message.is_empty()
        && let Some(action) = review.action
    {
        log = log.child(
            row()
                .child(
                    button("review-index", action, false, cx, Root::confirm_index)
                        .child(crate::keycap::cap("S")),
                )
                .child(muted("Entire file")),
        );
    }
    if let Some(line) = data.preview.first_warning {
        let mut reasons = Vec::new();
        if data.preview.clipped > 0 {
            reasons.push(format!("{} clipped", data.preview.clipped));
        }
        if data.preview.controls > 0 {
            reasons.push(format!("{} with escaped controls", data.preview.controls));
        }
        log = log.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .border_l_2()
                .border_color(color::warning())
                .pl_2()
                .child(
                    row().child(badge("Read only", color::warning())).child(
                        button(
                            "review-warning",
                            format!("Jump to line {}", line + 1),
                            false,
                            cx,
                            |r, _, _| {
                                if let Some(v) = &mut r.tool().patch {
                                    v.jump_to_warning();
                                }
                            },
                        )
                        .child(crate::keycap::cap("J")),
                    ),
                )
                .child(muted(format!(
                    "Diff lines · {}. Verify in Git.",
                    reasons.join(" · ")
                ))),
        );
    }
    if review.pages() > 1 {
        let mut nav = row().child(muted(format!(
            "Lines {}–{} of {}",
            review.page * LINES + 1,
            ((review.page + 1) * LINES).min(review.lines),
            review.lines
        )));
        for (i, next) in [false, true].into_iter().enumerate() {
            if if next {
                review.page + 1 < review.pages()
            } else {
                review.page > 0
            } {
                nav = nav.child(
                    button(
                        ("diff-page", i),
                        if next { "Next" } else { "Previous" },
                        false,
                        cx,
                        move |r, _, _| {
                            if let Some(v) = &mut r.tool().patch {
                                v.move_page(next);
                            }
                        },
                    )
                    .child(crate::keycap::cap(if next {
                        "→"
                    } else {
                        "←"
                    })),
                );
            }
        }
        log = log.child(nav);
    }
    match &data.diff {
        Err(e) => {
            log = log.child(muted(format!(
                "Preview unavailable. {e} Select a smaller file or inspect it in Git."
            )))
        }
        Ok(diff) if diff.is_empty() => {
            log = log.child(muted("No tracked changes in this selection."))
        }
        Ok(_) if data.binary_file() => {
            log = log
                .child(row().child(badge("Binary file", color::muted())))
                .child(muted("No text preview. Inspect this file in Git."));
        }
        Ok(diff) => {
            let mut code = div()
                .id(("review-lines", review.page))
                .font_family(FONT_FAMILY)
                .text_xs()
                .overflow_scroll()
                .track_scroll(&review.diff_scroll)
                .max_h(px(510.))
                .w_full();
            for line in diff.lines().skip(review.page * LINES).take(LINES) {
                code = code.child(diff_line(line));
            }
            if review.lines.saturating_sub(review.page * LINES) > 24 {
                log = log.child(row().child(crate::keycap::pair("PgUp/PgDn", "Scroll diff")));
            }
            log = log.child(code);
        }
    }
    let mut content = div().flex().flex_col().gap_3().child(controls);
    if review.paused_handoff.is_some() && board.tools.message.is_empty() {
        content = content.child(
            panel().gap_2().debug_selector(|| "handoff-recheck".into())
                .child(row()
                    .child(badge("Changes since review", color::warning()))
                    .child(primary(button("handoff-continue", "Continue draft", false, cx, Root::begin_handoff))
                        .child(crate::keycap::cap("H")).ml_auto()))
                .child(muted("Nothing saved. Check the updated diff below. Changing the selection or leaving Review clears the draft.")),
        );
    }
    if tree.locked || data.locked {
        let reason = if data.checkout.branch.starts_with("Detached · ") {
            "Read only · Detached HEAD"
        } else if data.locked {
            "Read only · Git has locked this worktree"
        } else {
            "Read only · Refresh Worktrees to check access"
        };
        content = content.child(muted(reason));
    }
    if let Some(result) = check::summary(review) {
        content = content.child(result);
    }
    let prefs = cx.global::<Preferences>();
    if prefs.agents_previews && !prefs.agents_privacy {
        for card in board.cards.iter().filter(|c| {
            c.directory
                .as_ref()
                .is_some_and(|dir| board.tools.tree_aliases.get(dir).unwrap_or(dir) == &tree.path)
                && (!board.local || c.window.is_none())
                && c.branch.as_ref().is_none_or(|b| b == &tree.branch)
        }) {
            if let Some(line) = card
                .lines
                .iter()
                .rev()
                .find(|s| super::super::test_summary(s))
            {
                content = content.child(muted(format!(
                    "Terminal · {} · {} · {} · {} · Revision unverified",
                    card.app, card.name, card.location, line
                )));
            }
        }
    }
    content.child(
        div()
            .flex()
            .items_start()
            .gap_3()
            .when(stacked, |d| d.flex_col())
            .child(files)
            .child(log),
    )
}

fn display_path(path: &str) -> String {
    if path.chars().any(|c| c == '\t' || git::review_control(c)) {
        format!("{path:?}")
    } else {
        path.to_owned()
    }
}

fn short_index(line: &str) -> Option<String> {
    let rest = line.strip_prefix("index ")?;
    let (ids, mode) = rest.split_once(' ').unwrap_or((rest, ""));
    let (before, after) = ids.split_once("..")?;
    if ![before, after]
        .iter()
        .all(|s| s.len() >= 12 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return None;
    }
    Some(format!("index {}..{} {mode}", &before[..10], &after[..10]))
}

fn preview_text(line: &str) -> String {
    use std::fmt::Write;
    let mut text = String::new();
    let (visible, _) = git::preview_line(line);
    for c in visible.chars() {
        if git::review_control(c) {
            write!(text, "[U+{:04X}]", c as u32).unwrap();
        } else {
            text.push(c);
        }
    }
    if visible.len() != line.len() {
        text.push_str(" … [line clipped]");
    }
    text
}

fn diff_line(line: &str) -> Div {
    let index = short_index(line);
    let line = index.as_deref().unwrap_or(line);
    let header = line.starts_with("+++ ")
        || line.starts_with("--- ")
        || line.starts_with("diff --git ")
        || line.starts_with("@@");
    let tint = match line.as_bytes().first() {
        _ if index.is_some() => color::muted(),
        _ if header => color::accent(),
        Some(b'+') => color::success(),
        Some(b'-') => color::danger(),
        _ => color::foreground(),
    };
    let text = preview_text(line);
    let escaped = line.chars().any(git::review_control);
    let spans = if escaped {
        Vec::new()
    } else if !header && text.starts_with([' ', '+', '-']) {
        tokens(&text)
    } else {
        vec![]
    };
    div()
        .whitespace_nowrap()
        .text_color(if escaped { color::warning() } else { tint })
        .child(gpui::StyledText::new(text).with_highlights(spans))
}

// Single-line lexical highlighting leaves the diff marker visible.
fn tokens(line: &str) -> Vec<(std::ops::Range<usize>, gpui::HighlightStyle)> {
    let mut spans = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 1;
    while i < bytes.len() {
        let start = i;
        let ch = bytes[i];
        i += 1;
        let tint = match ch {
            b'/' if bytes.get(i) == Some(&b'/') => {
                i = bytes.len();
                color::muted()
            }
            b'#' if bytes.get(i) != Some(&b'[') => {
                i = bytes.len();
                color::muted()
            }
            b'"' | b'\'' | b'`' => {
                while i < bytes.len() {
                    let c = bytes[i];
                    i += 1;
                    if c == ch {
                        break;
                    }
                    if c == b'\\' && i < bytes.len() {
                        i += 1;
                    }
                }
                color::warning()
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'0'..=b'9' => {
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                if ch.is_ascii_digit() {
                    color::warning()
                } else if matches!(
                    &line[start..i],
                    "let"
                        | "fn"
                        | "const"
                        | "import"
                        | "from"
                        | "return"
                        | "async"
                        | "await"
                        | "pub"
                        | "struct"
                        | "use"
                        | "impl"
                        | "enum"
                        | "match"
                        | "if"
                        | "else"
                        | "for"
                        | "while"
                        | "def"
                        | "function"
                        | "class"
                        | "export"
                        | "var"
                        | "type"
                        | "true"
                        | "false"
                        | "null"
                        | "mut"
                        | "new"
                        | "interface"
                        | "in"
                        | "as"
                        | "try"
                        | "catch"
                        | "throw"
                        | "break"
                        | "continue"
                ) {
                    color::accent()
                } else {
                    continue;
                }
            }
            _ => continue,
        };
        spans.push((
            start..i,
            gpui::HighlightStyle {
                color: Some(tint.into()),
                ..Default::default()
            },
        ));
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::{Branch, Review, display_path, git, short_index, tokens};
    #[test]
    fn agent_review_visible_control_limits() {
        let plain = "名".repeat(2048);
        let ordinary = git::Preview::inspect(&format!("+\tlet café = 1;\r\n{plain}\n"));
        assert_eq!(ordinary.first_warning, None);
        assert_eq!(super::preview_text(&plain), plain);
        assert_eq!(
            super::preview_text("+\u{202e}text\r\u{1b}\u{2069}"),
            "+[U+202E]text[U+000D][U+001B][U+2069]"
        );
        let many = "\u{200e}".repeat(257);
        assert_eq!(
            super::preview_text(&many),
            format!("{} … [line clipped]", "[U+200E]".repeat(256))
        );
        let stats = git::Preview::inspect(&format!("ok\n{plain}a\u{2067}\n{many}\n"));
        assert_eq!(
            (stats.first_warning, stats.controls, stats.clipped),
            (Some(1), 2, 2)
        );
    }
    #[test]
    fn agent_review_navigation_and_unicode() {
        let mut r = Review::new(git::Review {
            scope: Branch,
            head: String::new(),
            locked: false,
            checkout: crate::agent_tasks::Checkout {
                root: Default::default(),
                git_dir: Default::default(),
                branch: String::new(),
                filesystem_id: None,
            },
            paths: (0..18).map(|n| format!("src/{n}")).collect(),
            selected: Some(17),
            preview: git::Preview::inspect(&"x\n".repeat(501)),
            diff: Ok("x\n".repeat(501)),
        });
        assert_eq!(r.files, 1);
        assert_eq!(display_path("a\nb"), r#""a\nb""#);
        assert_eq!(
            short_index("index 0123456789abc..fedcba9876543 100644").unwrap(),
            "index 0123456789..fedcba9876 100644"
        );
        assert_eq!(r.next_file(false).as_deref(), Some("src/16"));
        assert!(r.next_file(true).is_none());
        assert_eq!(r.pages(), 5);
        for _ in 0..10 {
            r.move_page(true);
        }
        assert_eq!(r.page, 4);
        let code = r#"+let 名 = "café 🧪"; // ✓"#;
        let parts: Vec<_> = tokens(code)
            .into_iter()
            .map(|(range, _)| &code[range])
            .collect();
        assert_eq!(parts, ["let", r#""café 🧪""#, "// ✓"]);
    }
}

#[cfg(all(test, unix, feature = "ui-tests"))]
mod keyboard {
    use super::{Staged, git};
    #[gpui::test]
    fn agent_review_long_paths_and_exact_index_target(cx: &mut gpui::TestAppContext) {
        use crate::window_view::agent_ui_tests::{setup, workspace};
        let (_dir, path) = git::fixture().unwrap();
        let folder = "packages/checkout/mobile/payment/validation";
        std::fs::create_dir_all(path.join(folder)).unwrap();
        let name = |i| format!("{folder}/validate-payment-transaction-with-retry-[{i:02}].ts");
        for i in 0..18 {
            std::fs::write(path.join(name(i)), format!("retry({i})\n").repeat(150)).unwrap();
        }
        std::fs::write(path.join("icon.bin"), [0, 1, 2]).unwrap();
        git::git(&path, &["add", "."]).unwrap();
        setup(cx);
        let (root, cx) = cx.add_window_view(workspace);
        cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(880.)));
        cx.simulate_keystrokes("ctrl-alt-a");
        cx.update(|w, cx| {
            root.update(cx, |r, cx| {
                r.show_agent_tools("g", Some(path.clone()), w, cx)
            })
        });
        cx.run_until_parked();
        for key in ["enter", "2", "down", "s"] {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
        }
        assert!(cx.pending_prompt().is_none());
        cx.update(|_, cx| {
            let review = root
                .read(cx)
                .dashboard
                .as_ref()
                .unwrap()
                .tools
                .patch
                .as_ref()
                .unwrap();
            assert!(review.data.binary_file());
            assert!(review.data.index_change().is_none());
        });
        for key in ["]", "up"] {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
        }
        for width in [1280., 760.] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(820.)));
            cx.run_until_parked();
            let list = cx.debug_bounds("review-file-list").unwrap();
            let file = cx.debug_bounds("review-selected-file").unwrap();
            assert!(
                file.top() >= list.top() && file.bottom() <= list.bottom(),
                "{file:?} vs {list:?}"
            );
        }
        cx.simulate_keystrokes("pagedown");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let review = root
                .read(cx)
                .dashboard
                .as_ref()
                .unwrap()
                .tools
                .patch
                .as_ref()
                .unwrap();
            assert!(review.diff_scroll.offset().y < gpui::px(0.));
            assert_eq!(review.data.file(), Some(name(14).as_str()));
        });
        cx.simulate_keystrokes("right");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let review = root
                .read(cx)
                .dashboard
                .as_ref()
                .unwrap()
                .tools
                .patch
                .as_ref()
                .unwrap();
            assert_eq!(review.page, 1);
            assert_eq!(review.diff_scroll.offset().y, gpui::px(0.));
        });
        cx.simulate_keystrokes("s");
        cx.run_until_parked();
        let (title, detail) = cx.pending_prompt().unwrap();
        assert!(title.contains("Unstage") && detail.contains(&name(14)));
        cx.simulate_prompt_answer("Unstage");
        cx.run_until_parked();
        let staged = git::review(&path, &path, Staged, None).unwrap();
        assert_eq!(staged.paths.len(), 18);
        assert!(!staged.paths.contains(&name(14)));
        assert!(staged.paths.contains(&name(13)) && staged.paths.contains(&name(15)));
        assert!(path.join(name(14)).is_file());
    }

    #[gpui::test]
    fn agent_review_jump_to_hidden_changes(cx: &mut gpui::TestAppContext) {
        use crate::window_view::agent_ui_tests::{setup, workspace};
        let (_dir, path) = git::fixture().unwrap();
        let file = "checkout.ts";
        let mut code = (1..=152)
            .map(|i| format!("export const item{i} = {i};\n"))
            .collect::<String>();
        code.push_str("// Check \u{202e}price\u{202c} before payment\n");
        code.push_str(&format!("const label = '{}';\n", "x".repeat(2050)));
        code.push_str(&"validateTotal(cart);\n".repeat(32));
        std::fs::write(path.join(file), &code).unwrap();
        git::git(&path, &["add", file]).unwrap();
        setup(cx);
        let h = cx.add_window(workspace);
        cx.simulate_window_resize(h.into(), gpui::size(gpui::px(1280.), gpui::px(880.)));
        cx.run_until_parked();
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a");
        h.update(cx, |r, w, cx| {
            r.show_agent_tools("g", Some(path.clone()), w, cx)
        })
        .unwrap();
        cx.run_until_parked();
        for key in ["enter", "2", "down", "s", "j"] {
            cx.simulate_keystrokes(h.into(), key);
            cx.run_until_parked();
        }
        assert!(cx.pending_prompt().is_none());
        h.update(cx, |r, _, _| {
            let review = r.tool().patch.as_ref().unwrap();
            assert_eq!(review.data.file(), Some(file));
            assert_eq!(review.page, 1);
            let warning = &review.data.preview;
            assert_eq!((warning.controls, warning.clipped), (1, 1));
            assert!(review.data.index_change().is_none());
            let scroll = &review.diff_scroll;
            let bounds = scroll
                .bounds_for_item(warning.first_warning.unwrap() % super::LINES)
                .unwrap();
            assert!(
                (bounds.top() + scroll.offset().y - scroll.bounds().top()).abs() <= gpui::px(1.)
            );
        })
        .unwrap();
        assert_eq!(git::git(&path, &["show", ":checkout.ts"]).unwrap(), code);
    }

    #[gpui::test]
    fn agent_review_keyboard_and_confirmation(cx: &mut gpui::TestAppContext) {
        use crate::window_view::agent_ui_tests::{setup, workspace};
        let (_dir, path) = git::fixture().unwrap();
        std::fs::write(path.join("shared file"), "new value\n").unwrap();
        setup(cx);
        let h = cx.add_window(workspace);
        cx.run_until_parked();
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a");
        h.update(cx, |r, w, cx| {
            r.show_agent_tools("g", Some(path.clone()), w, cx)
        })
        .unwrap();
        cx.run_until_parked();
        for key in ["enter", "3", "down", "s"] {
            cx.simulate_keystrokes(h.into(), key);
            cx.run_until_parked();
        }
        let (title, detail) = cx.pending_prompt().expect("stage confirmation");
        assert!(title.contains("Stage") && detail.contains("shared file"));
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert!(
            git::review(&path, &path, Staged, None)
                .unwrap()
                .paths
                .is_empty()
        );
        cx.simulate_keystrokes(h.into(), "s");
        std::fs::write(path.join("shared file"), "base\n").unwrap();
        cx.simulate_prompt_answer("Stage");
        cx.run_until_parked();
        h.update(cx, |r, _, _| assert!(!r.tool().message.is_empty()))
            .unwrap();
        cx.simulate_keystrokes(h.into(), "r");
        cx.run_until_parked();
        h.update(cx, |r, _, _| {
            assert!(r.tool().message.is_empty());
            assert!(r.tool().patch.as_ref().unwrap().data.paths.is_empty());
        })
        .unwrap();
        std::fs::write(path.join("shared file"), "new value\n").unwrap();
        for key in ["r", "down", "s"] {
            cx.simulate_keystrokes(h.into(), key);
            cx.run_until_parked();
        }
        cx.simulate_prompt_answer("Stage");
        cx.run_until_parked();
        assert_eq!(
            git::review(&path, &path, Staged, None).unwrap().paths,
            ["shared file"]
        );
        cx.simulate_keystrokes(h.into(), "escape");
        h.update(cx, |r, _, _| {
            assert!(r.tool().patch.is_none() && r.tool().active())
        })
        .unwrap();
    }
}
