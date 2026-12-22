//! Searchable last-known agent reports. A stored path never starts a process.
use super::*;
use crate::agent_history::{Entry, Op};
const PAGE_SIZE: usize = 12;

#[derive(Default)]
pub(super) struct History {
    source: Option<PathBuf>,
    entries: Vec<Entry>,
    page: usize,
    selected: usize,
    expanded: bool,
    scroll: ScrollHandle,
    pending: bool,
}

impl History {
    fn toggle_details(&mut self, index: usize) {
        self.expanded = self.selected != index || !self.expanded;
        self.selected = index;
        self.scroll.scroll_to_item(index);
    }

    pub(super) fn go_to(&mut self, page: usize) {
        self.expanded = false;
        self.page = page;
        self.selected = 0;
        self.scroll = ScrollHandle::new();
    }
}

impl Root {
    pub(super) fn history_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) -> bool {
        let Some(path) = crate::agent_history::active_path(cx) else {
            return false;
        };
        let t = self.tool();
        if key == "r" {
            self.history_request(Op::List, cx);
            return true;
        }
        if t.history.pending || t.history.source.as_ref() != Some(&path) {
            return false;
        }
        let query = t.value(0, cx);
        let h = &mut t.history;
        let entries = h
            .entries
            .iter()
            .filter(|e| e.matches(&query))
            .collect::<Vec<_>>();
        let index = h.page * PAGE_SIZE + h.selected;
        match key {
            "space" if index < entries.len() => h.toggle_details(h.selected),
            "pageup" | "pagedown" | "home" | "end" if !entries.is_empty() => {
                let next = match key {
                    "home" => 0,
                    "end" => entries.len() - 1,
                    "pageup" => index.saturating_sub(PAGE_SIZE),
                    _ => (index + PAGE_SIZE).min(entries.len() - 1),
                };
                h.go_to(next / PAGE_SIZE);
                h.selected = next % PAGE_SIZE;
                h.scroll.scroll_to_item(h.selected);
            }
            "up" | "down" if !entries.is_empty() => {
                let next = if key == "up" {
                    index.saturating_sub(1)
                } else {
                    (index + 1).min(entries.len() - 1)
                };
                if next != index {
                    h.expanded = false;
                }
                if next / PAGE_SIZE != h.page {
                    h.go_to(next / PAGE_SIZE);
                }
                h.selected = next % PAGE_SIZE;
                h.scroll.scroll_to_item(h.selected);
            }
            "y" if index < entries.len() && crate::agent_resume::enabled(cx) => {
                let entry = entries[index].clone();
                self.choose_device(DeviceJob::Resume(path, entry), w, cx);
            }
            "enter" if crate::agent_resume::enabled(cx) => {
                let Some(e) = entries.get(index).copied().cloned() else {
                    return false;
                };
                let Some(target) = e.resume.as_ref().filter(|t| t.pinned()) else {
                    return false;
                };
                if target.live() {
                    self.confirm_hibernate(e, w, cx)
                } else {
                    self.confirm_resume(e, w, cx)
                }
            }
            "delete" | "backspace" if index < entries.len() => {
                let id = entries[index].id.clone();
                self.remove_history(Some(id), w, cx);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn history_request(&mut self, op: Op, cx: &mut Cx) {
        let Some(path) = crate::agent_history::active_path(cx) else {
            return;
        };
        let t = self.tool();
        if t.page != Page::History || t.history.pending {
            return;
        }
        let removing = matches!(op, Op::Delete(_) | Op::Clear(_));
        let receiver = match crate::agent_history::request(path.clone(), op) {
            Err(e) => {
                if !removing {
                    t.history = History::default();
                }
                t.message = e.to_string();
                return;
            }
            Ok(receiver) => receiver,
        };
        t.history.pending = true;
        t.history.source = Some(path.clone());
        t.message.clear();
        if removing {
            // The worker commits independently of this page's lifetime.
            // Notify peers even if the initiating window has closed.
            cx.spawn(async move |root, cx| {
                let result = receiver
                    .recv()
                    .await
                    .context("History worker stopped")
                    .and_then(|r| r);
                let _ = cx.update(|cx| {
                    for handle in cx.windows() {
                        let Some(handle) = handle.downcast::<Root>() else {
                            continue;
                        };
                        let _ = handle.update(cx, |r, _, cx| {
                            let error = result
                                .as_ref()
                                .err()
                                .filter(|_| root.entity_id() == cx.entity_id());
                            r.reload_history(&path, error, cx);
                        });
                    }
                });
            })
            .detach();
            return;
        }
        let query = t.value(0, cx);
        let h = &t.history;
        let expanded = h.expanded;
        let prior_index = h.page * PAGE_SIZE + h.selected;
        let selected = h
            .entries
            .iter()
            .filter(|e| e.matches(&query))
            .nth(prior_index)
            .map(|e| e.id.clone());
        t.history.entries.clear();
        t._scan = Some(cx.spawn(async move |root, cx| {
            let result = receiver
                .recv()
                .await
                .context("History worker stopped")
                .and_then(|r| r);
            let _ = root.update(cx, |r, cx| {
                let Some(b) = &mut r.dashboard else { return };
                let t = &mut b.tools;
                if t.page != Page::History {
                    return;
                }
                t.history = History::default();
                if crate::agent_history::active_path(cx) == Some(path.clone()) {
                    match result {
                        Ok(entries) => {
                            if query == t.value(0, cx)
                                && let Some(id) = selected
                            {
                                let matches = entries
                                    .iter()
                                    .filter(|e| e.matches(&query))
                                    .collect::<Vec<_>>();
                                let same = matches.iter().position(|e| e.id == id);
                                let index = same.unwrap_or_else(|| {
                                    prior_index.min(matches.len().saturating_sub(1))
                                });
                                t.history.go_to(index / PAGE_SIZE);
                                t.history.selected = index % PAGE_SIZE;
                                t.history.expanded = expanded && same.is_some();
                                t.history.scroll.scroll_to_item(t.history.selected);
                            }
                            t.history.entries = entries;
                            t.history.source = Some(path);
                        }
                        Err(e) => t.message = e.to_string(),
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    fn reload_history(&mut self, path: &Path, error: Option<&anyhow::Error>, cx: &mut Cx) {
        let Some(b) = &mut self.dashboard else { return };
        let t = &mut b.tools;
        if t.page != Page::History || t.history.source.as_deref() != Some(path) {
            return;
        }
        // Drop reads queued before the deletion. Read the latest archive
        // in worker order and keep each window's own search and selection.
        t._scan = None;
        t.history.pending = false;
        if crate::agent_history::active_path(cx).as_deref() != Some(path) {
            t.history = History::default();
        } else {
            self.history_request(Op::List, cx);
            if let Some(error) = error {
                self.tool().message = error.to_string();
            }
        }
        cx.notify();
    }

    fn completed_terminal(
        &self,
        entry: &Entry,
        w: &Window,
        cx: &App,
    ) -> Option<Entity<TerminalView>> {
        let mut found = None;
        self.visit_agents(w.window_handle(), cx, |_, _, _, _, _, _, term, _| {
            if term.read(cx).completed_launch(entry) {
                found = Some(term.clone());
            }
        });
        found
    }

    fn confirm_hibernate(&mut self, entry: Entry, w: &mut Window, cx: &mut Cx) {
        self.hibernate_with(entry, w, cx, agent_command);
    }

    fn hibernate_with(
        &mut self,
        entry: Entry,
        w: &mut Window,
        cx: &mut Cx,
        command: impl FnOnce(usize, &str) -> Result<Vec<std::ffi::OsString>> + Send + 'static,
    ) {
        if !crate::agent_resume::enabled(cx) {
            return;
        }
        let Some(path) = crate::agent_history::active_path(cx) else {
            return;
        };
        let Some(target) = &entry.resume else { return };
        let Some(term) = self.completed_terminal(&entry, w, cx) else {
            self.tool().message = "Session changed. Refresh History.".into();
            return;
        };
        let view = term.read(cx);
        let revision = view.program_status_revision;
        let output = view.session.output_bytes();
        let terminal = term.entity_id();
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        let title = format!("Hibernate this {} session?", entry.provider);
        let detail = format!(
            "{}\nFolder  {}\nBranch  {}\nSession  {}\n\nStop this agent and its terminal jobs. Resume later from the provider’s saved conversation. Unsent input and running processes cannot be restored.",
            entry.task,
            entry.directory,
            if entry.branch_label().is_empty() {
                "Unknown"
            } else {
                entry.branch_label()
            },
            target.id
        );
        let answer = w.prompt(
            PromptLevel::Warning,
            &title,
            Some(&detail),
            &["Cancel", "Hibernate"],
            cx,
        );
        let permission = self.begin_recovery(&path);
        self.tool().message.clear();
        let focus = self.dashboard.as_ref().unwrap().focus.clone();
        cx.spawn_in(w, async move |root, cx| {
            let confirmed = matches!(answer.await, Ok(1));
            drop(permit);
            if !confirmed {
                return;
            }
            let archive = path.clone();
            let check = entry.clone();
            let validation = cx
                .background_executor()
                .spawn(async move {
                    crate::agent_history::flush().await;
                    let target = check.checked_target(&archive)?;
                    let provider = match target.provider.as_str() {
                        "codex" => 0,
                        "claude" => 1,
                        _ => anyhow::bail!("Unsupported provider"),
                    };
                    target.argv(command(provider, &target.id)?)?;
                    // PATH lookup may block. Recheck the saved session after it.
                    check.checked_target(&archive)?;
                    Ok::<_, anyhow::Error>(())
                })
                .await;
            let _ = cx.update(|w, cx| {
                root.update(cx, |r, cx| {
                    if !r.dashboard.as_ref().is_some_and(|b| {
                        b.focus == focus
                            && b.tools.page == Page::History
                            && b.tools.history.source.as_ref() == Some(&path)
                            && !b.tools.history.pending
                            && b.tools.history.entries.contains(&entry)
                    }) || !crate::agent_resume::enabled(cx)
                        || crate::agent_history::active_path(cx).as_ref() != Some(&path)
                        || r.automation_available(cx).is_err()
                    {
                        return;
                    }
                    let result = validation.and_then(|_| {
                        ensure!(
                            permission.upgrade().as_deref() == Some(&path),
                            "Recovery settings changed. Review this session again."
                        );
                        let term = r
                            .completed_terminal(&entry, w, cx)
                            .filter(|t| t.entity_id() == terminal)
                            .context("This session changed. Refresh History.")?;
                        term.update(cx, |view, _| {
                            let target = entry.resume.as_ref().context("Missing session")?;
                            ensure!(
                                view.agent_capture.as_mut().and_then(|c| c.read())
                                    == Some(target.unpinned()),
                                "Session identity changed."
                            );
                            view.session.stop_completed_agent(
                                &format!("rmux-{}", target.provider),
                                revision,
                                output,
                            )?;
                            Ok(view.session.shutdown_handle())
                        })
                    });
                    match result {
                        Err(e) => r.tool().message = format!("Could not hibernate. {e}"),
                        Ok(shutdown) => {
                            r.tool().message = "Stopping the agent…".into();
                            cx.spawn(async move |root, cx| {
                                shutdown.wait().await;
                                shutdown.wait_output_drained().await;
                                let result = match crate::agent_history::request(
                                    path.clone(),
                                    Op::Hibernated(entry),
                                ) {
                                    Ok(rx) => rx
                                        .recv()
                                        .await
                                        .context("History worker stopped")
                                        .and_then(|r| r),
                                    Err(e) => Err(e),
                                };
                                let _ = root.update(cx, |r, cx| {
                                    if r.dashboard.as_ref().is_some_and(|b| {
                                        b.focus == focus && b.tools.page == Page::History
                                    }) && crate::agent_history::active_path(cx) == Some(path)
                                    {
                                        match result {
                                            Ok(_) => r.history_request(Op::List, cx),
                                            Err(e) => {
                                                r.tool().message = format!("Agent stopped. {e}")
                                            }
                                        }
                                        cx.notify();
                                    }
                                });
                            })
                            .detach();
                        }
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }

    fn confirm_resume(&mut self, entry: Entry, w: &mut Window, cx: &mut Cx) {
        self.resume_with(entry, w, cx, agent_command);
    }

    fn resume_with(
        &mut self,
        entry: Entry,
        w: &mut Window,
        cx: &mut Cx,
        command: impl FnOnce(usize, &str) -> Result<Vec<std::ffi::OsString>> + Send + 'static,
    ) {
        if !crate::agent_resume::enabled(cx) {
            return;
        }
        let Some(path) = crate::agent_history::active_path(cx) else {
            return;
        };
        let Some(target) = entry.resume.as_ref() else {
            return;
        };
        if target.live() {
            self.tool().message = "This session is already open in rmux.".into();
            return;
        }
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        let title = format!("Resume {} in a new workspace?", entry.provider);
        let detail = format!(
            "Folder  {}\nBranch  {}\nSession  {}\n\nThis opens the provider conversation. Check that it is not running in another app. No task will be submitted.",
            entry.directory,
            if entry.branch_label().is_empty() {
                "Unknown"
            } else {
                entry.branch_label()
            },
            target.id
        );
        let answer = w.prompt(
            PromptLevel::Warning,
            &title,
            Some(&detail),
            &["Cancel", "Resume"],
            cx,
        );
        let permission = self.begin_recovery(&path);
        self.tool().message.clear();
        let focus = self.dashboard.as_ref().unwrap().focus.clone();
        cx.spawn_in(w, async move |root, cx| {
            let confirmed = matches!(answer.await, Ok(1));
            drop(permit);
            if !confirmed {
                return;
            }
            let _ = cx.update(|w, cx| {
                root.update(cx, |r, cx| {
                    if r.dashboard.as_ref().is_some_and(|b| {
                        b.focus == focus
                            && b.tools.page == Page::History
                            && !b.tools.history.pending
                            && b.tools.history.entries.contains(&entry)
                    }) {
                        if permission.upgrade().as_deref() != Some(&path) {
                            r.tool().message = "Resume cancelled. Review your recovery settings.".into();
                            cx.notify();
                            return;
                        }
                        r.launch_with(w, cx, Some((path, entry)), command);
                    }
                })
            });
        })
        .detach();
    }
    fn remove_history(&mut self, id: Option<String>, w: &mut Window, cx: &mut Cx) {
        let Some(path) = crate::agent_history::active_path(cx) else {
            return;
        };
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        let t = self.tool();
        if t.history.pending || t.history.source.as_ref() != Some(&path) {
            return;
        }
        let (title, action, op) = if let Some(id) = id {
            let Some(entry) = t.history.entries.iter().find(|e| e.id == id) else {
                return;
            };
            (
                "Delete this session summary?".to_owned(),
                "Delete",
                Op::Delete(entry.clone()),
            )
        } else {
            let count = t.history.entries.len();
            if count == 0 {
                return;
            }
            let title = if count == 1 {
                "Clear the saved session summary?".into()
            } else {
                format!("Clear all {count} session summaries?")
            };
            (title, "Clear all", Op::Clear(t.history.entries.clone()))
        };
        let detail = if let Op::Delete(entry) = &op {
            let mut lines = vec![format!(
                "{} · {} · {}",
                entry.provider,
                entry.status,
                entry.reported_at()
            )];
            for text in [&*entry.task, &*entry.directory, entry.branch_label()] {
                if !text.is_empty() {
                    lines.push(text.to_owned());
                }
            }
            format!(
                "{}\n\nThis permanently removes the local summary. Active sessions can report again. Terminals and provider sessions stay open.",
                lines.join("\n")
            )
        } else {
            "This removes all local summaries, including those outside your search. Active sessions can report again. Terminals and provider sessions stay open.".to_owned()
        };
        let answer = w.prompt(
            PromptLevel::Warning,
            &title,
            Some(&detail),
            &["Cancel", action],
            cx,
        );
        cx.spawn(async move |root, cx| {
            let confirmed = matches!(answer.await, Ok(1));
            drop(permit);
            if confirmed {
                let _ = root.update(cx, |r, cx| {
                    if r.dashboard.as_ref().is_some_and(|b| {
                        b.tools.page == Page::History
                            && b.tools.history.source.as_ref() == Some(&path)
                    }) && crate::agent_history::active_path(cx) == Some(path)
                    {
                        r.history_request(op, cx);
                    }
                });
            }
        })
        .detach();
    }
}
pub(super) fn view(root: &Root, w: &Window, t: &Tools, width: f32, cx: &Cx) -> Div {
    let prefs = cx.global::<Preferences>();
    let h = &t.history;
    let mut content = div().flex().flex_col().gap_3();
    if prefs.agents_privacy {
        return content.child(muted(
            "Privacy mode pauses recording and hides local history.",
        ));
    }
    let Some(path) = crate::agent_history::active_path(cx) else {
        return content.child(muted("Turn on “Save agent history locally” in Settings → Agents and save the change to keep up to 200 summaries."));
    };
    let focused = root
        .dashboard
        .as_ref()
        .is_some_and(|b| b.focus.is_focused(w));
    let query = t.value(0, cx);
    let filtered = !query.trim().is_empty();
    content = content.child(
        row()
            .items_end()
            .child(field(t, 0, "Search tasks, agents, branches and folders"))
            .child(
                button("history-refresh", "Refresh", false, cx, |r, _, cx| {
                    r.history_request(Op::List, cx)
                })
                .when(focused, |d| d.child(crate::keycap::cap("R"))),
            )
            .when(
                !h.pending && h.source.as_ref() == Some(&path) && !h.entries.is_empty(),
                |d| {
                    d.child(button(
                        "history-clear",
                        if filtered {
                            format!("Clear all {}", h.entries.len())
                        } else {
                            "Clear all".into()
                        },
                        false,
                        cx,
                        |r, w, cx| r.remove_history(None, w, cx),
                    ))
                },
            ),
    );
    if h.pending {
        return content.child(muted("Loading local history…"));
    }
    if h.source.as_ref() != Some(&path) {
        return content;
    }
    let results = h
        .entries
        .iter()
        .filter(|e| e.matches(&query))
        .collect::<Vec<_>>();
    if results.is_empty() {
        return content.child(muted(if query.is_empty() {
            "No sessions recorded yet. New reports will appear here after refresh."
        } else {
            "No sessions match this search."
        }));
    }
    let count = if filtered {
        format!("{} of {}", results.len(), h.entries.len())
    } else {
        results.len().to_string()
    };
    let unit = if h.entries.len() == 1 {
        "session"
    } else {
        "sessions"
    };
    let mut nav = row().child(muted(format!(
        "{count} {unit} · Last reported status · Stored on this device"
    )));
    if h.page > 0 {
        nav = nav.child(
            button("history-prev", "Previous", false, cx, |r, w, cx| {
                r.history_key("pageup", w, cx);
            })
            .when(focused, |d| d.child(crate::keycap::cap("PgUp"))),
        );
    }
    if results.len() > (h.page + 1) * PAGE_SIZE {
        nav = nav.child(
            button("history-next", "Next", false, cx, |r, w, cx| {
                r.history_key("pagedown", w, cx);
            })
            .when(focused, |d| d.child(crate::keycap::cap("PgDn"))),
        );
    }
    content = content.child(nav);
    let mut list = div()
        .id("agent-history-results")
        .track_scroll(&h.scroll)
        .flex()
        .flex_col()
        .gap_2()
        .max_h(px((f32::from(w.viewport_size().height) - 264.).max(150.)))
        .overflow_y_scroll();
    for (i, e) in results
        .into_iter()
        .enumerate()
        .skip(h.page * PAGE_SIZE)
        .take(PAGE_SIZE)
    {
        let id = e.id.clone();
        let tint = match e.status.as_str() {
            "Done" => color::success(),
            "Error" => color::danger(),
            "Needs attention" => color::warning(),
            _ => color::muted(),
        };
        let provider = if e.provider.is_empty() {
            "Program"
        } else {
            &e.provider
        };
        let folder = Path::new(&e.directory)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Session");
        let mut project = folder.to_owned();
        if !e.branch_label().is_empty() {
            project.push_str(" · ");
            project.push_str(e.branch_label());
        }
        let (heading, sub) = if e.task.is_empty() {
            (project, e.directory.clone())
        } else {
            (e.task.clone(), project)
        };
        let detail = if e.elapsed > 0 {
            format!("{provider} · {} · {}", e.age(), duration(e.elapsed))
        } else {
            format!("{provider} · {}", e.age())
        };
        let selected = focused && i % PAGE_SIZE == h.selected;
        let expanded = h.expanded && i % PAGE_SIZE == h.selected;
        let detail_id = id.clone();
        let mut actions = row().child(
            button(
                ("history-details", i),
                if expanded { "Collapse" } else { "Details" },
                expanded,
                cx,
                move |r, w, cx| {
                    let Some(b) = &mut r.dashboard else { return };
                    let t = &mut b.tools;
                    let h = &t.history;
                    if t.page != Page::History
                        || h.pending
                        || h.source != crate::agent_history::active_path(cx)
                        || h.page != i / PAGE_SIZE
                    {
                        return;
                    }
                    let query = t.value(0, cx);
                    if h.entries
                        .iter()
                        .filter(|e| e.matches(&query))
                        .nth(i)
                        .is_some_and(|e| e.id == detail_id)
                    {
                        t.history.toggle_details(i % PAGE_SIZE);
                        b.focus.focus(w);
                    }
                },
            )
            .when(selected, |d| d.child(crate::keycap::cap("Space"))),
        );
        if let Some(target) = e
            .resume
            .as_ref()
            .filter(|_| crate::agent_resume::enabled(cx))
        {
            let entry = (*e).clone();
            if !target.pinned() {
                actions = actions.child(muted("Older record · Open in provider"));
            } else if target.live() {
                if e.status == "Done" && root.completed_terminal(e, w, cx).is_some() {
                    actions = actions.child(
                        button(
                            ("history-hibernate", i),
                            "Hibernate",
                            false,
                            cx,
                            move |r, w, cx| r.confirm_hibernate(entry.clone(), w, cx),
                        )
                        .when(selected, |d| d.child(crate::keycap::cap("Enter"))),
                    );
                } else {
                    actions = actions.child(muted("Open in rmux"));
                }
            } else {
                let offer = entry.clone();
                let file = path.clone();
                actions = actions
                    .child(
                        button(
                            ("history-device", i),
                            "Offer to device",
                            false,
                            cx,
                            move |r, w, cx| {
                                r.choose_device(
                                    DeviceJob::Resume(file.clone(), offer.clone()),
                                    w,
                                    cx,
                                )
                            },
                        )
                        .when(selected, |d| d.child(crate::keycap::cap("Y"))),
                    )
                    .child(
                        button(
                            ("history-resume", i),
                            "Resume",
                            false,
                            cx,
                            move |r, w, cx| r.confirm_resume(entry.clone(), w, cx),
                        )
                        .when(selected, |d| d.child(crate::keycap::cap("Enter"))),
                    );
            }
        }
        let delete = button(
            ("history-delete", i),
            "Delete",
            false,
            cx,
            move |r, w, cx| r.remove_history(Some(id.clone()), w, cx),
        )
        .when(selected, |d| d.child(crate::keycap::cap("Del")));
        let status = row()
            .child(badge(e.status.clone(), tint).mr_2())
            .child(muted(detail));
        let needs_footer = width < 640. || (width < 960. && e.resume.is_some());
        let (header, footer) = if needs_footer && e.resume.is_some() {
            (status.child(delete.ml_auto()), Some(actions.mt_1()))
        } else if needs_footer {
            (status, Some(actions.child(delete).mt_1()))
        } else {
            (status.child(actions.child(delete).ml_auto()), None)
        };
        list = list.child(
            panel()
                .flex_shrink_0()
                .when(selected, |d| d.border_color(color::accent()))
                .w_full()
                .child(header)
                .child(
                    title(heading)
                        .text_base()
                        .w_full()
                        .when(!expanded, |d| d.line_clamp(2).overflow_hidden()),
                )
                .when(!expanded && !sub.is_empty(), |d| {
                    d.child(muted(sub).w_full().line_clamp(2).overflow_hidden())
                })
                .when(expanded, |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .pt_2()
                            .border_t_1()
                            .border_color(color::border())
                            .debug_selector(|| "history-session-details".into())
                            .child(muted(format!("Last update · {}", e.reported_at())))
                            .when(!e.branch_label().is_empty(), |d| {
                                d.child(muted(format!("Branch · {}", e.branch_label())))
                            })
                            .when(!e.directory.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_sm()
                                        .font_family(FONT_FAMILY)
                                        .child(e.directory.clone()),
                                )
                            }),
                    )
                })
                .children(footer),
        );
    }
    content.child(list)
}

#[cfg(all(test, unix, feature = "ui-tests"))]
mod tests {
    use crate::window_view::agent_ui_tests::{pane, report, setup, workspace};
    use crate::{
        Preferences,
        agent_history::{Op, active_path, request},
        preferences::AppearanceBaseline,
    };
    use rmux_terminal::program_status::State;
    #[gpui::test]
    fn agent_hibernate_confirmation_and_recovery(cx: &mut gpui::TestAppContext) {
        recover(cx, false);
    }
    #[gpui::test]
    fn agent_devices_resume_after_hibernate(cx: &mut gpui::TestAppContext) {
        recover(cx, true);
    }
    fn recover(cx: &mut gpui::TestAppContext, device: bool) {
        use std::{fs, os::unix::net::UnixDatagram, thread, time::Duration};
        let dir = tempfile::tempdir().unwrap();
        if std::env::var_os("RMUX_TEST_HIBERNATE_CHILD").is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .arg(if device {
                    "agent_devices_resume_after_hibernate"
                } else {
                    "agent_hibernate_confirmation_and_recovery"
                })
                .env("RMUX_TEST_HIBERNATE_CHILD", "1")
                .env("CODEX_HOME", dir.path())
                .output()
                .unwrap();
            let log = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && log.contains("1 passed"),
                "{log} {}",
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        prefs.agents_history = true;
        prefs.agents_resume = true;
        let path = prefs.agent_history_path().unwrap();
        cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
        });
        let h = cx.add_window(workspace);
        cx.run_until_parked();
        let id = "019548e5-3344-7ed9-8912-aabbccddeeff";
        let root =
            std::path::PathBuf::from(std::env::var_os("CODEX_HOME").unwrap()).join("sessions");
        fs::create_dir_all(&root).unwrap();
        let profile = tempfile::tempdir_in(root).unwrap();
        let file = profile.path().join(format!("rollout-test-{id}.jsonl"));
        fs::write(&file, b"fixture").unwrap();
        let mut env = vec![];
        let capture = crate::agent_resume::Capture::bind(0, &mut env).unwrap();
        let packet = serde_json::to_vec(&("codex", id, dir.path(), &file)).unwrap();
        UnixDatagram::unbound()
            .unwrap()
            .send_to(&packet, &env[0].1)
            .unwrap();
        h.update(cx, |r, _, cx| {
            pane(r, 0, cx).update(cx, |v, _| {
                v.agent_directory = Some(dir.path().to_path_buf());
                v.agent_capture = Some(capture);
                v.agent_task = Some("This task must never be submitted twice".into());
                v.session
                    .input(b"\x1b]7501;state=done:id=rmux-codex:app=Codex\x07\n")
                    .unwrap();
            });
        })
        .unwrap();
        let list = || {
            request(path.clone(), Op::List)
                .unwrap()
                .recv_blocking()
                .unwrap()
                .unwrap()
        };
        for _ in 0..200 {
            cx.run_until_parked();
            if !list().is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let saved = list().remove(0);
        assert_eq!(saved.checked_target(&path).unwrap().id, id);
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a h");
        for _ in 0..200 {
            cx.run_until_parked();
            if h.update(cx, |r, _, _| !r.tool().history.pending).unwrap() {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        cx.simulate_keystrokes(h.into(), "enter enter");
        assert!(cx.pending_prompt().unwrap().0.contains("Hibernate"));
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        // A folder becoming a repository while the prompt is visible must
        // keep the original process alive, even when the user confirms.
        if !device {
            let wait_for_error = |cx: &mut gpui::TestAppContext, message: &str| {
                for _ in 0..200 {
                    cx.run_until_parked();
                    if h.update(cx, |r, _, _| r.tool().message.contains(message)).unwrap() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                h.update(cx, |r, _, cx| {
                    assert!(r.tool().message.contains(message), "{}", r.tool().message);
                    assert!(!pane(r, 0, cx).read(cx).session.process_exited());
                })
                .unwrap();
            };
            h.update(cx, |r, w, cx| {
                r.hibernate_with(saved.clone(), w, cx, |provider, id| {
                    super::client_command("/bin/cat".into(), provider, id)
                })
            })
            .unwrap();
            let git = dir.path().join(".git");
            fs::create_dir(&git).unwrap();
            fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
            cx.simulate_prompt_answer("Hibernate");
            wait_for_error(cx, "checkout");
            fs::rename(&git, dir.path().join("aside")).unwrap();
            // A temporary opt-out must invalidate even an open confirmation.
            h.update(cx, |r, w, cx| {
                r.hibernate_with(saved.clone(), w, cx, |provider, id| {
                    super::client_command("/bin/cat".into(), provider, id)
                });
            })
            .unwrap();
            cx.update(|cx| cx.global_mut::<Preferences>().agents_resume = false);
            cx.update(|cx| cx.global_mut::<Preferences>().agents_resume = true);
            cx.simulate_prompt_answer("Hibernate");
            wait_for_error(cx, "Recovery settings changed");
            // An installed but non-executable helper cannot recover this session.
            let helper = dir.path().join("disabled client");
            fs::write(&helper, b"fixture").unwrap();
            fs::set_permissions(&helper, fs::Permissions::from_mode(0o600)).unwrap();
            h.update(cx, |r, w, cx| {
                r.hibernate_with(saved.clone(), w, cx, move |provider, id| {
                    super::client_command(helper, provider, id)
                });
            })
            .unwrap();
            cx.simulate_prompt_answer("Hibernate");
            wait_for_error(cx, "not executable");
        }
        for answer in ["Cancel", "Hibernate"] {
            h.update(cx, |r, w, cx| {
                assert!(!pane(r, 0, cx).read(cx).session.process_exited());
                r.hibernate_with(saved.clone(), w, cx, |provider, id| {
                    super::client_command("/bin/cat".into(), provider, id)
                });
            })
            .unwrap();
            assert!(cx.pending_prompt().unwrap().0.contains("Hibernate"));
            cx.simulate_prompt_answer(answer);
            cx.run_until_parked();
        }
        for _ in 0..200 {
            cx.run_until_parked();
            if list()[0].status == "Hibernated" {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let updated = list().remove(0);
        h.update(cx, |r, _, cx| {
            assert_eq!(updated.status, "Hibernated", "{}", r.tool().message);
            assert!(pane(r, 0, cx).read(cx).session.process_exited());
            assert!(!pane(r, 1, cx).read(cx).session.process_exited());
        })
        .unwrap();
        for _ in 0..200 {
            cx.run_until_parked();
            if h.update(cx, |r, _, _| r.tool().history.entries.contains(&updated))
                .unwrap()
            {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!updated.checked_target(&path).unwrap().live());
        use std::os::unix::fs::PermissionsExt;
        let client = dir.path().join("fixture client");
        fs::write(
            &client,
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > received\nexec /bin/cat\n",
        )
        .unwrap();
        fs::set_permissions(&client, fs::Permissions::from_mode(0o700)).unwrap();
        let received = dir.path().join("received");
        if device {
            let (code, active) = h
                .update(cx, |r, _, cx| {
                    let host =
                        crate::agent_remote::Host::start(crate::agent_tasks::path(cx).unwrap())
                            .unwrap();
                    let code = host.paired_fixture();
                    r.remote = Some(host);
                    (code, r.workspace_state.active)
                })
                .unwrap();
            cx.simulate_keystrokes(h.into(), "y l");
            cx.simulate_prompt_answer("Share offer");
            cx.run_until_parked();
            h.update(cx, |r, w, cx| {
                let host = r.remote.as_ref().unwrap();
                let ticket = host.offered(&code).unwrap().id;
                assert_eq!(host.request_fixture(&code, &ticket, false), 204);
                r.dispatch_with(code, false, w, cx, move |provider, id| {
                    super::client_command(client, provider, id)
                });
            })
            .unwrap();
            cx.simulate_prompt_answer("Resume");
            cx.run_until_parked();
            h.update(cx, |r, _, _| assert_eq!(r.workspace_state.active, active))
                .unwrap();
        } else {
            h.update(cx, |r, w, cx| {
                r.resume_with(updated.clone(), w, cx, |_, _| panic!("revoked resume"));
            })
            .unwrap();
            cx.update(|cx| cx.global_mut::<Preferences>().agents_resume = false);
            cx.update(|cx| cx.global_mut::<Preferences>().agents_resume = true);
            cx.simulate_prompt_answer("Resume");
            cx.run_until_parked();
            h.update(cx, |r, _, _| {
                assert!(r.tool().message.contains("Resume cancelled"));
            })
            .unwrap();
            // Change the transcript during command discovery, after the first
            // identity check. Do not start a workspace or consume the lease.
            let original = profile.path().join("original");
            let replaced = file.clone();
            let backup = original.clone();
            let helper = client.clone();
            h.update(cx, |r, w, cx| {
                r.resume_with(updated.clone(), w, cx, move |provider, id| {
                    fs::rename(&replaced, backup)?;
                    fs::write(replaced, b"replacement")?;
                    super::client_command(helper, provider, id)
                });
            })
            .unwrap();
            cx.simulate_prompt_answer("Resume");
            cx.run_until_parked();
            h.update(cx, |r, _, _| {
                assert!(r.tool().message.contains("replaced"), "{}", r.tool().message);
                assert_eq!(r.workspace_state.entries.len(), 2);
            })
            .unwrap();
            assert!(!received.exists());
            fs::rename(&original, &file).unwrap();
            assert!(!updated.checked_target(&path).unwrap().live());

            // Revocation while launch is queued must survive re-enabling.
            let helper = client.clone();
            h.update(cx, |r, w, cx| {
                r.launch_with(w, cx, Some((path.clone(), updated.clone())), move |provider, id| {
                    super::client_command(helper, provider, id)
                });
                assert!(r.tool().busy);
                cx.global_mut::<Preferences>().agents_privacy = true;
            })
            .unwrap();
            cx.update(|cx| cx.global_mut::<Preferences>().agents_privacy = false);
            cx.run_until_parked();
            h.update(cx, |r, _, _| {
                assert!(r.tool().message.contains("Resume cancelled"), "{}", r.tool().message);
                assert!(!r.tool().message.contains(&updated.directory));
                assert_eq!(r.workspace_state.entries.len(), 2);
            })
            .unwrap();
            assert!(!received.exists());
            assert!(!updated.checked_target(&path).unwrap().live());
            for answer in ["Cancel", "Resume"] {
                let client = client.clone();
                h.update(cx, |r, w, cx| {
                    assert_eq!(r.workspace_state.entries.len(), 2);
                    assert!(!received.exists());
                    r.resume_with(updated.clone(), w, cx, move |provider, id| {
                        super::client_command(client, provider, id)
                    });
                })
                .unwrap();
                assert!(cx.pending_prompt().unwrap().0.contains("Resume"));
                cx.simulate_prompt_answer(answer);
                cx.run_until_parked();
            }
        }
        for _ in 0..200 {
            cx.run_until_parked();
            if fs::read_to_string(&received).ok() == Some(format!("codex\nresume\n{id}\n")) {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            fs::read_to_string(received).unwrap(),
            format!("codex\nresume\n{id}\n")
        );
        h.update(cx, |r, _, _| assert_eq!(r.workspace_state.entries.len(), 3))
            .unwrap();
        assert!(updated.checked_target(&path).unwrap().live());
    }

    #[gpui::test]
    fn agent_history_restart_search_and_cross_window_delete(cx: &mut gpui::TestAppContext) {
        use std::{process::Command, time::Duration};
        const PROFILE: &str = "RMUX_TEST_HISTORY_REOPEN_PROFILE";
        let dir = tempfile::tempdir().unwrap();
        let child = std::env::var_os(PROFILE);
        let config = child
            .as_ref()
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| dir.path().join("config.json"));
        let mut prefs = Preferences::agent_test_profile(config.clone());
        prefs.agents_enabled = true;
        prefs.agents_history = true;
        let file = prefs.agent_history_path().unwrap();
        let archive = |op| {
            request(file.clone(), op)
                .unwrap()
                .recv_blocking()
                .unwrap()
                .unwrap()
        };
        if child.is_none() {
            for i in 0..15 {
                archive(Op::Save(super::Entry {
                    id: format!("id-{i}"),
                    updated: 100 + i,
                    elapsed: 25,
                    provider: "Codex".into(),
                    task: format!("Review cart {i}"),
                    directory: "/tmp/shop".into(),
                    branch: "feat/orders".into(),
                    status: "Done".into(),
                    resume: None,
                }));
            }
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "agent_history_restart_search_and_cross_window_delete",
                    "--test-threads=1",
                    "--nocapture",
                ])
                .env(PROFILE, &config)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            assert!(!file.exists());
            return;
        }
        setup(cx);
        cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
        });
        let first = cx.add_window(workspace);
        let peer = cx.add_window(workspace);
        let settle = |cx: &mut gpui::TestAppContext| {
            // The ordered worker may enqueue another list after a mutation.
            for _ in 0..100 {
                cx.run_until_parked();
                if [first, peer].iter().all(|h| {
                    h.update(cx, |r, _, _| {
                        r.dashboard
                            .as_ref()
                            .is_none_or(|b| !b.tools.history.pending)
                    })
                    .unwrap()
                }) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("History did not finish loading");
        };
        for h in [first, peer] {
            cx.simulate_keystrokes(h.into(), "ctrl-alt-a h");
            settle(cx);
            h.update(cx, |r, _, cx| {
                let t = r.tool();
                assert_eq!(t.history.entries.len(), 15);
                t.fields[0].update(cx, |f, cx| f.replace_draft("cart codex orders", cx));
            })
            .unwrap();
        }
        peer.update(cx, |r, w, cx| {
            assert!(r.history_key("end", w, cx));
            assert_eq!(r.tool().history.selected, 2);
            assert!(r.history_key("pageup", w, cx));
            assert_eq!(r.tool().history.page, 0);
            assert!(r.history_key("home", w, cx));
            assert!(r.history_key("pagedown", w, cx));
            assert!(r.history_key("down", w, cx));
            assert!(r.history_key("space", w, cx));
            assert!(r.tool().history.expanded);
            assert_eq!(r.tool().history.page, 1);
        })
        .unwrap();
        first
            .update(cx, |r, w, cx| {
                assert!(r.history_key("delete", w, cx));
            })
            .unwrap();
        let (_, detail) = cx.pending_prompt().unwrap();
        assert!(
            detail.contains("Review cart 14")
                && detail.contains("/tmp/shop")
                && detail.contains("feat/orders")
        );
        cx.simulate_prompt_answer("Delete");
        settle(cx);
        peer.update(cx, |r, _, cx| {
            let t = r.tool();
            assert_eq!(t.value(0, cx), "cart codex orders");
            let h = &t.history;
            assert!(h.expanded);
            assert_eq!(h.entries.len(), 14);
            assert_eq!(h.entries[h.page * super::PAGE_SIZE + h.selected].id, "id-1");
            assert!(!h.entries.iter().any(|e| e.id == "id-14"));
        })
        .unwrap();

        peer.update(cx, |r, w, cx| assert!(r.history_key("delete", w, cx)))
            .unwrap();
        cx.simulate_prompt_answer("Delete");
        settle(cx);
        peer.update(cx, |r, _, _| {
            let h = &r.tool().history;
            assert_eq!((h.page, h.selected, h.expanded), (1, 0, false));
            assert_eq!(h.entries[super::PAGE_SIZE].id, "id-0");
        })
        .unwrap();

        // An active session can report again while the confirmation is open.
        first
            .update(cx, |r, w, cx| r.remove_history(Some("id-13".into()), w, cx))
            .unwrap();
        let mut changed = archive(Op::List)[0].clone();
        changed.status = "Working".into();
        archive(Op::Save(changed.clone()));
        cx.simulate_prompt_answer("Delete");
        settle(cx);
        first
            .update(cx, |r, _, _| {
                assert!(r.tool().message.contains("Session changed"));
                assert_eq!(r.tool().history.entries[0], changed);
            })
            .unwrap();
        first
            .update(cx, |r, w, cx| r.remove_history(None, w, cx))
            .unwrap();
        let mut other = changed.clone();
        other.id = "new".into();
        other.task = "Another task".into();
        archive(Op::Save(other));
        cx.simulate_prompt_answer("Clear all");
        settle(cx);
        assert_eq!(archive(Op::List).len(), 14);
        first
            .update(cx, |r, w, cx| {
                assert!(r.tool().message.contains("History changed"));
                r.remove_history(None, w, cx);
            })
            .unwrap();
        cx.simulate_prompt_answer("Clear all");
        settle(cx);
        for h in [first, peer] {
            h.update(cx, |r, _, _| assert!(r.tool().history.entries.is_empty()))
                .unwrap();
        }
    }

    #[gpui::test]
    fn agent_history_preserves_corrupt_file_and_retries(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        prefs.agents_history = true;
        let path = prefs.agent_history_path().unwrap();
        std::fs::write(&path, b"broken").unwrap();
        cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
        });
        let h = cx.add_window(workspace);
        cx.run_until_parked();
        let term = h.update(cx, |r, _, cx| pane(r, 0, cx)).unwrap();
        cx.update(|cx| {
            report(term.clone(), "Claude", State::Working, cx);
            term.update(cx, |v, cx| v.record_agent_history(cx));
        });
        assert!(
            request(path.clone(), Op::List)
                .unwrap()
                .recv_blocking()
                .unwrap()
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"broken");
        std::fs::remove_file(&path).unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            term.update(cx, |v, cx| {
                assert!(
                    v.error
                        .as_deref()
                        .is_some_and(|s| s.starts_with("Agent history could not"))
                );
                v.record_agent_history(cx);
            })
        });
        let records = request(path, Op::List)
            .unwrap()
            .recv_blocking()
            .unwrap()
            .unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].provider, "Claude");
    }
    #[gpui::test]
    fn agent_history_codex_native_and_hook_turn(cx: &mut gpui::TestAppContext) {
        setup(cx);
        let dir = tempfile::tempdir().unwrap();
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        prefs.agents_history = true;
        let path = prefs.agent_history_path().unwrap();
        cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
        });
        let h = cx.add_window(workspace);
        cx.run_until_parked();
        let term = h.update(cx, |r, _, cx| pane(r, 1, cx)).unwrap();
        use rmux_terminal::program_status::{Kind, Record, Records};
        let mut records = Records::default();
        for (state, hooked, expected, count) in [
            (State::Idle, true, "Idle", 1),
            (State::Working, false, "Working", 1),
            (State::Working, true, "Working", 1),
            (State::Done, false, "Done", 1),
            (State::Done, true, "Done", 1),
            // The previous Done outranks Working until both sources update.
            (State::Working, false, "Done", 1),
            (State::Working, true, "Working", 2),
        ] {
            records.put(Record {
                state,
                id: if hooked { "rmux-codex" } else { "" }.into(),
                app: if hooked { "Codex" } else { "codex" }.into(),
                kind: Kind::None,
                progress: None,
                title: String::new(),
                message: String::new(),
            });
            cx.update(|cx| {
                term.update(cx, |view, cx| {
                    let (revision, status) = records.summary_since(view.program_status_revision).unwrap();
                    view.set_agent_status(revision, status);
                    view.record_agent_history(cx);
                });
            });
            let entries = request(path.clone(), Op::List)
                .unwrap()
                .recv_blocking()
                .unwrap()
                .unwrap();
            assert_eq!(entries.len(), count);
            assert_eq!(entries[0].status, expected);
        }
    }

    #[gpui::test]
    fn agent_history_persists_after_window_close_with_saved_consent(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        prefs.agents_history = true;
        let path = prefs.agent_history_path().unwrap();
        cx.update(|cx| {
            cx.set_global(prefs.clone());
            assert!(active_path(cx).is_none());
            cx.set_global(AppearanceBaseline(prefs.clone()));
            assert!(active_path(cx).is_some());
        });
        let h = cx.add_window(workspace);
        cx.run_until_parked();
        h.update(cx, |root, w, cx| {
            let terminal = pane(root, 0, cx);
            report(terminal.clone(), "Codex", State::Done, cx);
            terminal.update(cx, |v, cx| {
                v.agent_task = Some("Review cart tax".into());
                v.git_branch = Some("cart-tax".into());
                v.program_status.as_mut().unwrap().record.message = "DO NOT STORE".into();
                v.record_agent_history(cx);
            });
            w.remove_window();
        })
        .unwrap();
        cx.run_until_parked();
        let sessions = request(path.clone(), Op::List)
            .unwrap()
            .recv_blocking()
            .unwrap()
            .unwrap();
        assert_eq!(sessions.len(), 1);
        assert!(!sessions[0].matches("checkout"));
        assert!(sessions[0].matches("cart tax done codex"));
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("DO NOT STORE")
        );
        let h = cx.add_window(workspace);
        cx.run_until_parked();
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a h");
        for _ in 0..100 {
            cx.run_until_parked();
            if h.update(cx, |root, _, _| !root.tool().history.pending)
                .unwrap()
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        cx.simulate_keystrokes(h.into(), "enter space");
        cx.run_until_parked();
        let mut visual = gpui::VisualTestContext::from_window(h.into(), cx);
        assert!(visual.debug_bounds("history-session-details").is_some());
        h.update(cx, |r, w, cx| {
            assert!(r.tool().history.expanded);
            assert_eq!(r.tool().history.entries, sessions);
            r.remove_history(None, w, cx);
        })
        .unwrap();
        cx.simulate_prompt_answer("Clear all");
        cx.run_until_parked();
        assert!(
            request(path, Op::List)
                .unwrap()
                .recv_blocking()
                .unwrap()
                .unwrap()
                .is_empty()
        );
        prefs.agents_privacy = true;
        cx.update(|cx| {
            cx.set_global(prefs);
            assert!(active_path(cx).is_none());
        });
    }
}
