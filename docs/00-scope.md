# 00 — Scope

Shepherd stores and explains project work across independent human and agent sessions. It answers what can be worked on, why other work is gated, what was decided, and what a later worker needs. It never launches or orchestrates agents: the owner runs one local daemon and its browser UI, and registered agents query the same daemon for work and report back.

Reading order: 00 scope → [01 architecture](01-architecture.md) → [02 domain model](02-domain-model.md) → [03 API](03-api.md) → [04 UI](04-ui.md) → [05 testing](05-testing.md) → [06 roadmap](06-roadmap.md). Agents start with the [agent guide](agent-guide.md); operators with [install](install.md).

## Requirements

Stable v1 meets every requirement below. The specification is [plan/00-product-scope.md](../plan/00-product-scope.md); the test for each scenario is in the [step 027 matrix](../plan/steps/027-acceptance-and-performance.md#implementation-handoff-record).

| ID | v1 behavior |
|---|---|
| HIER-01 | Project → Goal → Epic → Task, each with exactly one owner, fixed after creation. |
| HIER-02 | Goals carry a title, a description and derived epic counts; they have no lifecycle gates. |
| DEP-01 | Epic dependencies stay inside one goal and task dependencies inside one epic; cycles are refused. |
| FLOW-01 | Lifecycle status, task phase, manual blocks and computed eligibility are separate. |
| FLOW-02 | Accepted work can be planned early; execution waits for every dependency and, when required, an accepted plan. |
| FLOW-03 | An epic completes when its required tasks are done; cancellation and waiver are explicit owner commands. |
| CLAIM-01 | One active claim per task, with a bounded lease; a stale lease cannot change work. |
| REVIEW-01 | Plan review and work review each have their own policy: human, agent or none. |
| REVIEW-02 | Reviews target an exact immutable revision; an agent never reviews its own output. |
| CONTENT-01 | Versioned Markdown documents with links, and context assembled for the next worker. |
| AUTH-01 | The server enforces owner and agent permissions; the owner controls gates and credentials. |
| DATA-01 | Atomic commands, safe retries with idempotency keys, optimistic edits and a durable event history. |
| UI-01 | Hierarchy navigation, scoped dependency graphs and count-based progress. |
| API-01 | REST, the `shepherd` CLI and the `shepherd-mcp` server share one set of semantics. |
| OPS-01 | Fresh v1 storage, backup and restore, diagnostics, and macOS and Linux archives. |

## Not in v1

Agent spawning or remote runners, hosted or multi-user tenancy, sprints, scheduling, priorities, time tracking, weighted progress, portfolios, external issue sync, binary uploads, recursive epics or subtasks, and a search engine. Lists filter by their documented fields only. There is no converter from the MVP database: v1 refuses to open it and leaves it untouched.

## Defaults

A new project starts with `proposal_gate: true`, `planning_required: false`, `plan_review: human`, `work_review: human` and `memory: true`, and with the task types `code`, `research`, `design`, `documentation`, `test`, `other` and `memory`; the owner can add more. The built-in `memory` type runs last: creating an epic while the project's `memory` setting is on also creates its memory task, which condenses the epic's accepted learnings into the project memory document. A task copies the project's planning and review settings when it is created, so later changes to the defaults apply to new tasks only. An agent may ask for stricter settings but never lower them.

## Trust boundary

The daemon listens on 127.0.0.1 only. Tokens separate the API roles of cooperating tools; they are not an operating-system sandbox. Any process that can read the owner's files can read `owner-token` and act as the owner.
