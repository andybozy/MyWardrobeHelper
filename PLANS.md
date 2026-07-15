# Living execution plans

This file defines the required format for any implementation plan used in this repository. A plan is an executable, self-contained guide for one completion unit. It must let a contributor unfamiliar with the repository produce and verify the intended observable result without relying on chat history, private notes, or unstated knowledge.

`EXECUTION_PLAN.md` is the current repository-wide plan. A milestone may create a smaller plan under `plans/` only when the milestone cannot remain clear in the main file. Smaller plans follow this file exactly and link back to the milestone and `TASKS.md` IDs they implement.

## Non-negotiable rules

1. A plan describes observable outcomes, not only code edits.
2. A plan names every affected path and identifies its owner. Shared contract files and Xcode project files have one owner at a time.
3. A plan includes exact commands runnable from the repository root. Do not use `...`, `<device-id>`, guessed schemes, or implicit working directories.
4. A plan uses throwaway data and `/tmp` build output for validation. It never relies on `.data`, production credentials, a signed distribution identity, or destructive migrations.
5. A plan records dependencies and stopping rules before implementation begins.
6. A plan preserves user data and unrelated working-tree changes. Rollback means reverting the plan's own paths or restoring a throwaway fixture, not resetting the repository.
7. A plan is living documentation. Update it after each material discovery, decision, completed task, failed validation, or scope change.
8. Progress claims require evidence: command, date, exit status, and a concise result. A passing command from an earlier revision is not evidence for the current revision.
9. A task is not complete if required documentation, contract fixtures, migration checks, or claimed-platform builds are missing.
10. Do not solve an ambiguity by inventing product behavior. Record the conservative compatible assumption and a stopping rule; request a decision when the choice changes scope or compatibility materially.

## Required sections

Every execution plan must contain the following sections in this order.

### 1. Title and status

State the milestone/task IDs, owner, branch or worktree, creation date, last update date, and one of:

- `DRAFT`: not approved for implementation;
- `READY`: dependencies resolved and paths available;
- `IN PROGRESS`: one owner is executing it;
- `BLOCKED`: a named decision or external prerequisite prevents safe progress;
- `COMPLETE`: every acceptance criterion and verification gate passes.

### 2. Purpose, scope, constraints, and observable result

Explain what a user/operator/client can observe after completion and why the change matters. State included paths/behavior, governing safety/compatibility constraints, and what is deliberately outside scope.

### 3. Current state, context, and orientation

Describe the verified baseline, relevant runtime flow, and unfamiliar terms. Name entrypoints and important files with repository-relative paths. Include current failing behavior, classification, and evidence.

### 4. Milestones, dependencies, and path ownership

List ordered submilestones when the plan has more than one verifiable step, prerequisite task IDs and status, single-owner paths, and paths safe for parallel work. Explicitly state whether another worktree may run concurrently.

### 5. Contract and compatibility decisions

Describe request/response/schema/configuration changes before implementation details. Include backward compatibility, migration, versioning, error semantics, and Apple-client effects. If there is no contract change, say so.

### 6. Implementation narrative

Describe the ordered code changes in prose. For each step, identify the file, nearby symbol, intended logic, failure behavior, and tests. Prefer the smallest locally consistent change. Do not paste large speculative diffs.

### 7. Progress

Use checkboxes with timestamps. Each line must be independently verifiable, for example:

```text
- [x] 2026-07-15 14:20 CEST — Added a regression test for explicit-null PATCH clearing (`cargo test --all-features`, exit 0 after fix).
- [ ] Add OpenAPI parity fixture and update the Swift PATCH DTO.
```

Keep incomplete work unchecked. Do not rewrite history; append a correction if earlier evidence becomes invalid.

### 8. Surprises and discoveries

Record facts learned during execution that affect the plan, with evidence. Distinguish a reproduced defect from an inference or environmental blocker.

### 9. Decision log

For each decision record:

- date and decision ID;
- chosen behavior;
- alternatives considered;
- evidence and compatibility reason;
- who may revisit it and what would trigger reconsideration.

### 10. Exact commands

Provide commands in execution order, including setup, focused tests, full gates, artifact inspection, and cleanup. Commands must be safe to rerun. State the expected exit status and meaningful output.

### 11. Acceptance criteria and verification evidence

Translate every linked `TASKS.md` criterion into a check. Include positive and negative behavior. Record actual results only after running them on the current revision.

### 12. Rollback and recovery

Explain how to undo only this plan's changes and how to recover from partial migrations, partial filesystem work, or credential migration. State which operations are idempotent. Never prescribe `git reset --hard` or deletion of user data.

### 13. Stopping rules

List conditions that require stopping before more edits, such as:

- an unresolved public contract choice;
- need for a new dependency outside the accepted task;
- ownership collision in a shared file;
- migration behavior that risks real data;
- a request for signing credentials or production access;
- a previously green required gate turning red for an unrelated path.

### 14. Outcomes and retrospective

At completion, summarize delivered behavior, deviations, remaining tasks, verification, and safe follow-up. Link the matching SEC commit when one exists.

## Evidence format

Use this compact format consistently:

```text
2026-07-15 14:20 CEST | exit 0 | cargo test --all-features | 85 passed, 0 failed, 0 ignored
```

For failures, include the first actionable diagnostic and the owning path. For long output, summarize it and point to a committed fixture or report; do not commit DerivedData, temporary databases, logs containing user data, or secrets.

For Apple validation, evidence must include Xcode version, project, scheme, configuration, exact destination, signing flags, and exit status. Discover those values with `xcodebuild -list -json` and `-showdestinations` first.

For migration validation, use at least:

- fresh database initialization;
- upgrade from the immediately previous schema fixture;
- schema/data assertions after upgrade;
- failure/rollback behavior;
- `doctor` against the throwaway result.

## Plan maintenance

- Update the `last updated` field whenever the plan changes materially.
- Keep progress, surprises, decisions, and evidence current while work is underway, not only at the end.
- If scope changes, update purpose, dependencies, ownership, acceptance criteria, rollback, and stopping rules together.
- When blocked, leave completed evidence intact and name the exact decision or prerequisite.
- When complete, mark every linked task `DONE` in `TASKS.md`, move the matching SEC section from `TODO.md` to `IMPLEMENTED.md`, and record the commit.

## Minimal template

```markdown
# <Milestone/task title>

- Status: DRAFT
- Tasks: <IDs>
- Owner: <owner>
- Worktree: <path/branch>
- Created: <date>
- Last updated: <date>

## Purpose, scope, constraints, and observable result

## Current state, context, and orientation

## Milestones, dependencies, and path ownership

## Contract and compatibility decisions

## Implementation narrative

## Progress

- [ ] <first independently verifiable step>

## Surprises and discoveries

## Decision log

## Exact commands

## Acceptance criteria and verification evidence

## Rollback and recovery

## Stopping rules

## Outcomes and retrospective
```
