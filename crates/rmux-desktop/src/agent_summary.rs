//! Point-in-time agent, worktree and task board summary. No automatic model calls.
use super::*;
use crate::{
    agent_tasks as tasks,
    text_field::{EditEvent, TextField},
};
use std::{
    collections::BTreeSet,
    path::PathBuf,
    time::{Duration, Instant},
};
#[path = "agent_summary_ai.rs"]
mod ai;

use super::feed::{MIN_SPLIT as SPLIT, PANEL as WIDTH};
const LIMIT: usize = 16;
fn clean(text: &str, max: usize) -> String {
    text.chars()
        .filter(|c| !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[derive(Default, serde::Serialize)]
struct Reports {
    working: usize,
    quiet: usize,
    blocked_or_failed: usize,
    completed: usize,
    idle: usize,
}
#[derive(Default, serde::Serialize)]
struct Queue {
    ready: usize,
    waiting: usize,
    running: usize,
    review: usize,
    failed: usize,
    approved: usize,
    #[serde(skip)]
    next: Vec<(String, bool)>,
}
impl Queue {
    fn from_board(board: &tasks::Board) -> Self {
        let mut q = Self::default();
        for item in &board.items {
            use tasks::Phase::*;
            match item.phase {
                Queued => {
                    let ready = board.ready(item);
                    if ready {
                        q.ready += 1
                    } else {
                        q.waiting += 1
                    }
                    q.next.push((clean(&item.spec.workspace, 50), ready));
                }
                Running => q.running += 1,
                Review => q.review += 1,
                Failed => q.failed += 1,
                Done => q.approved += 1,
                Cancelled => {}
            }
        }
        q.next.sort_by_key(|(_, ready)| !*ready);
        q.next.truncate(4);
        q
    }
}

#[derive(Default)]
struct Snapshot {
    reports: Reports,
    completed: Vec<String>,
    changes: Vec<(String, git::Changes)>,
    names: Vec<String>,
    unavailable: usize,
    queue: Option<Queue>,
}
impl Snapshot {
    fn capture(board: &Dashboard) -> (Self, BTreeSet<PathBuf>) {
        let mut s = Self::default();
        let mut dirs = BTreeSet::new();
        for card in board
            .cards
            .iter()
            .filter(|c| !board.local || c.window.is_none())
        {
            match card.state {
                State::Working if card.quiet => s.reports.quiet += 1,
                State::Working => s.reports.working += 1,
                State::Blocked | State::Error => s.reports.blocked_or_failed += 1,
                State::Idle => s.reports.idle += 1,
                State::Done => {
                    s.reports.completed += 1;
                    if s.completed.len() < 4 {
                        s.completed.push(clean(
                            if card.task.is_empty() {
                                &card.name
                            } else {
                                &card.task
                            },
                            90,
                        ));
                    }
                }
            }
            if let Some(path) = &card.directory {
                dirs.insert(path.clone());
            } else {
                s.unavailable += 1
            }
        }
        (s, dirs)
    }
    fn scan(&mut self, dirs: BTreeSet<PathBuf>, path: PathBuf, stop: async_channel::Receiver<()>) {
        self.queue = tasks::load(&path).ok().as_ref().map(Queue::from_board);
        let mut roots = BTreeSet::new();
        self.unavailable += dirs.len().saturating_sub(LIMIT);
        for dir in dirs.into_iter().take(LIMIT) {
            if stop.is_closed() {
                return;
            }
            let Ok(root) = git::worktree_root(&dir) else {
                self.unavailable += 1;
                continue;
            };
            if !roots.insert(root.clone()) {
                continue;
            }
            if stop.is_closed() {
                return;
            }
            let Ok((files, stats)) = git::changes(&root, "HEAD") else {
                self.unavailable += 1;
                continue;
            };
            let name = clean(&root.file_name().unwrap_or_default().to_string_lossy(), 60);
            self.changes.push((name, stats));
            for file in files.into_iter().take(12 - self.names.len()) {
                self.names.push(clean(&file, 120));
            }
        }
    }
    fn totals(&self) -> git::Changes {
        let mut total = git::Changes {
            files: 0,
            added: 0,
            removed: 0,
        };
        for (_, s) in &self.changes {
            total.files += s.files;
            total.added += s.added;
            total.removed += s.removed;
        }
        total
    }
    fn facts(&self, files: bool) -> String {
        let total = self.totals();
        let mut data = serde_json::json!({
            "visible_live_reports":self.reports,
            "profile_task_board":self.queue,
            "unavailable_or_skipped_locations":self.unavailable,
            "git":{"worktrees":self.changes.len(),"files_including_untracked":total.files,"tracked_insertions":total.added,"tracked_deletions":total.removed}
        });
        if files {
            data["sample_relative_filenames"] = serde_json::json!(self.names);
        }
        data.to_string()
    }
}
pub(super) struct Panel {
    path: PathBuf,
    snapshot: Option<Snapshot>,
    scroll: ScrollHandle,
    fields: [Entity<TextField>; 2],
    setup: bool,
    include_names: bool,
    draft: Option<String>,
    message: String,
    stop: Option<async_channel::Sender<()>>,
    started: Instant,
    previews: bool,
    completed: bool,
}
impl Panel {
    pub(super) fn can_leave(&self) -> bool {
        !self.setup && self.stop.is_none() && self.draft.is_none()
    }
    fn valid(&self, cx: &App) -> bool {
        let p = cx.global::<Preferences>();
        tasks::path(cx).as_ref() == Some(&self.path)
            && p.agents_previews == self.previews
            && p.agents_completed == self.completed
    }
    fn data(&self, cx: &App) -> anyhow::Result<ai::RequestData> {
        anyhow::ensure!(
            self.valid(cx) && self.setup && self.stop.is_none(),
            "Refresh the summary first."
        );
        let Some(s) = &self.snapshot else {
            anyhow::bail!("Waiting for local data.")
        };
        ai::RequestData::new(
            self.fields[0].read(cx).value(),
            self.fields[1].read(cx).value(),
            s.facts(self.include_names),
        )
    }
}
impl Dashboard {
    pub(super) fn summary_visible(&self) -> bool {
        self.summary.is_some() && !self.feed.open()
    }
    pub(super) fn summary_width(&self, width: f32) -> f32 {
        if self.pinned || (self.summary.is_some() && width >= SPLIT) {
            width - WIDTH
        } else {
            self.feed.width(width)
        }
    }
    pub(super) fn clear_private_summary(&mut self, cx: &App) {
        if self.summary.as_ref().is_some_and(|s| !s.valid(cx)) {
            self.summary = None
        }
    }
}

impl WorkspaceWindow {
    fn open_summary(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = tasks::path(cx) else { return };
        let Some(b) = self.dashboard.as_mut() else {
            return;
        };
        if b.tools.active() {
            return;
        }
        b.pane_focused = true;
        b.feed = feed::Panel::default();
        b.focus.focus(w);
        let (mut snapshot, dirs) = Snapshot::capture(b);
        let previous = b.summary.take().filter(|p| p.valid(cx));
        let mut fields = ["".to_owned(), "11434".to_owned()];
        if let Some(p) = previous {
            fields = p.fields.each_ref().map(|f| f.read(cx).value().to_owned());
        }
        let fields = fields.map(|value| {
            let field = cx.new(|cx| TextField::new(&value, cx));
            cx.subscribe_in(&field, w, |root, field, event: &EditEvent, w, cx| {
                let Some(b) = root.dashboard.as_mut() else {
                    return;
                };
                let Some(p) = b.summary.as_mut().filter(|p| p.fields.contains(field)) else {
                    return;
                };
                match event {
                    EditEvent::Submitted { .. } | EditEvent::Cancelled => b.focus.focus(w),
                    EditEvent::Changed(_) => p.message.clear(),
                }
                cx.notify();
            })
            .detach();
            field
        });
        let token = fields[0].entity_id();
        let (tx, rx) = async_channel::bounded(1);
        let prefs = cx.global::<Preferences>();
        b.summary = Some(Panel {
            path: path.clone(),
            snapshot: None,
            fields,
            scroll: ScrollHandle::new(),
            setup: false,
            include_names: false,
            draft: None,
            message: String::new(),
            stop: Some(tx),
            started: Instant::now(),
            previews: prefs.agents_previews,
            completed: prefs.agents_completed,
        });
        let job = cx.background_executor().spawn(async move {
            snapshot.scan(dirs, path, rx);
            snapshot
        });
        cx.spawn(async move |root, cx| {
            let snapshot = job.await;
            let _ = root.update(cx, |root, cx| {
                if let Some(p) = root
                    .dashboard
                    .as_mut()
                    .and_then(|b| b.summary.as_mut())
                    .filter(|p| p.fields[0].entity_id() == token && p.valid(cx))
                {
                    p.stop = None;
                    p.snapshot = Some(snapshot);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
    fn confirm_summary(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.dashboard.as_mut().and_then(|b| b.summary.as_mut()) else {
            return;
        };
        let request = match p.data(cx) {
            Ok(r) => r,
            Err(e) => {
                p.message = e.to_string();
                cx.notify();
                return;
            }
        };
        let token = p.fields[0].entity_id();
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        let detail = format!(
            "Send {} to {} at 127.0.0.1:{}? The server may retain or forward data. No task prompts, diffs or terminal output are included.",
            if p.include_names {
                "counts and the listed relative filenames"
            } else {
                "counts only"
            },
            request.model,
            request.port
        );
        let answer = w.prompt(
            PromptLevel::Warning,
            "Generate an AI handoff?",
            Some(&detail),
            &["Cancel", "Generate"],
            cx,
        );
        cx.spawn_in(w, async move |root, cx| {
            let confirmed = matches!(answer.await, Ok(1));
            drop(permit);
            if !confirmed {
                return;
            }
            let _ = root.update(cx, |root, cx| {
                let Some(p) = root.dashboard.as_mut().and_then(|b| b.summary.as_mut()) else {
                    return;
                };
                if p.fields[0].entity_id() != token || p.data(cx).ok().as_ref() != Some(&request) {
                    return;
                }
                let (tx, rx) = async_channel::bounded(1);
                let (stop, cancel) = async_channel::bounded(1);
                if std::thread::Builder::new()
                    .name("rmux-summary".into())
                    .spawn(move || {
                        if !cancel.is_closed() {
                            let _ =
                                tx.send_blocking(ai::run(request, cancel, Duration::from_secs(60)));
                        }
                    })
                    .is_err()
                {
                    p.message = "Could not start summary worker.".into();
                    cx.notify();
                    return;
                }
                p.stop = Some(stop);
                p.message.clear();
                p.setup = false;
                p.draft = None;
                p.scroll = ScrollHandle::new();
                cx.notify();
                cx.spawn(async move |root, cx| {
                    let result = rx.recv().await;
                    let _ = root.update(cx, |root, cx| {
                        if let Some(p) = root
                            .dashboard
                            .as_mut()
                            .and_then(|b| b.summary.as_mut())
                            .filter(|p| p.fields[0].entity_id() == token && p.valid(cx))
                        {
                            p.stop = None;
                            match result {
                                Ok(Ok(text)) => p.draft = Some(text),
                                Ok(Err(e)) => p.message = e.to_string(),
                                Err(_) => p.message = "Summary worker stopped.".into(),
                            }
                            cx.notify();
                        }
                    });
                })
                .detach();
            });
        })
        .detach();
    }
    pub(super) fn summary_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(b) = self.dashboard.as_mut() else {
            return false;
        };
        if b.tools.active() {
            return false;
        }
        if !b.focus.is_focused(w) {
            if let Some(p) = &b.summary
                && p.setup
                && key == "tab"
            {
                if p.fields[0].read(cx).focus.is_focused(w) {
                    p.fields[1].read(cx).focus.focus(w)
                } else {
                    b.focus.focus(w)
                }
                return true;
            }
            return false;
        }
        if key == "s" {
            b.pane_focused = true;
        } else if b.pinned && !b.pane_focused {
            return false;
        }
        if b.feed.open() && b.summary.is_some() {
            if key == "s" {
                b.feed = feed::Panel::default();
                return true;
            }
            return false;
        }
        if b.summary.is_none() {
            if key != "s" || tasks::path(cx).is_none() {
                return false;
            }
            self.open_summary(w, cx);
            return true;
        }
        let p = b.summary.as_mut().unwrap();
        match key {
            "escape" if p.setup => {
                p.setup = false;
                p.message.clear();
            }
            "escape" if b.pinned => b.pane_focused = false,
            "s" if b.pinned => {}
            "escape" | "s" => b.summary = None,
            "r" => self.open_summary(w, cx),
            "w" => {
                b.toggle_scope();
                self.open_summary(w, cx);
            }
            "a" if p.snapshot.is_some() && p.stop.is_none() => {
                p.setup = !p.setup;
                p.include_names = false;
                p.message.clear();
                p.scroll = ScrollHandle::new();
                if p.setup {
                    p.fields[0].read(cx).focus.focus(w)
                }
            }
            "tab" if p.setup => p.fields[0].read(cx).focus.focus(w),
            "p" if p.setup => p.include_names = !p.include_names,
            "enter" if p.setup => self.confirm_summary(w, cx),
            "up" | "down" | "home" | "end" => {
                let mut offset = p.scroll.offset();
                offset.y = match key {
                    "home" => px(0.),
                    "end" => -p.scroll.max_offset().height,
                    "up" => offset.y + px(60.),
                    _ => offset.y - px(60.),
                };
                p.scroll.set_offset(offset);
            }
            "f" => self.toggle_activity(w, cx),
            "i" | "b" | "h" | "g" | "n" | "d" => {
                b.summary = None;
                return false;
            }
            _ => {}
        }
        true
    }
}

fn action(
    key: &'static str,
    label: &'static str,
    active: bool,
    cx: &Context<WorkspaceWindow>,
) -> Stateful<Div> {
    tools::button(
        SharedString::from(format!("agent-summary-{key}-{label}")),
        label,
        active,
        cx,
        move |r, w, cx| {
            if let Some(b) = &mut r.dashboard {
                b.pane_focused = true;
                b.focus.focus(w)
            }
            r.summary_key(key, w, cx);
        },
    )
    .child(crate::keycap::cap(match key {
        "escape" => "Esc".into(),
        "enter" => "↵".into(),
        _ => key.to_uppercase(),
    }))
}
fn note(s: impl Into<SharedString>) -> Div {
    tools::muted(s).text_xs().line_height(px(17.))
}
fn line() -> Div {
    div().flex().flex_wrap().items_center().gap_2()
}
fn section(label: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .py_3()
        .border_t_1()
        .border_color(color::border())
        .child(tools::title(label).text_base())
}
fn details(p: &Panel, s: &Snapshot, cx: &Context<WorkspaceWindow>) -> Div {
    let mut content = div().flex().flex_col().text_sm().gap_2();
    if !p.message.is_empty() {
        content = content.child(note(p.message.clone()).text_color(color::warning()));
    }
    if p.setup {
        let mut setup = section("AI handoff")
            .child(note(
                "Use a trusted chat completions server on this computer. It may forward requests.",
            ))
            .child(note("Model name"))
            .child(
                div()
                    .rounded_md()
                    .border_1()
                    .border_color(color::border())
                    .p_2()
                    .child(p.fields[0].clone()),
            )
            .child(
                line().child(note("127.0.0.1  ·  Port")).child(
                    div()
                        .w(px(92.))
                        .rounded_md()
                        .border_1()
                        .border_color(color::border())
                        .p_1()
                        .child(p.fields[1].clone()),
                ),
            )
            .child(note(
                "Shares report, Git and task counts. No terminal text, prompts or source code.",
            ));
        if !s.names.is_empty() {
            setup = setup.child(action(
                "p",
                if p.include_names {
                    "✓ Include filenames"
                } else {
                    "+ Include filenames"
                },
                p.include_names,
                cx,
            ));
            if p.include_names {
                for name in &s.names {
                    setup = setup.child(note(name.clone()));
                }
            }
        }
        content = content.child(setup.child(
            line().child(action("a", "Back", false, cx)).child(action(
                "enter",
                "Review request",
                true,
                cx,
            )),
        ));
    } else if p.stop.is_some() {
        content = content.child(note("Generating AI handoff… Close to stop waiting."));
    } else {
        if let Some(draft) = &p.draft {
            content = content.child(
                section("AI handoff")
                    .child(div().text_sm().child(draft.clone()))
                    .child(note("AI-generated · Verify against the snapshot.")),
            );
        }
        content = content.child(
            line()
                .child(action("a", "AI handoff", false, cx))
                .child(action("r", "Refresh", false, cx)),
        );
    }
    let reports = &s.reports;
    let attention = reports.quiet + reports.blocked_or_failed;
    let mut activity = section("Agent reports").child(
        line()
            .child(tools::badge(
                format!("{} working", reports.working),
                color::accent(),
            ))
            .child(tools::badge(
                format!("{} done", reports.completed),
                color::success(),
            ))
            .child(tools::badge(
                format!(
                    "{attention} {} attention",
                    if attention == 1 { "needs" } else { "need" }
                ),
                color::warning(),
            )),
    );
    if reports.idle != 0 || reports.quiet != 0 {
        activity = activity.child(note(format!(
            "{} idle · {} quiet",
            reports.idle, reports.quiet
        )));
    }
    for task in &s.completed {
        activity = activity.child(
            div()
                .line_clamp(2)
                .overflow_hidden()
                .child(format!("✓  {task}")),
        );
    }
    let mut changes = section("Changes since HEAD");
    if s.changes.is_empty() {
        changes = changes.child(note("No local Git changeset available."));
    } else {
        let total = s.totals();
        changes = changes.child(
            line()
                .child(tools::title(format!(
                    "{} {}",
                    total.files,
                    if total.files == 1 { "file" } else { "files" }
                )))
                .child(
                    div()
                        .text_color(color::success())
                        .child(format!("+{}", total.added)),
                )
                .child(
                    div()
                        .text_color(color::danger())
                        .child(format!("−{}", total.removed)),
                ),
        );
        for (name, counts) in s.changes.iter().take(6) {
            changes = changes.child(
                line()
                    .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                    .child(tools::counts(*counts)),
            );
        }
        changes = changes.child(note(
            "Shared worktrees counted once. Line totals exclude untracked and binary files.",
        ));
        for file in &s.names {
            changes = changes.child(note(file.clone()).font_family(FONT_FAMILY).truncate());
        }
        if total.files > s.names.len() {
            changes = changes.child(note(format!("+{} more files", total.files - s.names.len())));
        }
    }
    if s.unavailable > 0 {
        changes = changes.child(
            note(format!(
                "{} locations skipped or unavailable",
                s.unavailable
            ))
            .text_color(color::warning()),
        );
    }
    let mut queue = section("Task board").child(note("All projects · Manual launch"));
    if let Some(q) = &s.queue {
        queue = queue
            .child(
                line()
                    .child(tools::badge(format!("{} ready", q.ready), color::success()))
                    .child(tools::badge(
                        format!("{} waiting", q.waiting),
                        color::muted(),
                    )),
            )
            .child(note(format!(
                "{} dispatched · {} in review · {} approved · {} failed",
                q.running, q.review, q.approved, q.failed
            )));
        for (name, ready) in &q.next {
            queue = queue.child(
                line()
                    .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                    .child(note(if *ready { "Ready" } else { "Dependencies" })),
            );
        }
    } else {
        queue = queue.child(note("Task board unavailable.").text_color(color::warning()));
    }
    content.child(activity).child(changes).child(queue)
}

pub(super) fn body(
    board: &Dashboard,
    available: f32,
    grid: impl IntoElement,
    cx: &Context<WorkspaceWindow>,
) -> AnyElement {
    let Some(p) = board.summary.as_ref().filter(|_| !board.feed.open()) else {
        return feed::body(board, available, grid, cx);
    };
    let split = available >= SPLIT;
    let mut panel = div()
        .id("agent-summary")
        .debug_selector(|| "agent-summary".into())
        .flex()
        .flex_col()
        .h_full()
        .min_h_0()
        .when(split, |d| {
            d.w(px(WIDTH))
                .flex_none()
                .border_l_1()
                .border_color(color::border())
        })
        .when(!split, |d| d.w_full())
        .child(
            line()
                .justify_between()
                .px_3()
                .py_2()
                .child(note(format!(
                    "{} · {}",
                    if board.local {
                        "This window"
                    } else {
                        "All windows"
                    },
                    match p.started.elapsed().as_secs() / 60 {
                        0 => "Just now".into(),
                        m => format!("{m}m ago"),
                    }
                )))
                .when(!board.pinned, |d| d.child(action("s", "Close", false, cx))),
        );
    if let Some(snapshot) = &p.snapshot {
        panel = panel.child(
            div()
                .id("summary-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&p.scroll)
                .px_3()
                .child(details(p, snapshot, cx)),
        );
    } else {
        panel = panel.child(note("Reading local worktrees and tasks…").px_3());
    }
    div()
        .flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .when(split, |d| {
            d.child(div().flex().flex_col().flex_1().min_w_0().child(grid))
        })
        .child(panel)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Snapshot, git, tasks};
    #[test]
    fn agent_summary_counts_worktrees_once_and_excludes_sensitive_text() -> anyhow::Result<()> {
        let (tmp, repo) = git::fixture()?;
        std::fs::write(repo.join("shared file"), "changed\nsecond\n")?;
        let nested = repo.join("private");
        std::fs::create_dir(&nested)?;
        std::fs::write(nested.join("secrets.txt"), "NEVER SEND")?;
        let board = tmp.path().join("tasks.json");
        let spec = tasks::Spec {
            directory: repo.clone(),
            workspace: "private workspace".into(),
            task: "NEVER SEND".into(),
            provider: 0,
            base: "HEAD".into(),
            branch: "".into(),
            isolated: false,
            split: false,
        };
        tasks::change(&board, tasks::Change::Add(spec))?;
        let mut s = Snapshot::default();
        s.completed.push("NEVER SEND".into());
        let (_tx, rx) = async_channel::bounded(1);
        s.scan([repo, nested, tmp.path().join("missing")].into(), board, rx);
        assert_eq!(s.changes.len(), 1);
        assert_eq!(s.unavailable, 1);
        assert_eq!(
            s.totals(),
            git::Changes {
                files: 2,
                added: 2,
                removed: 1
            }
        );
        assert_eq!(s.queue.as_ref().unwrap().ready, 1);
        assert!(!s.facts(false).contains("private"));
        assert!(s.facts(true).contains("private/secrets.txt"));
        assert!(
            !s.facts(true).contains("NEVER SEND") && !s.facts(true).contains("private workspace")
        );
        Ok(())
    }
    #[cfg(all(unix, feature = "ui-tests"))]
    #[gpui::test]
    fn agent_summary_layout_confirmation_and_privacy(cx: &mut gpui::TestAppContext) {
        use crate::{
            Preferences,
            preferences::AppearanceBaseline,
            window_view::agent_ui_tests::{pane, report, setup, workspace},
        };
        setup(cx);
        let dir = tempfile::tempdir().unwrap();
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs.clone()));
        });
        let (root, cx) = cx.add_window_view(workspace);
        cx.simulate_resize(gpui::size(gpui::px(1420.), gpui::px(720.)));
        cx.update(|_, cx| {
            report(
                pane(root.read(cx), 0, cx),
                "Fixture",
                super::State::Done,
                cx,
            )
        });
        cx.simulate_keystrokes("ctrl-alt-a s");
        cx.run_until_parked();
        cx.simulate_keystrokes("s escape");
        cx.update(|_, cx| {
            let b = root.read(cx).dashboard.as_ref().unwrap();
            assert!(b.pinned && b.summary_visible() && !b.pane_focused);
        });
        cx.simulate_keystrokes("f f escape");
        cx.update(|_, cx| {
            let b = root.read(cx).dashboard.as_ref().unwrap();
            assert!(b.feed.open() && !b.pane_focused);
        });
        cx.simulate_keystrokes("s");
        let wide = cx.debug_bounds("agent-summary").unwrap();
        assert_eq!(wide.size.width, gpui::px(super::WIDTH));
        let strip = cx.debug_bounds("agent-pane-tabs").unwrap();
        assert_eq!(strip.left(), wide.left());
        assert_eq!(strip.right(), wide.right());
        assert_eq!(strip.bottom(), wide.top());
        cx.update(|_, cx| {
            let b = root.read(cx).dashboard.as_ref().unwrap();
            assert_eq!(
                b.summary
                    .as_ref()
                    .unwrap()
                    .snapshot
                    .as_ref()
                    .unwrap()
                    .reports
                    .completed,
                1
            );
        });
        cx.simulate_resize(gpui::size(gpui::px(760.), gpui::px(540.)));
        cx.run_until_parked();
        let narrow = cx.debug_bounds("agent-summary").unwrap();
        assert!(narrow.size.width > wide.size.width && narrow.right() <= gpui::px(760.));
        cx.simulate_keystrokes("a l o c a l enter enter");
        cx.run_until_parked();
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let b = root.read(cx).dashboard.as_ref().unwrap();
            let p = b.summary.as_ref().unwrap();
            assert!(p.stop.is_none() && p.draft.is_none() && !p.include_names);
        });
        cx.simulate_keystrokes("p escape a enter");
        cx.update(|_, cx| {
            assert!(
                !root
                    .read(cx)
                    .dashboard
                    .as_ref()
                    .unwrap()
                    .summary
                    .as_ref()
                    .unwrap()
                    .include_names
            )
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        let narrow = cx.debug_bounds("agent-summary").unwrap();
        let summary = cx.debug_bounds("toggle-summary").unwrap();
        let activity = cx.debug_bounds("toggle-activity").unwrap();
        let strip = cx.debug_bounds("agent-pane-tabs").unwrap();
        assert_eq!(strip.left(), narrow.left());
        assert_eq!(strip.right(), narrow.right());
        assert!(f32::from(strip.bottom() - narrow.top()).abs() <= 0.5);
        // An odd number of physical pixels leaves one extra pixel on one side.
        assert!(f32::from(summary.size.width - activity.size.width).abs() <= 1.);
        assert_eq!(summary.top(), activity.top());
        assert!(summary.right() <= activity.left() && activity.right() <= gpui::px(760.));
        cx.simulate_click(activity.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let b = root.read(cx).dashboard.as_ref().unwrap();
            assert!(!b.summary_visible() && b.feed.open());
        });
        cx.simulate_click(summary.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let b = root.read(cx).dashboard.as_ref().unwrap();
            assert!(b.summary_visible());
            assert_eq!(
                b.summary.as_ref().unwrap().fields[0].read(cx).value(),
                "local"
            );
        });
        cx.simulate_keystrokes("f escape");
        cx.update(|_, cx| {
            let b = root.read(cx).dashboard.as_ref().unwrap();
            assert!(b.summary.is_none() && !b.feed.open());
        });
        cx.simulate_keystrokes("s");
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert!(root.read(cx).dashboard.as_ref().unwrap().summary.is_some());
            prefs.agents_privacy = true;
            cx.set_global(prefs);
        });
        cx.run_until_parked();
        cx.update(|_, cx| assert!(root.read(cx).dashboard.as_ref().unwrap().summary.is_none()));
    }
}
