# 009 — Planning and execution leases

Status: complete — merged in [#91](https://github.com/apkg-ai/shepherd/pull/91) as `53dd4fe`. Requirements: CLAIM-01 FLOW-02.

## Objective and prerequisites

Deliver planning and execution leases. Required completed steps: [008](008-proposals-and-policy.md)

Read [execution rules](README.md) first, then:

- [03-domain-model.md](../03-domain-model.md)
- [04-workflow-state-machines.md](../04-workflow-state-machines.md)
- [05-backend.md](../05-backend.md)
- [07-rest-contract.md](../07-rest-contract.md)
- [12-security-and-local-identity.md](../12-security-and-local-identity.md)

Starting state: prerequisite step completion checks pass and their handoff records describe the actual code. The schemas and transition tables in plan/ are authoritative, not old MVP docs. Any temporary interfaces below must be private to core and backed by tests; no unimplemented success endpoint may be exposed.

## Files and boundaries

- `core/shepherd-core/src/model/claim.rs`
- `core/shepherd-core/src/commands/claims.rs`
- `core/shepherd-core/src/lease.rs`

Tests: `core/shepherd-core/tests/v1_phase_claims.rs`. Braces denote concrete sibling filenames, not optional modules. Update related module declarations/imports and only the documented dependency manifests. Never hand-edit generated files. Follow the final backend/frontend module map and retain existing primitives.

## Ordered implementation

1. Read the current scaffold and targeted tests. Identify the reusable plumbing and final modules owned by this step; do not restore removed MVP product behavior.
2. Implement claimTask for plan/execute, random lease, phase context pins, renew/release and expiry sweep. Re-read dependencies and selected plan under write lock. Update epic active only on execution start. Persist idempotent claim grant encrypted; require If-Match at claim acquisition, not renewal.
3. Implement the negative scenarios below using public domain commands or live HTTP at the appropriate boundary. Include actor, resource revision and expected state in fixtures.
4. Run the checks, repair regressions caused by this change, and update the handoff record with exact results.

## Acceptance tests and expected results

Ten simultaneous claims yield one active winner. Planning claim while upstream epic waits succeeds; execute fails. Renew at exact expiry fails. Block epic revokes planning/execution claims. Lost claim response replay returns same lease; release does not erase saved output.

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

Back-filled in step 028 from [#91](https://github.com/apkg-ai/shepherd/pull/91) (squash `53dd4fe`) and the current tree; the step merged without its record.

Files: `core/shepherd-core/src/lease.rs` (random 32-byte lease, SHA-256 at rest, constant-time comparison), `src/model/claim.rs`, `src/commands/claims.rs` (`claim_task`, `renew_claim`, `release_claim`), `src/queries/claims.rs` (`list_claims`; expiry is computed on read, never written), `src/error.rs` (`lease_invalid`, `not_eligible`), `tests/v1_phase_claims.rs`.

Decisions at merge: review-phase claims were refused until step 012 enabled them; `attempt_count` counts execute reports only (step 010); a planning claim does not activate its epic; If-Match is required to claim, not to renew or release.

| Acceptance sentence | Test (`core/shepherd-core/tests/v1_phase_claims.rs`) |
|---|---|
| Ten simultaneous claims yield one active winner | `ten_simultaneous_claims_yield_one_active_winner` |
| Planning claim while upstream epic waits succeeds; execute fails | `planning_claim_while_upstream_epic_waits_succeeds_execute_fails` |
| Renew at exact expiry fails | `renew_at_exact_expiry_fails` |
| Block epic revokes planning/execution claims | `block_epic_revokes_planning_and_execution_claims` |
| Lost claim response replay returns same lease; release does not erase saved output | `lost_claim_response_replay_returns_same_lease_release_does_not_erase_saved_output` |

Checks at merge (PR description): from `core/`, `cargo fmt --check`, `cargo clippy -- -D warnings` and `cargo test --workspace` (444 passed); from the repository root, `python3 plan/validate.py`. Step 028 re-ran them on the current tree; see its handoff.

Next eligible step: [010](010-reports-and-retries.md).
