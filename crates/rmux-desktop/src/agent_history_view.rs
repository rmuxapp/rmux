//! Searchable last-known agent reports. A stored path never starts a process.
use super::*;
use crate::agent_history::{Entry, Op};
const PAGE_SIZE: usize = 12;

#[derive(Default)]
pub(super) struct History {
    source: Option<PathBuf>,
    entries: Vec<Entry>,
    pub(super) page: usize,
    pending: bool,
}

impl Root {
    pub(super) fn history_request(&mut self, op: Op, cx: &mut Cx) {
        let Some(path) = crate::agent_history::active_path(cx) else {
            return;
        };
        let t = self.tool();
        if t.page != Page::History || t.history.pending {
            return;
        }
        let receiver = match crate::agent_history::request(path.clone(), op) {
            Err(e) => {
                t.message = e.to_string();
                return;
            }
            Ok(receiver) => receiver,
        };
        t.history.pending = true;
        t.message.clear();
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
    fn confirm_resume(&mut self, entry: Entry, w: &mut Window, cx: &mut Cx) {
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
            if entry.branch.is_empty() {
                "Unknown"
            } else {
                &entry.branch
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
                        r.launch_with(w, cx, Some((path, entry)), agent_command);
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
        let (title, action) = if id.is_some() {
            ("Delete this session summary?", "Delete")
        } else {
            ("Clear all agent history?", "Clear all")
        };
        let answer=w.prompt(PromptLevel::Warning,title,Some("This permanently removes local summaries. Running terminals and provider sessions stay open. New reports from active sessions can appear again."),&["Cancel",action],cx);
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
                        r.history_request(id.map_or(Op::Clear, Op::Delete), cx);
                    }
                });
            }
        })
        .detach();
    }
}
pub(super) fn view(t: &Tools, cx: &Cx) -> Div {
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
    content = content.child(
        row()
            .items_end()
            .child(field(t, 0, "Search tasks, agents, branches and folders"))
            .child(button(
                "history-refresh",
                "Refresh",
                false,
                cx,
                |r, _, cx| r.history_request(Op::List, cx),
            ))
            .when(!h.entries.is_empty(), |d| {
                d.child(button(
                    "history-clear",
                    "Clear all",
                    false,
                    cx,
                    |r, w, cx| r.remove_history(None, w, cx),
                ))
            }),
    );
    if h.pending {
        return content.child(muted("Loading local history…"));
    }
    if h.source.as_ref() != Some(&path) {
        return content;
    }
    let query = t.value(0, cx);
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
    let mut nav = row().child(muted(format!(
        "{} {} · Last reported status · Stored on this device",
        results.len(),
        if results.len() == 1 {
            "session"
        } else {
            "sessions"
        }
    )));
    if h.page > 0 {
        nav = nav.child(button("history-prev", "Previous", false, cx, |r, _, _| {
            r.tool().history.page -= 1
        }));
    }
    if results.len() > (h.page + 1) * PAGE_SIZE {
        nav = nav.child(button("history-next", "Next", false, cx, |r, _, _| {
            r.tool().history.page += 1
        }));
    }
    content = content.child(nav);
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
        if !e.branch.is_empty() {
            project.push_str(" · ");
            project.push_str(&e.branch);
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
        content = content.child(
            panel()
                .w_full()
                .child(
                    row()
                        .child(badge(e.status.clone(), tint).mr_2())
                        .child(muted(detail))
                        .when_some(
                            e.resume
                                .as_ref()
                                .filter(|_| crate::agent_resume::enabled(cx)),
                            |d, target| {
                                if target.live() {
                                    d.child(muted("Open in rmux").ml_auto())
                                } else {
                                    let entry = (*e).clone();
                                    d.child(
                                        button(
                                            ("history-resume", i),
                                            "Resume",
                                            false,
                                            cx,
                                            move |r, w, cx| r.confirm_resume(entry.clone(), w, cx),
                                        )
                                        .ml_auto(),
                                    )
                                }
                            },
                        )
                        .child(
                            button(
                                ("history-delete", i),
                                "Delete",
                                false,
                                cx,
                                move |r, w, cx| r.remove_history(Some(id.clone()), w, cx),
                            )
                            .when(
                                e.resume.is_none() || !crate::agent_resume::enabled(cx),
                                |d| d.ml_auto(),
                            ),
                        ),
                )
                .child(
                    title(heading)
                        .text_base()
                        .w_full()
                        .line_clamp(2)
                        .overflow_hidden(),
                )
                .when(!sub.is_empty(), |d| {
                    d.child(muted(sub).w_full().line_clamp(2).overflow_hidden())
                }),
        );
    }
    content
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
        h.update(cx, |r, w, cx| {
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
