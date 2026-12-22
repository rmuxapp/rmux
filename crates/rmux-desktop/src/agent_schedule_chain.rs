//! An explicit workflow approval freezes all targets before the first launch.
//! Follow-ups belong to the original occurrence, never the next cron date.
use super::*;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) step: usize,
    tree: git::WorktreePlan,
    runtime: Runtime,
}

impl Review {
    pub(super) fn plan_chain(mut self, resolve: Resolve) -> Result<Self> {
        use std::collections::BTreeSet;
        let steps = &self.schedule.flow.steps;
        ensure!(steps.len() > 1, "Choose a multi-step workflow.");
        let mut included = BTreeSet::from([steps[self.step].id]);
        while included.len() < steps.len() {
            let (step, s) = steps
                .iter()
                .enumerate()
                .find(|(_, s)| {
                    !included.contains(&s.id) && s.requires.iter().all(|id| included.contains(id))
                })
                .context("Unresolved prerequisites.")?;
            let spec = &s.spec;
            let branch = format!("{}-step-{}", self.tree.branch, step + 1);
            let tree = git::plan(
                &spec.directory,
                if spec.isolated { &spec.base } else { "HEAD" },
                &branch,
            )
            .with_context(|| format!("Check the Git target for step #{}.", step + 1))?;
            let runtime = resolve(spec, &tree)
                .with_context(|| format!("Check the provider for step #{}.", step + 1))?;
            self.targets.push_back(Target {
                step,
                tree,
                runtime,
            });
            included.insert(s.id);
        }
        self.deadline = Some(scheduler::workflow_deadline(&self.schedule)?);
        Ok(self)
    }
    pub(super) fn advance_chain(&self, item: &tasks::Item) -> Option<Self> {
        let mut next = self.clone();
        let target = next.targets.pop_front()?;
        next.prior.push((self.step, item.clone()));
        next.tree = target.tree;
        next.runtime = target.runtime;
        next.step = target.step;
        Some(next)
    }
    pub(super) fn chain_editor(&self, t: &Tools, limits: Div, cx: &Cx) -> Div {
        let deadline = self.deadline.unwrap();
        let count = self.remaining();
        let policy = "Approve each result and close its terminal to continue. Each step starts from its own commit. Changes stay in the original worktree.";
        let costs =
            "Limit per terminal. Provider permissions, hooks and charges apply. No spending cap.";
        let bar = row()
            .child(action("escape", "‹ Back", cx).mr_2())
            .child(title("Review workflow"))
            .child(
                primary(action("enter", "Approve workflow", cx))
                    .py_1()
                    .ml_auto(),
            );
        let mut body = div().flex().flex_col().gap_3().child(bar).child(
            panel()
                .child(
                    row()
                        .child(badge(format!("{count} steps"), color::accent()).mr_2())
                        .child(muted(self.schedule.zone.clone())),
                )
                .child(title(self.schedule.flow.name.clone()).text_base())
                .child(muted(format!(
                    "Start  ·  {}",
                    time::display(&self.schedule.zone, self.schedule.next.unwrap())
                )))
                .child(muted(format!(
                    "Launch by  ·  {}",
                    time::display(&self.schedule.zone, deadline)
                )))
                .child(muted(policy))
                .child(limits)
                .child(muted(costs)),
        );
        let targets = std::iter::once((self.step, &self.tree, &self.runtime))
            .chain(self.targets.iter().map(|p| (p.step, &p.tree, &p.runtime)));
        for (i, (index, tree, runtime)) in targets.enumerate() {
            let s = &self.schedule.flow.steps[index];
            let spec = &s.spec;
            let deps = s
                .requires
                .iter()
                .map(|id| format!("#{id}"))
                .collect::<Vec<_>>();
            let mut card = panel().child(
                row()
                    .child(badge(format!("Step #{}", s.id), color::accent()).mr_2())
                    .child(title(spec.workspace.clone()).text_base())
                    .child(
                        muted(if spec.provider == 0 {
                            "Codex"
                        } else {
                            "Claude Code"
                        })
                        .ml_auto(),
                    ),
            );
            if !deps.is_empty() {
                card = card.child(muted(format!("Requires {}", deps.join(", "))));
            }
            body = body.child(
                card.child(div().text_sm().child(spec.task.clone()))
                    .child(muted(format!("Provider · {}", runtime.program.display())))
                    .child(
                        field(t, i, "Model ID · Leave blank for provider default")
                            .relative()
                            .when_some(
                                t.tasks
                                    .schedules
                                    .as_ref()
                                    .and_then(|p| p.anchors.get(i).cloned()),
                                |field, y| {
                                    // Save the field position after layout, including wrapping prompts.
                                    field.child(
                                        gpui::canvas(
                                            move |bounds, _, _| y.set(bounds.origin.y),
                                            |_, _, _, _| {},
                                        )
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .size(px(1.)),
                                    )
                                },
                            ),
                    )
                    .child(muted(format!(
                        "Source · {} · {}",
                        tree.source.display(),
                        tree.base
                    )))
                    .child(
                        div()
                            .font_family(FONT_FAMILY)
                            .text_sm()
                            .child(tree.commit.clone()),
                    )
                    .child(muted(format!("Branch · {}", tree.branch)))
                    .child(muted(format!("Worktree · {}", tree.path.display()))),
            );
        }
        body
    }
}
