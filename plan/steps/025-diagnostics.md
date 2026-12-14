# 025 — Integrity diagnostics and graceful shutdown

Status: complete — merged in [#125](https://github.com/apkg-ai/shepherd/pull/125) as `9638ebe`. Requirements: OPS-01.

## Objective and prerequisites

Deliver integrity diagnostics and graceful shutdown. Required completed steps: [015](015-rest-integration.md), [014](014-portability.md)

Read [execution rules](README.md) first, then:

- [03-domain-model.md](../03-domain-model.md)
- [04-workflow-state-machines.md](../04-workflow-state-machines.md)
- [05-backend.md](../05-backend.md)
- [07-rest-contract.md](../07-rest-contract.md)
- [12-security-and-local-identity.md](../12-security-and-local-identity.md)

Starting state: prerequisite step completion checks pass and their handoff records describe the actual code. The schemas and transition tables in plan/ are authoritative, not old MVP docs. Any temporary interfaces below must be private to core and backed by tests; no unimplemented success endpoint may be exposed.

## Files and boundaries

- `core/shepherd-server/src/{diagnostics,logging,main}.rs`
- `core/shepherd-core/src/storage/connect.rs`

Tests: `Adjacent component tests / resource HTTP tests named for the changed behavior; retain existing target names used by CI.`. Braces denote concrete sibling filenames, not optional modules. Update related module declarations/imports and only the documented dependency manifests. Never hand-edit generated files. Follow the final backend/frontend module map and retain existing primitives.

## Ordered implementation

1. Read the current scaffold and targeted tests. Identify the reusable plumbing and final modules owned by this step; do not restore removed MVP product behavior.
2. Add structured tracing subscriber/log redaction, request IDs, schema/integrity checks, health fail behavior, doctor command and signal shutdown. Exercise storage_busy response and sweeper failures. Keep diagnostic-only mode on corruption/key mismatch; no silent repair.
3. Implement the negative scenarios below using public domain commands or live HTTP at the appropriate boundary. Include actor, resource revision and expected state in fixtures.
4. Run the checks, repair regressions caused by this change, and update the handoff record with exact results.

## Acceptance tests and expected results

Kill process at report failpoints then restart: DB valid with all-or-nothing result. Graceful stop releases lock and finishes/rolls back transactions. Logs contain request IDs and no secrets/content. doctor reports actionable resource IDs.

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

Branch `v1-025-diagnostics`: `313a078` (bounded stop, stalled streams), `7d4da75` (health 503), `11e7f55` (request codes and storage causes in logs), `93834c7` (integrity findings by resource id, replay-key check), `c7543ab` (`doctor`), `7c2b112` (docs and this record), `248b33f` (CI: the crash tests' data directory was dropped early), `beddeab` (core) and `a719d7b` (server) for CodeRabbit's review of #125 and the pre-push review, `78310c2` (its follow-up), then this update.

Defects found in review and fixed:

- SIGTERM could hang forever holding `daemon.lock`: the pool close waited on connections that spawned axum tasks still held. Stop is now staged (draining, stopped, forced): 10 s for in-flight requests, then at most 5 s to close the pool; a second signal skips the wait.
- A client that stopped reading an export or import response pinned a pooled read transaction and the WAL. The body now ends with an error, never a clean truncated end, after 30 s without progress or when the drain ends.
- `/health` answered 200 `{status: fail}` in diagnostic mode, so `curl -f` probes passed. It now answers 503 `integrity_failure`, or 503 `storage_busy` when the database stops answering.
- A timed-out pool answered 500 instead of the retryable 503 `storage_busy`.
- Storage 5xx left no trace and the request line had no result code. Each request line now carries `code` and, for storage errors, a sanitized `cause`: SQLite code and message, I/O kind, or a fixed label for decode errors, which can quote stored values.
- A log line was a dozen `write(2)` calls; it is now one.
- A replay key that could not open the stored replies made every replay and CSRF check fail with 500. It now puts the daemon in diagnostic mode.
- Integrity failures named at most five foreign-key violations as table rowids. Findings now carry the resource id, the column and an action. The domain checks add the command-lock row, a single schema-version row and acyclic task and epic dependencies.
- `find_cycle` named a different edge on each run (map order); it is now deterministic.

Acceptance tests:

- Kill at report failpoints, `shepherd-core/tests/v1_crash_recovery.rs`. A child process pauses at a test-only failpoint and is SIGKILLed. `killed_after_{lease_close,session_insert,task_update,event_insert}_restarts_with_no_report`: the lock is free, doctor passes on the WAL left behind and lists the claim as past its lease a day later, and the claim, sessions, task revision, events and stored reply for the key are all unchanged. The same-key retry then succeeds once. `killed_after_commit_restarts_with_the_whole_report`: the whole report is present, and the same-key retry replays the stored session.
- Graceful stop. Finishing is `sigterm_drains_the_in_flight_command_and_releases_the_lock` (boot.rs). Rolling back is `sigterm_rolls_back_a_command_stuck_past_the_drain` (`tests/shutdown.rs`, child process): clean exit, lock free, task revision and sessions unchanged, and the same-key retry returns 201. `the_end_of_the_drain_aborts_an_unread_export_and_frees_its_snapshot` and `a_stalled_export_is_abandoned_and_frees_its_snapshot` check that `wal_checkpoint(TRUNCATE)` is busy while the export is pinned and not after, and that the body ends in an error. `a_second_sigterm_stops_at_once_and_commits_nothing` (boot.rs).
- Logs, `each_line_names_its_request_and_problem_but_never_a_lease_or_stored_value` (`tests/logging.rs`): an agent token, a lease, a report summary canary, a 409 `lease_invalid`, and a corrupt stored setting read back as 503 with the cause "corrupt stored value". No token, lease or canary appears, and there is one line per request id. Also `each_event_reaches_the_stream_in_one_write`.
- Doctor, `storage/maintenance/doctor/tests.rs` (8) and `shepherd-server/tests/doctor.rs` (3):
  - a healthy install passes, with the database bytes and directory unchanged apart from the lock;
  - a goal with a missing project is reported as `goals goal-7 project_id` with the restore action, in text and `--json`;
  - a loose, mismatched or missing replay key, and a foreign owner token, are each named, and the token never appears in the output;
  - a pending restore is reported and left in place;
  - doctor is refused while the daemon runs;
  - a missing directory or database is reported and not created;
  - exit codes are 0 and 1.
- Also: `a_locked_database_answers_storage_busy_and_the_same_key_retry_succeeds` and `a_failing_sweep_is_logged_and_retried_until_it_succeeds` (`tests/storage_failures.rs`), `a_mismatched_replay_key_enters_diagnostic_only_mode` (boot.rs), `health_fails_once_the_database_stops_answering` (`tests/api.rs`).

Mutation checks, each restored afterwards:

| Mutation | Failed test |
|---|---|
| unbounded pool close | rollback test |
| no stall or stop in the stream writer | both export tests |
| `Corrupt` logged via `to_string` | log test leaks the canary |
| `writeln!` logger | 4 writes for 2 events |
| doctor always opening `immutable` | after-commit crash test (it skips the WAL) |
| map-order `find_cycle` | determinism test |

Review fixes (CodeRabbit on #125), each with a test that fails on the previous code:

- Doctor reads in sections: a section that fails, other than on a busy database, becomes a finding, and table reads stop after page damage (`damaged_pages_still_get_a_report`; before, a malformed page discarded the whole report).
- Expired claims take `project_id` from `tasks`, so a database awaiting migrations gets its report (`a_database_awaiting_migrations_still_gets_its_report`; before, "no such column").
- An owner token that is not text, or a replay key that cannot be read, is a finding (`an_owner_token_that_is_not_text_is_reported_as_a_finding`, `replay_key_problems_are_each_named`).
- A missing baseline table is a finding, so startup enters diagnostic mode instead of failing on "no such table" (`a_missing_table_is_a_finding_and_fails_the_startup_check`).
- A stored reply whose actor or key is not a UUID is reported as that row, not as a wrong replay key (`a_malformed_stored_reply_is_not_blamed_on_the_key`).
- A streamed body ends cleanly only after the writer's abort side settles, closing a race where an abort was lost between two polls (`the_end_of_the_chunks_waits_for_the_abort_side`).
- A failed health ping logs its sanitized cause (`health_fails_once_the_database_stops_answering`).
- The shutdown test's child is killed and reaped on any panic; a forced timeout left no process.

Pre-push review of those fixes, same rule:

- Startup checks the replay key before migrating, so a wrong key leaves the database as its release left it (`a_mismatched_replay_key_is_refused_before_any_migration`; before, all 10 migrations ran first).
- `serve_until_stopped` owns `daemon.lock`: released once the store closes, held until exit when open work was abandoned, so no restore or second daemon opens the database under a live writer (`a_clean_stop_releases_the_lock_when_it_returns`, and `shutdown_child` asserts the lock is still held).
- With unreadable tables, doctor still checks the credential files: replay-key presence, mode and length, owner-token mode and encoding (`damaged_pages_still_get_a_report`, `unreadable_credential_rows_leave_the_token_file_and_the_key_checked`).
- Owner-token and replay-key checks are separate doctor sections, so one that cannot be read keeps the other's finding (CodeRabbit's follow-up: `a_failed_replay_check_keeps_the_owner_token_finding`; before, a missing `idempotency` table discarded a token mismatch).

Commands and results (`core/` unless noted):

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace --doc`: exit 0.
- `cargo test --workspace`: exit 0, 1054 passed, 0 failed.
- CI's integration coverage command, `cargo llvm-cov --workspace --test '*' --ignore-filename-regex 'shepherd-core/|main\.rs|src/generated/'`, with cargo-llvm-cov 0.9.4 x86_64 (sha256 `d01fe756…1f98b482`, matches GitHub's digest): exit 0, 47 suites, 0 failed. Lines covered: `shutdown.rs` 102/103, `streaming.rs` 101/108, `diagnostics.rs` 46/56.
- Repository root:
  - `python3 plan/validate.py`: PASS.
  - `scripts/smoke.sh`: exit 0.
  - `scripts/hurl-e2e.sh`: 5 passed, 0 failed.
  - `scripts/v1-agent-handoff-e2e.sh`: exit 0, 68 requests and six TS checks.
  - Both Hurl runs used Hurl 8.1.0 x86_64 (sha256 `b497e7ab…71da4ca`, matches GitHub's digest).
- Manual checks:
  - Under `strace -f -e trace=write`, 10 log lines made 10 writes to fd 2.
  - A client with a 4 KiB receive buffer that never reads a 10 MB export: after SIGTERM the daemon exits 0 at 10.0 s and logs `shutting_down`. The client receives 1.8 MB with no terminating chunk, and `doctor` then passes.
  - With a smaller 487 kB export the socket buffers absorbed the whole body and the stop was immediate, so stalls only show above several MB on loopback.
  - On a hand-corrupted database, doctor names each dangling row with its column, the command-lock row, the cycle edge, and a 0644 replay key with `chmod 600`. Text and JSON are identical across runs.

Deviations and limitations:

- Doctor's inspection lives in `shepherd-core/src/storage/maintenance/doctor/`, next to backup and restore whose lock and files it shares. The server's `diagnostics.rs` renders it and sets the exit code.
- Doctor takes `daemon.lock`, so it creates that file in an existing directory, and never writes the database or its WAL. It opens the database `immutable` only when no WAL exists, leaving no other file; with a WAL it still reads the committed frames a crash left, and SQLite may create or update `shepherd.db-shm`.
- A command still running when the 10 s drain ends is not cancelled: it may commit while the pool closes, within the 5 s bound. Only one still open at exit is rolled back.
- Failpoints, including the pause mode the crash tests use, compile only under `test-support`; the release binary has none.

Follow-ups, not in this step:

- plan/13 says diagnostic mode should "reject mutation routes"; it still rejects every API call. Serving reads and project export would give a salvage path from a damaged database, but needs a store that cannot write. Tracked in #126.
- Rate-limit repeated sweeper warnings during a persistent failure. Tracked in #127.

Next eligible step: [026](026-release-packaging.md) (#17); its prerequisites 020, 022 and 023 are done and this step completes 025. [027](027-acceptance-and-performance.md) still waits on 026.
