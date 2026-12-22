//! GPUI test windows use a virtual display. All PTYs run only /bin/cat.
use super::{
    App, Context, Entity, InitialCommand, InitialDirectory, KeyBinding, NextAgentAttention,
    Preferences, PromptGate, Session, ShowAgents, Shutdowns, TerminalSeed, TerminalView, Window,
    WorkspaceWindow, copy_buffers, events, native_notifications, preferences,
};
use rmux_terminal::program_status::{Kind, Record, State, Summary};

pub(super) fn workspace(window: &mut Window, cx: &mut Context<WorkspaceWindow>) -> WorkspaceWindow {
    let mut root = WorkspaceWindow::empty(None, cx);
    for i in 0..2 {
        let session = Session::command_in(&["/bin/cat".into()], 80, 24, None).unwrap();
        root.add_configured(
            1,
            false,
            None,
            None,
            i == 0,
            Some((TerminalSeed::Session(session), None)),
            window,
            cx,
        )
        .unwrap();
    }
    root
}

pub(super) fn pane(root: &WorkspaceWindow, index: usize, cx: &App) -> Entity<TerminalView> {
    root.workspace_state.entries[index]
        .workspace
        .read(cx)
        .active_tab()
        .unwrap()
        .read(cx)
        .active_terminal()
        .unwrap()
        .clone()
}

pub(super) fn report(terminal: Entity<TerminalView>, app: &str, state: State, cx: &mut App) {
    terminal.update(cx, |terminal, cx| {
        terminal.program_status = Some(Summary {
            count: 1,
            record: Record {
                app: app.to_owned(),
                id: "fixture".into(),
                state,
                kind: Kind::Permission,
                title: String::new(),
                message: String::new(),
                progress: None,
            },
        });
        events::publish("surface.status_changed", cx.entity_id(), None, cx);
        cx.notify();
    });
}

pub(super) fn setup(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let mut prefs = Preferences::default();
        prefs.agents_enabled = true;
        cx.set_global(Shutdowns::default());
        cx.set_global(events::Journal::default());
        cx.set_global(native_notifications::Dispatcher::default());
        cx.set_global(copy_buffers::Store::default());
        cx.set_global(prefs.confirm_close);
        cx.set_global(prefs.clone());
        cx.set_global(preferences::AppearanceBaseline(prefs));
        cx.set_global(preferences::ReloadState::default());
        cx.set_global(preferences::LastSettingsSave::default());
        cx.set_global(PromptGate::default());
        cx.set_global(InitialDirectory(None));
        cx.set_global(InitialCommand(None));
        cx.bind_keys([
            KeyBinding::new("ctrl-alt-g", ShowAgents, None),
            KeyBinding::new("ctrl-p", super::ShowCommandPalette, None),
            KeyBinding::new("ctrl-alt-j", NextAgentAttention, None),
            KeyBinding::new("ctrl-alt-a", super::ToggleAgentDashboard, None),
            KeyBinding::new("ctrl-alt-o", super::ToggleMissionControl, None),
        ]);
    });
}

fn assert_focused(root: &WorkspaceWindow, index: usize, window: &Window, cx: &App) {
    assert_eq!(root.workspace_state.active, index);
    assert!(pane(root, index, cx).read(cx).focus.is_focused(window));
}

#[gpui::test]
fn agent_palette_live_filter_and_focus(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let handle = cx.add_window(workspace);
    cx.run_until_parked();
    handle
        .update(cx, |root, _, cx| {
            assert_eq!(root.workspace_state.active, 0);
            report(pane(root, 0, cx), "Claude", State::Working, cx);
            report(pane(root, 1, cx), "Codex", State::Working, cx);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-alt-g");
    handle
        .update(cx, |root, _, _| assert!(root.palette.is_some()))
        .unwrap();
    // No report matches until the live update arrives.
    cx.simulate_keystrokes(handle.into(), "a p p r o v a l enter");
    handle
        .update(cx, |root, _, _| assert!(root.palette.is_some()))
        .unwrap();
    handle
        .update(cx, |root, _, cx| {
            report(pane(root, 1, cx), "Codex", State::Blocked, cx);
        })
        .unwrap();
    cx.run_until_parked();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(100));
    cx.run_until_parked();
    cx.simulate_keystrokes(handle.into(), "enter");
    handle
        .update(cx, |root, window, cx| {
            assert!(root.palette.is_none());
            assert_focused(root, 1, window, cx);
            report(pane(root, 0, cx), "Claude", State::Blocked, cx);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-alt-j");
    handle
        .update(cx, |root, window, cx| assert_focused(root, 0, window, cx))
        .unwrap();
}

#[gpui::test]
fn agent_palette_cross_window_and_escape(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let other = cx.add_window(workspace);
    let origin = cx.add_window(workspace);
    cx.run_until_parked();
    other
        .update(cx, |root, _, cx| {
            report(pane(root, 1, cx), "Codex", State::Blocked, cx);
        })
        .unwrap();
    origin
        .update(cx, |root, _, cx| {
            report(pane(root, 0, cx), "Claude", State::Working, cx);
        })
        .unwrap();
    cx.simulate_keystrokes(origin.into(), "ctrl-alt-g escape");
    origin
        .update(cx, |root, window, cx| {
            assert!(root.palette.is_none());
            assert_focused(root, 0, window, cx);
        })
        .unwrap();
    // Enter the picker through the same searchable command as the main menu.
    cx.simulate_keystrokes(origin.into(), "ctrl-p s h o w space a g e n t s enter");
    origin
        .update(cx, |root, _, _| assert!(root.palette.is_some()))
        .unwrap();
    cx.simulate_keystrokes(origin.into(), "c o d e x enter");
    other
        .update(cx, |root, window, cx| assert_focused(root, 1, window, cx))
        .unwrap();
    origin
        .update(cx, |root, _, _| {
            assert!(root.palette.is_none());
            assert_eq!(root.workspace_state.active, 0);
            assert_eq!(root.notice, None);
        })
        .unwrap();
}

#[gpui::test]
fn agent_palette_rechecks_cleared_target_before_next_refresh(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let handle = cx.add_window(workspace);
    cx.run_until_parked();
    handle
        .update(cx, |root, _, cx| {
            report(pane(root, 1, cx), "Codex", State::Blocked, cx);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-alt-g");
    handle
        .update(cx, |root, _, cx| {
            pane(root, 1, cx).update(cx, |terminal, cx| {
                terminal.program_status = None;
                events::publish("surface.status_changed", cx.entity_id(), None, cx);
            });
        })
        .unwrap();
    // Submit while the row from the previous frame is still visible.
    cx.simulate_keystrokes(handle.into(), "enter");
    handle
        .update(cx, |root, window, cx| {
            assert_focused(root, 0, window, cx);
            assert!(root.notice.as_ref().unwrap().contains("stopped reporting"));
        })
        .unwrap();
}

#[gpui::test]
fn agent_close_warnings_are_scoped_and_cancel_preserves_work(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let other = cx.add_window(workspace);
    let handle = cx.add_window(workspace);
    cx.run_until_parked();
    other
        .update(cx, |root, _, cx| {
            report(pane(root, 0, cx), "Other window", State::Working, cx);
        })
        .unwrap();
    handle
        .update(cx, |root, _, cx| {
            report(pane(root, 0, cx), "Private label", State::Blocked, cx);
            report(pane(root, 1, cx), "Background", State::Working, cx);
        })
        .unwrap();

    let cancel = |cx: &mut gpui::TestAppContext, expected: &str| {
        let (title, detail) = cx.pending_prompt().expect("close prompt");
        assert!(detail.starts_with(expected), "{title}: {detail}");
        assert!(!detail.contains("Private label"), "{detail}");
        assert!(detail.contains("output history"), "{detail}");
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
        handle
            .update(cx, |root, _, cx| {
                assert!(!cx.global::<PromptGate>().is_active());
                assert_eq!(root.workspace_state.entries.len(), 2);
                for i in 0..2 {
                    assert!(!pane(root, i, cx).read(cx).session.process_exited());
                }
            })
            .unwrap();
    };
    cx.dispatch_action(handle.into(), super::ClosePane);
    cancel(cx, "1 terminal is waiting for approval.\n\n");
    handle
        .update(cx, |root, window, cx| {
            root.request_close_workspace(1, window, cx)
        })
        .unwrap();
    cancel(cx, "1 terminal is working.\n\n");
    cx.dispatch_action(handle.into(), super::CloseWindow);
    cancel(
        cx,
        "1 terminal is waiting for approval. 1 terminal is working.\n\n",
    );
    cx.update(crate::request_quit);
    cancel(
        cx,
        "1 terminal is waiting for approval. 2 terminals are working.\n\n",
    );
}

#[gpui::test]
fn agent_palette_confirms_a_replacement_after_refresh(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let handle = cx.add_window(workspace);
    cx.run_until_parked();
    handle
        .update(cx, |root, _, cx| {
            report(pane(root, 0, cx), "Codex", State::Blocked, cx);
            report(pane(root, 1, cx), "Codex", State::Working, cx);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-alt-g");
    handle
        .update(cx, |root, _, cx| {
            pane(root, 0, cx).update(cx, |terminal, cx| {
                terminal.program_status = None;
                events::publish("surface.status_changed", cx.entity_id(), None, cx);
            });
        })
        .unwrap();
    cx.run_until_parked();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(100));
    cx.run_until_parked();
    cx.simulate_keystrokes(handle.into(), "enter");
    handle
        .update(cx, |root, _, _| {
            assert!(root.palette.is_some());
            assert_eq!(root.workspace_state.active, 0);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "enter");
    handle
        .update(cx, |root, window, cx| assert_focused(root, 1, window, cx))
        .unwrap();
}

#[gpui::test]
fn agent_palette_tracks_custom_names_and_rpc_requires_opt_in(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let handle = cx.add_window(workspace);
    cx.run_until_parked();
    handle
        .update(cx, |root, _, cx| {
            report(pane(root, 1, cx), "Codex", State::Working, cx);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-alt-g r e f a c t o r enter");
    handle
        .update(cx, |root, _, cx| {
            assert!(root.palette.is_some());
            let tab = root.workspace_state.entries[1]
                .workspace
                .read(cx)
                .active_tab()
                .unwrap()
                .clone();
            tab.update(cx, |tab, cx| {
                tab.custom_title = Some("Refactor".into());
                events::publish(
                    "surface.title_changed",
                    tab.active_terminal_id().unwrap(),
                    None,
                    cx,
                );
            });
            for names in [false, true] {
                let mut rows = Vec::new();
                root.automation_agents("1", None, false, names, &mut rows, cx);
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].1["tab_name"].as_str(), names.then_some("Refactor"));
                assert_eq!(rows[0].1["workspace_name"].is_string(), names);
            }
        })
        .unwrap();
    cx.run_until_parked();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(100));
    cx.run_until_parked();
    cx.simulate_keystrokes(handle.into(), "enter");
    handle
        .update(cx, |root, window, cx| assert_focused(root, 1, window, cx))
        .unwrap();
}

#[gpui::test]
fn agent_palette_keeps_selection_across_remote_pane_swap(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let other = cx.add_window(workspace);
    let origin = cx.add_window(workspace);
    cx.run_until_parked();
    let selected = other
        .update(cx, |root, window, cx| {
            let selected = pane(root, 0, cx);
            let ws = root.workspace_state.entries[0].workspace.clone();
            ws.update(cx, |ws, cx| {
                let session = Session::command_in(&["/bin/cat".into()], 80, 24, None).unwrap();
                ws.add_initial_seed(
                    None,
                    false,
                    Some((TerminalSeed::Session(session), None)),
                    window,
                    cx,
                )
                .unwrap();
            });
            let tab = ws.read(cx).active_tab().unwrap().read(cx);
            assert_eq!(tab.terminals[0], selected);
            let sibling = tab.terminals[1].clone();
            report(selected.clone(), "Codex", State::Working, cx);
            report(sibling, "Claude", State::Working, cx);
            selected
        })
        .unwrap();
    cx.run_until_parked();
    cx.simulate_keystrokes(origin.into(), "ctrl-alt-g");
    other
        .update(cx, |root, _, cx| {
            let updates = cx.global::<events::Journal>().watch_agents();
            let tab = root.workspace_state.entries[0]
                .workspace
                .read(cx)
                .active_tab()
                .unwrap()
                .clone();
            tab.update(cx, |tab, cx| assert!(tab.swap_panes(0, 1, cx)));
            assert!(updates.try_recv().is_ok());
        })
        .unwrap();
    cx.run_until_parked();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(100));
    cx.run_until_parked();
    cx.simulate_keystrokes(origin.into(), "enter");
    other
        .update(cx, |root, window, cx| {
            assert_eq!(pane(root, 0, cx), selected);
            assert!(selected.read(cx).focus.is_focused(window));
        })
        .unwrap();
}

#[gpui::test]
fn agent_dashboard_scope_and_hidden_done_shortcuts(cx: &mut gpui::TestAppContext) {
    setup(cx);
    cx.update(|cx| {
        let mut prefs = cx.global::<Preferences>().clone();
        prefs.agents_completed = false;
        cx.set_global(prefs);
    });
    let other = cx.add_window(workspace);
    let h = cx.add_window(workspace);
    cx.run_until_parked();
    other
        .update(cx, |root, _, cx| {
            report(pane(root, 0, cx), "Codex", State::Working, cx);
        })
        .unwrap();
    h.update(cx, |root, _, cx| {
        report(pane(root, 1, cx), "Claude", State::Blocked, cx);
    })
    .unwrap();
    for (keys, count) in [
        ("ctrl-alt-a 4", 2),
        ("shift-tab", 1),
        ("w", 0),
        ("tab", 1),
        ("w", 2),
    ] {
        cx.simulate_keystrokes(h.into(), keys);
        h.update(cx, |root, _, _| {
            assert_eq!(
                root.agent_previews_for_test().unwrap().len(),
                count,
                "{keys}"
            );
        })
        .unwrap();
    }
}

#[gpui::test]
fn agent_dashboard_filter_shortcuts(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let h = cx.add_window(workspace);
    cx.run_until_parked();
    h.update(cx, |root, _, cx| {
        report(pane(root, 0, cx), "Codex", State::Working, cx);
        report(pane(root, 1, cx), "Claude", State::Blocked, cx);
    })
    .unwrap();
    for (keys, count) in [
        ("ctrl-alt-a 4", 0),
        ("tab", 2),
        ("shift-tab", 0),
        ("3", 1),
        ("1", 2),
        ("2", 1),
    ] {
        cx.simulate_keystrokes(h.into(), keys);
        h.update(cx, |root, _, _| {
            assert_eq!(
                root.agent_previews_for_test().unwrap().len(),
                count,
                "{keys}"
            );
        })
        .unwrap();
    }
    cx.simulate_keystrokes(h.into(), "enter");
    h.update(cx, |root, window, cx| assert_focused(root, 1, window, cx))
        .unwrap();
}

#[gpui::test]
fn agent_dashboard_navigates_expands_and_restores_focus(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let handle = cx.add_window(workspace);
    cx.run_until_parked();
    handle
        .update(cx, |root, _, cx| {
            report(pane(root, 0, cx), "Codex", State::Working, cx);
            report(pane(root, 1, cx), "Claude", State::Blocked, cx);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-alt-a right space escape");
    handle
        .update(cx, |root, _, _| assert!(root.dashboard.is_some()))
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "enter");
    handle
        .update(cx, |root, window, cx| {
            assert!(root.dashboard.is_none());
            assert_focused(root, 1, window, cx);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-alt-a escape");
    handle
        .update(cx, |root, window, cx| assert_focused(root, 1, window, cx))
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-alt-a");
    cx.update(|cx| {
        let mut prefs = cx.global::<Preferences>().clone();
        prefs.agents_enabled = false;
        cx.set_global(prefs);
        cx.refresh_windows();
    });
    cx.run_until_parked();
    cx.simulate_keystrokes(handle.into(), "ctrl-alt-a");
    handle
        .update(cx, |root, window, cx| {
            assert!(root.dashboard.is_none());
            assert_focused(root, 1, window, cx);
        })
        .unwrap();
}

#[gpui::test]
fn agent_dashboard_refuses_to_redirect_enter_after_close(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let handle = cx.add_window(workspace);
    cx.run_until_parked();
    handle
        .update(cx, |root, _, cx| {
            report(pane(root, 0, cx), "Codex", State::Blocked, cx);
            report(pane(root, 1, cx), "Claude", State::Working, cx);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "ctrl-alt-a");
    handle
        .update(cx, |root, _, cx| {
            pane(root, 0, cx).update(cx, |view, _| view.program_status = None)
        })
        .unwrap();
    cx.run_until_parked();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(550));
    cx.run_until_parked();
    cx.simulate_keystrokes(handle.into(), "enter");
    handle
        .update(cx, |root, _, _| {
            assert!(root.dashboard.is_some());
            assert_eq!(root.workspace_state.active, 0);
        })
        .unwrap();
    cx.simulate_keystrokes(handle.into(), "enter");
    handle
        .update(cx, |root, window, cx| assert_focused(root, 1, window, cx))
        .unwrap();
}

#[gpui::test]
fn agent_dashboard_privacy_and_done_preferences_apply_live(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let h = cx.add_window(workspace);
    cx.run_until_parked();
    h.update(cx, |root, _, cx| {
        report(pane(root, 0, cx), "Codex", State::Working, cx);
        report(pane(root, 1, cx), "Claude", State::Done, cx);
    })
    .unwrap();
    cx.simulate_keystrokes(h.into(), "ctrl-alt-a");
    h.update(cx, |root, _, cx| {
        let previews = root.agent_previews_for_test().unwrap();
        assert_eq!(previews.len(), 2);
        assert!(previews.iter().all(Option::is_some));
        let mut settings = cx.global::<Preferences>().clone();
        settings.agents_privacy = true;
        settings.agents_completed = false;
        cx.set_global(settings);
        cx.refresh_windows();
    })
    .unwrap();
    cx.run_until_parked();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(550));
    cx.run_until_parked();
    h.update(cx, |root, _, _| {
        assert_eq!(root.agent_previews_for_test().unwrap(), vec![None])
    })
    .unwrap();
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn agent_menu_targets_current_owner_and_respects_opt_out(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let h = cx.add_window(workspace);
    cx.run_until_parked();
    let id = h
        .update(cx, |root, _, cx| {
            let t = pane(root, 1, cx);
            let id = t.entity_id().as_u64();
            report(t, "Claude", State::Blocked, cx);
            id
        })
        .unwrap();
    cx.update(|cx| super::agent_menu::activate(u64::MAX, cx));
    h.update(cx, |root, _, _| assert!(root.mission.is_some()))
        .unwrap();
    cx.update(|cx| super::agent_menu::activate(0, cx));
    h.update(cx, |root, _, _| assert!(root.dashboard.is_some()))
        .unwrap();
    cx.update(|cx| super::agent_menu::activate(id, cx));
    h.update(cx, |root, w, cx| {
        assert!(root.dashboard.is_none());
        assert_focused(root, 1, w, cx);
        let mut prefs = cx.global::<Preferences>().clone();
        prefs.agents_menu_bar = false;
        cx.set_global(prefs);
    })
    .unwrap();
    cx.update(|cx| super::agent_menu::activate(0, cx));
    h.update(cx, |root, _, _| assert!(root.dashboard.is_none()))
        .unwrap();
}

#[gpui::test]
fn agent_first_launch_dialog(cx: &mut gpui::TestAppContext) {
    setup(cx);
    cx.update(crate::dialog::install);
    let handle = cx.add_window(workspace);
    cx.run_until_parked();
    for (answer, keys) in [
        ("Maybe later", "escape"),
        ("Maybe later", "enter"),
        ("Don’t ask again", "tab enter"),
        ("Enable Agents", "shift-tab enter"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let prefs = Preferences::agent_test_profile(path.clone());
        handle
            .update(cx, |root, w, cx| {
                cx.set_global(preferences::AppearanceBaseline(prefs.clone()));
                cx.set_global(prefs.clone());
                root.agent_startup(true, w, cx);
            })
            .unwrap();
        cx.run_until_parked();
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(150));
        cx.run_until_parked();
        handle
            .update(cx, |_, _, cx| {
                assert!(cx.global::<PromptGate>().is_active())
            })
            .unwrap();
        cx.simulate_keystrokes(handle.into(), keys);
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
        let enabled = answer == "Enable Agents";
        assert_eq!(path.exists(), enabled);
        if enabled {
            assert!(prefs.reload().unwrap().agents_enabled);
        }
        assert_eq!(
            path.with_extension("agents-v1.dismissed").exists(),
            answer == "Don’t ask again"
        );
        assert!(!prefs.offer_agents());
        handle
            .update(cx, |root, w, cx| {
                assert!(!cx.global::<PromptGate>().is_active());
                assert_eq!(cx.global::<Preferences>().agents_enabled, enabled);
                assert_eq!(root.dashboard.is_some(), enabled);
                if !enabled {
                    assert_focused(root, 0, w, cx);
                }
            })
            .unwrap();
    }
}

#[gpui::test]
fn themed_dialog_cancel_restores_terminal(cx: &mut gpui::TestAppContext) {
    setup(cx);
    cx.update(crate::dialog::install);
    let handle = cx.add_window(workspace);
    cx.run_until_parked();
    for keys in ["escape", "enter", "tab space", "shift-tab escape"] {
        cx.dispatch_action(handle.into(), super::CloseWindow);
        cx.run_until_parked();
        handle
            .update(cx, |_, _, cx| {
                assert!(cx.global::<PromptGate>().is_active())
            })
            .unwrap();
        cx.simulate_keystrokes(handle.into(), keys);
        cx.run_until_parked();
        handle
            .update(cx, |root, w, cx| {
                assert!(!cx.global::<PromptGate>().is_active());
                assert_focused(root, 0, w, cx);
                assert_eq!(root.workspace_state.entries.len(), 2);
            })
            .unwrap();
    }
}

#[gpui::test]
fn themed_dialog_explicit_confirmation_returns_original_index(cx: &mut gpui::TestAppContext) {
    setup(cx);
    cx.update(crate::dialog::install);
    let handle = cx.add_window(workspace);
    cx.run_until_parked();
    // Inspect the result without terminating the fixture.
    let mut answer = handle
        .update(cx, |_, w, cx| {
            w.prompt(
                gpui::PromptLevel::Warning,
                "Close other tabs?",
                Some("Output history will be discarded."),
                &["Cancel", "Close Other Tabs"],
                cx,
            )
        })
        .unwrap();
    cx.run_until_parked();
    cx.simulate_keystrokes(handle.into(), "tab right enter");
    cx.run_until_parked();
    assert_eq!(answer.try_recv().unwrap(), Some(1));
    handle
        .update(cx, |root, w, cx| assert_focused(root, 0, w, cx))
        .unwrap();
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn agent_sidebar_clears_native_window_controls(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let (root, cx) = cx.add_window_view(|w, cx| {
        let mut root = workspace(w, cx);
        root.sidebar_width = 160.;
        root
    });
    cx.run_until_parked();
    let button = cx.debug_bounds("agents-sidebar").unwrap();
    assert!(button.origin.y >= gpui::px(36.));
    assert!(button.origin.x < gpui::px(10.));
    cx.simulate_click(button.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| assert!(root.read(cx).dashboard.is_some()));
    assert_eq!(cx.debug_bounds("agents-sidebar"), Some(button));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(root.read(cx).dashboard.is_none()));
    assert_eq!(cx.debug_bounds("agents-sidebar"), Some(button));
}

#[gpui::test]
fn mission_modes_selection_and_temporary_focus(cx: &mut gpui::TestAppContext) {
    use super::mission_control::Mode;
    setup(cx);
    let dir = tempfile::tempdir().unwrap();
    let prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
    let state = prefs.mission_view_path().unwrap();
    cx.update(|cx| cx.set_global(prefs));
    let h = cx.add_window(workspace);
    cx.run_until_parked();
    let check = |cx: &mut gpui::TestAppContext, mode, index| {
        h.update(cx, |root, _, cx| {
            let board = root.mission.as_ref().unwrap();
            assert_eq!(board.mode, mode);
            assert_eq!(board.selected, Some(pane(root, index, cx).entity_id()));
        })
        .unwrap()
    };
    cx.simulate_keystrokes(h.into(), "ctrl-alt-o");
    check(cx, Mode::Map, 0);
    cx.simulate_keystrokes(h.into(), "end 2");
    check(cx, Mode::Rows, 1);
    cx.simulate_keystrokes(h.into(), "space");
    check(cx, Mode::Focus, 1);
    assert_eq!(std::fs::read_to_string(&state).unwrap(), "Rows");
    cx.simulate_keystrokes(h.into(), "escape tab");
    check(cx, Mode::Focus, 1);
    cx.simulate_keystrokes(h.into(), "tab");
    check(cx, Mode::Map, 1);
    cx.simulate_keystrokes(h.into(), "shift-tab");
    check(cx, Mode::Focus, 1);
    cx.simulate_keystrokes(h.into(), "enter");
    h.update(cx, |root, w, cx| assert_focused(root, 1, w, cx))
        .unwrap();
    cx.simulate_keystrokes(h.into(), "ctrl-alt-o");
    check(cx, Mode::Focus, 1);
    cx.simulate_keystrokes(h.into(), "1 home escape");
    h.update(cx, |root, w, cx| assert_focused(root, 1, w, cx))
        .unwrap();
}

#[gpui::test]
fn mission_search_cross_window_and_stale(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let other = cx.add_window(workspace);
    let h = cx.add_window(workspace);
    cx.run_until_parked();
    other
        .update(cx, |root, _, _| {
            root.workspace_state.entries[1].name = "Zebra".into()
        })
        .unwrap();
    cx.simulate_keystrokes(h.into(), "ctrl-alt-o / z e b r a");
    let target = other
        .update(cx, |root, _, cx| pane(root, 1, cx).entity_id())
        .unwrap();
    h.update(cx, |root, _, _| {
        assert_eq!(root.mission.as_ref().unwrap().selected, Some(target))
    })
    .unwrap();
    cx.simulate_keystrokes(h.into(), "enter");
    other
        .update(cx, |root, w, cx| assert_focused(root, 1, w, cx))
        .unwrap();
    other.update(cx, |_, w, _| w.remove_window()).unwrap();
    cx.run_until_parked();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(550));
    cx.run_until_parked();
    h.update(cx, |root, _, _| {
        assert!(root.mission.as_ref().unwrap().stale)
    })
    .unwrap();
    cx.simulate_keystrokes(h.into(), "escape escape");
    h.update(cx, |root, w, cx| assert_focused(root, 0, w, cx))
        .unwrap();
}

#[gpui::test]
fn mission_sidebar_and_agents_are_independent(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let (root, cx) = cx.add_window_view(workspace);
    cx.run_until_parked();
    let mission = cx.debug_bounds("mission-sidebar").unwrap();
    let agents = cx.debug_bounds("agents-sidebar").unwrap();
    assert!(mission.bottom() <= agents.top());
    if cfg!(target_os = "macos") {
        assert!(mission.top() >= gpui::px(36.));
    }
    cx.simulate_click(mission.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| assert!(root.read(cx).mission.is_some()));
    cx.simulate_click(agents.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(root.read(cx).mission.is_none());
        assert!(root.read(cx).dashboard.is_some());
        let mut prefs = cx.global::<Preferences>().clone();
        prefs.mission_control_sidebar = false;
        prefs.agents_enabled = false;
        cx.set_global(prefs);
        cx.refresh_windows();
    });
    cx.run_until_parked();
    // GPUI retains debug bounds for removed elements. Check the new header position.
    assert_eq!(
        cx.debug_bounds("workspace-header").unwrap().top(),
        gpui::px(0.)
    );
    cx.simulate_keystrokes("ctrl-alt-o");
    cx.update(|_, cx| assert!(root.read(cx).mission.is_some()));
}

#[gpui::test]
fn mission_palette_privacy_and_stale_replacement(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let h = cx.add_window(workspace);
    cx.run_until_parked();
    cx.simulate_keystrokes(h.into(), "ctrl-p m i s s i o n enter");
    h.update(cx, |root, _, cx| {
        assert!(root.mission.as_ref().unwrap().has_cached_preview());
        let mut prefs = cx.global::<Preferences>().clone();
        prefs.agents_privacy = true;
        cx.set_global(prefs);
        cx.refresh_windows();
    })
    .unwrap();
    cx.run_until_parked();
    h.update(cx, |root, _, _| {
        assert!(!root.mission.as_ref().unwrap().has_cached_preview())
    })
    .unwrap();
    cx.simulate_keystrokes(h.into(), "pagedown");
    h.update(cx, |root, _, cx| {
        assert_eq!(
            root.mission.as_ref().unwrap().selected,
            Some(pane(root, 1, cx).entity_id())
        );
        root.workspace_state.entries.pop();
    })
    .unwrap();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(550));
    cx.run_until_parked();
    h.update(cx, |root, _, _| {
        assert!(root.mission.as_ref().unwrap().stale)
    })
    .unwrap();
    cx.simulate_keystrokes(h.into(), "enter");
    h.update(cx, |root, _, _| {
        assert!(!root.mission.as_ref().unwrap().stale)
    })
    .unwrap();
    cx.simulate_keystrokes(h.into(), "enter");
    h.update(cx, |root, w, cx| assert_focused(root, 0, w, cx))
        .unwrap();
}

#[gpui::test]
fn mission_click_opens_exact_split(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let (root, cx) = cx.add_window_view(workspace);
    cx.run_until_parked();
    let sibling = cx.update(|window, cx| {
        let ws = root.read(cx).workspace_state.entries[0].workspace.clone();
        ws.update(cx, |ws, cx| {
            let session = Session::command_in(&["/bin/cat".into()], 80, 24, None).unwrap();
            ws.add_initial_seed(
                None,
                false,
                Some((TerminalSeed::Session(session), None)),
                window,
                cx,
            )
            .unwrap()
        })
    });
    cx.simulate_keystrokes("ctrl-alt-o home right");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            root.read(cx).mission.as_ref().unwrap().selected,
            Some(sibling)
        )
    });
    let card = cx.debug_bounds("mission-selected").unwrap();
    cx.simulate_keystrokes("home");
    cx.simulate_click(card.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|w, cx| {
        let root = root.read(cx);
        assert!(root.mission.is_none());
        assert_eq!(pane(root, 0, cx).entity_id(), sibling);
        assert_focused(root, 0, w, cx);
    });
}

#[gpui::test]
fn sidebar_active_bar_tracks_navigation_independently_of_batch_selection(
    cx: &mut gpui::TestAppContext,
) {
    setup(cx);
    let (root, cx) = cx.add_window_view(workspace);
    cx.run_until_parked();
    let first = cx.debug_bounds("sidebar-active-bar").unwrap();
    assert_eq!(first.size.width, gpui::px(3.));
    assert!(first.top() > cx.debug_bounds("workspace-header").unwrap().bottom());
    cx.update(|_, cx| {
        root.update(cx, |root, cx| {
            let second = &mut root.workspace_state.entries[1];
            second.color = Some(0x71cbaa);
            let target = second.workspace.entity_id();
            root.extend_sidebar_selection(target, true, cx);
            assert_eq!(root.workspace_state.sidebar_selection.len(), 2);
        })
    });
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("sidebar-active-bar"), Some(first));
    for name in ["mission-sidebar", "agents-sidebar"] {
        let bounds = cx.debug_bounds(name).unwrap();
        cx.simulate_click(bounds.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        let bar = cx.debug_bounds("sidebar-active-bar").unwrap();
        assert!(bar.top() > bounds.top() && bar.bottom() < bounds.bottom());
        assert_eq!(bar.left(), first.left());
    }
    cx.update(|w, cx| root.update(cx, |root, cx| root.select(1, w, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar-active-bar").unwrap().top() > first.bottom());
}

#[gpui::test]
fn mission_keycaps_switch_modes_and_leave_shortcuts_working(cx: &mut gpui::TestAppContext) {
    use super::mission_control::Mode;
    setup(cx);
    let (root, cx) = cx.add_window_view(workspace);
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-alt-o");
    cx.run_until_parked();
    for (id, mode) in [
        ("mission-key-2", Mode::Rows),
        ("mission-key-3", Mode::Focus),
        ("mission-key-1", Mode::Map),
    ] {
        let cap = cx.debug_bounds(id).unwrap();
        assert!(cap.size.width >= gpui::px(18.));
        cx.simulate_click(cap.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(root.read(cx).mission.as_ref().unwrap().mode, mode));
    }
    cx.simulate_keystrokes("2");
    cx.update(|_, cx| assert_eq!(root.read(cx).mission.as_ref().unwrap().mode, Mode::Rows));
}

#[gpui::test]
fn sidebar_workspace_keycaps_follow_the_open_overview(cx: &mut gpui::TestAppContext) {
    setup(cx);
    cx.update(|cx| {
        cx.bind_keys([KeyBinding::new(
            "f8",
            super::SelectWorkspaceNumber { number: 2 },
            None,
        )])
    });
    let (root, cx) = cx.add_window_view(workspace);
    cx.run_until_parked();
    for (toggle, selector) in [
        ("ctrl-alt-o", "MissionControl-workspace-F8"),
        ("ctrl-alt-a", "Agents-workspace-F8"),
    ] {
        cx.simulate_keystrokes(toggle);
        cx.run_until_parked();
        assert!(cx.debug_bounds(selector).is_some());
        cx.simulate_keystrokes("f8");
        cx.run_until_parked();
        cx.update(|w, cx| {
            let view = root.read(cx);
            assert!(view.dashboard.is_none() && view.mission.is_none());
            assert_focused(view, 1, w, cx);
        });
    }
}

#[gpui::test]
fn sidebar_overview_shortcuts_align_with_workspace_keys(cx: &mut gpui::TestAppContext) {
    setup(cx);
    cx.update(|cx| {
        cx.bind_keys([KeyBinding::new(
            "f8",
            super::SelectWorkspaceNumber { number: 1 },
            None,
        )])
    });
    let (root, cx) = cx.add_window_view(workspace);
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-alt-o");
    cx.run_until_parked();
    let ws = cx.debug_bounds("MissionControl-workspace-F8").unwrap();
    for (id, button) in [
        ("mission-sidebar-shortcut", "mission-sidebar"),
        ("agents-sidebar-shortcut", "agents-sidebar"),
    ] {
        let key = cx.debug_bounds(id).unwrap();
        let row = cx.debug_bounds(button).unwrap();
        assert!(key.left() > row.left() && key.right() < row.right());
        assert_eq!(key.right(), ws.right());
    }
    let key = cx.debug_bounds("agents-sidebar-shortcut").unwrap();
    assert_eq!(
        key.size,
        cx.debug_bounds("mission-sidebar-shortcut").unwrap().size
    );
    assert_eq!(key.size.height, ws.size.height);
    cx.simulate_click(key.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| assert!(root.read(cx).dashboard.is_some()));
}

#[gpui::test]
fn mission_inline_names_follow_the_exact_split(cx: &mut gpui::TestAppContext) {
    setup(cx);
    cx.update(|cx| {
        cx.bind_keys(crate::shortcuts::title_defaults(true));
        cx.bind_keys(crate::pane_shortcuts::splits(true));
    });
    let (root, cx) = cx.add_window_view(workspace);
    cx.run_until_parked();
    let (tab, sibling) = cx.update(|window, cx| {
        let ws = root.read(cx).workspace_state.entries[0].workspace.clone();
        ws.update(cx, |ws, cx| {
            let session = Session::command_in(&["/bin/cat".into()], 80, 24, None).unwrap();
            let id = ws
                .add_initial_seed(
                    None,
                    false,
                    Some((TerminalSeed::Session(session), None)),
                    window,
                    cx,
                )
                .unwrap();
            let tab = ws.active_tab().unwrap().clone();
            tab.update(cx, |t, cx| assert!(t.focus_terminal(id, window, cx)));
            (tab, id)
        })
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-r");
    cx.run_until_parked();
    assert!(cx.debug_bounds("inline-tab-title").is_some());
    cx.simulate_keystrokes("s e r v i c e enter cmd-alt-r");
    cx.run_until_parked();
    assert!(cx.debug_bounds("inline-terminal-title").is_some());
    cx.simulate_keystrokes("l o g s enter");
    cx.update(|w, cx| {
        let t = tab.read(cx);
        assert_eq!(t.tab_title(cx), "service");
        assert_eq!(t.active_terminal_id(), Some(sibling));
        assert!(t.is_focused(w, cx));
        let saved = t.snapshot(cx).unwrap();
        assert_eq!(saved.custom_title.as_deref(), Some("service"));
        let crate::snapshot::Node::Split { children, .. } = saved.layout else {
            panic!()
        };
        for (child, terminal) in children.iter().zip(&t.terminals) {
            let crate::snapshot::Node::Pane { terminal: saved } = child else {
                panic!()
            };
            assert_eq!(
                saved.custom_title.as_deref(),
                (terminal.entity_id() == sibling).then_some("logs")
            );
        }
    });
    for mode in ["1", "2", "3"] {
        cx.simulate_keystrokes(&format!("ctrl-alt-o {mode} / l o g s"));
        cx.update(|_, cx| {
            assert_eq!(
                root.read(cx).mission.as_ref().unwrap().selected,
                Some(sibling)
            )
        });
        cx.simulate_keystrokes("enter");
    }
    cx.simulate_keystrokes("ctrl-alt-o / s e r v i c e");
    cx.update(|_, cx| {
        let selected = root.read(cx).mission.as_ref().unwrap().selected.unwrap();
        assert!(
            tab.read(cx)
                .terminals
                .iter()
                .any(|t| t.entity_id() == selected)
        );
    });
    cx.update(|w, _| w.activate_window());
    cx.simulate_keystrokes("enter cmd-alt-r x");
    cx.run_until_parked();
    cx.update(|w, _| assert!(w.is_window_active()));
    cx.update(|w, cx| {
        tab.update(cx, |t, cx| assert!(t.focus_terminal(sibling, w, cx)));
    });
    cx.run_until_parked();
    cx.update(|_, cx| assert!(!tab.read(cx).automation_busy(cx), "editor still active"));
    cx.update(|w, cx| {
        let t = tab.read(cx);
        assert_eq!(t.active_terminal_id(), Some(sibling));
        assert!(t.is_focused(w, cx));
        assert_eq!(t.pane_title(t.active_index(), cx), "logs");
    });
    for (selector, zoomed) in [("split-header-1", true), ("outer-tab-0", false)] {
        let position = cx.debug_bounds(selector).unwrap().center();
        cx.simulate_event(gpui::MouseDownEvent {
            position,
            button: gpui::MouseButton::Left,
            modifiers: Default::default(),
            click_count: 2,
            first_mouse: false,
        });
        cx.simulate_event(gpui::MouseUpEvent {
            position,
            button: gpui::MouseButton::Left,
            modifiers: Default::default(),
            click_count: 2,
        });
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(tab.read(cx).pane_state.zoomed, zoomed.then_some(sibling)));
        cx.update(|_, cx| {
            assert!(
                !root.read(cx).workspace_state.entries[0]
                    .workspace
                    .read(cx)
                    .automation_busy(cx)
            )
        });
    }
    cx.simulate_keystrokes("cmd-shift-enter cmd-alt-r x escape");
    cx.update(|_, cx| {
        let t = tab.read(cx);
        assert_eq!(t.pane_state.zoomed, Some(sibling));
        assert_eq!(t.pane_title(t.active_index(), cx), "logs");
    });
    cx.simulate_keystrokes("cmd-alt-r backspace enter cmd-shift-enter cmd-r backspace enter");
    cx.update(|_, cx| {
        let t = tab.read(cx);
        assert!(t.pane_state.zoomed.is_none());
        assert!(t.custom_title.is_none());
        assert!(t.active_terminal().unwrap().read(cx).custom_title.is_none());
    });
}

#[gpui::test]
fn agent_dashboard_inbox_snooze_restore_and_open(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let h = cx.add_window(workspace);
    cx.run_until_parked();
    h.update(cx, |root, _, cx| {
        report(pane(root, 1, cx), "Codex", State::Blocked, cx)
    })
    .unwrap();
    cx.simulate_keystrokes(h.into(), "ctrl-alt-a i s");
    h.update(cx, |root, _, cx| {
        assert!(pane(root, 1, cx).read(cx).agent_snooze.is_some());
    })
    .unwrap();
    cx.simulate_keystrokes(h.into(), "3 s 1 enter");
    h.update(cx, |root, w, cx| {
        assert!(pane(root, 1, cx).read(cx).agent_snooze.is_none());
        assert_focused(root, 1, w, cx);
    })
    .unwrap();
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[gpui::test]
fn agent_dashboard_inbox_snooze_sleep_and_review(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let h = cx.add_window(workspace);
    cx.run_until_parked();
    let (blocked, other) = h
        .update(cx, |root, _, cx| {
            let blocked = pane(root, 0, cx);
            let other = pane(root, 1, cx);
            report(blocked.clone(), "Codex", State::Blocked, cx);
            report(other.clone(), "Claude", State::Done, cx);
            blocked.update(cx, |v, _| {
                let record = &mut v.program_status.as_mut().unwrap().record;
                record.title = "Verify checkout retries".into();
                record.message = "Waiting for approval to run integration tests.".into();
            });
            other.update(cx, |v, _| {
                let record = &mut v.program_status.as_mut().unwrap().record;
                record.title = "Check receipt totals".into();
                record.message = "Verified tax rounding on partial refunds.".into();
            });
            (blocked, other)
        })
        .unwrap();
    let keys = |cx: &mut gpui::TestAppContext, text: &str| {
        cx.simulate_keystrokes(h.into(), text);
        cx.run_until_parked();
    };
    keys(cx, "ctrl-alt-a i s 3");
    cx.update(|cx| {
        assert_eq!(blocked.read(cx).agent_snooze_minutes(), Some(15));
        assert!(blocked.read(cx).agent_needs_attention());
        assert!(other.read(cx).agent_snooze.is_none());
        blocked.update(cx, |v, _| {
            v.agent_snooze.as_mut().unwrap().simulate_sleep(480)
        });
    });
    let refresh = |cx: &mut gpui::TestAppContext| {
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(550));
        cx.run_until_parked();
    };
    refresh(cx);
    cx.update(|cx| assert_eq!(blocked.read(cx).agent_snooze_minutes(), Some(7)));
    keys(cx, "2 s");
    cx.update(|cx| assert!(other.read(cx).agent_snooze.is_none()));
    let mut visual = gpui::VisualTestContext::from_window(h.into(), cx);
    let review = visual.debug_bounds("inbox-review").unwrap();
    let open = visual.debug_bounds("inbox-open").unwrap();
    assert_eq!(review.size.height, open.size.height);
    cx.simulate_window_resize(h.into(), gpui::size(gpui::px(740.), gpui::px(750.)));
    keys(cx, "r 4");
    let heading = visual.debug_bounds("inbox-heading").unwrap();
    assert!(heading.size.width > gpui::px(260.) && heading.size.height > gpui::px(20.));
    cx.update(|cx| {
        assert!(other.read(cx).agent_review);
        assert!(!blocked.read(cx).agent_review);
    });
    keys(cx, "r 3");
    cx.update(|cx| {
        assert!(!other.read(cx).agent_review);
        blocked.update(cx, |v, _| {
            v.agent_snooze.as_mut().unwrap().simulate_sleep(420)
        });
    });
    refresh(cx);
    cx.update(|cx| assert_eq!(blocked.read(cx).agent_snooze_minutes(), None));
    keys(cx, "1 s");
    cx.update(|cx| assert_eq!(blocked.read(cx).agent_snooze_minutes(), Some(15)));
}

#[gpui::test]
fn agent_dashboard_inbox_stale_actions_are_scoped(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let h = cx.add_window(workspace);
    cx.run_until_parked();
    let (first, second) = h
        .update(cx, |root, _, cx| {
            let first = pane(root, 0, cx);
            let second = pane(root, 1, cx);
            report(first.clone(), "Codex", State::Blocked, cx);
            report(second.clone(), "Claude", State::Blocked, cx);
            (first, second)
        })
        .unwrap();
    cx.simulate_keystrokes(h.into(), "ctrl-alt-a i s");
    cx.update(|cx| {
        assert_eq!(first.read(cx).agent_snooze_minutes(), Some(15));
        assert_eq!(second.read(cx).agent_snooze_minutes(), None);
        report(first.clone(), "Codex", State::Done, cx);
        report(second.clone(), "Claude", State::Done, cx);
    });
    let refresh = |cx: &mut gpui::TestAppContext| {
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(550));
        cx.run_until_parked();
    };
    refresh(cx);
    cx.simulate_keystrokes(h.into(), "2");
    // A new live report removes the selected item from Completed.
    cx.update(|cx| report(first.clone(), "Codex", State::Working, cx));
    refresh(cx);
    cx.simulate_keystrokes(h.into(), "r");
    cx.update(|cx| assert!(!second.read(cx).agent_review));
    cx.simulate_keystrokes(h.into(), "enter r");
    cx.update(|cx| {
        assert!(second.read(cx).agent_review);
        assert!(!first.read(cx).agent_review);
    });
}

#[gpui::test]
fn agent_dashboard_launcher_escape_and_inbox_stale(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let h = cx.add_window(workspace);
    cx.run_until_parked();
    h.update(cx, |root, _, cx| {
        report(pane(root, 0, cx), "Codex", State::Blocked, cx);
        report(pane(root, 1, cx), "Claude", State::Error, cx);
    })
    .unwrap();
    cx.simulate_keystrokes(h.into(), "ctrl-alt-a n tab escape i");
    h.update(cx, |root, _, cx| {
        pane(root, 0, cx).update(cx, |t, _| t.program_status = None);
    })
    .unwrap();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(550));
    cx.run_until_parked();
    cx.simulate_keystrokes(h.into(), "enter");
    h.update(cx, |root, _, _| assert!(root.dashboard.is_some()))
        .unwrap();
    cx.simulate_keystrokes(h.into(), "enter");
    h.update(cx, |root, w, cx| assert_focused(root, 1, w, cx))
        .unwrap();
}

#[gpui::test]
fn agent_dashboard_compact_toolbar_and_modal(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let (_, cx) = cx.add_window_view(workspace);
    cx.simulate_resize(gpui::size(gpui::px(740.), gpui::px(520.)));
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-alt-a");
    cx.run_until_parked();
    let inbox = cx.debug_bounds("agents-action-i").unwrap();
    let git = cx.debug_bounds("agents-action-g").unwrap();
    let launch = cx.debug_bounds("agents-action-n").unwrap();
    assert!(
        inbox.right() <= git.left()
            && git.right() <= launch.left()
            && launch.right() <= gpui::px(740.)
    );
    cx.simulate_click(launch.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    let dialog = cx.debug_bounds("agent-dialog").unwrap();
    assert!(dialog.right() <= gpui::px(740.) && dialog.bottom() <= gpui::px(520.));
}

#[cfg(unix)]
#[gpui::test]
fn agent_quiet_usage_matching_and_exit(cx: &mut gpui::TestAppContext) {
    use std::time::Duration;
    setup(cx);
    cx.update(|cx| {
        let mut prefs = cx.global::<Preferences>().clone();
        prefs.native_notifications = false;
        prefs.agents_stall_minutes = 1;
        cx.set_global(prefs.clone());
        cx.set_global(preferences::AppearanceBaseline(prefs));
    });
    let h = cx.add_window(workspace);
    cx.run_until_parked();
    let mut env = Vec::new();
    let term = h
        .update(cx, |root, _, cx| {
            let term = pane(root, 1, cx);
            report(term.clone(), "Claude", State::Working, cx);
            term.update(cx, |v, cx| {
                v.agent_usage = Some(
                    crate::agent_usage::Monitor::bind(1, &mut env, cx.background_executor())
                        .unwrap(),
                );
                v.agent_last_report = Some(crate::agent_usage::ReportTime::ago(70));
                v.refresh_stall(cx);
                assert!(v.agent_quiet());
            });
            term
        })
        .unwrap();
    let tx = std::os::unix::net::UnixDatagram::unbound().unwrap();
    tx.send_to(b"[1,20,8,5400,200000,null]", &env[0].1).unwrap();
    for _ in 0..100 {
        cx.run_until_parked();
        if cx.update(|cx| {
            term.read(cx)
                .agent_usage
                .as_ref()
                .unwrap()
                .last_activity("rmux-claude")
                .is_some()
        }) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    cx.update(|cx| {
        term.update(cx, |v, cx| {
            v.refresh_stall(cx);
            assert!(v.agent_quiet(), "another program must not inherit usage");
            v.agent_snooze = Some(crate::agent_stall::Snooze::new(v.program_status_revision));
            v.program_status.as_mut().unwrap().record.id = "rmux-claude".into();
            assert!(!v.agent_quiet(), "fresh usage before the next timer tick");
            assert_eq!(v.agent_quiet_minutes(), None);
            v.refresh_stall(cx);
            assert!(!v.agent_quiet() && v.agent_snooze.is_none());
            assert_eq!(v.notifications.iter().count(), 1);
            v.session.shutdown_handle().request().unwrap();
        })
    });
    for _ in 0..100 {
        cx.run_until_parked();
        if cx.update(|cx| term.read(cx).process_exit.is_some()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    cx.update(|cx| {
        let v = term.read(cx);
        assert!(v.process_exit.is_some() && v.agent_usage.is_none());
        assert!(!v.agent_quiet());
    });
}

#[gpui::test]
fn agent_quiet_alert_timer_snooze_recovery_and_privacy(cx: &mut gpui::TestAppContext) {
    use std::time::Duration;
    setup(cx);
    let h = cx.add_window(workspace);
    cx.run_until_parked();
    let term = h
        .update(cx, |root, _, cx| {
            let term = pane(root, 1, cx);
            report(term.clone(), "Fixture", State::Working, cx);
            term.update(cx, |view, cx| {
                view.agent_last_report = Some(crate::agent_usage::ReportTime::ago(70));
                view.refresh_stall(cx);
                assert!(!view.agent_quiet());
            });
            term
        })
        .unwrap();
    let mut prefs = cx.update(|cx| cx.global::<Preferences>().clone());
    prefs.native_notifications = false;
    prefs.agents_stall_minutes = 1;
    cx.update(|cx| cx.set_global(prefs.clone()));
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(!term.read(cx).agent_quiet());
        term.update(cx, |v, _| {
            v.agent_last_report = Some(crate::agent_usage::ReportTime::now())
        });
        cx.set_global(preferences::AppearanceBaseline(prefs.clone()));
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(!term.read(cx).agent_quiet());
        term.update(cx, |v, _| {
            v.agent_last_report = Some(crate::agent_usage::ReportTime::ago(65))
        });
    });
    cx.background_executor
        .advance_clock(Duration::from_secs(11));
    cx.run_until_parked();
    cx.update(|cx| {
        let v = term.read(cx);
        assert!(v.agent_quiet() && v.agent_needs_attention());
        assert_eq!(
            v.program_status.as_ref().unwrap().record.state,
            State::Working
        );
        assert_eq!(v.notifications.iter().count(), 1);
    });
    cx.simulate_keystrokes(h.into(), "ctrl-alt-a 2 i s");
    cx.update(|cx| {
        assert!(term.read(cx).agent_snooze.is_some());
        prefs.agents_stall_minutes = 5;
        cx.set_global(prefs.clone());
        cx.set_global(preferences::AppearanceBaseline(prefs.clone()));
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(!term.read(cx).agent_quiet());
        assert!(term.read(cx).agent_snooze.is_none());
        prefs.agents_stall_minutes = 1;
        cx.set_global(prefs.clone());
        cx.set_global(preferences::AppearanceBaseline(prefs.clone()));
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(term.read(cx).agent_quiet());
        term.update(cx, |v, cx| {
            v.refresh_stall(cx);
            assert_eq!(v.notifications.iter().count(), 1);
            v.agent_progress(cx);
            assert!(!v.agent_needs_attention());
            assert!(v.agent_snooze.is_none());
        });
    });
    cx.simulate_keystrokes(h.into(), "escape escape");
    // A second terminal receives no external or internal notification when muted.
    prefs.agents_notifications = false;
    cx.update(|cx| {
        cx.set_global(prefs.clone());
        cx.set_global(preferences::AppearanceBaseline(prefs.clone()));
    });
    h.update(cx, |root, _, cx| {
        let first = pane(root, 0, cx);
        report(first.clone(), "Fixture", State::Working, cx);
        first.update(cx, |v, cx| {
            v.agent_last_report = Some(crate::agent_usage::ReportTime::ago(65));
            v.program_status.as_mut().unwrap().count = 2;
            v.refresh_stall(cx);
            assert!(!v.agent_quiet());
            v.program_status.as_mut().unwrap().count = 1;
            v.refresh_stall(cx);
            assert!(v.agent_quiet());
            assert_eq!(v.notifications.iter().count(), 0);
        });
        prefs.agents_privacy = true;
        cx.set_global(prefs);
    })
    .unwrap();
    cx.run_until_parked();
    h.update(cx, |root, _, cx| {
        assert!(!pane(root, 0, cx).read(cx).agent_quiet());
    })
    .unwrap();
}

#[gpui::test]
fn agent_quiet_banner_requires_the_original_live_period(cx: &mut gpui::TestAppContext) {
    setup(cx);
    let h = cx.add_window(workspace);
    cx.run_until_parked();
    h.update(cx, |root, _, cx| {
        let term = pane(root, 1, cx);
        report(term.clone(), "Fixture", State::Working, cx);
        let mut prefs = cx.global::<Preferences>().clone();
        prefs.agents_stall_minutes = 1;
        prefs.agents_notifications = true;
        // Create the history record without invoking the real OS backend.
        prefs.native_notifications = false;
        cx.set_global(prefs.clone());
        cx.set_global(preferences::AppearanceBaseline(prefs.clone()));
        term.update(cx, |v, cx| {
            let report = crate::agent_usage::ReportTime::ago(65);
            let at = report.awake;
            v.agent_last_report = Some(report);
            v.refresh_stall(cx);
            assert!(v.agent_quiet());
            prefs.native_notifications = true;
            cx.set_global(prefs.clone());
            assert!(!v.can_deliver_quiet(at, cx));
            cx.set_global(preferences::AppearanceBaseline(prefs.clone()));
            assert!(v.can_deliver_quiet(at, cx));
            assert!(!v.can_deliver_quiet(at - std::time::Duration::from_secs(1), cx));
            v.agent_snooze = Some(crate::agent_stall::Snooze::new(v.program_status_revision));
            assert!(!v.can_deliver_quiet(at, cx));
            v.agent_snooze = None;
            cx.global_mut::<Preferences>().agents_privacy = true;
            assert!(!v.can_deliver_quiet(at, cx));
            cx.set_global(prefs.clone());
            cx.global_mut::<preferences::AppearanceBaseline>().0.agents_notifications = false;
            assert!(!v.can_deliver_quiet(at, cx));
            cx.set_global(preferences::AppearanceBaseline(prefs));
            v.agent_progress(cx);
            assert!(!v.can_deliver_quiet(at, cx));
            assert_eq!(v.notifications.iter().count(), 1);
        });
    }).unwrap();
}
