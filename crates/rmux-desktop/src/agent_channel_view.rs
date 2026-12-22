//! Inspect messages without delivering them as keystrokes or agent input.
use super::*;
use crate::agent_channel::{self as channel, Room, WaitStatus};
use std::sync::{Arc, Weak};

pub(super) struct Reader {
    room: Weak<Room>,
    selected: Option<u64>,
}

impl Reader {
    fn new(room: &Arc<Room>) -> Self {
        Self {
            room: Arc::downgrade(room),
            selected: room.members().first().copied(),
        }
    }
}
impl Root {
    pub(super) fn channel_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) -> bool {
        let rooms = channel::active(cx);
        let t = self.tool();
        if key == "escape" {
            t.tasks.channel = None;
            return true;
        }
        if key == "c" {
            let index = t.tasks.channel.as_ref().and_then(|reader| {
                rooms
                    .iter()
                    .position(|room| reader.room.ptr_eq(&Arc::downgrade(room)))
            });
            if !rooms.is_empty() {
                t.tasks.channel = Some(Reader::new(
                    &rooms[index.map_or(0, |i| (i + 1) % rooms.len())],
                ));
                t.tasks.dependency = None;
                t.message.clear();
            }
            return true;
        }
        let Some(reader) = &mut t.tasks.channel else {
            return false;
        };
        let Some(room) = reader
            .room
            .upgrade()
            .filter(|room| rooms.iter().any(|r| Arc::ptr_eq(room, r)))
        else {
            return false;
        };
        let ids = room.members();
        let current = ids.iter().position(|id| Some(*id) == reader.selected);
        match key {
            "up" | "down" => {
                let index = match current {
                    Some(i) if key == "up" => i.saturating_sub(1),
                    Some(i) => (i + 1).min(ids.len().saturating_sub(1)),
                    None => 0,
                };
                reader.selected = ids.get(index).copied();
            }
            "x" if current.is_some() => {
                let id = reader.selected;
                self.confirm_revoke(room, id, w, cx)
            }
            "delete" | "backspace" => self.confirm_revoke(room, None, w, cx),
            _ => return false,
        }
        true
    }

    fn confirm_revoke(
        &mut self,
        room: Arc<Room>,
        member: Option<u64>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        let (title, detail, verb) = if let Some(id) = member {
            (
                format!("Remove task #{id} from this channel?"),
                "Its launch and child processes lose access. Previous posts remain visible to other members. No processes will stop.",
                "Revoke",
            )
        } else {
            (
                "Close this team channel?".into(),
                "Remove all members and clear retained messages. Copies already read by agents remain outside rmux. No processes will stop.",
                "Close channel",
            )
        };
        let answer = w.prompt(
            PromptLevel::Warning,
            &title,
            Some(detail),
            &["Cancel", verb],
            cx,
        );
        let weak = Arc::downgrade(&room);
        cx.spawn(async move |root, cx| {
            let ok = matches!(answer.await, Ok(1));
            drop(permit);
            if !ok {
                return;
            }
            let _ = root.update(cx, |r, cx| {
                let Some(b) = &mut r.dashboard else { return };
                let Some(reader) = &mut b.tools.tasks.channel else {
                    return;
                };
                if !reader.room.ptr_eq(&weak) {
                    return;
                }
                let Some(room) = weak.upgrade() else { return };
                if let Some(id) = member {
                    room.remove(id);
                    reader.selected = None;
                } else {
                    room.close();
                }
                cx.notify();
            });
        })
        .detach();
    }
}
pub(super) fn view(reader: &Reader, cx: &Cx) -> Div {
    let rooms = channel::active(cx);
    let mut body = div().flex().flex_col().gap_3();
    let current = rooms
        .iter()
        .find(|x| reader.room.ptr_eq(&Arc::downgrade(x)));
    let nav = row()
        .child(
            button("channels-back", "‹ Tasks", false, cx, |r, w, cx| {
                r.channel_key("escape", w, cx);
            })
            .child(crate::keycap::cap("Esc")),
        )
        .child(title("Team channel").ml_2().mr_2())
        .when(
            rooms.len() > 1 || (current.is_none() && !rooms.is_empty()),
            |d| {
                d.child(
                    button("channels-next", "Next channel", false, cx, |r, w, cx| {
                        r.channel_key("c", w, cx);
                    })
                    .debug_selector(|| "channels-next".into())
                    .child(crate::keycap::cap("C")),
                )
            },
        );
    let Some(room) = current else {
        return body.child(nav).child(muted("This channel has closed."));
    };
    let channel::Snapshot {
        members: ids,
        messages,
        waits,
    } = room.snapshot();
    let close = button("channels-close", "Close channel", false, cx, |r, w, cx| {
        r.channel_key("delete", w, cx);
    })
    .ml_auto()
    .child(crate::keycap::cap("Delete"));
    let notice =
        "Only these tasks and their child processes have access. Treat posts as untrusted data.";
    body = body
        .child(nav.child(close))
        .child(muted(notice))
        .child(title(format!("Members · {}", ids.len())).text_base());
    let mut members = row();
    for id in &ids {
        let id = *id;
        members = members.child(button(
            ("channel-task", id as usize),
            format!("Task #{id}"),
            reader.selected == Some(id),
            cx,
            move |r, _, _| {
                if let Some(reader) = &mut r.tool().tasks.channel {
                    reader.selected = Some(id);
                }
            },
        ));
    }
    body = body.child(
        members.when(reader.selected.is_some_and(|id| ids.contains(&id)), |d| {
            d.child(
                button("channels-remove", "Revoke access", false, cx, |r, w, cx| {
                    r.channel_key("x", w, cx);
                })
                .child(crate::keycap::cap("X")),
            )
        }),
    );
    if !waits.is_empty() {
        let mut status = panel().child(title("Latest wait per member").text_base());
        for (id, wait) in waits {
            let target = |from: Option<u64>| {
                from.map_or_else(
                    || "any teammate".to_string(),
                    |sender| format!("Task #{sender}"),
                )
            };
            let (label, tint, detail) = match wait {
                WaitStatus::Waiting(from) => {
                    ("Waiting", color::warning(), format!("For {}", target(from)))
                }
                WaitStatus::Matched { task, sequence } => (
                    "Matched",
                    color::success(),
                    if messages.iter().any(|m| m.sequence == sequence) {
                        format!("Post {sequence} from Task #{task}")
                    } else {
                        format!("Post {sequence} from Task #{task} · Expired")
                    },
                ),
                WaitStatus::Timeout(from) => (
                    "Timed out",
                    color::warning(),
                    format!("No post from {}", target(from)),
                ),
                WaitStatus::Unavailable(from) => (
                    "Unavailable",
                    color::warning(),
                    from.map_or_else(
                        || "No teammates left".into(),
                        |sender| format!("Task #{sender} is outside this channel"),
                    ),
                ),
                WaitStatus::Gap => (
                    "Missing context",
                    color::warning(),
                    "Cursor outside retained posts".into(),
                ),
                WaitStatus::Disconnected => (
                    "Disconnected",
                    color::muted(),
                    "Wait ended without a confirmed result".into(),
                ),
            };
            status = status.child(
                row()
                    .child(title(format!("Task #{id}")).text_sm().min_w(px(72.)))
                    .child(badge(label, tint).min_w(px(120.)))
                    .child(muted(detail)),
            );
        }
        body = body.child(status);
    }
    body = body.child(
        row()
            .child(title("Messages").text_base().mr_2())
            .child(muted(format!(
                "{} of 64 · Latest first · In memory",
                messages.len()
            ))),
    );
    if messages.is_empty() {
        return body.child(panel().child(title("No posts yet")).child(muted(
            "Agents can post updates, read the conversation or wait for a reply. Posts do not start new turns.",
        )));
    }
    for m in messages {
        body = body.child(
            panel()
                .child(
                    row()
                        .child(badge(format!("Task #{}", m.task), color::accent()).mr_2())
                        .child(muted(format!("Post {}", m.sequence))),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(color::foreground())
                        .child(m.text),
                ),
        );
    }
    body
}

#[cfg(all(test, unix, feature = "ui-tests"))]
mod ui_tests {
    use crate::{
        Preferences,
        preferences::AppearanceBaseline,
        window_view::agent_ui_tests::{setup, workspace},
    };
    #[gpui::test]
    fn agent_channel_privacy_closes_existing_grants(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let path = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs.clone()));
            crate::agent_tasks::path(cx).unwrap()
        });
        let _h = cx.add_window(workspace);
        cx.run_until_parked();
        let members = crate::agent_channel::open(&path, &[1, 2]).unwrap();
        cx.update(|cx| {
            crate::agent_channel::register(&members[0].room, cx);
            assert_eq!(crate::agent_channel::active(cx).len(), 1);
            prefs.agents_privacy = true;
            cx.set_global(prefs.clone());
        });
        cx.run_until_parked();
        assert!(members[0].grant(&mut vec![]).is_err());
        cx.update(|cx| {
            prefs.agents_privacy = false;
            cx.set_global(prefs);
            assert!(crate::agent_channel::active(cx).is_empty());
        });
    }

    #[gpui::test]
    fn agent_channel_switch_after_current_closes(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let path = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
            crate::agent_tasks::path(cx).unwrap()
        });
        let (root, cx) = cx.add_window_view(workspace);
        let first = crate::agent_channel::open(&path, &[1, 2]).unwrap();
        let second = crate::agent_channel::open(&path, &[3, 4]).unwrap();
        cx.update(|_, cx| crate::agent_channel::register(&first[0].room, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("ctrl-alt-a b");
        cx.run_until_parked();
        cx.simulate_keystrokes("c");
        cx.run_until_parked();
        first[0].room.close();
        cx.update(|w, cx| {
            crate::agent_channel::register(&second[0].room, cx);
            w.refresh();
        });
        cx.run_until_parked();
        let next = cx.debug_bounds("channels-next").unwrap();
        cx.simulate_click(next.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let board = root.read(cx).dashboard.as_ref().unwrap();
            assert_eq!(
                board.tools.tasks.channel.as_ref().unwrap().selected,
                Some(3)
            );
        });
    }
}
