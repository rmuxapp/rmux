use super::*;

const NEVER: usize = 0;
const ENABLE: usize = 2;

impl WorkspaceWindow {
    pub(super) fn prompt_agents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        match cx.global::<Preferences>().record_agent_choice(false) {
            Ok(false) => return,
            Err(error) => eprintln!("rmux: could not remember Agents invitation: {error}"),
            Ok(true) => {}
        }
        let answer = window.prompt(
            PromptLevel::Info,
            "Enable Agents?",
            Some("Preview live terminals in one dashboard and jump to agents that need your input.\n\nChange this anytime in Settings → Agents."),
            &[
                PromptButton::Other("Don’t ask again".into()),
                PromptButton::Cancel("Maybe later".into()),
                PromptButton::Ok("Enable Agents".into()),
            ],
            cx,
        );
        cx.spawn_in(window, async move |entity, cx| {
            let answer = answer.await;
            drop(permit);
            let never = match answer {
                Ok(ENABLE) => false,
                Ok(NEVER) => true,
                _ => return,
            };
            let _ = cx.update(|window, cx| {
                entity.update(cx, |root, cx| {
                    if cx.global::<preferences::ReloadState>().0
                        || cx.global::<Shutdowns>().quitting
                    {
                        return;
                    }
                    let result = if never {
                        cx.global::<Preferences>()
                            .record_agent_choice(true)
                            .map(|_| ())
                    } else {
                        root.enable_agents(window, cx)
                    };
                    if let Err(error) = result {
                        root.notice = Some(format!("Could not save Agents preference. {error}"));
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }
}
