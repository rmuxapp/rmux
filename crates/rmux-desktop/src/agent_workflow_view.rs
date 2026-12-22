//! A saved graph is inert. Both saving and expanding a template require review.
use super::*;
use std::collections::BTreeSet;
use tasks::workflows::{Operation, Step};

#[derive(Default)]
pub(super) struct Library {
    index: usize,
    cursor: usize,
    chosen: BTreeSet<u64>,
    scroll: ScrollHandle,
    page: ScrollHandle,
    mode: Mode,
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Mode {
    #[default]
    Browse,
    Choose,
    Save,
    Queue,
}

impl Library {
    pub(super) fn review_scroll(&self) -> Option<&ScrollHandle> {
        matches!(self.mode, Mode::Save | Mode::Queue).then_some(&self.page)
    }

    // Refresh by identity. A stale brief must never move to the workflow
    // that happens to occupy the same position in the updated library.
    pub(super) fn refresh(&mut self, old: &Board, new: &Board) -> Option<&'static str> {
        let workflow = old.workflows.get(self.index);
        let matched = new.workflows.iter().position(|w| Some(w) == workflow);
        self.index = matched.unwrap_or(0);
        self.page = ScrollHandle::new();
        self.scroll = ScrollHandle::new();
        match self.mode {
            Mode::Browse | Mode::Queue => {
                self.scroll.scroll_to_item(self.index);
                if workflow.is_some() && matched.is_none() {
                    self.mode = Mode::Browse;
                    return Some(
                        "Workflow changed or removed. Select a workflow and review it again.",
                    );
                }
            }
            Mode::Choose | Mode::Save => {
                if new.items.is_empty() || self.chosen.iter().any(|id| new.get(*id).is_none()) {
                    *self = Self::at(self.index);
                    return Some("A selected task was removed. Choose tasks again.");
                }
                let selected = old.items.get(self.cursor).map(|x| x.id);
                self.cursor = new
                    .items
                    .iter()
                    .position(|x| Some(x.id) == selected)
                    .unwrap_or(0);
                self.scroll.scroll_to_item(self.cursor);
            }
        }
        None
    }

    pub(super) fn guide(&self) -> &'static [(&'static str, &'static str)] {
        match self.mode {
            Mode::Browse => &[
                ("↑↓", "Workflow"),
                ("N", "New"),
                ("Enter", "Review"),
                ("Esc", "Tasks"),
            ],
            Mode::Choose => &[
                ("↑↓", "Task"),
                ("Space", "Toggle"),
                ("Enter", "Review"),
                ("Esc", "Back"),
            ],
            Mode::Save => &[
                ("Tab", "Name"),
                ("PgUp/PgDn", "Scroll"),
                ("Enter", "Save"),
                ("Esc", "Back"),
            ],
            Mode::Queue => &[
                ("Tab", "Brief"),
                ("PgUp/PgDn", "Scroll"),
                ("Enter", "Queue"),
                ("Esc", "Back"),
            ],
        }
    }
    pub(super) fn at(index: usize) -> Self {
        let library = Self {
            index,
            ..Self::default()
        };
        library.scroll.scroll_to_item(index);
        library
    }
}

impl Tools {
    fn workflow_op(&self, cx: &App) -> Result<Operation> {
        let lib = self
            .tasks
            .library
            .as_ref()
            .context("Open Workflows first.")?;
        let board = &self.tasks.board;
        match lib.mode {
            Mode::Save => Ok(Operation::Save(
                board.capture(self.value(0, cx), &lib.chosen)?,
            )),
            Mode::Queue => {
                let workflow = board
                    .workflows
                    .get(lib.index)
                    .context("Choose a workflow.")?;
                Ok(board.queue_workflow(workflow, self.value(0, cx)))
            }
            Mode::Browse => Ok(Operation::Remove(
                board
                    .workflows
                    .get(lib.index)
                    .context("Choose a workflow.")?
                    .clone(),
            )),
            Mode::Choose => anyhow::bail!("Review the steps first."),
        }
    }
}

impl Root {
    fn workflow_field(&mut self, initial: &str, w: &mut Window, cx: &mut Cx) {
        let input = cx.new(|cx| TextField::new(initial, cx));
        cx.subscribe_in(&input, w, |r, f, event: &EditEvent, w, cx| {
            let Some(b) = &mut r.dashboard else { return };
            if b.tools.page != Page::Tasks || b.tools.fields.first() != Some(f) {
                return;
            }
            match event {
                EditEvent::Changed(_) => b.tools.message.clear(),
                EditEvent::Cancelled | EditEvent::Submitted { .. } => b.focus.focus(w),
            }
            cx.notify();
        })
        .detach();
        self.tool().fields = vec![input];
    }

    pub(super) fn workflow_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) -> bool {
        let b = self.dashboard.as_mut().unwrap();
        let t = &mut b.tools;
        let Some(lib) = t.tasks.library.as_mut() else {
            return false;
        };
        let board = &t.tasks.board;
        if key == "r" {
            self.task_request(None, w, cx);
            return true;
        }
        if let Some(page) = lib.review_scroll()
            && scroll_page(page, key)
        {
            return true;
        }
        if key == "tab" {
            if let Some(f) = t.fields.first() {
                let focus = &f.read(cx).focus;
                if focus.is_focused(w) {
                    b.focus.focus(w)
                } else {
                    scroll_page(&lib.page, "home");
                    focus.focus(w)
                }
            }
            return true;
        }
        if key == "escape" {
            b.focus.focus(w);
            t.message.clear();
            t.fields.clear();
            match lib.mode {
                Mode::Browse => t.tasks.library = None,
                Mode::Save => {
                    lib.page = ScrollHandle::new();
                    lib.mode = Mode::Choose;
                }
                _ => *lib = Library::at(lib.index),
            }
            return true;
        }
        match (lib.mode, key) {
            (Mode::Browse, "n") if !board.items.is_empty() => {
                lib.mode = Mode::Choose;
                lib.cursor = t.tasks.selected;
                lib.chosen.insert(board.items[lib.cursor].id);
                lib.scroll = ScrollHandle::new();
                lib.scroll.scroll_to_item(lib.cursor);
            }
            (Mode::Browse | Mode::Choose, "up" | "down") => {
                let (pos, total) = if lib.mode == Mode::Browse {
                    (&mut lib.index, board.workflows.len())
                } else {
                    (&mut lib.cursor, board.items.len())
                };
                *pos = if key == "up" {
                    pos.saturating_sub(1)
                } else {
                    (*pos + 1).min(total.saturating_sub(1))
                };
                lib.scroll.scroll_to_item(*pos);
            }
            (Mode::Choose, "space") => {
                let id = board.items[lib.cursor].id;
                if !lib.chosen.remove(&id) {
                    lib.chosen.insert(id);
                }
            }
            (Mode::Choose, "enter") if !lib.chosen.is_empty() => {
                let name = board
                    .items
                    .iter()
                    .find(|x| lib.chosen.contains(&x.id))
                    .unwrap()
                    .spec
                    .workspace
                    .clone();
                lib.mode = Mode::Save;
                self.workflow_field(&name, w, cx);
            }
            (Mode::Browse, "enter") if !board.workflows.is_empty() => {
                lib.mode = Mode::Queue;
                self.workflow_field("", w, cx);
            }
            (Mode::Browse, "delete" | "backspace") if !board.workflows.is_empty() => {
                self.confirm_workflow(w, cx)
            }
            (Mode::Save | Mode::Queue, "enter") => self.confirm_workflow(w, cx),
            _ => return false,
        }
        true
    }

    fn confirm_workflow(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(path) = tasks::path(cx) else { return };
        let op = match self.tool().workflow_op(cx) {
            Ok(op) => op,
            Err(e) => {
                self.tool().message = e.to_string();
                return;
            }
        };
        let (verb, name, description) = match &op {
            Operation::Save(flow) => (
                "Save workflow",
                &flow.name,
                "Save an independent plain-text copy of these prompts, folders, agent settings and dependencies. Deleting source tasks will leave this copy intact.",
            ),
            Operation::Queue {
                workflow,
                first,
                brief,
            } => {
                if let Err(e) = workflow.expand(*first, brief) {
                    self.tool().message = e.to_string();
                    return;
                }
                (
                    "Queue tasks",
                    &workflow.name,
                    "Save these prompts and the optional brief as new local tasks. Each task requires a separate launch decision.",
                )
            }
            Operation::Remove(flow) => (
                "Delete workflow",
                &flow.name,
                "Permanently delete this template. Existing tasks and running agents stay unchanged.",
            ),
        };
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        let title = format!("{verb} · {name}?");
        let answer = w.prompt(
            PromptLevel::Warning,
            &title,
            Some(description),
            &["Cancel", verb],
            cx,
        );
        let focus = self.dashboard.as_ref().unwrap().focus.clone();
        cx.spawn_in(w, async move |root, cx| {
            let accepted = matches!(answer.await, Ok(1));
            drop(permit);
            if !accepted {
                return;
            }
            let _ = cx.update(|w, cx| {
                root.update(cx, |r, cx| {
                    if tasks::path(cx) == Some(path)
                        && r.dashboard.as_ref().is_some_and(|b| {
                            b.focus == focus
                                && b.tools.page == Page::Tasks
                                && b.tools.workflow_op(cx).ok().as_ref() == Some(&op)
                        })
                    {
                        r.task_request(Some(Change::Workflow(op)), w, cx);
                    }
                })
            });
        })
        .detach();
    }
}

fn action(id: &'static str, text: &'static str, key: &'static str, cx: &Cx) -> Stateful<Div> {
    let cap = match key {
        "escape" => "Esc",
        "enter" => "Enter",
        "delete" => "Del",
        "n" => "N",
        "r" => "R",
        _ => key,
    };
    button(id, text, false, cx, move |r, w, cx| {
        r.task_key(key, w, cx);
    })
    .child(crate::keycap::cap(cap))
}

fn summary(steps: &[Step]) -> String {
    let n = steps.len();
    let edges = steps.iter().map(|s| s.requires.len()).sum::<usize>();
    format!(
        "{n} {} · {edges} {}",
        if n == 1 { "task" } else { "tasks" },
        if edges == 1 {
            "dependency"
        } else {
            "dependencies"
        }
    )
}

pub(super) fn view(t: &Tools, lib: &Library, cx: &Cx) -> Div {
    let board = &t.tasks.board;
    let mut body = div().flex().flex_col().gap_3();
    let heading = match lib.mode {
        Mode::Browse => "Saved workflows",
        Mode::Choose => "Choose tasks",
        Mode::Save => "Review workflow",
        Mode::Queue => &board.workflows[lib.index].name,
    };
    let mut bar = row()
        .child(action("workflow-back", "‹ Back", "escape", cx).mr_2())
        .child(title(heading.to_owned()))
        .child(action("workflow-refresh", "Refresh", "r", cx).ml_auto());
    match lib.mode {
        Mode::Browse => {
            bar = bar.when(!board.items.is_empty(), |d| {
                d.child(action("workflow-new", "+ New", "n", cx).ml_2())
            });
            body = body.child(bar);
            if board.workflows.is_empty() {
                let hint = if board.items.is_empty() {
                    "Save a task on the board first."
                } else {
                    "Choose New to save tasks with their prerequisites. Each reuse creates fresh tasks for review."
                };
                return body.child(
                    panel()
                        .child(title("Reuse a set of tasks"))
                        .child(muted(hint)),
                );
            }
            let mut list = div()
                .id("workflow-list")
                .track_scroll(&lib.scroll)
                .overflow_y_scroll()
                .max_h(px(320.))
                .flex()
                .flex_col()
                .gap_2();
            for (i, flow) in board.workflows.iter().enumerate() {
                list = list.child(
                    button(
                        ("workflow-select", i),
                        flow.name.clone(),
                        i == lib.index,
                        cx,
                        move |r, _, _| {
                            if let Some(lib) = &mut r.tool().tasks.library {
                                lib.index = i;
                            }
                        },
                    )
                    .flex_shrink_0()
                    .p_3()
                    .flex_wrap()
                    .child(muted(summary(&flow.steps)).ml_auto()),
                );
            }
            body.child(list).child(
                row()
                    .child(primary(action("workflow-review", "Review tasks", "enter", cx)).py_1())
                    .child(action("workflow-remove", "Delete workflow", "delete", cx)),
            )
        }
        Mode::Choose => {
            body = body.child(bar).child(muted(
                "Prerequisites are included automatically. Review all prompts before saving.",
            ));
            let mut list = div()
                .id("workflow-tasks")
                .track_scroll(&lib.scroll)
                .max_h(px(340.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_2();
            let included = board.capture("Preview".into(), &lib.chosen).ok();
            for (i, item) in board.items.iter().enumerate() {
                let label = if lib.chosen.contains(&item.id) {
                    "✓ Selected"
                } else if included
                    .as_ref()
                    .is_some_and(|x| x.steps.iter().any(|s| s.id == item.id))
                {
                    "Required"
                } else {
                    "Add"
                };
                list = list.child(
                    button(
                        ("workflow-pick", i),
                        format!("#{} · {}", item.id, item.spec.workspace),
                        lib.cursor == i,
                        cx,
                        move |r, w, cx| {
                            if let Some(lib) = &mut r.tool().tasks.library {
                                lib.cursor = i;
                            }
                            r.task_key("space", w, cx);
                        },
                    )
                    .flex_shrink_0()
                    .p_3()
                    .flex_wrap()
                    .child(badge(label, color::accent()).ml_auto())
                    .child(
                        muted(item.spec.task.clone())
                            .w_full()
                            .line_clamp(1)
                            .overflow_hidden(),
                    ),
                );
            }
            body.child(list).when_some(included, |d, flow| {
                d.child(
                    row()
                        .child(
                            primary(action("workflow-check", "Review workflow", "enter", cx))
                                .py_1(),
                        )
                        .child(muted(summary(&flow.steps))),
                )
            })
        }
        Mode::Save | Mode::Queue => {
            let save = lib.mode == Mode::Save;
            body = body
                .child(bar)
                .child(field(t, 0, if save { "Workflow name" } else { "Optional brief for every new task" }))
                .child(muted(if save {
                    "Stored locally in plain text. Reuse creates fresh worktree branches for isolated tasks."
                } else {
                    "Check each prompt and folder. Queueing creates local tasks only."
                }));
            let steps: Result<Vec<_>> = match t.workflow_op(cx) {
                Ok(Operation::Save(flow)) => Ok(flow.steps),
                Ok(Operation::Queue {
                    workflow,
                    first,
                    brief,
                }) => workflow.expand(first, &brief).map(|items| {
                    items
                        .into_iter()
                        .map(|i| tasks::workflows::Step {
                            id: i.id,
                            spec: i.spec,
                            requires: i.requires,
                        })
                        .collect()
                }),
                _ => return body.child(muted("Enter a valid workflow name to continue.")),
            };
            let steps = match steps {
                Ok(steps) => steps,
                Err(e) => return body.child(muted(e.to_string())),
            };
            body = body.child(title(summary(&steps)).text_base());
            let order = match tasks::workflows::review_order(&steps) {
                Ok(order) => order,
                Err(e) => return body.child(muted(e.to_string())),
            };
            for index in order {
                let step = &steps[index];
                let spec = &step.spec;
                let mut card = panel()
                    .child(
                        row()
                            .child(
                                badge(
                                    if spec.provider == 0 {
                                        "Codex"
                                    } else {
                                        "Claude Code"
                                    },
                                    color::accent(),
                                )
                                .mr_2(),
                            )
                            .child(title(format!("#{} · {}", step.id, spec.workspace)))
                            .when(step.requires.is_empty(), |d| {
                                d.child(muted("Ready first").ml_auto().text_color(color::accent()))
                            }),
                    )
                    .child(muted(spec.directory.display().to_string()));
                if let Some(source) = &spec.review_source {
                    card = card.child(
                        muted(format!("Review handoff · {}", source.branch))
                            .text_color(color::accent()),
                    );
                }
                if spec.isolated {
                    card = card.child(muted(format!(
                        "Worktree · {} → {}",
                        spec.base_label(),
                        if save { "fresh branch" } else { &spec.branch }
                    )));
                }
                if spec.split {
                    card = card.child(muted("Includes shell split"));
                }
                if !step.requires.is_empty() {
                    card = card.child(muted(format!(
                        "Requires {}",
                        step.requires
                            .iter()
                            .map(|id| format!("#{id}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )));
                }
                body = body.child(
                    card.child(
                        div()
                            .text_sm()
                            .text_color(color::foreground())
                            .child(spec.task.clone()),
                    ),
                );
            }
            body.child(
                row().justify_end().child(
                    primary(action(
                        "workflow-commit",
                        if save { "Save workflow" } else { "Queue tasks" },
                        "enter",
                        cx,
                    ))
                    .py_1(),
                ),
            )
        }
    }
}

#[cfg(all(test, unix, feature = "ui-tests"))]
mod tests {
    use super::{Action, Change, Mode, Spec, tasks};
    use crate::{
        Preferences,
        preferences::AppearanceBaseline,
        window_view::agent_ui_tests::{setup, workspace},
    };
    #[gpui::test]
    fn agent_workflow_keyboard_review_queue_cancel_and_delete(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let path = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
            tasks::path(cx).unwrap()
        });
        for name in ["Check", "Build"] {
            let spec = Spec {
                review_source: None,
                workspace: name.into(),
                provider: 1,
                directory: dir.path().into(),
                task: format!("Run {name}"),
                base: "HEAD".into(),
                branch: String::new(),
                split: false,
                isolated: false,
            };
            tasks::change(&path, Change::Add(spec)).unwrap();
        }
        let check = tasks::load(&path).unwrap().items.remove(0);
        tasks::change(&path, Change::Edit(check, Action::Toggle(2))).unwrap();
        let h = cx.add_window(workspace);
        cx.run_until_parked();
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a b");
        cx.run_until_parked();
        cx.simulate_window_resize(h.into(), gpui::size(gpui::px(740.), gpui::px(480.)));
        cx.simulate_keystrokes(h.into(), "w n enter");
        cx.run_until_parked();
        let scroll = |cx: &mut gpui::TestAppContext, key: &str| {
            cx.simulate_keystrokes(h.into(), key);
            cx.run_until_parked();
            h.update(cx, |root, _, _| {
                let page = root.tool().tasks.review_scroll().unwrap();
                assert!(page.max_offset().height > gpui::px(0.));
                page.offset().y
            })
            .unwrap()
        };
        assert!(scroll(cx, "pagedown") < gpui::px(0.));
        assert_eq!(scroll(cx, "pageup"), gpui::px(0.));
        assert!(scroll(cx, "end") < gpui::px(0.));
        assert_eq!(scroll(cx, "home"), gpui::px(0.));
        h.update(cx, |root, _, _| {
            assert!(root.tool().tasks.library.as_ref().unwrap().mode == Mode::Save)
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "enter");
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert!(tasks::load(&path).unwrap().workflows.is_empty());
        cx.simulate_keystrokes(h.into(), "enter");
        cx.simulate_prompt_answer("Save workflow");
        cx.run_until_parked();
        let saved = tasks::load(&path).unwrap();
        assert_eq!(saved.workflows[0].steps.len(), 2);
        cx.simulate_keystrokes(h.into(), "enter tab");
        h.update(cx, |r, w, cx| {
            let f = &r.tool().fields[0];
            assert!(f.read(cx).focus.is_focused(w));
            f.update(cx, |f, cx| f.replace_draft("Check fixtures", cx));
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "enter enter");
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert_eq!(tasks::load(&path).unwrap().items, saved.items);
        // A different window consumes the next task ID while review is open.
        assert!(scroll(cx, "end") < gpui::px(0.));
        cx.simulate_keystrokes(h.into(), "enter");
        tasks::change(&path, Change::Add(saved.items[0].spec.clone())).unwrap();
        cx.simulate_prompt_answer("Queue tasks");
        cx.run_until_parked();
        assert_eq!(tasks::load(&path).unwrap().items.len(), 3);
        h.update(cx, |r, _, _| {
            assert!(r.tool().message.contains("board changed"));
            assert_eq!(
                r.tool().tasks.review_scroll().unwrap().offset().y,
                gpui::px(0.)
            );
        })
        .unwrap();
        assert_eq!(scroll(cx, "r"), gpui::px(0.));
        assert!(scroll(cx, "end") < gpui::px(0.));
        assert_eq!(scroll(cx, "tab"), gpui::px(0.));
        cx.simulate_keystrokes(h.into(), "tab");
        h.update(cx, |r, _, cx| {
            let super::Operation::Queue { first, brief, .. } = r.tool().workflow_op(cx).unwrap()
            else {
                panic!()
            };
            assert_eq!(first, 4);
            assert_eq!(brief, "Check fixtures");
        })
        .unwrap();
        assert!(cx.pending_prompt().is_none());
        cx.simulate_keystrokes(h.into(), "enter");
        cx.simulate_prompt_answer("Queue tasks");
        cx.run_until_parked();
        let b = tasks::load(&path).unwrap();
        assert_eq!(b.items.len(), 5);
        assert_eq!(b.items[3].requires, [5]);
        assert!(
            b.items[3..]
                .iter()
                .all(|item| item.spec.task.ends_with("Check fixtures"))
        );
        h.update(cx, |r, _, _| {
            assert_eq!(r.workspace_state.entries.len(), 2);
            assert_eq!(r.tool().tasks.selected, 4);
        })
        .unwrap();
        // A replacement with the same name must never inherit an old brief.
        cx.simulate_keystrokes(h.into(), "w enter tab");
        h.update(cx, |r, _, cx| {
            r.tool().fields[0].update(cx, |f, cx| f.replace_draft("Private draft", cx));
        })
        .unwrap();
        let replacement = b.workflows[0].clone();
        tasks::change(
            &path,
            Change::Workflow(super::Operation::Remove(replacement.clone())),
        )
        .unwrap();
        tasks::change(
            &path,
            Change::Workflow(super::Operation::Save(
                b.capture(
                    replacement.name.clone(),
                    &std::collections::BTreeSet::from([2]),
                )
                .unwrap(),
            )),
        )
        .unwrap();
        cx.simulate_keystrokes(h.into(), "enter r");
        cx.run_until_parked();
        h.update(cx, |r, _, _| {
            let t = r.tool();
            assert!(t.tasks.library.as_ref().unwrap().mode == Mode::Browse);
            assert!(t.fields.is_empty());
            assert!(t.message.contains("changed or removed"));
        })
        .unwrap();
        cx.simulate_keystrokes(h.into(), "backspace");
        cx.simulate_prompt_answer("Delete workflow");
        cx.run_until_parked();
        let after = tasks::load(&path).unwrap();
        assert!(after.workflows.is_empty());
        assert_eq!(after.items, b.items);
    }
}
