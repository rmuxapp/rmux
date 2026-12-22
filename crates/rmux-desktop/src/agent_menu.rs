//! Pass only cached public labels and status to the main-thread AppKit popover.
//! The callback queues an identity, never an index into a changing list.
use super::*;
use rmux_terminal::program_status::State;
use std::{ffi::c_void, sync::OnceLock};

static PICKS: OnceLock<async_channel::Sender<u64>> = OnceLock::new();
const MISSION: u64 = u64::MAX;

extern "C" fn pick(id: u64) {
    if let Some(tx) = PICKS.get() {
        let _ = tx.try_send(id);
    }
}

#[derive(PartialEq, serde::Serialize)]
struct Row {
    id: u64,
    workspace: String,
    detail: String,
    status: &'static str,
    progress: Option<u8>,
}

#[derive(PartialEq, Default, serde::Serialize)]
struct Menu {
    pending: Vec<Row>,
    done: Vec<Row>,
    running: Vec<Row>,
    idle: usize,
    agents_key: Option<String>,
    mission_key: Option<String>,
}

fn label(text: &str) -> String {
    text.chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(76)
        .collect()
}

impl Menu {
    fn progress(&self) -> Option<usize> {
        let sum = self
            .running
            .iter()
            .map(|r| r.progress.map(usize::from))
            .sum::<Option<usize>>()?;
        sum.checked_div(self.running.len())
    }

    fn summary(&self) -> String {
        let mut parts = vec!["rmux Agents".to_owned()];
        for (count, label) in [
            (self.pending.len(), "needing attention"),
            (self.done.len(), "completed"),
            (self.running.len(), "working"),
            (self.idle, "idle"),
        ] {
            if count > 0 {
                parts.push(format!("{count} {label}"));
            }
        }
        if parts.len() == 1 {
            parts.push("No active reports".into());
        }
        parts.join(" · ")
    }

    fn snapshot(cx: &App) -> Option<Self> {
        let prefs = cx.global::<Preferences>();
        if !prefs.agents_enabled || !prefs.agents_menu_bar {
            return None;
        }
        let key = |action: &dyn Action| {
            cx.key_bindings()
                .borrow()
                .bindings_for_action(action)
                .rev()
                .find(|b| b.predicate().is_none())
                .map(|b| crate::shortcut_label::binding_label(b, true))
        };
        let mut menu = Self {
            agents_key: key(&ToggleAgentDashboard),
            mission_key: key(&ToggleMissionControl),
            ..Self::default()
        };
        let (window, owner) = cx.windows().into_iter().find_map(|w| {
            let root = w.downcast::<WorkspaceWindow>()?.read(cx).ok()?;
            (!root.benchmark).then_some((w, root))
        })?;
        owner.visit_agents(
            window,
            cx,
            |_, (window_no, position), entry, tab_index, tab, pane, terminal, summary| {
                let record = &summary.record;
                let quiet = terminal.read(cx).agent_quiet();
                let group = match record.state {
                    State::Working if quiet => &mut menu.pending,
                    State::Blocked | State::Error => &mut menu.pending,
                    State::Done if prefs.agents_completed => &mut menu.done,
                    State::Done => return,
                    State::Working => &mut menu.running,
                    State::Idle => {
                        menu.idle += 1;
                        return;
                    }
                };
                let (badge, _) = pane_view::task_badge(record);
                let mut parts = if prefs.agents_privacy {
                    vec![
                        private_agent_provider(&record.id).into(),
                        format!("Tab {}", tab_index + 1),
                    ]
                } else {
                    vec![label(&record.app)]
                };
                if !prefs.agents_privacy
                    && let Some(name) = &tab.custom_title
                {
                    parts.push(label(name));
                } else if !prefs.agents_privacy && entry.workspace.read(cx).tabs.len() > 1 {
                    parts.push(format!("Tab {}", tab_index + 1));
                }
                if tab.terminals.len() > 1 {
                    parts.push(format!("Pane {}", pane + 1));
                }
                parts.retain(|s| !s.is_empty());
                group.push(Row {
                    id: terminal.entity_id().as_u64(),
                    workspace: if prefs.agents_privacy {
                        format!("Window {} · Workspace {}", window_no + 1, position + 1)
                    } else {
                        label(&entry.name)
                    },
                    detail: parts.join(" · "),
                    status: if quiet { "Quiet" } else { badge },
                    progress: record.progress.map(|p| p.min(100)),
                });
            },
        );
        Some(menu)
    }
}

pub(super) fn activate(id: u64, cx: &mut App) {
    let prefs = cx.global::<Preferences>();
    if !prefs.agents_enabled || !prefs.agents_menu_bar {
        return;
    }
    let active = cx.active_window();
    let mut windows = cx.windows();
    windows.sort_by_key(|w| Some(*w) != active);
    for w in windows {
        let Some(handle) = w.downcast::<WorkspaceWindow>() else {
            continue;
        };
        if handle
            .update(cx, |root, w, cx| {
                if root.benchmark {
                    return false;
                }
                if id == MISSION {
                    if root.mission.is_none() {
                        root.toggle_mission(w, cx);
                    }
                } else if id == 0 {
                    if root.dashboard.is_none() {
                        root.toggle_dashboard(w, cx);
                    }
                } else {
                    let terminal = EntityId::from(id);
                    let Some((owner, _)) = root.automation_surface_target(terminal, cx) else {
                        return false;
                    };
                    if let Err(error) = root.focus_agent(owner, terminal, w, cx) {
                        root.show_startup_notice(format!("Agents — {error}"), cx);
                    }
                }
                activate_destination(w, cx);
                true
            })
            .unwrap_or(false)
        {
            break;
        }
    }
}

// The native side owns a retained controller. Updates synchronously copy
// the JSON and never retain Rust references or call back into a borrowed App.
unsafe extern "C" {
    fn rmux_menu_create(pick: extern "C" fn(u64)) -> *mut c_void;
    fn rmux_menu_update(item: *mut c_void, bytes: *const u8, len: usize);
    fn rmux_menu_destroy(item: *mut c_void);
}
struct Item(*mut c_void);
impl Drop for Item {
    fn drop(&mut self) {
        unsafe { rmux_menu_destroy(self.0) }
    }
}
impl Item {
    fn new() -> Option<Self> {
        let ptr = unsafe { rmux_menu_create(pick) };
        (!ptr.is_null()).then(|| Self(ptr))
    }
    fn show(&mut self, data: &Menu) {
        let payload =
            serde_json::json!({"menu": data, "summary":data.summary(), "progress":data.progress()})
                .to_string();
        unsafe { rmux_menu_update(self.0, payload.as_ptr(), payload.len()) }
    }
}

pub(crate) fn install(cx: &mut App) {
    let (tx, rx) = async_channel::bounded(8);
    if PICKS.set(tx).is_err() {
        return;
    }
    cx.spawn(async move |cx| {
        while let Ok(id) = rx.recv().await {
            if cx.update(|cx| activate(id, cx)).is_err() {
                break;
            }
        }
    })
    .detach();
    let journal = cx.global::<events::Journal>().clone();
    let (wake, settings) = async_channel::bounded(1);
    cx.observe_global::<Preferences>(move |_| {
        let _ = wake.try_send(());
    })
    .detach();
    cx.spawn(async move |cx| {
        let mut item = None;
        let mut previous = None;
        let mut updates = None;
        loop {
            let Ok(snapshot) = cx.update(|cx| Menu::snapshot(cx)) else {
                break;
            };
            if snapshot != previous {
                objc::rc::autoreleasepool(|| {
                    if let Some(data) = &snapshot {
                        if item.is_none() {
                            item = Item::new();
                        }
                        if let Some(handle) = &mut item {
                            handle.show(data);
                        }
                    } else {
                        item = None;
                    }
                });
                previous = snapshot;
            }
            // Leave the journal alone when the user has disabled the status item.
            if previous.is_none() {
                updates = None;
                if settings.recv().await.is_err() {
                    break;
                }
                continue;
            }
            let updates = updates.get_or_insert_with(|| journal.watch_agents());
            if futures_lite::future::race(updates.recv(), settings.recv())
                .await
                .is_err()
            {
                break;
            }
            cx.background_executor()
                .timer(std::time::Duration::from_millis(100))
                .await;
            let _ = updates.try_recv();
            let _ = settings.try_recv();
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::{Menu, Row, label};
    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn agent_menu_private_snapshot_and_open_picker(cx: &mut gpui::TestAppContext) {
        use super::super::agent_ui_tests::{pane, report, setup, workspace};
        use super::Preferences;
        use rmux_terminal::program_status::State;
        setup(cx);
        let h = cx.add_window(workspace);
        cx.run_until_parked();
        h.update(cx, |r, _, cx| {
            r.workspace_state.entries[1].name = "Confidential".into();
            report(pane(r, 1, cx), "Confidential", State::Blocked, cx);
            let mut prefs = cx.global::<Preferences>().clone();
            prefs.agents_menu_bar = true;
            cx.set_global(prefs);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(
                serde_json::to_string(&Menu::snapshot(cx).unwrap())
                    .unwrap()
                    .contains("Confidential")
            )
        });
        cx.simulate_keystrokes(h.into(), "ctrl-alt-g");
        cx.update(|cx| {
            let mut prefs = cx.global::<Preferences>().clone();
            prefs.agents_privacy = true;
            cx.set_global(prefs);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let rows = Menu::snapshot(cx).unwrap();
            assert!(
                !serde_json::to_string(&rows)
                    .unwrap()
                    .contains("Confidential")
            );
            assert!(rows.pending[0].workspace.contains("Workspace 2"));
            assert!(rows.pending[0].detail.contains("Program"));
        });
        cx.simulate_keystrokes(h.into(), "c o n f i d e n t i a l enter");
        h.update(cx, |r, _, _| {
            assert!(r.palette.is_some());
            assert_eq!(r.workspace_state.active, 0);
        })
        .unwrap();
    }

    #[test]
    fn agent_menu_only_shows_known_aggregate_progress() {
        let mut menu = Menu::default();
        assert_eq!(menu.summary(), "rmux Agents · No active reports");
        assert_eq!(menu.progress(), None);
        let row = |id, progress| Row {
            id,
            workspace: "private".into(),
            detail: String::new(),
            status: "Working",
            progress,
        };
        menu.running.push(row(1, Some(48)));
        menu.running.push(row(2, Some(76)));
        menu.pending.push(row(3, None));
        menu.done.push(row(4, None));
        assert_eq!(menu.progress(), Some(62));
        assert_eq!(
            menu.summary(),
            "rmux Agents · 1 needing attention · 1 completed · 2 working"
        );
        menu.running.push(row(5, None));
        assert_eq!(menu.progress(), None);
        assert_eq!(label("one\n\u{202e}two"), "onetwo");
    }
}
