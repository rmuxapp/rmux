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
                        terminal: pane.entity_id().as_u64(),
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
            if host.proxy_failed()
                && let Some(b) = &mut self.dashboard
                && b.tools.page == Page::Devices
            {
                b.tools.message="Tailscale Serve stopped. Check that Tailscale is installed, signed in and HTTPS is enabled, then retry.".into();
            }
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
    fn start_devices(&mut self, tailscale: bool, cx: &mut Cx) {
        let Some(profile) = agent_tasks::path(cx) else {
            return;
        };
        if self.remote.is_some() {
            return;
        }
        match if tailscale {
            Host::open(profile, true)
        } else {
            Host::start(profile)
        } {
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
                "b" if info.tail.is_some() => {
                    let Some((code, _, alerts)) = info
                        .devices
                        .get(self.dashboard.as_ref().unwrap().tools.index)
                    else {
                        return;
                    };
                    if alerts.is_some() {
                        let _ = host.alerts(code, false);
                        return;
                    }
                    let code = code.clone();
                    let Some(permit) = cx.global::<PromptGate>().acquire() else {
                        return;
                    };
                    let msg = format!(
                        "Device {code} can opt in to generic attention alerts until sharing ends. Your computer will contact the browser’s push service, which can see your IP and alert timing. No agent content is sent. Already queued alerts can still arrive after revocation."
                    );
                    let answer = w.prompt(
                        PromptLevel::Warning,
                        "Allow phone alerts?",
                        Some(&msg),
                        &["Cancel", "Allow alerts"],
                        cx,
                    );
                    cx.spawn_in(w, async move |root, cx| {
                        let ok = matches!(answer.await, Ok(1));
                        drop(permit);
                        if ok {
                            let _ = root.update(cx, |r, cx| {
                                if agent_tasks::path(cx).as_ref() == Some(&profile)
                                    && r.dashboard
                                        .as_ref()
                                        .is_some_and(|b| b.tools.page == Page::Devices)
                                    && let Some(h) = &r.remote
                                    && h.info().host == info.host
                                    && h.alerts(&code, true).is_err()
                                {
                                    r.tool().message =
                                        "Cannot enable alerts. Check the paired device.".into();
                                }
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                }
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
                    if let Some((code, _, _)) = info
                        .devices
                        .get(self.dashboard.as_ref().unwrap().tools.index)
                    {
                        host.revoke(code);
                        self.tool().index = 0;
                    }
                }
                _ => {}
            }
        } else if key == "p" || (cfg!(unix) && key == "t") {
            let Some(permit) = cx.global::<PromptGate>().acquire() else {
                return;
            };
            let tail = key == "t";
            let answer = if tail {
                w.prompt(PromptLevel::Warning,"Share status over Tailscale?",Some("Start private HTTPS with Tailscale Serve for up to eight hours. Certificate logs publish this computer’s full DNS name. Anyone on your tailnet who scans the one-time code can see current and future agent status in this window. Keep the code private. Privacy mode stops sharing."),&["Cancel","Start Tailscale"],cx)
            } else {
                w.prompt(PromptLevel::Warning,"Open device pairing?",Some("Start a loopback listener for up to eight hours. Use a trusted SSH tunnel. Each device needs your approval to see status in this window. Switching on privacy mode stops sharing."),&["Cancel","Start pairing"],cx)
            };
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
                            r.start_devices(tail, cx);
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
fn invitation(qr: std::sync::Arc<qrcodegen::QrCode>) -> impl IntoElement {
    use gpui::{Bounds, canvas, fill, point, rgb, size};
    let modules = qr.size() + 8;
    let scale = (240 / modules).max(2);
    let edge = px((scale * modules) as f32);
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            w.paint_quad(fill(bounds, rgb(0xffffff)));
            let offset = |i: i32| px(((i + 4) * scale) as f32);
            for y in 0..qr.size() {
                let mut x = 0;
                while x < qr.size() {
                    if !qr.get_module(x, y) {
                        x += 1;
                        continue;
                    }
                    let start = x;
                    while x < qr.size() && qr.get_module(x, y) {
                        x += 1;
                    }
                    let origin = bounds.origin + point(offset(start), offset(y));
                    w.paint_quad(fill(
                        Bounds::new(
                            origin,
                            size(px(((x - start) * scale) as f32), px(scale as f32)),
                        ),
                        rgb(0x000000),
                    ));
                }
            }
        },
    )
    .size(edge)
    .flex_shrink_0()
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
            .child(muted("See agent status and progress on a phone or another computer."))
            .child(muted("Shares numbered workspaces, tabs and panes. Names, folders, prompts and terminal contents stay private. Devices cannot type or launch commands."))
            .when(cfg!(unix),|d|d.child(muted("Use Tailscale on both devices for a one-time QR code, or connect with an SSH tunnel and approve matching codes.")))
            .child(row().when(cfg!(unix),|d|d.child(primary(action("t","Connect via Tailscale",cx)).py_1())).child(action("p","Pair via SSH",cx))));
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
    if let Some(authority) = &info.tail {
        if authority.is_empty() {
            return body.child(
                panel()
                    .child(title("Starting Tailscale Serve…"))
                    .child(muted(
                        "Waiting for a private HTTPS address. Press X to cancel.",
                    )),
            );
        }
        body = body.child(muted(format!("Tailscale · {authority}")));
    }
    if let Some(qr) = info.qr {
        body=body.child(panel().p_4().child(row().gap_4().child(invitation(qr)).child(
            div().flex().flex_col().gap_2().flex_1().min_w(px(210.))
            .child(title("Scan with your phone"))
            .child(muted("Connect to the same tailnet, then scan with your camera and open the private link. Keep the browser tab open."))
            .child(div().text_sm().text_color(color::warning()).child(format!("One use · {}s left",info.seconds)))
            .child(muted("Anyone on your tailnet with this code can view status. Keep it private."))
            .child(row().child(action("p","Replace code",cx)))
        )));
    } else if let Some(code) = info.pending {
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
                        .child(primary(action("a", "Review access", cx)).py_1())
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
    for (i, (code, online, alerts)) in info.devices.into_iter().enumerate() {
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
                    badge("Connected", color::success()).ml_2().mr_2()
                } else {
                    badge("Offline", color::muted()).ml_2().mr_2()
                })
                .when(info.tail.is_some(), |d| {
                    let label = alerts.map_or("Allow alerts", |_| "Disable alerts");
                    d.when_some(alerts, |d, s| d.child(muted(s).mr_2())).child(
                        button(("device-alerts", i), label, false, cx, move |r, w, cx| {
                            if r.remote
                                .as_ref()
                                .and_then(|h| h.info().devices.get(i).cloned())
                                .is_some_and(|d| d.0 == code)
                            {
                                r.tool().index = i;
                                r.device_key("b", w, cx)
                            }
                        })
                        .mr_2()
                        .when(t.index == i, |d| d.child(crate::keycap::cap("B"))),
                    )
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
        cx.simulate_keystrokes("ctrl-alt-a d");
        #[cfg(unix)]
        {
            cx.simulate_keystrokes("t");
            cx.run_until_parked();
            cx.simulate_prompt_answer("Cancel");
            cx.run_until_parked();
            cx.update(|_, cx| assert!(root.read(cx).remote.is_none()));
        }
        cx.simulate_keystrokes("p");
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
