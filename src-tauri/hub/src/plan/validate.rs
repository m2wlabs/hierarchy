//! Strict validation of a [`PlanDraft`] before it reaches the database.
//!
//! Errors are `input.invalid` with a field path. Counts from the vision doc
//! (5-15 stages, 2-8 phases, 2-10 tasks) are ingestion targets, so they only
//! produce warnings here.

use std::collections::{HashMap, HashSet};

use crate::error::{HubError, HubResult};

use super::model::{PlanDraft, SCHEMA_VERSION};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanValidation {
    pub warnings: Vec<String>,
}

fn invalid(field: impl Into<String>, message: impl Into<String>) -> HubError {
    HubError::InvalidInput {
        field: Some(field.into()),
        message: message.into(),
    }
}

pub fn validate(draft: &PlanDraft) -> HubResult<PlanValidation> {
    if draft.schema_version != SCHEMA_VERSION {
        return Err(invalid(
            "schema_version",
            format!(
                "unsupported plan schema version {} (expected {SCHEMA_VERSION})",
                draft.schema_version
            ),
        ));
    }
    if draft.stages.is_empty() {
        return Err(invalid("stages", "a plan needs at least one stage"));
    }

    let mut warnings = Vec::new();
    if !(5..=15).contains(&draft.stages.len()) {
        warnings.push(format!(
            "{} stages: the ingestion target is 5-15 (not a hard limit)",
            draft.stages.len()
        ));
    }

    let mut task_keys: HashSet<String> = HashSet::new();
    let mut dependencies: HashMap<String, Vec<String>> = HashMap::new();

    for (stage_idx, stage) in draft.stages.iter().enumerate() {
        let stage_path = format!("stages[{stage_idx}]");
        if stage.name.trim().is_empty() {
            return Err(invalid(format!("{stage_path}.name"), "stage name is empty"));
        }
        if stage.entry_criteria.is_empty() {
            return Err(invalid(
                format!("{stage_path}.entry_criteria"),
                "every stage needs at least one entry criterion",
            ));
        }
        if stage.exit_criteria.is_empty() {
            return Err(invalid(
                format!("{stage_path}.exit_criteria"),
                "every stage needs at least one exit criterion",
            ));
        }
        if stage.phases.is_empty() {
            return Err(invalid(
                format!("{stage_path}.phases"),
                "every stage needs at least one phase",
            ));
        }
        if !(2..=8).contains(&stage.phases.len()) {
            warnings.push(format!(
                "{stage_path}: {} phases: the ingestion target is 2-8",
                stage.phases.len()
            ));
        }

        for (phase_idx, phase) in stage.phases.iter().enumerate() {
            let phase_path = format!("{stage_path}.phases[{phase_idx}]");
            if phase.name.trim().is_empty() {
                return Err(invalid(format!("{phase_path}.name"), "phase name is empty"));
            }
            if phase.tasks.is_empty() {
                return Err(invalid(
                    format!("{phase_path}.tasks"),
                    "every phase needs at least one task",
                ));
            }
            if !(2..=10).contains(&phase.tasks.len()) {
                warnings.push(format!(
                    "{phase_path}: {} tasks: the ingestion target is 2-10",
                    phase.tasks.len()
                ));
            }

            for (task_idx, task) in phase.tasks.iter().enumerate() {
                let task_path = format!("{phase_path}.tasks[{task_idx}]");
                let key = task.key.trim();
                if key.is_empty() {
                    return Err(invalid(format!("{task_path}.key"), "task key is empty"));
                }
                if !task_keys.insert(key.to_string()) {
                    return Err(invalid(
                        format!("{task_path}.key"),
                        format!("duplicate task key '{key}'"),
                    ));
                }
                if task.title.trim().is_empty() {
                    return Err(invalid(format!("{task_path}.title"), "task title is empty"));
                }
                if task.required_evidence.is_empty() {
                    return Err(invalid(
                        format!("{task_path}.required_evidence"),
                        "every task needs at least one machine-verifiable evidence requirement",
                    ));
                }
                if task.depends_on.iter().any(|dep| dep == key) {
                    return Err(invalid(
                        format!("{task_path}.depends_on"),
                        "a task cannot depend on itself",
                    ));
                }
                dependencies.insert(key.to_string(), task.depends_on.clone());
            }
        }
    }

    // Dependencies must reference tasks in this plan.
    for (task, deps) in &dependencies {
        for dep in deps {
            if !task_keys.contains(dep) {
                return Err(invalid(
                    "depends_on",
                    format!("task '{task}' depends on unknown task '{dep}'"),
                ));
            }
        }
    }

    // Acyclic check (DFS with colors).
    let mut color: HashMap<&str, u8> = HashMap::new(); // 0 unvisited, 1 in stack, 2 done
    fn visit<'a>(
        node: &'a str,
        dependencies: &'a HashMap<String, Vec<String>>,
        color: &mut HashMap<&'a str, u8>,
    ) -> Result<(), String> {
        match color.get(node).copied().unwrap_or(0) {
            2 => return Ok(()),
            1 => return Err(node.to_string()),
            _ => {}
        }
        color.insert(node, 1);
        if let Some(deps) = dependencies.get(node) {
            for dep in deps {
                visit(dep, dependencies, color)?;
            }
        }
        color.insert(node, 2);
        Ok(())
    }
    for task in dependencies.keys() {
        visit(task, &dependencies, &mut color).map_err(|cycle| {
            invalid(
                "depends_on",
                format!("dependency cycle involving task '{cycle}'"),
            )
        })?;
    }

    // Plan-sourced hooks: closed rule types, valid params, plan/task scope only.
    for (hook_idx, hook) in draft.hooks.iter().enumerate() {
        let hook_path = format!("hooks[{hook_idx}]");
        match hook.scope.as_str() {
            "plan" => {
                if hook.task_key.is_some() {
                    return Err(invalid(
                        format!("{hook_path}.task_key"),
                        "task_key is only allowed when scope is 'task'",
                    ));
                }
            }
            "task" => {
                let Some(key) = hook.task_key.as_deref().map(str::trim) else {
                    return Err(invalid(
                        format!("{hook_path}.task_key"),
                        "task-scoped plan hooks need a task_key",
                    ));
                };
                if !task_keys.contains(key) {
                    return Err(invalid(
                        format!("{hook_path}.task_key"),
                        format!("unknown task key '{key}'"),
                    ));
                }
            }
            other => {
                return Err(invalid(
                    format!("{hook_path}.scope"),
                    format!("plan hooks only support scope 'plan' or 'task', got '{other}'"),
                ));
            }
        }
        hook.boundary
            .parse::<crate::hooks::HookBoundary>()
            .map_err(|err| invalid(format!("{hook_path}.boundary"), err))?;
        let rule_type = hook
            .rule_type
            .parse::<crate::hooks::RuleType>()
            .map_err(|err| invalid(format!("{hook_path}.rule_type"), err))?;
        hook.action
            .parse::<crate::hooks::HookAction>()
            .map_err(|err| invalid(format!("{hook_path}.action"), err))?;
        if let Some(severity) = &hook.severity {
            severity
                .parse::<crate::hooks::HookSeverity>()
                .map_err(|err| invalid(format!("{hook_path}.severity"), err))?;
        }
        crate::hooks::rules::parse_rule(rule_type, &hook.params)
            .map_err(|err| invalid(format!("{hook_path}.params"), err.to_string()))?;
    }

    Ok(PlanValidation { warnings })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evidence::EvidenceKind;
    use crate::plan::model::{EvidenceRequirement, PhaseDraft, StageDraft, TaskDraft};

    fn task(key: &str) -> TaskDraft {
        TaskDraft {
            key: key.into(),
            title: format!("Task {key}"),
            description: None,
            min_tier: crate::tier::Tier::Worker,
            required_capabilities: vec![],
            required_evidence: vec![EvidenceRequirement {
                kind: EvidenceKind::TestOutput,
                description: None,
                command: None,
                pattern: None,
                min_count: None,
                min_width: None,
                min_height: None,
            }],
            lock_keys: vec![],
            touches_paths: vec![],
            depends_on: vec![],
        }
    }

    fn draft(tasks: Vec<TaskDraft>) -> PlanDraft {
        PlanDraft {
            schema_version: 1,
            spec_hash: None,
            blueprint_hash: None,
            hooks: vec![],
            stages: vec![StageDraft {
                name: "Stage".into(),
                description: None,
                entry_criteria: vec![crate::plan::model::Criterion::Text("start".into())],
                exit_criteria: vec![crate::plan::model::Criterion::Text("done".into())],
                phases: vec![PhaseDraft {
                    name: "Phase".into(),
                    description: None,
                    tasks,
                }],
            }],
        }
    }

    #[test]
    fn accepts_a_minimal_draft_and_warns_about_counts() {
        let report = validate(&draft(vec![task("a"), task("b")])).unwrap();
        assert!(!report.warnings.is_empty()); // 1 stage / 1 phase is outside targets

        let empty = PlanDraft {
            stages: vec![],
            ..draft(vec![])
        };
        assert!(validate(&empty).is_err());
    }

    #[test]
    fn rejects_task_without_evidence() {
        let mut t = task("a");
        t.required_evidence.clear();
        let err = validate(&draft(vec![t])).unwrap_err();
        assert!(err.to_string().contains("evidence requirement"));
    }

    #[test]
    fn rejects_cycles_and_dangling_dependencies() {
        let mut a = task("a");
        a.depends_on = vec!["b".into()];
        let mut b = task("b");
        b.depends_on = vec!["a".into()];
        let err = validate(&draft(vec![a, b])).unwrap_err();
        assert!(err.to_string().contains("cycle"));

        let mut c = task("c");
        c.depends_on = vec!["nope".into()];
        let err = validate(&draft(vec![c])).unwrap_err();
        assert!(err.to_string().contains("unknown task"));
    }

    #[test]
    fn rejects_missing_exit_criteria_and_duplicate_keys() {
        let mut d = draft(vec![task("a")]);
        d.stages[0].exit_criteria.clear();
        assert!(validate(&d).is_err());

        let err = validate(&draft(vec![task("a"), task("a")])).unwrap_err();
        assert!(err.to_string().contains("duplicate"));
    }

    #[test]
    fn rejects_wrong_schema_version() {
        let mut d = draft(vec![task("a")]);
        d.schema_version = 2;
        let err = validate(&d).unwrap_err();
        assert!(err.to_string().contains("schema version"));
    }
}
