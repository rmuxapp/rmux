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
    // Models follow execution order, which may differ from the order of cards.
    pub(super) fn approved_targets(&self, models: &[String]) -> Vec<ApprovedStep> {
        std::iter::once((self.step, &self.tree))
            .chain(self.targets.iter().map(|p| (p.step, &p.tree)))
            .zip(models.iter().skip(self.prior.len()))
            .map(|((index, tree), model)| ApprovedStep {
                index,
                model: model.clone(),
                base: tree.base.clone(),
                commit: tree.commit.clone(),
                destination: tree.path.clone(),
            })
            .collect()
    }
    pub(super) fn plan_chain(mut self, resolve: Resolve) -> Result<Self> {
        let steps = &self.schedule.flow.steps;
        ensure!(steps.len() > 1, "Choose a multi-step workflow.");
        let order = tasks::workflows::review_order(steps)?;
        ensure!(order[0] == self.step, "Review the first ready step again.");
        for step in order.into_iter().skip(1) {
            let s = &steps[step];
            let spec = &s.spec;
            let branch = format!("{}-step-{}", self.tree.branch, step + 1);
            let tree = git::plan_task(spec, &branch)
                .with_context(|| format!("Check the Git target for step #{}.", step + 1))?;
            let runtime = resolve(spec, &tree)
                .with_context(|| format!("Check the provider for step #{}.", step + 1))?;
            self.targets.push_back(Target {
                step,
                tree,
                runtime,
            });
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
        let zone = &self.schedule.zone;
        let labels = time::PreviewLabels::new(&self.schedule.expression, zone);
        let timing = |label: &'static str, date: Div| {
            row().child(muted(label).w(px(124.)).flex_none()).child(date)
        };
        // The 24-hour cutoff can be the second instant in a DST fold. Only
        // the start is a cron occurrence, so omit the first-occurrence hint.
        let mut cutoff = div()
            .debug_selector(|| "workflow-cutoff".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(div().text_sm().child(time::display(zone, deadline)));
        if let Some(local) = labels.as_ref().and_then(|l| l.local_date(deadline)) {
            cutoff = cutoff.child(muted(local).text_xs());
        }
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
                        .child(muted(self.schedule.zone.clone()))
                        .child(action("i", "Checked files", cx).ml_auto()),
                )
                .child(title(self.schedule.flow.name.clone()).text_base())
                .child(timing(
                    "Start minute",
                    run_date(zone, self.schedule.next.unwrap(), &labels, true),
                ))
                .child(timing("Later steps before", cutoff))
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
                    .when(runtime.resolved != runtime.program, |d| {
                        d.child(muted(format!(
                            "Resolves to · {}",
                            runtime.resolved.display()
                        )))
                    })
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
                        if spec.review_source.is_some() {
                            "Reviewed commit"
                        } else {
                            &tree.base
                        }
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

const PAGE_FILES: usize = 6;
impl Review {
    fn inputs(&self) -> impl Iterator<Item = (u64, &'static str, &str)> {
        std::iter::once((self.step, &self.runtime))
            .chain(self.targets.iter().map(|t| (t.step, &t.runtime)))
            .flat_map(|(step, r)| {
                let id = self.schedule.flow.steps[step].id;
                r.local
                    .iter()
                    .map(move |p| (id, "Host", p.to_str().unwrap_or("Non-UTF-8 path")))
                    .chain(
                        r.git_config
                            .files
                            .iter()
                            .map(move |p| (id, "Git", p.to_str().unwrap_or("Non-UTF-8 path"))),
                    )
                    .chain(r.project.paths().map(move |p| (id, "Commit", p)))
            })
    }
    pub(in super::super) fn pages(&self) -> usize {
        self.inputs().count().div_ceil(PAGE_FILES).max(1)
    }
    pub(in super::super) fn checked_files(&self, page: usize, cx: &Cx) -> Div {
        let count = self.inputs().count();
        let pages = self.pages();
        let bar = row()
            .child(action("escape", "‹ Review", cx).mr_2())
            .child(title("Checked files"))
            .when(pages > 1, |r| {
                r.child(muted(format!("{} of {pages}", page + 1)).ml_auto().mr_2())
                    .when(page > 0, |d| d.child(action("left", "Previous", cx).mr_2()))
                    .when(page + 1 < pages, |d| d.child(action("right", "Next", cx)))
            });
        let mut body = div().flex().flex_col().gap_3()
            .child(bar)
            .child(muted(format!("{count} files · Changes stop automatic launch. Review again to approve new settings.")));
        let entries = self
            .inputs()
            .skip(page * PAGE_FILES)
            .take(PAGE_FILES)
            .collect::<Vec<_>>();
        for group in entries.chunk_by(|a, b| a.0 == b.0 && a.1 == b.1) {
            let (id, source, _) = group[0];
            let host = source != "Commit";
            let header = row()
                .child(
                    title(match source {
                        "Git" => "Git configuration",
                        "Host" => "Host files",
                        _ => "Project files",
                    })
                    .text_base()
                    .mr_2(),
                )
                .when(!self.targets.is_empty(), |d| {
                    d.child(muted(format!("Step #{id}")))
                })
                .child(
                    badge(
                        if host {
                            "This computer"
                        } else {
                            "Reviewed commit"
                        },
                        if host {
                            color::accent()
                        } else {
                            color::success()
                        },
                    )
                    .ml_auto(),
                );
            let mut list = panel().gap_2().child(header);
            for (_, _, path) in group {
                let path = if path.chars().any(|c| {
                    c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                }) {
                    format!("{path:?}")
                } else {
                    (*path).to_owned()
                };
                list = list.child(div().text_sm().font_family(FONT_FAMILY).child(path));
            }
            body = body.child(list);
        }
        body.child(muted("rmux checks each new worktree before starting the provider. Remote policy, external tools and plugins can change independently."))
    }
}
