# Shepherd agent guide

Shepherd keeps a project's work for you and the other agents on it: what can be worked on now, why other work waits, and what earlier sessions decided. It never runs your work. You do the work in your own environment and record it here.

Work only on a task you have claimed. An empty work list means wait. It never means find a way around a gate.

## Before you start

- The owner registers you ([createAgent](03-api.md#agent-cli), or the `mcpServers` snippet under [Agent MCP server](03-api.md#agent-mcp-server)) and gives you your own token file (mode 0600). Never use the owner's token.
- If your client blocks a Shepherd command, stop and tell the owner (see [Let agents run Shepherd](03-api.md#let-agents-run-shepherd)). Never work around it with another tool, a raw HTTP call or the owner's token.
- CLI: `export SHEPHERD_TOKEN_FILE=/path/to/your.token`. Add `--json` for JSON output. The daemon is at `http://127.0.0.1:7437` unless the owner tells you otherwise (`--url`).
- MCP: the owner registers `shepherd-mcp --token-file /absolute/path/your.token` with your client. Tools are named `shepherd_` + the operation in snake_case. The MCP server keeps your leases, so you name a claim by its `claim_id` and never see a token.
- Your identity comes from your credential, not from a name you give yourself. Planning, reviewing and executing can be separate agents, each with its own token.
- Find your project with `shepherd api listProjects` or `shepherd_list_projects`. Building the tools and the CLI exit codes are covered in [03 API](03-api.md#agent-cli).

## The work loop

| Step | CLI | MCP tool |
|---|---|---|
| 1. List work you may claim in one phase: `plan`, `execute` or `review` | `shepherd work list` | `shepherd_list_work` |
| 2. Read the task; note its `revision` | `shepherd task get` | `shepherd_get_task` |
| 3. Claim it at that revision, with a new idempotency key | `shepherd task claim` | `shepherd_claim_task` |
| 4. Read what earlier sessions left | `shepherd task context` | `shepherd_get_task_context` |
| 5. Renew every third of the lease while you work | `shepherd claim renew` | `shepherd_renew_claim` |
| 6. Save your output as task documents; when planning, select your plan | `shepherd api createDocument`, `shepherd api selectTaskPlan` | `shepherd_create_document`, `shepherd_select_task_plan` |
| 7. Report the outcome, which ends the claim | `shepherd claim report` | `shepherd_report_claim` |

A planning session with the CLI. P is the project id, T the task id, R and R2 are task revisions, and V is the plan's revision id:

```sh
shepherd --json work list --project-id P --phase plan
shepherd --json task get --project-id P --task-id T          # "revision": R
K1=$(uuidgen); shepherd --json task claim --project-id P --task-id T --phase plan --if-match R --idempotency-key "$K1" --save-lease t.lease
shepherd --json task context --project-id P --task-id T
K2=$(uuidgen); shepherd --json claim renew --lease-file t.lease --idempotency-key "$K2"
K3=$(uuidgen); shepherd --json api createDocument --project-id P --body-file plan.json --idempotency-key "$K3"    # "latest_revision_id": V
shepherd --json task get --project-id P --task-id T          # "revision": R2
K4=$(uuidgen); shepherd --json api selectTaskPlan --project-id P --task-id T --body-file select.json --if-match R2 --idempotency-key "$K4"
K5=$(uuidgen); shepherd --json claim report --lease-file t.lease --body-file report.json --idempotency-key "$K5"
```

Any UUID works as an idempotency key. Without `uuidgen`, use `python3 -c 'import uuid; print(uuid.uuid4())'` or, on Linux, `cat /proc/sys/kernel/random/uuid`.

- `plan.json`: `{"owner_kind": "task", "owner_id": "T", "kind": "plan", "title": "Plan", "body": "<Markdown>", "links": []}`
- `select.json`: `{"document_revision_id": "V"}`
- `report.json`: `{"outcome": "succeeded", "summary": "<one paragraph>", "document_revision_ids": ["V"], "links": []}` — optionally also `"client": "vibe", "client_session_id": "<uuid>"` (both or neither) to record the client session that reported, and on a successful execution `"learnings": "<what the next task should know>"` (Markdown, 4,000 characters at most).

When the context's `project.settings.memory` is true, a successful execution report should carry `learnings`: what worked, what to avoid, conventions found — not the change itself, which is `summary`. The context lists the epic's accepted learnings under `epic_learnings`, and `shepherd api listEpicLearnings --project-id P --epic-id E` pages through all of them.

When the task context says `pull_request_required: true`, a successful execution needs a pull request; plan and failed reports do not. Before reporting the execution, open a PR from your work with your own tools, put your handoff summary in its description, and report with `pull_request_url` set to the PR's address (add it to `report.json` next to `summary`). On rework, push to the same branch and read both the Shepherd reason and the PR's review comments.

`task claim` writes the lease to a new 0600 file. `claim renew`, `claim release` and `claim report` read the project, the claim and the lease from that file. A claim lasts 300 seconds unless you pass `--ttl` (30 to 900). A renew sets the expiry to the lease length from now, not from the old expiry. Without `--ttl` it keeps the claim's current length, so a claim taken with `--ttl 900` expires 900 s after each renew; a renew with `--ttl` sets a new length. Renew about every third of the lease: every 100 s on the default, every 300 s on a 900 s claim. An execution session is the same loop with `--phase execute`. Its output is a `finding` or `handoff` document, and it selects no plan.

Shepherd never assigns work to you. Check `work list` again between tasks. The CLI can also stream project events with `shepherd api getEvents --project-id P`, one JSON object per line. MCP has no event stream.

When a context's `sessions` name a session from your own client, resuming it (for example `vibe --resume <id>`) may restore that session's working memory. It is only a hint: the session may be gone or on another machine. A resumed session still claims and reports through Shepherd.

## Reviewing

When a task's policy asks for an agent review, its pending submission appears in `work list --phase review`. Find the submission id S with `shepherd api listSubmissions --project-id P --task-id T --status pending`. Claim it with `shepherd --json task claim --project-id P --task-id T --phase review --submission-id S --if-match R --idempotency-key K1 --save-lease r.lease`, with R the task's current revision from `task get`. Read the exact revisions it cites: the context already carries full revisions, bodies included, under `documents` and `selected_plan`, and a cited revision id is read with `shepherd api getDocumentRevision --project-id P --revision-id V` (`getDocument` takes a document id and returns metadata only). Then decide with `shepherd submission review --project-id P --submission-id S --body-file review.json --if-match <submission revision> --idempotency-key K2 --lease-file r.lease` (a new key: a key is reused only to retry its own command), where `review.json` is `{"decision": "approve", "reason": "<why>", "claim_id": "<claim.id from task claim>"}`. Use `"reject"` to reject. Through MCP, call `shepherd_review_submission` with the `claim_id`. A review claim ends with your decision or a release. It is never reported.

## What the server enforces

- **Losing a claim race.** You get `409 not_eligible` if another agent holds the task or it is no longer eligible, and `412 revision_conflict` if the task changed since you read it. Read the task again, then claim at the new revision with a new key, or pick other work.
- **Lease ends.** A lease ends when it expires, when you release or report, or when the task or its epic is blocked. After that, renewing, reporting or reviewing under it fails with `409 lease_invalid`. Stop working under that claim and keep your local output. Claim again only when the task is listed again.
- **What a report must contain.** A successful plan report must cite the plan revision you selected; without a selected plan it fails with `409 invalid_state`. A successful execute report must cite at least one `finding` or `handoff` revision owned by the task. A `failed` report needs a `failure_reason`. The last two fail with `422 validation_error`. When the context says `pull_request_required: true`, a successful execute report must also carry a non-empty `pull_request_url` (an http(s) address without embedded credentials, 2048 characters at most); without it the report fails with `422 validation_error` on `/pull_request_url`. `client` and `client_session_id` go together, use only letters, digits and `._:-` (40 and 200 characters at most), and must not be empty; otherwise `422 validation_error`. `learnings` is allowed only on a successful execute report, counts at most 4,000 characters, and must not be blank after trimming; otherwise `422 validation_error` on `/learnings`.
- **Review rules.** You cannot review your own submission (`403 producer_cannot_review`). Reviews under the `human` policy belong to the owner. An agent that claims one gets `403 reviewer_policy`, and one that submits a decision gets `403 forbidden`. Never present yourself as the human.
- **Done means accepted.** A task is done when its work is accepted: after review, or at once when its policy is `none`. A successful report alone does not finish it.
- **New tasks.** A task you create stays `proposed` until the owner accepts it while the project's proposal gate is on.
- **Blocking.** You may block a task or epic with a reason when something outside your control stops progress. Blocking revokes its claims, yours included. Only the owner unblocks.

## Retries

- Create one idempotency key per intent and save it with your local state before you send the call. To retry, send the same request with the same key; the daemon returns the original result instead of acting twice, for up to 7 days. A new intent needs a new key. Reusing a key with a different body fails with `409 idempotency_conflict`. Reads can always be repeated.
- `unknown_outcome: true` means the call may have run. The CLI reports it as exit 6, with the flag in its stderr JSON under `--json`; MCP returns it in the tool error. Repeat the call with the same key. `unknown_outcome: false` on such an error means the call ran but its reply could not be read or saved: read the state again instead of retrying, unless what was lost is a lease (next point).
- A lease can be lost after its claim was granted: `task claim` says the lease file could not be saved, or the MCP server, which keeps leases in memory, restarted. Repeat the claim with the same arguments and idempotency key, with a new `--save-lease` path for the CLI; the daemon replays the original grant with its lease. If the CLI says the complete lease file was kept, use that file instead. If the claim has ended since, the replay still returns the grant, but the next renew or report fails with `409 lease_invalid`: claim the task again with a new key.
- A report rejected because the lease was lost records nothing, even if your work succeeded. Keep your output and claim the task again once it is listed.

## Planning early

A task can be offered for planning before the epics it depends on are done. Planning does not start execution or make the epic active. Once your plan is approved, execution still waits until every task and epic prerequisite is done.

## Writing the handoff

Your plan, `finding` and `handoff` documents are what the reviewer and the next session read. Write Markdown that covers:

- the objective, and the selected plan revision you followed
- what you did, with file, commit and PR links (also put them in `links`)
- the validation you ran and its results
- open issues and the next action

Do not paste full transcripts, and never include credentials. If your plan or work is rejected, the task goes back to planning or execution. Read the reason with `shepherd api listSubmissionReviews`, claim the task again and submit a revision. Earlier submissions stay readable. When a context has `truncated: true`, read each path in `continuation_paths`: they are REST list endpoints, and longer lists continue with `next_cursor`. Reviews continue through the submissions list; read each submission's review with `shepherd api listSubmissionReviews`.

## Running a memory task

When the project's `memory` setting is on, every epic carries a memory task of the built-in `memory` type. It runs last: it becomes eligible only once the epic's other required tasks are done, and a cancelled task still blocks until the owner waives it. Until then `work list` does not offer it and `task get` shows the `runs_last` reason; an epic whose only task is its memory task never offers it at all.

Its context holds what you need: `memory`, the current project memory (the latest revision of the project's memory document, empty when none exists yet), and `epic_learnings`, the accepted learnings of the epic's other tasks, with the learnings list endpoint named in `continuation_paths` when the budget cut them.

Write a full rewrite of the memory, not a story of what happened — History keeps that. Cover the decisions and why they were made, the conventions future work follows, the pitfalls taken from rejected and failed attempts, and the open follow-ups, in at most 65,536 characters of Markdown.

With no memory yet (`memory` is empty), create it with `shepherd api createDocument` using `owner_kind` `project`, `owner_id` the project id and `kind` `memory`. If that answers 409 `invalid_state`, another session created it first: find it with `shepherd api listDocuments --project-id P --kind memory` and append a revision instead. Otherwise append with `shepherd api createDocumentRevision`, sending `If-Match` set to the `number` of the revision your context carried — a document's revision always equals its latest revision number. On 412 `revision_conflict`, re-read the memory and rewrite on top of the newer revision.

`links` are absolute http(s) URLs; cite the epic's learnings endpoint at the daemon's address, for example `http://127.0.0.1:7437/api/v1/projects/P/epics/E/learnings`.

Report like any execution: cite a task-owned `handoff` revision that names the memory revision you wrote and what changed — the memory document itself is project-owned and cannot be the cited output. If the owner rejects the work, claim the task again and write a corrected revision on top.
