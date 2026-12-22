//! A workflow owns copies of launch settings and graph edges. All references
//! are internal, so deleting a source task cannot change a saved workflow.
use super::{Board, Item, LIMIT, Phase, Spec};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workflow {
    pub name: String,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub id: u64,
    pub spec: Spec,
    pub requires: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operation {
    Save(Workflow),
    Queue {
        workflow: Workflow,
        first: u64,
        brief: String,
    },
    Remove(Workflow),
}

impl Board {
    pub fn capture(&self, name: String, selection: &BTreeSet<u64>) -> Result<Workflow> {
        ensure!(!selection.is_empty(), "Choose at least one task.");
        let mut included = BTreeMap::new();
        let mut pending: Vec<_> = selection.iter().copied().collect();
        while let Some(id) = pending.pop() {
            if included.contains_key(&id) {
                continue;
            }
            let item = self.get(id).context("Task removed. Refresh the board.")?;
            pending.extend(&item.requires);
            included.insert(
                id,
                Step {
                    id,
                    spec: item.spec.clone(),
                    requires: item.requires.clone(),
                },
            );
        }
        let workflow = Workflow {
            name,
            steps: included.into_values().collect(),
        };
        workflow.check()?;
        Ok(workflow)
    }

    pub fn queue_workflow(&self, workflow: &Workflow, brief: String) -> Operation {
        Operation::Queue {
            workflow: workflow.clone(),
            first: self.next,
            brief,
        }
    }

    pub(super) fn validate_library(&self) -> Result<()> {
        let mut names = BTreeSet::new();
        for workflow in &self.workflows {
            workflow.check()?;
            ensure!(
                names.insert(workflow.name.to_lowercase()),
                "Workflow names must be unique."
            );
        }
        Ok(())
    }

    pub(super) fn apply_workflow(&mut self, op: Operation) -> Result<()> {
        match op {
            Operation::Save(workflow) => {
                ensure!(
                    !self
                        .workflows
                        .iter()
                        .any(|w| w.name.eq_ignore_ascii_case(&workflow.name)),
                    "Choose a different workflow name."
                );
                let ids = workflow.steps.iter().map(|s| s.id).collect();
                ensure!(
                    self.capture(workflow.name.clone(), &ids)? == workflow,
                    "A source task changed. Refresh and review the workflow."
                );
                self.workflows.push(workflow);
            }
            Operation::Remove(workflow) => {
                let i = self
                    .workflows
                    .iter()
                    .position(|w| *w == workflow)
                    .context("Workflow changed. Refresh and try again.")?;
                self.workflows.remove(i);
            }
            Operation::Queue {
                workflow,
                first,
                brief,
            } => {
                ensure!(
                    self.next == first && self.workflows.contains(&workflow),
                    "The board changed. Refresh and review the new tasks."
                );
                ensure!(
                    self.items.len() + workflow.steps.len() <= LIMIT,
                    "The board has too few free task slots. Delete finished tasks first."
                );
                let items = workflow.expand(first, &brief)?;
                self.next = first
                    .checked_add(items.len() as u64)
                    .context("No free task IDs")?;
                self.items.extend(items);
            }
        }
        Ok(())
    }
}

// Keep storage and assigned IDs stable. Display and schedule the earliest
// eligible step first, even when it has a higher ID than its dependants.
pub fn review_order(steps: &[Step]) -> Result<Vec<usize>> {
    let mut included = BTreeSet::new();
    let mut order = Vec::with_capacity(steps.len());
    while order.len() < steps.len() {
        let index = steps
            .iter()
            .position(|step| {
                !included.contains(&step.id) && step.requires.iter().all(|id| included.contains(id))
            })
            .context("Unresolved prerequisites.")?;
        included.insert(steps[index].id);
        order.push(index);
    }
    Ok(order)
}

impl Workflow {
    pub(super) fn check(&self) -> Result<()> {
        ensure!(
            crate::window_view::normalized_workspace_name(&self.name).as_ref() == Some(&self.name),
            "Enter a workflow name of up to 128 characters."
        );
        ensure!(
            !self.steps.is_empty()
                && self.steps.len() <= LIMIT
                && self.steps.windows(2).all(|s| s[0].id < s[1].id),
            "Invalid workflow steps."
        );
        for step in &self.steps {
            step.spec.check()?;
        }
        super::validate_graph(
            self.steps.iter().map(|x| (x.id, x.requires.as_slice())),
            u64::MAX,
        )
    }

    pub fn expand(&self, first: u64, brief: &str) -> Result<Vec<Item>> {
        self.check()?;
        first
            .checked_add(self.steps.len() as u64)
            .context("No free task IDs")?;
        let ids: BTreeMap<_, _> = self
            .steps
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id, first + i as u64))
            .collect();
        self.steps
            .iter()
            .map(|step| {
                let id = ids[&step.id];
                let mut spec = step.spec.clone();
                if spec.isolated {
                    spec.branch = format!("rmux/workflow-{id}");
                }
                if !brief.trim().is_empty() {
                    spec.task.push_str("\n\nWorkflow brief\n");
                    spec.task.push_str(brief.trim());
                }
                spec.check()?;
                Ok(Item {
                    id,
                    spec,
                    phase: Phase::Queued,
                    attempts: 0,
                    revision: 0,
                    schedule: None,
                    host_epoch: None,
                    attempt_id: None,
                    checkout: None,
                    setup_pending: false,
                    scheduled_stop: None,
                    requires: step.requires.iter().map(|id| ids[id]).collect(),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_tasks::{Action, Change, change, load};
    use std::path::Path;
    fn spec(dir: &Path, prompt: &str) -> Spec {
        Spec {
            review_source: None,
            workspace: "Checkout".into(),
            provider: 0,
            directory: dir.into(),
            base: "HEAD".into(),
            branch: "original".into(),
            task: prompt.into(),
            isolated: true,
            split: true,
        }
    }
    #[test]
    fn agent_workflow_reuse_remaps_dependencies_and_preserves_originals() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("tasks.json");
        for step in ["Publish", "Tests", "Unrelated", "Build"] {
            change(&file, Change::Add(spec(dir.path(), step)))?;
        }
        assert!(!std::fs::read_to_string(&file)?.contains("workflows"));
        let edit = |id, action| {
            let b = load(&file)?;
            change(&file, Change::Edit(b.get(id).unwrap().clone(), action))
        };
        edit(1, Action::Toggle(2))?;
        let b = edit(2, Action::Toggle(4))?;
        let flow = b.capture("Release checks".into(), &BTreeSet::from([1]))?;
        assert_eq!(
            flow.steps.iter().map(|s| s.id).collect::<Vec<_>>(),
            [1, 2, 4]
        );
        assert_eq!(review_order(&flow.steps)?, [2, 1, 0]);
        let save = Change::Workflow(Operation::Save(flow.clone()));
        edit(2, Action::Toggle(4))?;
        assert!(change(&file, save.clone()).is_err());
        edit(2, Action::Toggle(4))?;
        change(&file, save.clone())?;
        assert!(change(&file, save).is_err());
        for id in 1..=4 {
            edit(id, Action::Cancel)?;
            edit(id, Action::Delete)?;
        }
        let b = load(&file)?;
        assert!(b.items.is_empty());
        let queue = Change::Workflow(b.queue_workflow(&flow, "v1 $(false)".into()));
        let b = change(&file, queue.clone())?;
        assert_eq!(b.items.len(), 3);
        assert_eq!(b.items[0].requires, [6]);
        assert_eq!(b.items[1].requires, [7]);
        assert!(b.ready(&b.items[2]));
        assert!(!b.ready(&b.items[0]));
        assert!(b.items.iter().all(|x| x.phase == Phase::Queued
            && x.attempts == 0
            && x.spec.split
            && x.spec.task.ends_with("v1 $(false)")));
        assert_eq!(b.items[0].spec.branch, "rmux/workflow-5");
        assert_eq!(b.workflows[0].steps[0].spec.task, "Publish");
        assert!(change(&file, queue).is_err());
        let b = change(
            &file,
            Change::Workflow(b.queue_workflow(&flow, String::new())),
        )?;
        assert_eq!(b.items[3].requires, [9]);
        assert_eq!(b.items[3].spec.task, "Publish");
        assert_ne!(b.items[0].spec.branch, b.items[3].spec.branch);
        let stale = b.queue_workflow(&flow, String::new());
        let b = change(&file, Change::Workflow(Operation::Remove(flow)))?;
        assert!(b.workflows.is_empty());
        assert!(change(&file, Change::Workflow(stale)).is_err());
        assert_eq!(load(&file)?.items, b.items);
        Ok(())
    }

    #[test]
    fn agent_workflow_rejects_cycles_missing_steps_and_oversized_batches() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("tasks.json");
        let b = change(&file, Change::Add(spec(dir.path(), "task")))?;
        let flow = b.capture("Checks".into(), &BTreeSet::from([1]))?;
        let mut bad = flow.clone();
        for invalid in [1, 2] {
            bad.steps[0].requires = vec![invalid];
            assert!(bad.expand(2, "").is_err());
        }
        assert!(flow.expand(u64::MAX, "").is_err());
        let b = change(&file, Change::Workflow(Operation::Save(flow.clone())))?;
        let original = std::fs::read(&file)?;
        assert!(
            change(
                &file,
                Change::Workflow(b.queue_workflow(&flow, "X".repeat(8192)))
            )
            .is_err()
        );
        assert_eq!(std::fs::read(&file)?, original);
        let mut full = b;
        for id in 2..=LIMIT as u64 {
            let mut item = full.items[0].clone();
            item.id = id;
            full.items.push(item);
        }
        full.next = LIMIT as u64 + 1;
        let queue = full.queue_workflow(&flow, String::new());
        assert!(full.apply_workflow(queue).is_err());
        assert_eq!(full.items.len(), LIMIT);
        Ok(())
    }
}
