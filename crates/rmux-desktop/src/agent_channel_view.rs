//! Inspect messages without delivering them as keystrokes or agent input.
use super::*;
use crate::agent_channel::{self as channel, Room, WaitStatus};
use std::sync::{Arc, Weak};

pub(super) struct Reader {
    room: Weak<Room>,
    selected: Option<u64>,
    // Keep only a sequence. An open post must expire with the channel buffer.
    post: Option<u64>,
    list_scroll: ScrollHandle,
    post_scroll: ScrollHandle,
}

impl Reader {
    fn new(room: &Arc<Room>) -> Self {
        Self {
            room: Arc::downgrade(room),
            selected: room.members().first().copied(),
            post: None,
            list_scroll: ScrollHandle::new(),
            post_scroll: ScrollHandle::new(),
        }
    }

    pub(super) fn scroll(&self) -> &ScrollHandle {
        if self.post.is_some() {
            &self.post_scroll
        } else {
            &self.list_scroll
        }
    }
    fn inspect(&mut self, sequence: u64) {
        self.post = Some(sequence);
        self.post_scroll.set_offset(Default::default());
    }
    pub(super) fn guide(&self) -> &'static [(&'static str, &'static str)] {
        if let Some(post) = self.post {
            if self
                .room
                .upgrade()
                .and_then(|room| room.latest_reply(post))
                .is_none()
            {
                return &[
                    ("←→", "Post"),
                    ("M", "Latest"),
                    ("PgUp/PgDn", "Scroll"),
                    ("Esc", "Channel"),
                ];
            }
            &[
                ("←→", "Post"),
                ("R", "Latest reply"),
                ("M", "Latest"),
                ("PgUp/PgDn", "Scroll"),
                ("Esc", "Channel"),
            ]
        } else {
            &[
                ("↑↓", "Member"),
                ("Enter", "View post"),
                ("M", "Latest"),
                ("X", "Revoke"),
                ("Esc", "Back"),
            ]
        }
    }
}
impl Root {
    pub(super) fn channel_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) -> bool {
        let rooms = channel::active(cx);
        let t = self.tool();
        if key == "escape" {
            if let Some(reader) = &mut t.tasks.channel
                && reader.post.take().is_some()
                && rooms
                    .iter()
                    .any(|room| reader.room.ptr_eq(&Arc::downgrade(room)))
            {
                return true;
            }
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
        if scroll_page(reader.scroll(), key) {
            return true;
        }
        if key == "m" {
            if let Some(latest) = room.snapshot().messages.first() {
                reader.inspect(latest.sequence);
            }
            return true;
        }
        if let Some(sequence) = reader.post {
            let next = match key {
                "r" => room.latest_reply(sequence),
                "o" => room
                    .snapshot()
                    .messages
                    .iter()
                    .find(|m| m.sequence == sequence)
                    .and_then(|m| m.reply_to),
                "left" => sequence.checked_sub(1),
                "right" => sequence.checked_add(1),
                _ => return false,
            };
            if let Some(next) = next
                && room.snapshot().messages.iter().any(|m| m.sequence == next)
            {
                reader.inspect(next);
            }
            return true;
        }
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
            "enter" => {
                if let Some(id) = reader.selected
                    && let Some(sequence) = room.snapshot().waits.get(&id).and_then(wait_post)
                {
                    reader.inspect(sequence);
                }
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
fn wait_post(wait: &WaitStatus) -> Option<u64> {
    match *wait {
        WaitStatus::Matched { sequence, .. } => Some(sequence),
        WaitStatus::Cycle { question, .. } => question,
        WaitStatus::Waiting { reply_to, .. }
        | WaitStatus::Timeout { reply_to, .. }
        | WaitStatus::Unavailable { reply_to, .. } => reply_to,
        _ => None,
    }
}

fn inspect_button(
    reader: &Reader,
    sequence: u64,
    waiter: Option<(u64, WaitStatus)>,
    cx: &Cx,
) -> Stateful<Div> {
    let weak = reader.room.clone();
    let id = match waiter {
        Some((id, _)) => format!("channel-match-{id}-{sequence}"),
        None => format!("channel-post-{sequence}"),
    };
    button(
        SharedString::from(id.clone()),
        match waiter {
            Some((_, WaitStatus::Matched { .. })) => "View match",
            Some(_) => "View post",
            None => "Inspect",
        },
        false,
        cx,
        move |r, _, _| {
            if let Some(active) = &mut r.tool().tasks.channel
                && active.room.ptr_eq(&weak)
            {
                active.inspect(sequence);
            }
        },
    )
    .debug_selector(move || id.clone().into())
    .ml_auto()
}

fn preview(text: &str) -> String {
    let mut chars = text.chars();
    let mut preview = chars.by_ref().take(140).collect::<String>();
    if chars.next().is_some() {
        preview.push('…');
    }
    preview.split_whitespace().collect::<Vec<_>>().join(" ")
}

// Snapshot order is newest first. Never cache replies beyond the room buffer.
fn direct_replies(
    snapshot: &channel::Snapshot,
    parent: u64,
) -> impl Iterator<Item = &channel::Message> {
    snapshot
        .messages
        .iter()
        .filter(move |m| m.reply_to == Some(parent))
}

fn with_replies(
    mut body: Div,
    reader: &Reader,
    snapshot: &channel::Snapshot,
    parent: u64,
    cx: &Cx,
) -> Div {
    let replies = direct_replies(snapshot, parent).collect::<Vec<_>>();
    if replies.is_empty() {
        return body;
    }
    body = body.child(
        row()
            .child(title("Direct replies").text_base().mr_2())
            .child(muted(format!("{} · Newest first", replies.len()))),
    );
    for (index, reply) in replies.into_iter().enumerate() {
        let sequence = reply.sequence;
        body = body.child(
            panel()
                .debug_selector(move || format!("channel-reply-{sequence}").into())
                .child(
                    row()
                        .child(badge(format!("Task #{}", reply.task), color::accent()).mr_2())
                        .child(muted(format!("Post {}", reply.sequence)))
                        .when(!snapshot.members.contains(&reply.task), |d| {
                            d.child(muted("Left channel").ml_2())
                        })
                        .child(
                            inspect_button(reader, reply.sequence, None, cx)
                                .when(index == 0, |d| d.child(crate::keycap::cap("R"))),
                        ),
                )
                .child(muted(preview(&reply.text))),
        );
    }
    body
}

fn post_view(reader: &Reader, snapshot: &channel::Snapshot, sequence: u64, cx: &Cx) -> Div {
    let control = |key: &'static str, label, cap| {
        button(key, label, false, cx, move |r, w, cx| {
            r.channel_key(key, w, cx);
        })
        .child(crate::keycap::cap(cap))
    };
    let nav = row()
        .child(control("escape", "‹ Channel", "Esc").mr_2())
        .child(title(format!("Post {sequence}")));
    let mut body = div().w_full().flex().flex_col().gap_3();
    let Some(message) = snapshot.messages.iter().find(|m| m.sequence == sequence) else {
        return with_replies(
            body.child(nav).child(
                panel()
                    .debug_selector(|| "channel-expired".into())
                    .child(title("Post expired").text_base())
                    .child(muted("Only the latest 64 posts are kept."))
                    .child(row().child(control("m", "Latest post", "M"))),
            ),
            reader,
            snapshot,
            sequence,
            cx,
        );
    };
    let older = snapshot
        .messages
        .last()
        .is_some_and(|m| m.sequence < sequence);
    let newer = snapshot
        .messages
        .first()
        .is_some_and(|m| m.sequence > sequence);
    body = body.child(
        nav.when(older, |d| d.child(control("left", "Older", "←").ml_auto()))
            .when(newer, |d| {
                d.child(
                    control("right", "Newer", "→")
                        .when(!older, |b| b.ml_auto())
                        .when(older, |b| b.ml_2()),
                )
            }),
    );
    if let Some(parent) = message.reply_to {
        body = body.child(
            if let Some(original) = snapshot.messages.iter().find(|m| m.sequence == parent) {
                panel()
                    .debug_selector(|| "channel-original".into())
                    .child(
                        row()
                            .child(
                                title(format!(
                                    "In reply to Post {parent} · Task #{}",
                                    original.task
                                ))
                                .text_sm(),
                            )
                            .child(control("o", "Original", "O").ml_auto()),
                    )
                    .child(muted(preview(&original.text)))
            } else {
                muted(format!("In reply to Post {parent} · Expired"))
                    .debug_selector(|| "channel-original-expired".into())
            },
        );
    }
    let mut header = row().child(badge(format!("Task #{}", message.task), color::accent()));
    if !snapshot.members.contains(&message.task) {
        header = header.child(muted("Left channel"));
    }
    for (id, wait) in &snapshot.waits {
        if matches!(wait, WaitStatus::Matched {sequence: n, ..} if *n == sequence) {
            header = header.child(badge(format!("Matched for Task #{id}"), color::success()));
        } else if wait_post(wait) == Some(sequence) {
            let text = match wait {
                WaitStatus::Waiting {
                    from: Some(sender), ..
                } => format!("Task #{id} awaits Task #{sender}"),
                WaitStatus::Waiting { .. } => format!("Task #{id} awaits a reply"),
                WaitStatus::Cycle { .. } => format!("Circular wait avoided for Task #{id}"),
                WaitStatus::Timeout { .. } => format!("Task #{id} timed out"),
                WaitStatus::Unavailable {
                    from: Some(sender), ..
                } => format!("Task #{id} could not reach Task #{sender}"),
                _ => format!("No teammates available to Task #{id}"),
            };
            header = header
                .child(badge(text, color::warning()).debug_selector(|| "channel-post-wait".into()));
        }
    }
    body = body
        .child(
            panel()
                .p_4()
                .gap_3()
                .debug_selector(|| "channel-inspected-post".into())
                .child(header)
                .child(
                    div()
                        .text_sm()
                        .text_color(color::foreground())
                        .child(message.text.clone()),
                ),
        )
        .child(muted(if message.reply_to.is_some() {
            "Check the reply before acting. Everyone in this channel can read it."
        } else {
            "Check the content before acting. A matching post may be unrelated to the request."
        }));
    body = with_replies(body, reader, snapshot, sequence, cx);
    let mut nearby = snapshot
        .messages
        .iter()
        .rev()
        .filter(|m| {
            m.sequence.abs_diff(sequence) == 1
                && Some(m.sequence) != message.reply_to
                && m.reply_to != Some(sequence)
        })
        .peekable();
    if nearby.peek().is_some() {
        body = body.child(title("Nearby posts").text_base());
        for adjacent in nearby {
            let label = if adjacent.sequence < sequence {
                "Earlier"
            } else {
                "Later"
            };
            body = body.child(
                panel()
                    .child(
                        row()
                            .child(
                                badge(format!("Task #{}", adjacent.task), color::accent()).mr_2(),
                            )
                            .child(muted(format!("{label} · Post {}", adjacent.sequence)))
                            .child(inspect_button(reader, adjacent.sequence, None, cx)),
                    )
                    .child(muted(preview(&adjacent.text))),
            );
        }
    }
    body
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
        return body
            .child(nav)
            .child(muted("This channel has closed.").debug_selector(|| "channel-closed".into()));
    };
    if let Some(sequence) = reader.post {
        return post_view(reader, &room.snapshot(), sequence, cx);
    }
    let channel::Snapshot {
        members: ids,
        contacted,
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
    body = body.child(nav.child(close)).child(muted(notice)).child(
        row()
            .child(title("Members").text_base())
            .child(muted(format!(
                "{} of {} contacted the channel",
                contacted.len(),
                ids.len()
            ))),
    );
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
    if contacted.len() < ids.len() {
        let missing = ids
            .iter()
            .filter(|id| !contacted.contains(id))
            .map(|id| format!("Task #{id}"))
            .collect::<Vec<_>>()
            .join(", ");
        body = body.child(
            panel()
                .debug_selector(|| "channel-await-contact".into())
                .child(row()
                    .child(badge("No contact yet", color::warning()))
                    .child(title(missing).text_sm()))
                .child(muted("These tasks haven’t used the channel yet. Check their terminals for a permission request or a blocked local socket.")),
        );
    }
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
                WaitStatus::Waiting { from, reply_to, .. } => (
                    "Waiting",
                    color::warning(),
                    match reply_to {
                        Some(post) => format!("Reply to Post {post} from {}", target(from)),
                        None => format!("For {}", target(from)),
                    },
                ),
                WaitStatus::Matched { task, sequence } => (
                    "Matched",
                    color::success(),
                    if messages.iter().any(|m| m.sequence == sequence) {
                        format!("Post {sequence} from Task #{task}")
                    } else {
                        format!("Post {sequence} from Task #{task} · Expired")
                    },
                ),
                WaitStatus::Timeout { from, reply_to } => (
                    "Timed out",
                    color::warning(),
                    match reply_to {
                        Some(post) => format!("No reply to Post {post} from {}", target(from)),
                        None => format!("No post from {}", target(from)),
                    },
                ),
                WaitStatus::Unavailable { from, reply_to } => ("Unavailable", color::warning(), {
                    let reason = from.map_or_else(
                        || "No teammates left".into(),
                        |sender| format!("Task #{sender} has no access"),
                    );
                    match reply_to {
                        Some(post) => format!("Post {post} · {reason}"),
                        None => reason,
                    }
                }),
                WaitStatus::Cycle {
                    waiting_task,
                    question,
                } => (
                    "Circular wait avoided",
                    color::warning(),
                    match question {
                        Some(post) => format!(
                            "Task #{waiting_task} was waiting for #{id} to answer Post {post}"
                        ),
                        None => {
                            format!("Task #{waiting_task} was waiting for a post from Task #{id}")
                        }
                    },
                ),
                WaitStatus::Gap => (
                    "Missing context",
                    color::warning(),
                    "Cursor or original post outside retained history".into(),
                ),
                WaitStatus::Cancelled => (
                    "Cancelled",
                    color::muted(),
                    "The client stopped waiting. Posts remain in the channel.".into(),
                ),
                WaitStatus::Disconnected => (
                    "Disconnected",
                    color::muted(),
                    "Wait ended without a confirmed result".into(),
                ),
            };
            let detail = if !matches!(wait, WaitStatus::Matched { .. })
                && wait_post(&wait).is_some_and(|n| !messages.iter().any(|m| m.sequence == n))
            {
                format!("{detail} · Post expired")
            } else {
                detail
            };
            status = status.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .border_l_2()
                            .pl_2()
                            .border_color(if reader.selected == Some(id) {
                                color::accent()
                            } else {
                                color::border()
                            })
                            .child(
                                row()
                                    .child(title(format!("Task #{id}")).text_sm().mr_1())
                                    .child(badge(label, tint)),
                            )
                            .child(muted(detail).text_xs()),
                    )
                    .when_some(
                        wait_post(&wait)
                            .filter(|&sequence| messages.iter().any(|m| m.sequence == sequence)),
                        |d, sequence| {
                            d.child(
                                inspect_button(reader, sequence, Some((id, wait)), cx)
                                    .flex_none()
                                    .when(reader.selected == Some(id), |button| {
                                        button.child(crate::keycap::cap("Enter"))
                                    }),
                            )
                        },
                    ),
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
    let latest = messages.first().map(|m| m.sequence);
    for m in messages {
        body = body.child(
            panel()
                .child(
                    row()
                        .child(badge(format!("Task #{}", m.task), color::accent()).mr_2())
                        .child(muted(match m.reply_to {
                            Some(parent) => format!("Post {} · Reply to Post {parent}", m.sequence),
                            None => format!("Post {}", m.sequence),
                        }))
                        .child(
                            inspect_button(reader, m.sequence, None, cx)
                                .when(Some(m.sequence) == latest, |d| {
                                    d.child(crate::keycap::cap("M"))
                                }),
                        ),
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
    fn agent_channel_inspect_circular_wait(cx: &mut gpui::TestAppContext) {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let path = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
            crate::agent_tasks::path(cx).unwrap()
        });
        let members = crate::agent_channel::open(&path, &[12, 15, 18]).unwrap();
        let room = &members[0].room;
        members[0].test_request(json!({"post":"Does the API return the original receipt?"}));
        members[1]
            .test_request(json!({"post":"Can you verify the retry keeps the same request ID?"}));
        std::thread::scope(|scope| {
            let earlier = scope.spawn(|| {
                members[1]
                    .test_request(json!({"wait":{"from":12,"after":2,"reply_to":2,"seconds":15}}))
            });
            let start = std::time::Instant::now();
            while !room.snapshot().waits.contains_key(&15) {
                assert!(start.elapsed().as_secs() < 2);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let result = members[0]
                .test_request(json!({"wait":{"from":15,"after":2,"reply_to":1,"seconds":1}}));
            assert_eq!(result["outcome"], "cycle");
            let h = cx.add_window(workspace);
            cx.update(|cx| crate::agent_channel::register(room, cx));
            let keys = |cx: &mut gpui::TestAppContext, key: &str| {
                cx.simulate_keystrokes(h.into(), key);
                cx.run_until_parked();
            };
            cx.simulate_window_resize(h.into(), gpui::size(gpui::px(740.), gpui::px(850.)));
            keys(cx, "ctrl-alt-a b");
            keys(cx, "c");
            let mut visual = gpui::VisualTestContext::from_window(h.into(), cx);
            assert!(visual.debug_bounds("channel-match-12-2").is_some());
            assert!(visual.debug_bounds("channel-await-contact").is_some());
            keys(cx, "enter");
            h.update(cx, |r, _, _| {
                let channel = r.tool().tasks.channel.as_ref().unwrap();
                assert_eq!(channel.post, Some(2));
                assert!(!channel.guide().contains(&("R", "Latest reply")));
            })
            .unwrap();
            members[0]
                .test_request(json!({"reply":{"reply_to":2,"text":"Verified in the retry test."}}));
            assert_eq!(earlier.join().unwrap()["matched_sequence"], 3);
            h.update(cx, |r, _, _| {
                let channel = r.tool().tasks.channel.as_ref().unwrap();
                assert!(channel.guide().contains(&("R", "Latest reply")));
            })
            .unwrap();
        });
    }

    #[gpui::test]
    fn agent_channel_inspect_unanswered_post(cx: &mut gpui::TestAppContext) {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let path = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
            crate::agent_tasks::path(cx).unwrap()
        });
        let members = crate::agent_channel::open(&path, &[12, 15, 18]).unwrap();
        let room = &members[0].room;
        members[0].test_request(
            json!({"post":"Can you check that a payment retry keeps the same request ID?"}),
        );
        members[1].test_request(json!({"post":"The checkout layout is ready for review."}));
        members[2].test_request(json!({"reply":{"reply_to":2,"text":"Verified the narrow layout and keyboard navigation."}}));
        room.remove(15);
        assert_eq!(
            members[0].test_request(json!({"wait":{"from":15,"after":3,"reply_to":1,"seconds":2}}))
                ["outcome"],
            "unavailable"
        );
        assert_eq!(
            members[2].test_request(json!({"wait":{"from":15,"after":1,"seconds":2}}))["matched_sequence"],
            2
        );
        let h = cx.add_window(workspace);
        cx.update(|cx| crate::agent_channel::register(room, cx));
        let keys = |cx: &mut gpui::TestAppContext, key: &str| {
            cx.simulate_keystrokes(h.into(), key);
            cx.run_until_parked();
        };
        cx.simulate_window_resize(h.into(), gpui::size(gpui::px(1170.), gpui::px(830.)));
        keys(cx, "ctrl-alt-a b");
        keys(cx, "c");
        cx.simulate_window_resize(h.into(), gpui::size(gpui::px(740.), gpui::px(850.)));
        cx.run_until_parked();
        let mut visual = gpui::VisualTestContext::from_window(h.into(), cx);
        let button = visual.debug_bounds("channel-match-12-1").unwrap();
        keys(cx, "enter");
        assert!(visual.debug_bounds("channel-post-wait").is_some());
        let post = |cx: &mut gpui::TestAppContext| {
            h.update(cx, |r, _, _| r.tool().tasks.channel.as_ref().unwrap().post)
                .unwrap()
        };
        assert_eq!(post(cx), Some(1));
        keys(cx, "escape");
        visual.simulate_click(button.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(post(cx), Some(1));
        keys(cx, "escape down enter");
        assert_eq!(post(cx), Some(2));
        members[0].test_request(json!({"post":"CI has finished."}));
        members[0].test_request(json!({"reply":{"reply_to":2,"text":"The checkout also passes the screen reader check."}}));
        members[2]
            .test_request(json!({"reply":{"reply_to":1,"text":"Checking payment retries next."}}));
        h.update(cx, |_, w, _| w.refresh()).unwrap();
        cx.run_until_parked();
        assert!(visual.debug_bounds("channel-reply-5").is_some());
        assert!(visual.debug_bounds("channel-reply-3").is_some());
        keys(cx, "r");
        assert_eq!(post(cx), Some(5));
        keys(cx, "o");
        assert_eq!(post(cx), Some(2));
        let older = visual.debug_bounds("channel-post-3").unwrap();
        visual.simulate_click(older.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(post(cx), Some(3));
        keys(cx, "o");
        for _ in 0..62 {
            members[0].test_request(json!({"post":"Update"}));
        }
        h.update(cx, |_, w, _| w.refresh()).unwrap();
        cx.run_until_parked();
        assert!(visual.debug_bounds("channel-expired").is_some());
        assert_eq!(
            super::direct_replies(&room.snapshot(), 2)
                .map(|m| m.sequence)
                .collect::<Vec<_>>(),
            vec![5]
        );
        keys(cx, "r");
        assert_eq!(post(cx), Some(5));
        keys(cx, "o");
        assert_eq!(post(cx), Some(5));
    }

    #[gpui::test]
    fn agent_channel_inspect_matched_post(cx: &mut gpui::TestAppContext) {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let path = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
            crate::agent_tasks::path(cx).unwrap()
        });
        let members = crate::agent_channel::open(&path, &[12, 15, 18]).unwrap();
        let room = &members[0].room;
        let post = |i: usize, text: &str| members[i].test_request(json!({"post":text}));
        post(0, "Can you check whether the checkout retry is safe?");
        members[1].test_request(json!({"reply":{"reply_to":1,"text":
            "The retry keeps the same payment ID. Both duplicate request tests passed. I’m checking the timeout path next."
        }}));
        post(
            2,
            "Updated the checkout copy and verified the narrow layout.",
        );
        for i in [0, 2] {
            assert_eq!(
                members[i].test_request(json!({"wait":{"from":15,"after":1,"seconds":2}}))["matched_sequence"],
                2
            );
        }
        let (root, cx) = cx.add_window_view(workspace);
        cx.update(|_, cx| crate::agent_channel::register(room, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("ctrl-alt-a b");
        cx.run_until_parked();
        cx.simulate_keystrokes("c");
        cx.run_until_parked();
        let matched = cx.debug_bounds("channel-match-12-2").unwrap();
        cx.simulate_click(matched.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("channel-inspected-post").is_some());
        assert!(cx.debug_bounds("channel-original").is_some());
        let selected = |cx: &mut gpui::VisualTestContext| {
            cx.update(|_, cx| {
                root.read(cx)
                    .dashboard
                    .as_ref()
                    .unwrap()
                    .tools
                    .tasks
                    .channel
                    .as_ref()
                    .unwrap()
                    .post
            })
        };
        for (key, expected) in [
            ("o", Some(1)),
            ("right", Some(2)),
            ("escape", None),
            ("enter", Some(2)),
            ("right", Some(3)),
            ("left", Some(2)),
        ] {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            assert_eq!(selected(cx), expected);
        }
        post(1, "Newer status");
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        assert_eq!(selected(cx), Some(2));
        cx.simulate_keystrokes("delete x");
        assert!(cx.pending_prompt().is_none());
        for _ in 0..61 {
            post(0, "Later");
        }
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        assert!(cx.debug_bounds("channel-original-expired").is_some());
        // The frame cache can retain old debug bounds. Check the actual
        // source for the preview, including the retained reply.
        let snapshot = room.snapshot();
        assert_eq!(snapshot.messages.last().unwrap().sequence, 2);
        assert_eq!(snapshot.messages.last().unwrap().reply_to, Some(1));
        assert!(
            snapshot
                .messages
                .iter()
                .all(|m| !m.text.contains("Can you check"))
        );
        cx.simulate_keystrokes("o");
        assert_eq!(selected(cx), Some(2));
        post(0, "Later");
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        assert!(cx.debug_bounds("channel-expired").is_some());
        assert!(room.snapshot().messages.iter().all(|m| m.sequence > 2));
        post(0, &"Detail line\n".repeat(130));
        cx.simulate_keystrokes("m");
        cx.run_until_parked();
        cx.simulate_keystrokes("pagedown");
        cx.run_until_parked();
        cx.update(|w, cx| {
            let reader = root
                .read(cx)
                .dashboard
                .as_ref()
                .unwrap()
                .tools
                .tasks
                .channel
                .as_ref()
                .unwrap();
            assert_eq!(reader.post, Some(67));
            assert!(reader.scroll().offset().y < gpui::px(0.));
            room.close();
            w.refresh();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("channel-closed").is_some());
        assert!(room.snapshot().messages.is_empty());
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
