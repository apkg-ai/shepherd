# 024 — Runnable agent handoff guide

Status: complete — merged in [#124](https://github.com/apkg-ai/shepherd/pull/124) as `9ad40a7`. Requirements: API-01 CONTENT-01.

## Objective and prerequisites

Deliver runnable agent handoff guide. Required completed steps: [022](022-cli.md), [023](023-mcp.md)

Read [execution rules](README.md) first, then:

- [00-product-scope.md](../00-product-scope.md)
- [11-agent-guide.md](../11-agent-guide.md)
- [14-test-strategy.md](../14-test-strategy.md)

Starting state: prerequisite step completion checks pass and their handoff records describe the actual code. The schemas and transition tables in plan/ are authoritative, not old MVP docs. Any temporary interfaces below must be private to core and backed by tests; no unimplemented success endpoint may be exposed.

## Files and boundaries

- `docs/agent-guide.md`
- `scripts/v1-agent-handoff-e2e.sh`
- `tests/hurl/10-v1-agent-handoff.hurl`
- `tests/v1-agent-workflow.py`

Tests: `Adjacent component tests / resource HTTP tests named for the changed behavior; retain existing target names used by CI.`. Braces denote concrete sibling filenames, not optional modules. Update related module declarations/imports and only the documented dependency manifests. Never hand-edit generated files. Follow the final backend/frontend module map and retain existing primitives.

## Ordered implementation

1. Read the current scaffold and targeted tests. Identify the reusable plumbing and final modules owned by this step; do not restore removed MVP product behavior.
2. Promote plan/11-agent-guide.md and validated examples into stable docs/agent-guide.md while preserving user untracked files. Turn example operation sequences into live Hurl/CLI/MCP acceptance scenarios with captured IDs and revisions. Add `scripts/v1-agent-handoff-e2e.sh`: it starts the daemon with an isolated fresh data directory, bootstraps owner plus distinct planner/reviewer/executor credential files, runs `tests/hurl/10-v1-agent-handoff.hurl` and `tests/v1-agent-workflow.py` against that daemon, and always tears the process and data directory down. Explain polling/renewal, unknown response retry and handoff content.
3. Implement the negative scenarios below using public domain commands or live HTTP at the appropriate boundary. Include actor, resource revision and expected state in fixtures.
4. Run the checks, repair regressions caused by this change, and update the handoff record with exact results.

## Acceptance tests and expected results

Fresh independent agent can follow instructions without old conversation. All example operations exist. Planner/reviewer/executor use distinct credentials; guide never tells agent to impersonate owner or bypass human gates.

The wrapper proves both live workflows against one freshly bootstrapped daemon and leaves no daemon or data directory behind on success or failure.

For each sentence above create a named regression test with setup → action → expected status/error → persisted state checks. Mutation failures must leave resource revision/history unchanged except an independently committed prior command. Use file-backed SQLite and independent pools for concurrency, controllable clock for TTL; do not test only a mocked helper that mirrors implementation. For UI, cover loading/empty/error plus keyboard interaction for new controls, using MSW for component tests and real server for critical E2E.

## Excluded work

Do not implement subsequent steps or change confirmed product decisions. No external-agent spawning, recursive hierarchy, cross-goal dependency, server-wide auth bypass or MVP data converter. Only add dependencies pinned in [dependency choices](../dependencies.md). Never reset or delete the user's existing database to make tests pass.

## Verification

```sh
# Repository root.
python3 plan/validate.py
node plan/validate-contracts.cjs
scripts/v1-agent-handoff-e2e.sh
```

Run Rust commands from core/, not the repository root. Keep the minimal scaffold contract until step 015 wires the complete v1 REST surface; never expose successful placeholder operations. Run scripts/regen-generated.sh only when the owning contract step requires generated application files, knowing it formats Rust. For UI generation run npm run generate:api --prefix ui before typecheck when the contract changed. Hurl/Playwright need a fresh isolated database and their installed tools; use existing scripts rather than a personal running daemon.

Expected: zero exit status, all named acceptance cases pass, no changes outside this step's scope. These are future implementation checks, not claims that tests ran during document creation.

## Completion checklist

- [x] Referenced requirements and every acceptance sentence implemented.
- [x] Schemas, permissions, transitions and clients remain consistent.
- [x] Success and rejection behavior verified at the public boundary.
- [x] Required commands pass; material environmental limitation recorded accurately.
- [x] Temporary code and next-step dependencies documented.
- [x] Handoff below completed; next eligible step linked.

## Implementation handoff record

Branch `v1/024-agent-guide`: `08108c0` (guide and README/plan pointers), `3af0908` (live proof), `71ea606` (CI), `c1b6be3` (this record), `af8bd80` (PR number), then the fixes for CodeRabbit's review of #124 with this update.

Delivered:

- `docs/agent-guide.md` (83 lines): setup, the work loop with CLI and MCP names side by side, a CLI planning session, reviewing, the rules the server enforces with their error codes, retries, early planning and handoff content. The README's work-loop passages now link to it, and its stale "Current state" line is corrected.
- `tests/hurl/10-v1-agent-handoff.hurl`: 68 requests with owner, planner, reviewer and executor tokens. Named scenarios: `distinct_agent_identities`, `agent_cannot_issue_credentials`, `agent_task_stays_proposed`, `early_plan_not_execute`, `stale_revision_claim`, `plan_report_needs_selected_plan`, `retry_same_key_replays`, `same_key_changed_body`, `report_after_lease_end`, `producer_cannot_review_own_plan`, `failed_report_needs_reason`, `execute_report_needs_output`, `blocking_revokes_lease`, `agent_cannot_unblock`, `agent_cannot_approve_human_review`. All 13 rejections assert their status and Problem code. Each of the 12 task-level ones is followed by a read showing the task's revision unchanged, or, for the two report retries, its session count still 1. The three refused reports are also followed by a read showing that no session was recorded.
- `tests/v1-agent-workflow.ts` with `tests/lib/{guide-claims,mcp-stdio}.ts`: `guide_names_exist` (every `shepherd_*` tool in the guide is in the real `tools/list`; every `shepherd …` command answers `--help` and takes every flag the guide gives it), `guide_errors_asserted` (every "NNN code" in the guide is asserted by one Hurl entry), `mcp_refuses_owner_token` (exit 3, empty stdout), `cli_lease_recovered_by_replay` (the same `task claim` and key into a new lease file returns the same claim, whose lease the rest of the session uses), `mcp_restart_reattaches_lease` (a new adapter re-attaches an active claim's lease; for an ended claim the replay returns the grant and renewal fails with `lease_invalid`), and `guide_loop_planner_reviewer_executor`. That last check runs the planning handoff from `plan/examples/planning-handoff.md`: the planner uses the guide's CLI commands, the reviewer its "Reviewing" commands and the executor the MCP tools. It checks the task phase at each step, the epic staying open during planning, the planner's own review claim refused, and the executor's claim context still pinning the approved plan after a newer unselected note. The owner's approval leaves the task done/complete.
- `scripts/v1-agent-handoff-e2e.sh`: builds the server, CLI and adapter, starts a daemon on a fresh `mktemp` data directory, issues the three agent tokens with `shepherd api createAgent --output`, passes tokens to Hurl through a 0600 variables file (never argv), runs both suites, and removes the daemon and both directories on every exit. The daemon log is printed only on failure.
- CI: the `core-test-hurl` job sets up Node from `.nvmrc`, runs the wrapper, then fails if a `shepherd-handoff.*` directory or a `shepherd-server`/`shepherd-mcp` process is left.

Deviations:

- The workflow is TypeScript (`tests/v1-agent-workflow.ts`), not `tests/v1-agent-workflow.py`, following the repository's TypeScript-only rule; decided with the owner. The root `tsconfig.json` includes `tests/**/*.ts` and allows `.ts` imports, so `node --run typecheck` covers it. `plan/examples/workflow.py` is removed and its references point at the TS file.
- `scripts/hurl-e2e.sh` skips `10-v1-agent-handoff.hurl`, which needs agent tokens only the wrapper issues.
- The reviewer runs through the CLI and the executor through MCP, so the guide's CLI review command runs live; MCP review is already covered by `core/shepherd-mcp/tests/workflow.rs`.
- plan/11 and `plan/examples/execution-and-review.md` give one refusal for an agent reviewing human-policy work. The code has two, and the guide states both: claiming that review is `403 reviewer_policy` (eligibility gate), deciding it is `403 forbidden` (capability check). An agent review also needs `claim_id` in the body; `--lease-file` only sets the lease header.

Commands and results (repository root):

- `scripts/v1-agent-handoff-e2e.sh`: exit 0; Hurl 68 requests pass; the six TS checks print `ok`. Hurl 8.1.0 x86_64 was downloaded for this run; its sha256 `b497e7ab…71da4ca` matches GitHub's published digest.
- Failure path: five mutations (an unknown flag, an unknown subcommand and an unknown MCP tool in the guide, an error code no Hurl entry asserts, a broken Hurl assertion) each exit non-zero (1, 1, 1, 1, 4) with a message naming the cause, and leave no `shepherd-handoff.*` directory, no `shepherd-server` and no new `shepherd-mcp` process.
- Review fixes: with a fake `mktemp` that fails on its second call, the wrapper exits 1 and leaves no directory. `McpSession.start` against a stand-in adapter that never answers rejects after 30 s and leaves no process. The new session-count assertion, changed to expect 1, fails with `actual: integer <0>`.
- The CI step replicated under `bash -e`: the wrapper and the directory check pass. The process check flagged a `shepherd-mcp` started on 2026-11-30 by an earlier worktree's `owner_token_is_refused_at_startup` test, not by this step; PID lists taken before and after each run show the wrapper adds none.
- `scripts/hurl-e2e.sh`: exit 0, 5 passed, 0 failed.
- `node --run typecheck`: exit 0.
- `shellcheck scripts/*.sh` with the pinned 0.12.0 (x86_64, sha256 `28827970…b9dc754`, matches GitHub's digest): exit 0.
- `python3 plan/validate.py` and `node plan/validate-contracts.cjs`: PASS. `scripts/check-v1-contracts.sh`: PASS, with openapi-to-rust 0.26.0 installed into a scratch root because the machine's copy is 0.17.0.
- Semgrep 1.189.0 (the amd64 image, `sha256:2408c330…`; CI pins the arm64 digest) with CI's configs and exclusions on the changed files: 0 findings.

Limitations: Hurl's jsonpath returns a single filter match as a bare value, so list membership is asserted with `[?(@.id == …)].id == …` and absence with `not exists`. The guide check validates command and flag names, not argument values.

Next eligible step: [025](025-diagnostics.md) (#78), the only remaining step whose prerequisites are done; [027](027-acceptance-and-performance.md) now waits only on [026](026-release-packaging.md).
