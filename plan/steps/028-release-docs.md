# 028 — Documentation and release readiness

Status: complete on branch `v1/028-release-docs`, pull request pending. Requirements: OPS-01.

## Objective and prerequisites

Deliver documentation and release readiness. Required completed steps: [027](027-acceptance-and-performance.md)

Read [execution rules](README.md) first, then:

- [00-product-scope.md](../00-product-scope.md)
- [11-agent-guide.md](../11-agent-guide.md)
- [14-test-strategy.md](../14-test-strategy.md)

Starting state: prerequisite step completion checks pass and their handoff records describe the actual code. The schemas and transition tables in plan/ are authoritative, not old MVP docs. Any temporary interfaces below must be private to core and backed by tests; no unimplemented success endpoint may be exposed.

## Files and boundaries

- `README.md`
- `docs/00-scope.md`
- `docs/01-architecture.md`
- `docs/02-domain-model.md`
- `docs/03-api.md`
- `docs/04-ui.md`
- `docs/05-testing.md`
- `docs/06-roadmap.md`

Tests: `Adjacent component tests / resource HTTP tests named for the changed behavior; retain existing target names used by CI.`. Braces denote concrete sibling filenames, not optional modules. Update related module declarations/imports and only the documented dependency manifests. Never hand-edit generated files. Follow the final backend/frontend module map and retain existing primitives.

## Ordered implementation

1. Read the current scaffold and targeted tests. Identify the reusable plumbing and final modules owned by this step; do not restore removed MVP product behavior.
2. Write the repository README and design docs for stable-v1 vocabulary, behavior and installation. Remove any health-only or test scaffolding left after integration. Complete step handoff records, the release checklist and compatibility notes. Preserve untracked user data and make no automatic MVP conversion.
3. Implement the negative scenarios below using public domain commands or live HTTP at the appropriate boundary. Include actor, resource revision and expected state in fixtures.
4. Run the checks, repair regressions caused by this change, and update the handoff record with exact results.

## Acceptance tests and expected results

rg finds no live epic-as-task/review_gate/decomposition workflow code; intentional historical mentions are labeled. Full required CI passes, packaged acceptance evidence is linked, every step is complete with checks recorded. Release does not depend on this conversation.

For each sentence above create a named regression test with setup → action → expected status/error → persisted state checks. Mutation failures must leave resource revision/history unchanged except an independently committed prior command. Use file-backed SQLite and independent pools for concurrency, controllable clock for TTL; do not test only a mocked helper that mirrors implementation. For UI, cover loading/empty/error plus keyboard interaction for new controls, using MSW for component tests and real server for critical E2E.

## Excluded work

Do not implement subsequent steps or change confirmed product decisions. No external-agent spawning, recursive hierarchy, cross-goal dependency, server-wide auth bypass or MVP data converter. Only add dependencies pinned in [dependency choices](../dependencies.md). Never reset or delete the user's existing database to make tests pass.

## Verification

```sh
# Repository root.
python3 plan/validate.py
node plan/validate-contracts.cjs
openapi-to-rust generate plan/contracts/openapi.yaml --types-only --dry-run --json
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

Branch `v1/028-release-docs` from `main` at `28735ca`. Commits:

| Commit | Change |
|---|---|
| `bda7a5d` | `review_gate_error` → `review_refusal`; the registry test is now `agent_cannot_weaken_review_policies_via_registry`; new `core/shepherd-core/tests/v1_legacy_terms.rs` |
| `d4952e3` | Tests for acceptance sentences of 014, 016 and 018 that had none (listed below) |
| `4e8949e` | Graph side panel stays in place on wide screens, so a double-click reaches the node instead of the panel that opened under the pointer |
| `7fba8cc` | A restore leaves the owner token and replay key at mode 0600 |
| `c854225` | Every merged step record: status with PR and merge commit, ticked checklist, backfilled handoffs for 009, 014, 016, 017 and 018, 013's open item resolved |
| `ad67195` | `docs/00`–`06`; README trimmed to quickstart, docs map, gates and contributing; plan/README.md and plan/02 labeled historical; agent-guide link moved to 03-api.md |
| `cfee0bb` | `the_api_doc_lists_every_problem_code_under_its_status` (problem.rs); the agent handoff run checks the commands and tools docs/03-api.md cites |
| `9612716` | `02-scaffold-boundary.hurl` → `02-catalog-boundary.hurl`; Playwright "scaffold shell" → "app shell" |
| `0d685b2` | `ui/src/legacy.test.ts` also rejects `decomposition` |
| `dbf579c` | `plan/validate.py` requires every step complete, no unchecked item and a handoff naming its checks, and link-checks docs/ and README.md; this record |
| review follow-up | From the #132 review: diagnostic mode, release order and generator setup corrected in docs; the 03-api.md aliases carry `shepherd` so the handoff run checks them; the 009 rejection tests check persisted state; the 014 restore test finishes a task before the backup; a new 018 E2E refuses a dependency for active work |

The 001, 007 and 029 records still name `02-scaffold-boundary.hurl`, as it was when they merged.

### Acceptance sentences

| Sentence | Evidence |
|---|---|
| rg finds no live epic-as-task/review_gate/decomposition workflow code | `v1_legacy_terms::no_live_code_carries_mvp_workflow_terms` scans core, openapi, scripts and tests (over 300 files); `the_scan_recognizes_each_mvp_shape` proves the patterns match; `ui/src/legacy.test.ts` scans `ui/src`. A probe comment fails each scan (core exit 101, Vitest exit 1). Outside `plan/`, `rg -i` for review_gate, reviewgate, decomposition or epic-as-task matches only these two tests. |
| intentional historical mentions are labeled | plan/README.md opens with "Historical build handbook"; plan/02-current-codebase-audit.md says it audits the removed MVP. |
| Full required CI passes | Every CI gate command run locally on the final tree, results below; hosted CI runs on the pull request. |
| packaged acceptance evidence is linked | docs/05-testing.md links the [027 handoff](027-acceptance-and-performance.md#implementation-handoff-record) (A01–A22 and performance); the Release workflow smoke-tests each archive with `scripts/release-smoke.sh`. |
| every step is complete with checks recorded | `plan/validate.py` `step_record_errors`, run in CI by `scripts/check-v1-contracts.sh`. Before this record it failed on 028 and on the 016–018 handoffs, which named no commands; those now cite them. |
| Release does not depend on this conversation | docs/06-roadmap.md: release checklist, compatibility notes, post-v1 issues. Docs claims are checked: the error table against `problem_for`, the commands and MCP tools in 03-api.md and the agent guide against a live daemon, links in docs/ and README.md by `plan/validate.py`. |

Tests added for earlier steps' sentences: 014 `boot::backup_and_restore_print_no_credential_content`, 014 restored credential modes in `v1_portability::restore_preserves_completed_state_and_credentials`, 016 "a project with two goals navigates to each goal and its own epics" (ProjectOverviewScreen), 016 "shows no form until its defaults load, then submits them" (TaskFormScreen), 018 Playwright "double-click and Enter drill into a node, and the breadcrumb returns" and "a refused cycle keeps the selection and adds no edge". Each was run against a deliberately broken implementation and failed.

### Checks on the final tree (2026-12-14)

- `core/`: `cargo fmt --check` 0; `cargo clippy --workspace --all-targets -- -D warnings` 0; `cargo test --workspace` 0, 1,117 passed across 69 test targets, none ignored; `cargo test --workspace --doc` 0.
- `ui/`: `node --run lint` 0, `node --run fmt:check` 0, `node --run typecheck` 0, `node --run test:unit:cov` 0 (701 tests in 68 files, 96.29% lines), `node --run build` 0.
- Root: `node --run typecheck` 0; `node --run lint:spec` 0; `scripts/check-v1-contracts.sh` 0 with the pinned openapi-to-rust 0.26.0; `python3 plan/validate.py` PASS.
- `scripts/hurl-e2e.sh` 0 (five suites) and `scripts/v1-agent-handoff-e2e.sh` 0, with hurl 8.1.0; `scripts/smoke.sh` 0; `scripts/playwright-e2e.sh` 0, 69 passed and 1 skipped (the graph-scale test runs only with `SHEPHERD_PERF`).
- `shellcheck scripts/*.sh` 0 with the pinned 0.12.0; the semgrep scan from sast.yaml with semgrep 1.189.0: 0 findings over 591 files.

Not run locally: the coverage-threshold job (`cargo-llvm-cov` is not installed here) and `scripts/performance-v1.sh`; the Quality Gates coverage-report job and the Performance workflow run them on the pull request, which touches `core/` and `ui/src/`.

Temporary interfaces: none. Next: no step remains; the release itself follows the checklist in [docs/06-roadmap.md](../../docs/06-roadmap.md#release-checklist) once this is merged.
