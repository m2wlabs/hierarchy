# Plan Schema (v1)

The JSON document accepted by `plan_import`. Strict: unknown fields are
rejected (`deny_unknown_fields`). A full example fixture lives at
`src-tauri/hub/fixtures/plan-v1.json`.

## Top level

```jsonc
{
  "schema_version": 1,          // required, must be 1
  "spec_hash": "…",             // optional; defaults to SHA-256 of this JSON
  "blueprint_hash": "…",        // optional
  "stages": [ /* at least 1 */ ]
}
```

Array order defines ordinals: the first stage is ordinal 1, the first phase in
a stage is 1, the first task in a phase is 1. Ordinals are therefore always
unique and contiguous; there is no `ordinal` field to get wrong.

## Stage

```jsonc
{
  "name": "Foundation",                    // required, non-empty
  "description": "…",                     // optional
  "entry_criteria": [Criterion],           // required, at least 1
  "exit_criteria": [Criterion],            // required, at least 1
  "phases": [Phase]                       // required, at least 1
}
```

## Phase

```jsonc
{
  "name": "Scaffold",   // required, non-empty
  "description": "…",  // optional
  "tasks": [Task]      // required, at least 1
}
```

## Task

```jsonc
{
  "key": "repo-init",            // required, unique within the plan
  "title": "Initialise repo",    // required, non-empty
  "description": "…",           // optional
  "min_tier": "worker",          // worker | specialist | reviewer | leader (default worker)
  "required_capabilities": ["git"],
  "required_evidence": [EvidenceRequirement],  // required, at least 1
  "lock_keys": ["repo"],        // serializes tasks sharing a resource
  "touches_paths": ["src/api/"], // path overlap also serializes tasks
  "depends_on": ["ci"]          // task keys in this plan
}
```

- `min_tier` orders `worker < specialist < reviewer < leader`.
- The dependency graph must be acyclic and every key must exist in the plan.
- A task can never depend on itself.

## EvidenceRequirement

```jsonc
{ "kind": "test_output", "description": "…" }
```

`kind` is one of `test_output`, `file_diff`, `screenshot`, `command_result`,
`log_output`, `assertion`.

## Criterion

Either a typed criterion or free text:

```jsonc
{ "type": "all_phases_complete" }
{ "type": "no_blocked_tasks" }
{ "type": "all_tasks_have_evidence" }
{ "type": "manual_human_signoff" }
"Anything else"   // free text: display-only, requires a human signoff
```

Typed criteria are evaluated by the Hub when advancing stages. Free-text
criteria can only be satisfied by a recorded human signoff.

## Validation summary

Rejected (`input.invalid`):

- `schema_version` != 1, no stages;
- a stage without a name, entry criteria, exit criteria or phases;
- a phase without a name or tasks;
- a task without a key/title, with a duplicate key, without evidence
  requirements, or with a self-dependency;
- a dependency on an unknown key, or a dependency cycle.

Warnings only (ingestion targets from the vision doc, not limits): stage count
outside 5-15, phases per stage outside 2-8, tasks per phase outside 2-10.
