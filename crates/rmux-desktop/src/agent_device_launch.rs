use super::*;
use crate::agent_remote::dispatch::Target as Job;

impl Root {
    pub(in super::super) fn choose_device(&mut self, job: Job, w: &mut Window, cx: &mut Cx) {
        if job.valid(cx) {
            self.show_agent_tools("d", None, w, cx);
            self.tool().device_job = Some(Box::new(job));
        }
    }
    pub(super) fn dispatch_key(&mut self, code: String, cancel: bool, w: &mut Window, cx: &mut Cx) {
        self.dispatch_with(code, cancel, w, cx, agent_command);
    }
    pub(in super::super) fn dispatch_with(
        &mut self,
        code: String,
        cancel: bool,
        w: &mut Window,
        cx: &mut Cx,
        command: impl FnOnce(usize, &str) -> Result<Vec<std::ffi::OsString>> + Send + 'static,
    ) {
        let Some(host) = &self.remote else { return };
        let host_id = host.info().host;
        let offer = host.offered(&code);
        if cancel {
            if let Some(o) = offer {
                host.decide(&code, &o.id, false);
            }
            return;
        }
        let Some(b) = &self.dashboard else { return };
        let focus = b.focus.clone();
        let Some(target) = offer
            .as_ref()
            .map(|o| &o.target)
            .or(b.tools.device_job.as_deref())
            .cloned()
        else {
            return;
        };
        if !target.valid(cx) || b.tools.busy || offer.as_ref().is_some_and(|o| !o.pending) {
            return;
        }
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        let (title, msg, accept) = if let Some(o) = &offer {
            (
                "Approve this device request?",
                format!(
                    "Device {code} · Host {host_id} · {} request #{}\nOpen in a background workspace on this computer. Approval is final even if the device disconnects.\n\n{}",
                    target.action(),
                    o.number,
                    target.detail()
                ),
                target.action(),
            )
        } else {
            (
                "Offer one request to this device?",
                format!(
                    "Device {code} · Host {host_id}\n\n{} · {}\n\nThe device will see the label above for up to five minutes. You must approve its request here before anything starts.",
                    target.action(),
                    target.label()
                ),
                "Share offer",
            )
        };
        let answer = w.prompt(
            PromptLevel::Warning,
            title,
            Some(&msg),
            &["Cancel", accept],
            cx,
        );
        cx.spawn_in(w, async move |root, cx| {
            let ok = matches!(answer.await, Ok(1));
            drop(permit);
            let _ = cx.update(|w, cx| {
                root.update(cx, |r, cx| {
                    r.enforce_device_settings(cx);
                    let Some(h) = &r.remote else { return };
                    if h.info().host != host_id
                        || !r
                            .dashboard
                            .as_ref()
                            .is_some_and(|b| b.focus == focus && b.tools.page == Page::Devices)
                    {
                        return;
                    }
                    cx.notify();
                    if let Some(o) = offer {
                        let Some(receipt) = h.decide(&code, &o.id, ok && target.valid(cx)) else {
                            if ok {
                                r.tool().message =
                                    "Request expired or withdrawn. Nothing started.".into();
                            }
                            return;
                        };
                        r.launch_from(w, cx, None, Some((target, receipt)), command);
                    } else if ok
                        && target.valid(cx)
                        && r.dashboard.as_ref().unwrap().tools.device_job.as_deref()
                            == Some(&target)
                    {
                        match h.offer(&code, target) {
                            Ok(()) => r.tool().device_job = None,
                            Err(e) => r.tool().message = e.to_string(),
                        }
                    }
                })
            });
        })
        .detach();
    }
}
pub(super) fn controls(body: Div, host: &Host, code: &str, job: Option<&Job>, cx: &Cx) -> Div {
    if let Some(o) = host.offered(code) {
        let line = row()
            .child(badge(
                if o.pending {
                    "Request ready"
                } else {
                    "Awaiting device"
                },
                color::accent(),
            ))
            .when(o.pending, |d| d.child(action("l", "Review request", cx)))
            .child(action("k", "Cancel offer", cx));
        body.child(
            panel()
                .p_3()
                .gap_2()
                .child(muted(format!(
                    "{} request #{} · {}",
                    o.target.action(),
                    o.number,
                    o.target.label()
                )))
                .child(line),
        )
    } else if let Some(job) = job.filter(|j| j.valid(cx)) {
        body.child(
            panel()
                .p_3()
                .gap_2()
                .child(muted(format!("{} · {}", job.action(), job.label())))
                .child(
                    row()
                        .child(action("l", "Share offer", cx))
                        .child(muted("5 min · Desktop approval required")),
                ),
        )
    } else {
        body
    }
}

#[cfg(all(test, unix, feature = "ui-tests"))]
mod tests {
    use super::{Host, Job, Page, Preferences};
    use crate::{
        agent_tasks::{self as tasks, Change, Phase, Spec},
        preferences::AppearanceBaseline,
        window_view::agent_ui_tests::{setup, workspace},
    };
    #[gpui::test]
    fn agent_devices_request_background_task(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(dir.path().join("config.json"));
        prefs.agents_enabled = true;
        let file = cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs));
            tasks::path(cx).unwrap()
        });
        let spec = Spec {
            review_source: None,
            workspace: "Checkout".into(),
            directory: dir.path().into(),
            provider: 0,
            task: "review this".into(),
            isolated: false,
            base: String::new(),
            branch: String::new(),
            split: false,
        };
        tasks::change(&file, Change::Add(spec)).unwrap();
        let h = cx.add_window(workspace);
        cx.run_until_parked();
        let (code, active) = h
            .update(cx, |r, _, _| {
                let host = Host::start(file.clone()).unwrap();
                let code = host.paired_fixture();
                r.remote = Some(host);
                (code, r.workspace_state.active)
            })
            .unwrap();
        cx.simulate_keystrokes(h.into(), "ctrl-alt-a b");
        cx.run_until_parked();
        cx.simulate_keystrokes(h.into(), "y l");
        cx.simulate_prompt_answer("Share offer");
        cx.run_until_parked();
        let id = h
            .update(cx, |r, _, _| {
                let host = r.remote.as_ref().unwrap();
                let id = host.offered(&code).unwrap().id;
                assert_eq!(host.request_fixture(&code, &id, false), 204);
                id
            })
            .unwrap();
        cx.simulate_keystrokes(h.into(), "l");
        h.update(cx, |r, _, _| {
            assert_eq!(
                r.remote.as_ref().unwrap().request_fixture(&code, &id, true),
                204
            )
        })
        .unwrap();
        cx.simulate_prompt_answer("Launch");
        cx.run_until_parked();
        assert_eq!(tasks::load(&file).unwrap().items[0].phase, Phase::Queued);
        h.update(cx, |r, w, cx| {
            let host = r.remote.as_ref().unwrap();
            host.offer(
                &code,
                Job::Task(file.clone(), tasks::load(&file).unwrap().items.remove(0)),
            )
            .unwrap();
            let id = host.offered(&code).unwrap().id;
            assert_eq!(host.request_fixture(&code, &id, false), 204);
            r.dispatch_with(code.clone(), false, w, cx, |provider, task| {
                assert_eq!(provider, 0);
                assert_eq!(task, "review this");
                Ok(vec!["/bin/cat".into()])
            });
        })
        .unwrap();
        cx.simulate_prompt_answer("Launch");
        cx.run_until_parked();
        h.update(cx, |r, _, _| {
            assert_eq!(r.workspace_state.entries.len(), 3, "{}", r.tool().message);
            assert_eq!(r.workspace_state.active, active);
            assert!(r.tool().page == Page::Devices);
            assert!(r.remote.as_ref().unwrap().offered(&code).is_none());
        })
        .unwrap();
        assert_eq!(tasks::load(&file).unwrap().items[0].phase, Phase::Running);
    }
}
