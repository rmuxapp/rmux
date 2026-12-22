//! Search live agent reports without reading terminal output or locking a PTY.
use super::*;
use rmux_terminal::program_status::Summary;

pub(crate) struct AgentRow {
    priority: u8,
    command: Command,
}

impl AgentRow {
    pub(crate) fn new(
        window: Option<AnyWindowHandle>,
        workspace: EntityId,
        terminal: EntityId,
        summary: &Summary,
        quiet: bool,
        location: String,
        private_provider: Option<&str>,
    ) -> Self {
        let record = &summary.record;
        let (badge, _) = pane_view::task_badge(record);
        let badge = if quiet { "Quiet" } else { badge };
        let priority = if quiet { 1 } else { workspace_status::agent_priority(record.state) };
        let app = if let Some(provider) = private_provider {
            provider
        } else if record.app.is_empty() {
            "Program"
        } else {
            &record.app
        };
        let mut title = format!("{badge} · {app}");
        if let Some(percent) = record.progress {
            title.push_str(&format!(" · {percent}%"));
        }
        if summary.count > 1 {
            title.push_str(&format!(" +{}", summary.count - 1));
        }
        Self {
            priority,
            command: Command {
                title,
                subtitle: Some(location),
                target: PaletteEvent::SelectAgent(window, workspace, terminal),
                shortcut: None,
            },
        }
    }
}

pub(super) fn target(command: &Command) -> Option<EntityId> {
    match command.target {
        PaletteEvent::SelectAgent(_, _, terminal) => Some(terminal),
        _ => None,
    }
}

fn same_row(old: &Command, new: &Command) -> bool {
    let destination = |row: &Command| match row.target {
        PaletteEvent::SelectAgent(window, workspace, terminal) => {
            Some((window, workspace, terminal))
        }
        _ => None,
    };
    old.title == new.title && old.subtitle == new.subtitle && destination(old) == destination(new)
}

fn ordered(mut rows: Vec<AgentRow>) -> Vec<Command> {
    rows.sort_by_key(|row| {
        (
            row.priority,
            matches!(row.command.target, PaletteEvent::SelectAgent(Some(_), _, _)),
        )
    });
    rows.into_iter().map(|row| row.command).collect()
}

fn restore_selection(
    commands: &[Command],
    matches: &[usize],
    selected: Option<EntityId>,
) -> Option<usize> {
    selected.and_then(|id| {
        matches
            .iter()
            .position(|index| target(&commands[*index]) == Some(id))
    })
}

impl CommandPalette {
    pub(crate) fn agents(
        rows: Vec<AgentRow>,
        owner: WeakEntity<window_view::WorkspaceWindow>,
        current: AnyWindowHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut palette = Self::with_commands(
            ordered(rows),
            "Agents · All windows",
            "No matching reports · Only terminals reporting program status appear here",
            window,
            cx,
        );
        palette.input.update(cx, |input, _| {
            input.placeholder = Some("Filter by app, status, workspace or tab…")
        });
        let parent = owner.clone();
        cx.observe_global::<Preferences>(move |palette, cx| {
            if let Some(root) = parent.upgrade() {
                let rows = root.read(cx).agent_rows(current, cx);
                palette.update_agents(rows, cx);
            }
        }).detach();
        let updates = cx.global::<events::Journal>().watch_agents();
        palette.agent_watch = Some(cx.spawn(async move |entity, cx| {
            while updates.recv().await.is_ok() {
                // Combine bursts without a polling timer when idle.
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(75))
                    .await;
                let _ = updates.try_recv();
                let Ok(rows) = owner.read_with(cx, |root, cx| root.agent_rows(current, cx)) else {
                    break;
                };
                if entity
                    .update(cx, |palette, cx| palette.update_agents(rows, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
        palette
    }

    fn update_agents(&mut self, rows: Vec<AgentRow>, cx: &mut Context<Self>) {
        let selected = self
            .search
            .matches
            .get(self.selected)
            .and_then(|i| target(&self.commands[*i]));
        let commands = ordered(rows);
        if self.commands.len() == commands.len()
            && self
                .commands
                .iter()
                .zip(&commands)
                .all(|(old, new)| same_row(old, new))
        {
            return;
        }
        self.commands = commands;
        self.search = palette_match::RankedSearch::with_details(
            self.commands
                .iter()
                .map(|row| row.title.to_lowercase())
                .collect(),
            self.commands
                .iter()
                .map(|row| row.subtitle.as_deref().unwrap_or_default().to_lowercase())
                .collect(),
            vec![String::new(); self.commands.len()],
        );
        self.search.update(self.input.read(cx).value());
        let restored = restore_selection(&self.commands, &self.search.matches, selected);
        if selected.is_some() && restored.is_none() {
            // Never let a pending Enter silently jump to the replacement row.
            self.feedback = Some("Selection changed · Press Enter to confirm the highlighted row");
        }
        self.selected = restored.unwrap_or_else(|| {
            self.selected
                .min(self.search.matches.len().saturating_sub(1))
        });
        self.scroll.reset(self.search.matches.len());
        if !self.search.matches.is_empty() {
            crate::list_navigation::reveal(&self.scroll, self.selected);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{AgentRow, EntityId, Summary, ordered, restore_selection, target};
    use rmux_terminal::program_status::{Kind, Record, State};

    fn row(id: u64, state: State) -> AgentRow {
        let summary = Summary {
            count: 2,
            record: Record {
                id: "private".into(),
                title: "private".into(),
                message: "private".into(),
                app: "Codex".into(),
                state,
                progress: Some(45),
                kind: Kind::Permission,
            },
        };
        AgentRow::new(
            None,
            EntityId::from(4294967297),
            EntityId::from(4294967297 + id),
            &summary,
            false,
            "Backend · Tab 1".into(),
            None,
        )
    }

    #[test]
    fn agent_picker_prioritizes_approvals_and_preserves_filtered_selection() {
        let commands = ordered(vec![
            row(1, State::Idle),
            row(2, State::Error),
            row(3, State::Blocked),
            row(4, State::Working),
        ]);
        assert_eq!(commands[0].title, "Approval · Codex · 45% +1");
        assert!(commands[1].title.starts_with("Error"));
        assert!(!commands[0].search_text().contains("private"));
        let selected = target(&commands[1]);
        assert_eq!(restore_selection(&commands, &[0, 2, 1], selected), Some(2));
        assert_eq!(restore_selection(&commands, &[0], selected), None);
        assert_eq!(restore_selection(&commands, &[], selected), None);
    }
}
