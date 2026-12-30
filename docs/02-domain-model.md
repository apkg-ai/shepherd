# 02 — Domain model

This page summarizes the rules a user or client sees. The full specification is [plan/03-domain-model.md](../plan/03-domain-model.md) and [plan/04-workflow-state-machines.md](../plan/04-workflow-state-machines.md); field shapes and bounds are in [openapi/shepherd.yaml](../openapi/shepherd.yaml).

## Hierarchy

A project owns goals and a task-type registry; a goal owns epics; an epic owns tasks. Ownership is fixed at creation: to move work, create a replacement and cancel the original with a reason. Every mutable resource carries a `revision` that each change increments; edits send it back in `If-Match`. Every project starts with the built-in types `code`, `research`, `design`, `documentation`, `test`, `other` and `memory`. A task type may set `requires_pull_request`: a successful execute report on a task of that type must then carry a non-empty `pull_request_url`, and the task's context tells the agent with `pull_request_required`. A type may also set `runs_last` (see Eligibility below); the built-in `memory` type is runs-last, and creating an epic while the project's `memory` setting is on also creates its memory task.

Goals have no lifecycle: a goal shows its epic counts and is complete when it has at least one epic and every epic is done. Counts keep cancelled and waived work visible: `3 / 5 tasks done · 1 cancelled · 1 waived`.

Only the owner archives, and only terminal work (a project or goal may also be empty). Archiving is one-way, hides records from ordinary lists and blocks further changes beneath them; reads by id, history and export still return them, and counts and dependencies are unchanged. Nothing is ever hard-deleted.

## Status, phase and eligibility

Epics and tasks share the statuses `proposed`, `open`, `active`, `done` and `cancelled`. A task also has a phase: `planning`, `plan_review`, `execution`, `work_review`, `complete`. It starts in `planning` when `planning_required` is set, else in `execution`.

- The owner's new work is `open`; an agent's is `proposed` while the project's `proposal_gate` is on, until the owner accepts it.
- A task becomes `active` on its first claim; an epic on its first execute claim, never on early planning.
- An accepted, unblocked epic whose own prerequisites are done completes itself when every task that is not waived is done. The owner completes an empty or all-waived epic explicitly.
- Cancelling is terminal; the owner may then waive a cancelled task so it no longer counts toward its epic. A cancelled or waived task never satisfies a dependency.
- A block, by the owner or an agent, with a reason, revokes the affected claims; only the owner unblocks. Terminal work never reopens.

Eligibility is computed on every read and command, never stored. Each task reports `can_plan`, `can_execute` and `can_review` for the caller, the reasons that gate the others (`proposal_required`, `epic_proposal_required`, `explicit_block`, `epic_block`, `epic_prerequisite`, `task_prerequisite`, `runs_last`, `plan_required`, `plan_review_required`, `work_review_required`, `claimed`, `terminal`, `archived`, `wrong_phase`, `reviewer_policy`, `producer_cannot_review`), and `allowed_actions`, which also applies the caller's permissions. Planning needs accepted, unblocked, unclaimed work; execution also needs every task and epic prerequisite done and, when planning is required, an accepted plan. A task whose type is runs-last (the built-in `memory` type is) additionally waits until its epic has at least one other required task and every such task is done — required meaning not waived and not itself runs-last, so two runs-last tasks never wait for each other — and reports the `runs_last` reason, naming the epic, until then.

## Dependencies

Epic dependencies link epics of the same goal; task dependencies link tasks of the same epic. Self-links, cross-scope links and cycles are refused. Agents may add a valid link; only the owner removes one. Links cannot change while the dependent work is terminal, claimed or under review.

## Claims and leases

A claim gives one actor exclusive work on one task in one phase: `plan`, `execute` or `review`. Claiming returns a lease token; renewing, releasing and reporting need it. Leases last 300 s by default (30–900 s, set per claim); a renew sets the expiry to now plus the claim's lease length, and a requested TTL becomes the new length. An expired lease cannot change anything; the daemon sweeps expired claims every 5 s and every command also checks expiry itself. Claim statuses are `active`, `released`, `expired`, `revoked` and `reported`.

Reporting closes the claim and records an immutable session with outcome `succeeded` or `failed`. A failed report needs a reason; every execute report counts in the task's `attempt_count`. A successful plan report must include the task's selected plan revision; a successful execute report must cite at least one revision of a task-owned `finding` or `handoff` document. A report may carry a `pull_request_url`, stored on the session (empty when none); on a type with `requires_pull_request` a successful execute report must carry one. A report may also record its client session as `client` and `client_session_id` (both or neither; letters, digits and `._:-` only, so the id is safe to paste into a shell), stored on the session, empty when none. A succeeded execute report may also carry `learnings` — Markdown of at most 4,000 characters, refused when blank after trimming, stored on the session exactly as sent — and the project's `memory` setting (default true) decides whether a task's context carries the accepted learnings of its epic's other tasks.

## Documents

Documents belong to the project, an epic or a task, and have a kind: `brief`, `plan`, `finding`, `handoff`, `note`, `decision` or `memory`. A `memory` document belongs to the project, at most one per project; creating a second is 409 `invalid_state` and one owned by an epic or task is 422 on `kind`. Each change appends an immutable revision of Markdown (up to 65,536 characters) plus up to 50 http(s) links; reviewed content is never overwritten. A task's selected plan is a revision of a `plan` document on that task; selecting another revision clears plan acceptance. The project memory holds what the epic memory tasks condensed; a task's context carries its latest revision (when the project's `memory` setting is on) as mandatory content like the selected plan, and never lists the memory document among `documents`.

## Submissions and reviews

A successful report creates a submission of kind `plan` or `work`. The task's `plan_review` and `work_review` policies decide what happens next:

| Policy | Who decides |
|---|---|
| `human` | The owner approves or rejects. |
| `agent` | A registered agent other than the producer claims the `review` phase and decides. |
| `none` | The submission is accepted at once. |

Submission statuses are `pending`, `accepted`, `rejected` and `withdrawn`; a rejection needs a reason and sends the task back to `planning` or `execution`. The owner or the producer may withdraw a pending submission. Every decision is an immutable review of the exact submitted revisions.

## Events and history

Every command writes its events in the same transaction: `project.changed`, `goal.changed`, `epic.changed`, `task.changed`, `dependency.changed`, `claim.changed`, `session.recorded`, `document.changed`, `submission.changed`, `review.recorded` and `task_type.changed`. A `.changed` event tells clients to fetch the resource again; it carries no body. History keeps every event; the live stream replays the last seven days (see [03 API](03-api.md#events)).
