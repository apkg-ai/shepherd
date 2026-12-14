# 027 — Cross-interface and performance acceptance

Status: complete — merged in [#131](https://github.com/apkg-ai/shepherd/pull/131) as `28735ca`; its [Performance run 49243851957](https://github.com/apkg-ai/shepherd/actions/runs/49243851957) proves the performance budget. Requirements: API-01 OPS-01 DATA-01.

## Objective and prerequisites

Deliver cross-interface and performance acceptance. Required completed steps: [024](024-agent-guide.md), [026](026-release-packaging.md)

Read [execution rules](README.md) first, then:

- [14-test-strategy.md](../14-test-strategy.md)
- [examples/planning-handoff.md](../examples/planning-handoff.md)
- [examples/failures-and-recovery.md](../examples/failures-and-recovery.md)

Starting state: prerequisite step completion checks pass and their handoff records describe the actual code. The schemas and transition tables in plan/ are authoritative, not old MVP docs. Any temporary interfaces below must be private to core and backed by tests; no unimplemented success endpoint may be exposed.

## Files and boundaries

- `core/shepherd-core/tests/v1_acceptance.rs`
- `core/shepherd-server/tests/v1_acceptance.rs`
- `ui/e2e/v1-acceptance.spec.ts`
- `scripts/performance-v1.sh`

Tests: `Adjacent component tests / resource HTTP tests named for the changed behavior; retain existing target names used by CI.`. Braces denote concrete sibling filenames, not optional modules. Update related module declarations/imports and only the documented dependency manifests. Never hand-edit generated files. Follow the final backend/frontend module map and retain existing primitives.

## Ordered implementation

1. Read the current scaffold and targeted tests. Identify the reusable plumbing and final modules owned by this step; do not restore removed MVP product behavior.
2. Implement complete acceptance matrix and synthetic load fixture. Run representative Space Game through all clients; inject failures/races and validate progress/review history. Measure documented workloads on recorded runner, save timing results, and fix correctness/performance regressions before release.
3. Implement the negative scenarios below using public domain commands or live HTTP at the appropriate boundary. Include actor, resource revision and expected state in fixtures.
4. Run the checks, repair regressions caused by this change, and update the handoff record with exact results.

## Acceptance tests and expected results

Every requirement has passing test ID; p95 read/work budget and graph timing reported honestly. Ten concurrent agents preserve claim/review invariants. Backup/restore and reconnect scenarios pass. Existing required coverage gates remain satisfied.

For each sentence above create a named regression test with setup → action → expected status/error → persisted state checks. Mutation failures must leave resource revision/history unchanged except an independently committed prior command. Use file-backed SQLite and independent pools for concurrency, controllable clock for TTL; do not test only a mocked helper that mirrors implementation. For UI, cover loading/empty/error plus keyboard interaction for new controls, using MSW for component tests and real server for critical E2E.

## Excluded work

Do not implement subsequent steps or change confirmed product decisions. No external-agent spawning, recursive hierarchy, cross-goal dependency, server-wide auth bypass or MVP data converter. Only add dependencies pinned in [dependency choices](../dependencies.md). Never reset or delete the user's existing database to make tests pass.

## Verification

```sh
# Repository root; activate Node 26 from .nvmrc before npm commands.
python3 plan/validate.py
# core/ (for new Rust behavior)
cargo fmt --check
cargo test --workspace
cargo clippy --all-targets -- -D warnings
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

Branch `v1/027-acceptance-and-performance`, one commit per verified task (`git log main..`).

Decisions with the owner: the performance budget is enforced by `performance.yaml` on `ubuntu-24.04-arm`, on demand and on pull requests touching what it measures, not on every PR; one PR for the step.

Files:

- `core/shepherd-core/tests/v1_acceptance/`: generated command sequences, the soak and the A04 race. The plan names `v1_acceptance.rs`; it is a directory target with the same target name.
- `core/shepherd-server/tests/v1_acceptance/`: the security sweep, agent races and recovery against the built daemon.
- `core/shepherd-server/src/testing/parity.rs` (test-support only) and `core/shepherd-{cli,mcp}/tests/parity.rs`.
- `ui/e2e/v1-acceptance.spec.ts`.
- `scripts/performance-v1.sh`, `tests/performance-v1.ts`, `tests/lib/perf-{http,seed,report}.ts`, and `ui/e2e/graph-scale.spec.ts`, which now writes its runs to `$SHEPHERD_PERF_OUT`.
- `.github/workflows/performance.yaml` and `.github/actions/setup-playwright`, which `test-e2e` now uses too.
- `core/shepherd-server/src/logging/queue.rs`, with `tests/log_stream.rs` and a queue test in `tests/logging.rs`.

Product fixes found by these tests:

- The reviewer-policy refusal repeated itself ("…review policy: caller does not match the review policy"); its reason now names the reviewer the submission needs.
- At 320 px the goal graph's bordered canvas was 2 px wider than the viewport; it is now `border-box`.
- The daemon wrote each log line to stderr while holding the logger's lock, so a parent that piped stderr and never read it froze every request, `/health` included, once the pipe filled. Lines now go through a bounded queue to a writer thread; past 1,024 waiting lines new ones are dropped and counted, a `WARN` line reports the count once the stream is read again, and exit waits at most 1 s for the queue. That second comes out of the database close, now 4 s, so a stop still ends within 15 s; a compile-time assertion keeps the three windows at 15 s. `a_daemon_whose_stderr_nobody_reads_keeps_answering` sends 4,000 requests with stderr unread and accounts for every line as written or dropped; with the old logger it fails within 5 s.

| Acceptance sentence | Check |
|---|---|
| Every requirement has a passing test ID | The scenario matrix below; every requirement in plan/00 appears in at least one row |
| p95 read/work budget and graph timing reported honestly | `scripts/performance-v1.sh`: local numbers below; the reference runner is `performance.yaml` |
| Ten concurrent agents preserve claim/review invariants | A08 row; the performance load (10 agents, 20 projects) then the SQL invariants on the stopped database |
| Backup/restore and reconnect scenarios pass | A15 and A19 rows |
| Existing required coverage gates remain satisfied | Coverage results below |

Generated sequences (`generated_command_sequences_keep_every_invariant`): 8 seeds × 200 steps over every task, epic, dependency, claim, document, report, review and withdrawal command. Every refusal leaves `table_contents` byte-identical; a same-key replay returns the same result and adds nothing; the invariants hold after each commit: owner chain, scope, acyclicity, one active claim, phase-matched claims, `listWork` soundness, terminal work never reopens, accepted plans cite the selected revision, revisions immutable, `attempt_count` equals execute reports, no agent self-review, epic completion. Removing the `attempt_count` increment from failed execute reports fails it at seed 0xacce0003, step 81; letting `completeEpic` accept an epic with an unfinished required task fails it at seed 0xacce0001, step 102.

Cross-adapter parity: one table in `testing::parity` (stale revision, wrong actor, human-only review, missing resource, self-review, revoked token, expired lease) goes to REST over a raw socket and through each adapter. The CLI's stderr Problem and the MCP `isError` Problem equal the daemon's Problem except `request_id`, the CLI exits with the plan/09 code, and the history and claims are unchanged. Narrowing the CLI's `409 | 412 => 5` to `412` fails the lease row.

| Scenario | Requirements | Tests (crate under `core/` unless noted) |
|---|---|---|
| A01 | HIER-01 HIER-02 | `owner_creates_project_and_two_goals`, `empty_goal_reports_zero_counts_and_not_completed`, `cross_project_goal_get_returns_not_found` (shepherd-core `v1_projects_and_goals`); `task_without_epic_fails`, `create_epic_with_goal_from_wrong_project`, `wrong_project_epic_fails` (`v1_epics_and_tasks`); `unknown_and_malformed_route_ids_are_404_and_422` (shepherd-server `rest_hierarchy`); owner-chain invariants after every generated command (`v1_acceptance`) |
| A02 | DEP-01 | `valid_branch_and_join_passes`, `cross_epic_task_link_is_scope_mismatch`, `cross_goal_epic_link_is_scope_mismatch`, `cycle_race_yields_at_most_one_accepted_edge` (`v1_dependencies_and_eligibility`); `dependency_cycle_is_409_and_leaves_state_unchanged` (`rest_workflow`); scope and acyclicity invariants over generated dependency edits (`v1_acceptance`) |
| A03 | FLOW-01 FLOW-02 | `early_planning_ignores_dependency_waits_but_not_proposal_or_manual_blocks`, `candidate_waits_until_every_prerequisite_done` (`v1_dependencies_and_eligibility`); `planning_claim_while_upstream_epic_waits_succeeds_execute_fails` (`v1_phase_claims`); every task `listWork` offers passes every gate when read directly (`v1_acceptance`); the Space Game journey (`ui/e2e/v1-acceptance.spec.ts`) |
| A04 | FLOW-03 | `completing_last_required_task_completes_epic_and_unlocks_successors_in_one_transaction`, `proposed_epic_does_not_auto_complete`, `blocked_epic_does_not_auto_complete_until_unblocked`, `cancel_vs_complete_race_yields_single_winner`, `creating_task_under_completed_epic_is_terminal` (`v1_completion_and_blocking`); `races::a_task_created_while_its_epic_completes_either_keeps_it_open_or_is_refused` (`v1_acceptance`) |
| A05 | FLOW-03 | `cancelled_task_blocks_completion_until_waived`, `waiver_does_not_satisfy_task_dependency`, `empty_epic_requires_owner_complete`, `all_waived_epic_requires_owner_complete`, `counts_still_include_archived_work` (`v1_completion_and_blocking`); epic-completion invariant over generated cancel/waive/archive/complete (`v1_acceptance`) |
| A06 | AUTH-01 | `agent_cannot_forge_owner_role_in_body`, `agent_cannot_weaken_review_policies_via_registry` (`v1_identity_and_permissions`); `update_task_agent_cannot_lower_policy` (`v1_epics_and_tasks`); `agent_token_cannot_approve_human_gate` (`v1_reviews`); `security::agents_are_refused_every_owner_only_operation_the_owner_may_perform` (shepherd-server `v1_acceptance`: every owner-only operation, tables unchanged) |
| A07 | AUTH-01 | `security::every_operation_but_login_and_health_needs_a_credential`, `security::a_revoked_agent_is_refused_by_every_operation`, `security::cookie_mutations_need_an_allowed_origin_and_the_exact_csrf_token`, `security::a_foreign_origin_is_refused_even_with_the_owner_bearer`, `security::every_route_refuses_a_host_outside_the_allowlist` (shepherd-server `v1_acceptance`); `full_lifecycle_login_issue_restrict_revoke_logout`, `csrf_token_required_and_exact` (`identity_http`) |
| A08 | CLAIM-01 | `ten_simultaneous_claims_yield_one_active_winner` (`v1_phase_claims`); `agents::ten_agents_racing_for_one_task_and_then_its_review_win_once_each_time`, `agents::ten_agents_working_thirty_tasks_finish_each_once_with_independent_reviews` (shepherd-server `v1_acceptance`); `soak::ten_agents_on_independent_pools_finish_every_task_once_through_expiry` (`v1_acceptance`) |
| A09 | CLAIM-01 | `renew_at_exact_expiry_fails` (`v1_phase_claims`); `expired_claim_report_fails_with_lease_invalid`, `revoked_claim_report_fails_with_lease_invalid` (`v1_reports_and_retries`); `block_and_cancel_revoke_seeded_active_claims` (`v1_completion_and_blocking`); `a_command_judges_expiry_when_it_runs_not_when_it_was_sent` (`v1_claim_expiry`); generated sequences advance the clock past leases and sweep (`v1_acceptance`) |
| A10 | DATA-01 | `same_key_successful_retry_returns_original_session`, `different_payload_on_same_key_returns_idempotency_conflict` (`v1_reports_and_retries`); `same_key_report_claim_replay_yields_single_session` (shepherd-client `contract`); a same-key replay of a committed generated command adds no row (`v1_acceptance`) |
| A11 | DATA-01 | `failure_after_{lease_close,session_insert,task_update,event_insert}_rolls_back_everything` (`v1_reports_and_retries`); `killed_after_*` (`v1_crash_recovery`); `recovery::a_kill_during_reports_leaves_each_whole_or_absent_and_retries_apply_once` (shepherd-server `v1_acceptance`) |
| A12 | CONTENT-01 REVIEW-02 | `accepted_plan_revision_remains_readable`, `changing_selected_plan_clears_approval`, `stale_append_returns_revision_conflict` (`v1_documents_and_submissions`); revision bodies never change across generated sequences (`v1_acceptance`) |
| A13 | REVIEW-01 REVIEW-02 | `successful_plan_report_with_{human,none}_policy_*`, `successful_execute_report_with_{human,none}_policy_*` (`v1_reports_and_retries`); `approved_plan_moves_to_execution_and_pins_acceptance`, `rejected_plan_returns_planning_and_clears_selection_and_acceptance`, `rejected_work_returns_execution_with_plan_retained`, `withdrawn_plan_returns_planning_with_selection_retained`, `none_policy_accepts_submission_without_fake_review`, `producer_cannot_agent_review_own_output_using_another_session`, `expired_review_claim_fails_late_decision_and_frees_the_queue` (`v1_reviews`); random human/agent/none policies per project and task (`v1_acceptance`) |
| A14 | CONTENT-01 | `context_assembly::context_returns_pinned_accepted_plan_not_latest_revision`, `context_assembly::context_truncates_documents_with_exact_continuation_paths` (`v1_context_and_history`); `tests/v1-agent-workflow.ts` (`scripts/v1-agent-handoff-e2e.sh`) |
| A15 | DATA-01 | `sse_cursor_ahead_cursor_expired_and_backlog_limit_emit_resync_and_close`, `sse_lagging_client_disconnects_after_256_notifications` (`sse`); `recovery::a_full_restore_keeps_credentials_and_streams_ask_clients_to_resync` (shepherd-server `v1_acceptance`); `ui/e2e/live.spec.ts` "after a dropped connection each page catches up from its last event and keeps an unsaved draft" |
| A16 | UI-01 | `ui/e2e/v1-acceptance.spec.ts` at 1280 and 320 px (two goals, branches and a join, keyboard-only approvals, live counts and eligibility, no horizontal scroll, no console errors); `graph.spec.ts` keyboard node selection; `a11y.spec.ts` |
| A17 | UI-01 CONTENT-01 | `documents.spec.ts` "concurrent revision keeps the draft and adds no revision" and "unsafe markdown neither executes nor loads remote images"; `session.spec.ts` "an ended session asks to sign in over the page and keeps the draft" |
| A18 | API-01 | `every_refusal_matches_rest_with_its_exit_code`, `an_expired_lease_is_refused_as_rest_refuses_it` (shepherd-cli `parity`); `every_refusal_matches_rest`, `an_expired_lease_is_refused_as_rest_refuses_it` (shepherd-mcp `parity`); `tools_are_the_adapter_map_mcp_entries`, `stdout_carries_only_json_rpc_frames` (shepherd-mcp); `parity::api_subcommands_are_the_served_operations` (shepherd-cli `catalog`) |
| A19 | OPS-01 DATA-01 | `export::export_reads_one_snapshot_while_commands_write`, `import_invalid::invalid_imports_are_rejected_and_create_nothing`, `import_transform::imported_actors_are_revoked_and_cannot_authenticate_or_claim` (`v1_export_import`); `restore_preserves_completed_state_and_credentials` (`v1_portability`); `recovery::a_full_restore_keeps_credentials_and_streams_ask_clients_to_resync` |
| A20 | OPS-01 | `sigterm_drains_the_in_flight_command_and_releases_the_lock`, `missing_owner_token_fails_loud_and_reissue_recovers`, `second_daemon_is_refused_by_the_advisory_lock` (`boot`); `doctor_fails_with_the_broken_row_and_what_to_do` (`doctor`); `recovery::a_kill_during_reports_leaves_each_whole_or_absent_and_retries_apply_once` |
| A21 | OPS-01 | [Release run 49134012556](https://github.com/apkg-ai/shepherd/actions/runs/49134012556) (step 026) |
| A22 | OPS-01 | `scripts/performance-v1.sh` (`tests/performance-v1.ts`, `ui/e2e/graph-scale.spec.ts`); [Performance run 49243851957](https://github.com/apkg-ai/shepherd/actions/runs/49243851957) |

Local results (Debian 13 x86_64, i7-7700K 8 CPUs, 62.5 GiB, NVMe; Node 26.13.0, Rust 1.100.1):

- `core/`: `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` pass. `cargo test --workspace` passes 1,113 tests in 68 suites, 0 failed; each new target runs its tests (core `v1_acceptance` 3, server `v1_acceptance` 11, CLI and MCP `parity` 2 each). Repeated runs of the server agent tests (5×), the kill-recovery test (5×), the core target (3×), the race (3×, both orders observed every time) and the log tests (3×) passed.
- Coverage, as CI computes it with cargo-llvm-cov 0.9.4 and `scripts/coverage-report.ts --check`: core 96.9% unit, 94.3% integration, 95.9% union; UI 96.3% unit, 80.6% E2E, 95.7% union. All thresholds are met.
- `ui/`: `node --run lint`, `fmt:check` and `typecheck` pass, and `test:unit:cov` passes 699 tests in 68 files. `scripts/playwright-e2e.sh` with `E2E_COVERAGE=1` passes 66 tests and skips 1, the opt-in maximum graph.
- `scripts/hurl-e2e.sh` (Hurl 8.1.0) passes 5 files, 0 failed. `scripts/v1-agent-handoff-e2e.sh` and `scripts/smoke.sh` pass.
- ShellCheck 0.12.0 on `scripts/*.sh`, the root `tsc --noEmit` and `python3 plan/validate.py` pass. Semgrep 1.189.0 with the CI rule sets reports 0 findings on 584 files.

Performance, local and not the reference runner (`scripts/performance-v1.sh`, release build, commit `a6a6bde`):

- Seeding took 13.1 s over REST, the export 0.2 s, and each of the 19 imports 0.49–0.65 s.
- Load ran 33 s: 1,109 rounds, 1,660 claims won, 92 lost races, 1,072 reports and 588 independent reviews.

| Operation | Measured | p50 ms | p95 ms | p99 ms | Max ms |
|---|---|---|---|---|---|
| listWork (execute and review) | 2,118 | 11.9 | 25.4 | 29.5 | 61.1 |
| listTasks pages | 1,009 | 9.1 | 17.7 | 21.5 | 57.1 |
| listHistory pages | 1,009 | 5.7 | 13 | 17.2 | 23.9 |

- Graph of 2,000 nodes and 4,000 edges in Chromium, 3 runs: interactive (the first node's panel focused after Enter) 1,066–1,112 ms after navigation, first content 281–292 ms, longest main-thread task 61–63 ms. The gate is interactive < 2 s and every main-thread task < 200 ms.
- SIGTERM exited 0 and `doctor --json` passed. The invariant SQL over 42,000 tasks found 0 violations in all 8 rules. The daemon log has 20,253 lines and none dropped.
- Before the log queue (commit `4b6c518`), the same run measured listWork p95 54.6 ms, listTasks 36.9 ms and listHistory 27.5 ms.
- With `SHEPHERD_PERF_BUDGET_MS=1` the script exits non-zero and names each operation over budget.

Performance, reference runner: [run 49243851957](https://github.com/apkg-ai/shepherd/actions/runs/49243851957) on `ubuntu-24.04-arm` (4 CPUs, 15.6 GiB, Linux 7.0 arm64; Node 26.14.0, Rust 1.100.1), on the PR's merge commit `8223204` with head `26e828a`. Every step passed: api, graph, shutdown, doctor and invariants all exited 0.

- Seeding took 14.4 s over REST, the export 0.08 s, and each of the 19 imports 0.79–0.83 s.
- Load: 1,109 rounds, 1,683 claims won, 62 lost races, 1,095 reports and 588 independent reviews.

| Operation | Measured | p50 ms | p95 ms | p99 ms | Max ms |
|---|---|---|---|---|---|
| listWork (execute and review) | 2,118 | 11.9 | 21.2 | 25.8 | 82.1 |
| listTasks pages | 1,009 | 9.8 | 16.8 | 18.5 | 24.3 |
| listHistory pages | 1,009 | 7 | 13.8 | 16.1 | 127.7 |

- Graph, 3 runs: interactive 1,369–1,422 ms after navigation, first content 317–352 ms, longest main-thread task 87–127 ms.
- The invariant SQL found 0 violations in all 8 rules. The daemon wrote 20,318 JSON log lines and none were dropped.
- The virtual machine reports no CPU model and a rotational `sda` disk.

Next eligible step: [028](028-release-docs.md) ([#79](https://github.com/apkg-ai/shepherd/issues/79)) Documentation and release readiness.
