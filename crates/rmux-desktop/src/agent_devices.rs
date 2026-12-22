//! Local device controls for the window that owns the listener.
#[path = "agent_device_launch.rs"]
mod launch;
use super::*;
use crate::agent_remote::{
    Host, Report,
    screen::{Target, viewport},
};
fn previews(cx: &App) -> bool {
    cx.global::<Preferences>().agents_previews
        && cx
            .try_global::<crate::preferences::AppearanceBaseline>()
            .is_some_and(|p| p.0.agents_previews)
}
impl Root {
    fn view_target(&self, id: u64, cx: &App) -> Option<(Target, Entity<TerminalView>)> {
        if !previews(cx) {
            return None;
        }
        for (i, entry) in self.workspace_state.entries.iter().enumerate() {
            for (j, tab) in entry.workspace.read(cx).tabs.iter().enumerate() {
                for (k, pane) in tab.read(cx).terminals.iter().enumerate() {
                    if pane.entity_id().as_u64() != id {
                        continue;
                    }
                    let view = pane.read(cx);
                    let status = view.program_status.as_ref()?;
                    if view.session.process_exited()
                        || status.count != 1
                        || !matches!(status.record.state, State::Working | State::Blocked)
                    {
                        return None;
                    }
                    let provider = match status.record.id.as_str() {
                        "rmux-codex" => "Codex",
                        "rmux-claude" => "Claude",
                        _ => return None,
                    };
                    return Some((
                        Target {
                            terminal: id,
                            started: view.agent_started,
                            foreground: view.session.foreground_process_id(),
                            provider,
                            location: [i + 1, j + 1, k + 1],
                        },
                        pane.clone(),
                    ));
                }
            }
        }
        None
    }
    fn selected_screen(&self, cx: &App) -> Option<Target> {
        let b = self.dashboard.as_ref()?;
        let c = b
            .visible()
            .find(|c| Some(c.id) == b.selected && c.window.is_none())?;
        let (target, _) = self.view_target(c.id.as_u64(), cx)?;
        (target.started == c.started).then_some(target)
    }
    fn question(&self, target: Target, cx: &App) -> Option<rmux_terminal::session::QuestionStamp> {
        let (current, pane) = self.view_target(target.terminal, cx)?;
        let v = pane.read(cx);
        if current != target || v.input_focused || v.session.paste_pending() {
            return None;
        }
        v.session.question_stamp(
            &v.program_status.as_ref()?.record.id,
            v.program_status_revision,
        )
    }
    fn review_reply(&mut self, code: String, cancel: bool, w: &mut Window, cx: &mut Cx) {
        let Some(host) = &self.remote else { return };
        let Some(ticket) = host.ticket(&code) else {
            if cancel {
                return;
            }
            let Some(target) = host.reply_target(&code) else {
                return;
            };
            let Some(stamp) = self.question(target, cx) else {
                self.tool().message = "Replies require a direct local agent question, bracketed paste and no new input.".into();
                return;
            };
            if let Err(e) = host.invite_reply(&code, target, stamp) {
                self.tool().message = e.to_string();
            }
            return;
        };
        if cancel {
            host.cancel_reply(&code, &ticket);
            return;
        }
        let Some(text) = &ticket.draft else {
            return;
        };
        if self.question(ticket.target, cx) != Some(ticket.stamp) {
            host.cancel_reply(&code, &ticket);
            self.tool().message = "Terminal changed. Request a new reply.".into();
            return;
        }
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        let msg = format!(
            "Device {code} proposes this text for {}. Verify the entire line and the receiving program. A paste may trigger actions. rmux will not press Enter.\n\n{text}",
            ticket.target.label()
        );
        let answer = w.prompt(
            PromptLevel::Warning,
            "Paste this device reply?",
            Some(&msg),
            &["Reject", "Paste once"],
            cx,
        );
        cx.spawn_in(w, async move |root, cx| {
            let ok = matches!(answer.await, Ok(1));
            drop(permit);
            let _ = root.update(cx, |r, cx| {
                r.enforce_device_settings(cx);
                let Some(h) = &r.remote else { return };
                if !ok
                    || !r
                        .dashboard
                        .as_ref()
                        .is_some_and(|b| b.tools.page == Page::Devices)
                {
                    h.cancel_reply(&code, &ticket);
                    cx.notify();
                    return;
                }
                let pane = r.view_target(ticket.target.terminal, cx);
                let result = h.consume_reply(&code, &ticket, |text| {
                    let (target, pane) = pane.context("Terminal unavailable.")?;
                    let v = pane.read(cx);
                    ensure!(
                        target == ticket.target && !v.input_focused,
                        "Target or input focus changed."
                    );
                    let status = v.program_status.as_ref().context("Question ended.")?;
                    v.session
                        .paste_reviewed_answer(&status.record.id, ticket.stamp, text)
                });
                r.tool().message = match result {
                    Ok(()) => "Paste queued. Check the terminal before submitting.".into(),
                    Err(e) => format!("Nothing pasted. {e}"),
                };
                cx.notify();
            });
        })
        .detach();
    }
    fn review_screen(&mut self, code: String, host_id: String, w: &mut Window, cx: &mut Cx) {
        let Some(target) = self.selected_screen(cx) else {
            self.tool().message="Select a working or blocked Codex or Claude agent in this window with previews enabled.".into();
            return;
        };
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        let msg = format!(
            "Device {code} on host {host_id} can read the visible text in {} for up to 10 minutes. This may include prompts, paths, credentials and other private output. Check the pane and device code first. The device cannot type.",
            target.label()
        );
        let answer = w.prompt(
            PromptLevel::Warning,
            "Share this terminal screen?",
            Some(&msg),
            &["Cancel", "Share screen"],
            cx,
        );
        cx.spawn_in(w, async move |root, cx| {
            let ok = matches!(answer.await, Ok(1));
            drop(permit);
            if !ok {
                return;
            }
            let _ = root.update(cx, |r, cx| {
                r.enforce_device_settings(cx);
                let approved = r
                    .dashboard
                    .as_ref()
                    .is_some_and(|b| b.tools.page == Page::Devices)
                    && r.selected_screen(cx) == Some(target)
                    && r.remote.as_ref().is_some_and(|h| {
                        h.info().host == host_id && h.allow_view(&code, target).is_ok()
                    });
                if !approved
                    && let Some(b) = &mut r.dashboard
                    && b.tools.page == Page::Devices
                {
                    b.tools.message =
                        "Device or terminal changed. Check both and try again.".into();
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Root {
    pub(in crate::window_view) fn enforce_device_settings(&mut self, cx: &App) {
        if let Some(host) = &self.remote
            && agent_tasks::path(cx).as_ref() != Some(&host.profile)
        {
            self.remote = None;
        } else if !previews(cx)
            && let Some(h) = &self.remote
        {
            h.stop_view(None);
        }
        if let Some(h) = &self.remote {
            h.clear_invalid(cx);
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
        host.refresh_views(|target| {
            let (current, pane) = self.view_target(target.terminal, cx)?;
            if current != target {
                return None;
            }
            let view = pane.read(cx);
            let text = view
                .session
                .try_frame()
                .ok()
                .flatten()
                .and_then(|f| viewport(&f));
            (target.foreground == view.session.foreground_process_id()).then_some(text)
        });
        host.check_replies(|target| self.question(target, cx));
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
        let pending_changed = host.request_changed();
        if host.screen_changed()
            || pending_changed
            || self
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
                "l" | "k" => {
                    if let Some((code, _, _)) = info
                        .devices
                        .get(self.dashboard.as_ref().unwrap().tools.index)
                    {
                        self.dispatch_key(code.clone(), key == "k", w, cx);
                    }
                }
                "r" | "c" => {
                    if let Some((code, _, _)) = info
                        .devices
                        .get(self.dashboard.as_ref().unwrap().tools.index)
                    {
                        self.review_reply(code.clone(), key == "c", w, cx);
                    }
                }
                "v" => {
                    let Some((code, online, _)) = info
                        .devices
                        .get(self.dashboard.as_ref().unwrap().tools.index)
                    else {
                        return;
                    };
                    if info.views.iter().any(|v| v.0 == *code) {
                        host.stop_view(Some(code));
                    } else if *online {
                        self.review_screen(code.clone(), info.host, w, cx);
                    }
                }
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
                "a" if info.pending_online => {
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
pub(super) fn guide(host: Option<&Host>) -> &'static [(&'static str, &'static str)] {
    let Some(host) = host else {
        return if cfg!(unix) {
            &[("T", "Tailscale"), ("P", "SSH"), ("Esc", "Back")]
        } else {
            &[("P", "SSH"), ("Esc", "Back")]
        };
    };
    let info = host.info();
    if info.pending.is_some() {
        if info.tail.is_some() {
            return &[("P", "New code"), ("N", "Cancel"), ("X", "Stop"), ("Esc", "Back")];
        }
        if info.pending_online {
            return &[("A", "Review"), ("N", "Reject"), ("X", "Stop"), ("Esc", "Back")];
        }
        return &[("N", "Reject"), ("X", "Stop"), ("Esc", "Back")];
    }
    if info.devices.is_empty() && info.tail.is_none() && info.inviting {
        return &[("P", "Restart timer"), ("X", "Stop"), ("Esc", "Back")];
    }
    &[
        ("P", "Pair"),
        ("↑↓", "Device"),
        ("Delete", "Revoke"),
        ("X", "Stop"),
        ("Esc", "Back"),
    ]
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
            .child(muted("Pairing shares status only. Screen access, replies and launch requests require separate approval."))
            .when(cfg!(unix),|d|d.child(muted("Use Tailscale on both devices for a one-time QR code, or connect with an SSH tunnel and approve matching codes.")))
            .child(row().when(cfg!(unix),|d|d.child(primary(action("t","Connect via Tailscale",cx)).py_1())).child(action("p","Pair via SSH",cx))));
    };
    let info = host.info();
    let port = host.port;
    let window_time = match info.minutes {
        m if m < 60 => format!("{m} min"),
        m if m % 60 == 0 => format!("{}h", m / 60),
        m => format!("{}h {}m", m / 60, m % 60),
    };
    let countdown = format!("{}:{:02} left", info.seconds / 60, info.seconds % 60);
    let offered = info
        .devices
        .iter()
        .any(|(code, _, _)| host.offered(code).is_some());
    body = body
        .child(
            row()
                .child(title(format!("Host {}", info.host)))
                .child(
                    badge(
                        if info.views.is_empty() {
                            if offered {
                                "Offer shared"
                            } else {
                                "Status only"
                            }
                        } else {
                            "Screen shared"
                        },
                        if info.views.is_empty() && !offered {
                            color::success()
                        } else {
                            color::warning()
                        },
                    )
                    .ml_2(),
                )
                .child(action("x", "Stop sharing", cx).ml_auto()),
        )
        .child(muted(format!(
            "This window · {window_time} remaining · Up to four devices"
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
            .child(div().text_sm().text_color(color::warning()).child(format!("One use · {countdown}")))
            .child(muted("Anyone on your tailnet with this code can view status. Keep it private."))
            .child(row().child(action("p","Replace code",cx)))
        )));
    } else if info.tail.is_some() && info.pending.is_some() {
        body = body.child(
            panel()
                .debug_selector(|| "tail-connecting".into())
                .p_4()
                .gap_3()
                .child(
                    row()
                        .flex_wrap()
                        .child(title("Waiting for the device"))
                        .child(muted(countdown).font_family(FONT_FAMILY).ml_auto()),
                )
                .child(muted("The invitation was used. Keep the tab open on your device until it connects."))
                .child(muted("If the connection failed, create a new code. This cancels the pending connection."))
                .child(
                    row()
                        .flex_wrap()
                        .child(action("p", "New code", cx))
                        .child(action("n", "Cancel", cx)),
                ),
        );
    } else if let Some(code) = info.pending {
        body = body.child(
            panel()
                .p_4()
                .child(
                    row()
                        .child(title(if info.pending_online {
                            "Compare codes"
                        } else {
                            "Device offline"
                        }))
                        .child(muted(countdown).font_family(FONT_FAMILY).ml_auto()),
                )
                .child(muted(if info.pending_online {
                    "Check the host and code on your device. Reject unexpected requests."
                } else {
                    "Keep the pairing tab open and check the SSH tunnel. Review resumes when the device reconnects."
                }))
                .child(
                    div()
                        .font_family(FONT_FAMILY)
                        .text_2xl()
                        .text_color(color::accent())
                        .child(code),
                )
                .child(
                    row()
                        .when(info.pending_online, |d| {
                            d.child(primary(action("a", "Review access", cx)).py_1())
                        })
                        .child(action("n", "Reject", cx)),
                ),
        );
    } else if info.inviting {
        body=body.child(panel().p_4().gap_3().child(
            row().child(title("Pair a device"))
                .child(muted(countdown).font_family(FONT_FAMILY).ml_auto())
        )
            .child(muted("1. On the other device, forward this port through SSH to this computer. Keep both ends on loopback."))
            .child(div().font_family(FONT_FAMILY).text_sm().child(format!("ssh -N -L 127.0.0.1:{port}:127.0.0.1:{port} user@host")))
            .child(muted("2. Open this address on that device and request access before the timer ends."))
            .child(div().font_family(FONT_FAMILY).text_color(color::accent()).child(format!("http://127.0.0.1:{port}")))
            .child(muted("3. Compare the codes before approving. Only use your own trusted devices.")));
    } else if info.devices.len() < 4 {
        body = body.child(row().child(action("p", "Pair another device", cx)));
    }
    body = body.child(title("Paired devices"));
    let selected = root.selected_screen(cx);
    if info.devices.is_empty() {
        body = body.child(muted("No devices have access."));
    } else if let Some(target) = selected {
        body = body.child(muted(format!("Selected terminal · {}", target.label())));
    } else {
        body=body.child(muted("Select a working or blocked Codex or Claude agent in this window, then press D. Live previews must be on."));
    }
    for (i, (code, online, alerts)) in info.devices.into_iter().enumerate() {
        let sharing = info.views.iter().find(|v| v.0 == code);
        let reply_code = code.clone();
        let device = code.clone();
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
                .when(sharing.is_some() || online && selected.is_some(), |d| {
                    d.child(
                        button(
                            ("device-screen", i),
                            if sharing.is_some() {
                                "Stop screen"
                            } else {
                                "Share screen"
                            },
                            false,
                            cx,
                            move |r, w, cx| {
                                if r.remote
                                    .as_ref()
                                    .and_then(|h| h.info().devices.get(i).cloned())
                                    .is_some_and(|d| d.0 == device)
                                {
                                    r.tool().index = i;
                                    r.device_key("v", w, cx);
                                }
                            },
                        )
                        .mr_2()
                        .when(t.index == i, |d| d.child(crate::keycap::cap("V"))),
                    )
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
        if t.index != i
            && let Some(o) = host.offered(&reply_code)
        {
            body = body.child(
                muted(if o.pending {
                    "Request ready · Select device to review"
                } else {
                    "Awaiting device"
                })
                .text_color(color::accent()),
            );
        }
        if t.index == i && online {
            body = launch::controls(body, host, &reply_code, t.device_job.as_deref(), cx);
        }
        if let Some((_, label, minutes)) = sharing {
            body = body.child(
                muted(format!("Sharing {label} · {minutes} min left")).text_color(color::warning()),
            );
            if t.index == i {
                if let Some(ticket) = host.ticket(&reply_code) {
                    let mut line = row().child(
                        badge(
                            if ticket.draft.is_some() {
                                "Reply ready"
                            } else {
                                "Waiting for device"
                            },
                            color::accent(),
                        )
                        .mr_2(),
                    );
                    if ticket.draft.is_some() {
                        line = line.child(action("r", "Review reply", cx));
                    }
                    body = body.child(line.child(action("c", "Cancel reply", cx)));
                } else if host
                    .reply_target(&reply_code)
                    .and_then(|target| root.question(target, cx))
                    .is_some()
                {
                    body = body.child(
                        row()
                            .child(action("r", "Request reply", cx))
                            .child(muted("One draft · 90s · Review before pasting")),
                    );
                }
            }
        }
    }
    body.child(muted(
        "Closing this window, disabling Agents or enabling privacy mode revokes all devices.",
    ))
}

#[cfg(all(test, unix, feature = "ui-tests"))]
mod tests {
    use crate::{
        Preferences,
        preferences::AppearanceBaseline,
        window_view::agent_ui_tests::{setup, workspace},
    };
    #[gpui::test]
    fn agent_devices_unconfirmed_qr(cx: &mut gpui::TestAppContext) {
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
        cx.simulate_prompt_answer("Start pairing");
        cx.run_until_parked();
        root.update(cx, |r, cx| {
            let host = r.remote.as_ref().unwrap();
            host.claim_fixture();
            let info = host.info();
            assert!(info.pending.is_some() && !info.pending_online && info.devices.is_empty());
            assert!(super::guide(Some(host)).contains(&("P", "New code")));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("tail-connecting").is_some());
        cx.simulate_keystrokes("a p");
        cx.run_until_parked();
        root.update(cx, |r, cx| {
            let host = r.remote.as_ref().unwrap();
            let info = host.info();
            assert!(info.pending.is_none() && info.qr.is_some() && info.devices.is_empty());
            host.claim_fixture();
            cx.notify();
        });
        cx.simulate_keystrokes("n");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let info = root.read(cx).remote.as_ref().unwrap().info();
            assert!(info.pending.is_none() && info.qr.is_none() && info.devices.is_empty());
        });
    }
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
        let pending = |online, cx: &mut gpui::VisualTestContext| {
            root.update(cx, |r, cx| {
                let host = r.remote.as_ref().unwrap();
                host.pending_fixture(online);
                let info = host.info();
                assert_eq!(info.pending_online, online);
                assert_eq!(super::guide(Some(host)).contains(&("A", "Review")), online);
                assert!((1..=120).contains(&info.seconds));
                cx.notify();
                info.pending.unwrap()
            })
        };
        let code = pending(false, cx);
        cx.run_until_parked();
        cx.simulate_keystrokes("a");
        cx.run_until_parked();
        assert_eq!(pending(true, cx), code);
        cx.run_until_parked();
        cx.simulate_keystrokes("a");
        cx.run_until_parked();
        cx.simulate_prompt_answer("Allow");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let info = root.read(cx).remote.as_ref().unwrap().info();
            assert_eq!(info.devices[0].0, code);
            assert!(info.pending.is_none());
        });
        cx.simulate_keystrokes("escape escape");
        cx.update(|_, cx| {
            assert!(root.read(cx).remote.is_some());
            prefs.agents_privacy = true;
            cx.set_global(prefs);
        });
        cx.run_until_parked();
        cx.update(|_, cx| assert!(root.read(cx).remote.is_none()));
    }
    #[gpui::test]
    fn agent_devices_screen_cancel_approve_target_change(cx: &mut gpui::TestAppContext) {
        use crate::window_view::agent_ui_tests::{pane, report};
        setup(cx);
        let dir = tempfile::tempdir().unwrap();
        let mut prefs = Preferences::agent_test_profile(dir.path().join("prefs.json"));
        prefs.agents_enabled = true;
        prefs.agents_previews = true;
        cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
        });
        let h = cx.add_window(workspace);
        let terminal = h
            .update(cx, |r, _, cx| {
                let t = pane(r, 0, cx);
                report(t.clone(), "Codex", super::State::Working, cx);
                t.update(cx, |v, _| {
                    v.program_status.as_mut().unwrap().record.id = "rmux-codex".into()
                });
                t
            })
            .unwrap();
        let keys = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        keys(cx, "ctrl-alt-a d p");
        cx.simulate_prompt_answer("Start pairing");
        cx.run_until_parked();
        h.update(cx, |r, _, cx| {
            r.remote.as_ref().unwrap().paired_fixture();
            assert!(r.selected_screen(cx).is_some());
        })
        .unwrap();
        let count = |cx: &mut gpui::TestAppContext| {
            h.update(cx, |r, _, _| r.remote.as_ref().unwrap().info().views.len())
                .unwrap()
        };
        for (answer, n) in [("Cancel", 0), ("Share screen", 1)] {
            keys(cx, "v");
            cx.simulate_prompt_answer(answer);
            cx.run_until_parked();
            assert_eq!(count(cx), n);
        }
        cx.update(|cx| cx.global_mut::<Preferences>().agents_previews = false);
        cx.run_until_parked();
        assert_eq!(count(cx), 0);
        cx.update(|cx| cx.global_mut::<Preferences>().agents_previews = true);
        cx.run_until_parked();
        keys(cx, "v");
        cx.simulate_prompt_answer("Share screen");
        cx.run_until_parked();
        assert_eq!(count(cx), 1);
        keys(cx, "v");
        assert_eq!(count(cx), 0);
        keys(cx, "v");
        cx.simulate_prompt_answer("Share screen");
        cx.run_until_parked();
        h.update(cx, |r, _, cx| {
            terminal.update(cx, |v, _| {
                v.agent_started += std::time::Duration::from_secs(1)
            });
            r.publish_devices(cx);
        })
        .unwrap();
        assert_eq!(count(cx), 0);
    }
}
