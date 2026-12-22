//! Local device controls for the window that owns the listener.
use super::*;
use crate::agent_remote::{Host, Report};
impl Root {
    pub(in crate::window_view) fn enforce_device_settings(&mut self, cx: &App) {
        if let Some(host) = &self.remote
            && agent_tasks::path(cx).as_ref() != Some(&host.profile)
        {
            self.remote = None;
        }
    }
    fn publish_devices(&mut self, cx: &mut Cx) -> bool {
        self.enforce_device_settings(cx);
        let Some(host) = &self.remote else {
            return false;
        };
        let completed = cx.global::<Preferences>().agents_completed;
        let mut reports = vec![];
        for (index, entry) in self.workspace_state.entries.iter().enumerate() {
            for (tab_no, tab) in entry.workspace.read(cx).tabs.iter().enumerate() {
                for (pane_no, pane) in tab.read(cx).terminals.iter().enumerate() {
                    let view = pane.read(cx);
                    let Some(status) = &view.program_status else {
                        continue;
                    };
                    if view.session.process_exited()
                        || (!completed && status.record.state == State::Done)
                    {
                        continue;
                    }
                    let record = &status.record;
                    reports.push(Report {
                        workspace: index + 1,
                        tab: tab_no + 1,
                        pane: pane_no + 1,
                        provider: match record.id.as_str() {
                            "rmux-codex" => "Codex",
                            "rmux-claude" => "Claude",
                            _ => "Agent",
                        },
                        state: match record.state {
                            State::Working if view.agent_quiet() => "Quiet",
                            State::Working => "Working",
                            State::Idle => "Idle",
                            State::Blocked => "Blocked",
                            State::Error => "Error",
                            State::Done => "Done",
                        },
                        progress: record.progress.filter(|v| *v <= 100),
                    });
                }
            }
        }
        if !host.update(reports) {
            self.remote = None;
            cx.notify();
            return false;
        }
        if self
            .dashboard
            .as_ref()
            .is_some_and(|b| b.tools.page == Page::Devices)
        {
            cx.notify()
        }
        true
    }
    fn start_devices(&mut self, cx: &mut Cx) {
        let Some(profile) = agent_tasks::path(cx) else {
            return;
        };
        if self.remote.is_some() {
            return;
        }
        match Host::start(profile) {
            Ok(mut host) => {
                host.task = Some(cx.spawn(async move |root, cx| {
                    loop {
                        cx.background_executor().timer(Duration::from_secs(1)).await;
                        if !root
                            .update(cx, |r, cx| r.publish_devices(cx))
                            .unwrap_or(false)
                        {
                            break;
                        }
                    }
                }));
                self.remote = Some(host);
                self.publish_devices(cx);
            }
            Err(_) => {
                self.tool().message =
                    "Cannot start a local listener. Check networking permissions and retry.".into()
            }
        }
    }
    pub(super) fn device_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) {
        let Some(b) = &mut self.dashboard else { return };
        if b.tools.page != Page::Devices {
            return;
        }
        b.focus.focus(w);
        b.tools.message.clear();
        if key == "escape" {
            self.back_to_cards(w, cx);
            return;
        }
        if key == "x" {
            self.remote = None;
            return;
        }
        self.enforce_device_settings(cx);
        let Some(profile) = agent_tasks::path(cx) else {
            return;
        };
        if let Some(host) = &self.remote {
            let info = host.info();
            match key {
                "p" => host.invite(),
                "n" => {
                    if let Some(code) = info.pending {
                        host.revoke(&code)
                    }
                }
                "a" => {
                    if let Some(code) = info.pending {
                        let Some(permit) = cx.global::<PromptGate>().acquire() else {
                            return;
                        };
                        let msg = format!(
                            "Only approve if your device displays {code} for host {}. This grants access to current and future agent status in this window until sharing stops.",
                            info.host
                        );
                        let answer = w.prompt(
                            PromptLevel::Warning,
                            "Allow status access?",
                            Some(&msg),
                            &["Cancel", "Allow"],
                            cx,
                        );
                        cx.spawn_in(w, async move |root, cx| {
                            let ok = matches!(answer.await, Ok(1));
                            drop(permit);
                            if ok {
                                let _ = root.update(cx, |r, cx| {
                                    if agent_tasks::path(cx).as_ref() != Some(&profile)
                                        || !r
                                            .dashboard
                                            .as_ref()
                                            .is_some_and(|b| b.tools.page == Page::Devices)
                                    {
                                        return;
                                    }
                                    if let Some(host) = &r.remote
                                        && host.info().host == info.host
                                        && !host.approve(&code)
                                    {
                                        r.tool().message =
                                            "Request expired or offline. Pair again.".into();
                                    }
                                    cx.notify();
                                });
                            }
                        })
                        .detach();
                    }
                }
                "up" | "down" => {
                    let t = self.tool();
                    let last = info.devices.len().saturating_sub(1);
                    t.index = if key == "up" {
                        t.index.saturating_sub(1)
                    } else {
                        (t.index + 1).min(last)
                    };
                }
                "delete" | "backspace" => {
                    if let Some((code, _)) = info
                        .devices
                        .get(self.dashboard.as_ref().unwrap().tools.index)
                    {
                        host.revoke(code);
                        self.tool().index = 0;
                    }
                }
                _ => {}
            }
        } else if key == "p" {
            let Some(permit) = cx.global::<PromptGate>().acquire() else {
                return;
            };
            let answer=w.prompt(PromptLevel::Warning,"Open device pairing?",Some("Start a loopback listener for up to eight hours. Use a trusted SSH tunnel. Each device needs your approval to see status in this window. Switching on privacy mode stops sharing."),&["Cancel","Start pairing"],cx);
            cx.spawn_in(w, async move |root, cx| {
                let ok = matches!(answer.await, Ok(1));
                drop(permit);
                if ok {
                    let _ = root.update(cx, |r, cx| {
                        if agent_tasks::path(cx).as_ref() == Some(&profile)
                            && r.dashboard
                                .as_ref()
                                .is_some_and(|b| b.tools.page == Page::Devices)
                        {
                            r.start_devices(cx);
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
        }
    }
}
fn action(key: &'static str, label: &'static str, cx: &Cx) -> Stateful<Div> {
    button(key, label, false, cx, move |r, w, cx| {
        r.device_key(key, w, cx)
    })
    .child(crate::keycap::cap(key.to_uppercase()))
}
pub(super) fn view(root: &Root, t: &Tools, cx: &Cx) -> Div {
    let mut body = div().flex().flex_col().gap_3().max_w(px(780.)).mx_auto();
    if agent_tasks::path(cx).is_none() {
        return body.child(muted(
            "Device access unavailable. Check Agents and privacy settings.",
        ));
    }
    let Some(host) = &root.remote else {
        return body.child(panel().p_5().gap_3()
            .child(row().child(title("Monitor this window")).child(badge("Off",color::muted()).ml_2()))
            .child(muted("See agent status and progress on a phone or another computer through an SSH tunnel. Each device needs your approval."))
            .child(muted("Shares numbered workspaces, tabs and panes. Names, folders, prompts and terminal contents stay private. Devices cannot type or launch commands."))
            .child(row().child(primary(action("p","Start pairing",cx)))));
    };
    let info = host.info();
    let port = host.port;
    body = body
        .child(
            row()
                .child(title(format!("Host {}", info.host)))
                .child(badge("Status only", color::success()).ml_2())
                .child(action("x", "Stop sharing", cx).ml_auto()),
        )
        .child(muted(format!(
            "This window · {} min remaining · Up to four devices",
            info.minutes
        )));
    if let Some(code) = info.pending {
        body = body.child(
            panel()
                .p_4()
                .child(title("Compare codes"))
                .child(muted(
                    "Check this code on the device you are pairing. Reject unexpected requests.",
                ))
                .child(
                    div()
                        .font_family(FONT_FAMILY)
                        .text_2xl()
                        .text_color(color::accent())
                        .child(code),
                )
                .child(
                    row()
                        .child(primary(action("a", "Review access", cx)))
                        .child(action("n", "Reject", cx)),
                ),
        );
    } else if info.inviting {
        body=body.child(panel().p_4().gap_3().child(title("Pair a device"))
            .child(muted("1. On the other device, forward this port through SSH to this computer. Keep both ends on loopback."))
            .child(div().font_family(FONT_FAMILY).text_sm().child(format!("ssh -N -L 127.0.0.1:{port}:127.0.0.1:{port} user@host")))
            .child(muted("2. Open this address on that device and request access within two minutes."))
            .child(div().font_family(FONT_FAMILY).text_color(color::accent()).child(format!("http://127.0.0.1:{port}")))
            .child(muted("3. Compare the codes before approving. Only use your own trusted devices.")));
    } else if info.devices.len() < 4 {
        body = body.child(row().child(action("p", "Pair another device", cx)));
    }
    body = body.child(title("Paired devices"));
    if info.devices.is_empty() {
        body = body.child(muted("No devices have access."))
    }
    for (i, (code, online)) in info.devices.into_iter().enumerate() {
        let revoke = code.clone();
        body = body.child(
            row()
                .child(button(
                    ("peer", i),
                    format!("Device {code}"),
                    t.index == i,
                    cx,
                    move |r, _, _| r.tool().index = i,
                ))
                .child(if online {
                    badge("Connected", color::success())
                } else {
                    badge("Offline", color::muted())
                })
                .child(
                    button(("revoke", i), "Revoke", false, cx, move |r, _, _| {
                        if let Some(h) = &r.remote {
                            h.revoke(&revoke);
                        }
                        r.tool().index = 0;
                    })
                    .ml_auto(),
                ),
        );
    }
    body.child(muted(
        "Closing this window, disabling Agents or enabling privacy mode revokes all devices.",
    ))
}

#[cfg(test)]
mod tests {
    use crate::{
        Preferences,
        preferences::AppearanceBaseline,
        window_view::agent_ui_tests::{setup, workspace},
    };
    #[gpui::test]
    fn agent_devices_opt_in_and_privacy(cx: &mut gpui::TestAppContext) {
        setup(cx);
        let dir = tempfile::tempdir().unwrap();
        let mut prefs = Preferences::agent_test_profile(dir.path().join("prefs.json"));
        prefs.agents_enabled = true;
        cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs.clone()));
        });
        let (root, cx) = cx.add_window_view(workspace);
        cx.simulate_keystrokes("ctrl-alt-a d p");
        cx.run_until_parked();
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        cx.update(|_, cx| assert!(root.read(cx).remote.is_none()));
        cx.simulate_keystrokes("p");
        cx.run_until_parked();
        cx.simulate_prompt_answer("Start pairing");
        cx.run_until_parked();
        cx.update(|_, cx| assert!(root.read(cx).remote.as_ref().unwrap().info().inviting));
        cx.simulate_keystrokes("escape escape");
        cx.update(|_, cx| {
            assert!(root.read(cx).remote.is_some());
            prefs.agents_privacy = true;
            cx.set_global(prefs);
        });
        cx.run_until_parked();
        cx.update(|_, cx| assert!(root.read(cx).remote.is_none()));
    }
}
