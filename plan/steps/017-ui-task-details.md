# 017 — Task and epic forms, phases and actions

Status: complete — merged in [#105](https://github.com/apkg-ai/shepherd/pull/105) as `9ac6251`. Requirements: UI-01 FLOW-01.

## Objective and prerequisites

Deliver task and epic forms, phases and actions. Required completed steps: [016](016-ui-shell-and-hierarchy.md)

Read [execution rules](README.md) first, then:

- [06-frontend.md](../06-frontend.md)
- [07-rest-contract.md](../07-rest-contract.md)
- [08-events-and-history.md](../08-events-and-history.md)

Starting state: prerequisite step completion checks pass and their handoff records describe the actual code. The schemas and transition tables in plan/ are authoritative, not old MVP docs. Any temporary interfaces below must be private to core and backed by tests; no unimplemented success endpoint may be exposed.

## Files and boundaries

- `ui/src/screens/epics/{EpicFormScreen,EpicDetailScreen}.tsx`
- `ui/src/screens/tasks/TaskFormScreen.tsx`
- `ui/src/screens/tasks/detail/{TaskDetailScreen,TaskActions}.tsx`
- `ui/src/components/{EligibilityPanel,PhaseBadge,ProgressCounts}.tsx`

Tests: `Adjacent component tests / resource HTTP tests named for the changed behavior; retain existing target names used by CI.`. Braces denote concrete sibling filenames, not optional modules. Update related module declarations/imports and only the documented dependency manifests. Never hand-edit generated files. Follow the final backend/frontend module map and retain existing primitives.

## Ordered implementation

1. Read the current scaffold and targeted tests. Identify the reusable plumbing and final modules owned by this step; do not restore removed MVP product behavior.
2. Implement all creation/edit/detail screens from frontend route table. Add phase and eligibility panels, count components, owner claim/report/release controls and exact allowed_actions rendering. Keep lease only in memory. Replace generic Approve with Accept proposal or submission-specific review actions.
3. Implement the negative scenarios below using public domain commands or live HTTP at the appropriate boundary. Include actor, resource revision and expected state in fixtures.
4. Run the checks, repair regressions caused by this change, and update the handoff record with exact results.

## Acceptance tests and expected results

Required membership cannot be bypassed by form. Multiple block reasons display with links. Description conflict preserves local draft. Busy controls prevent duplicate intent. Counts distinguish cancelled/waived. No claim or status action is inferred from old task statuses.

For each sentence above create a named regression test with setup → action → expected status/error → persisted state checks. Mutation failures must leave resource revision/history unchanged except an independently committed prior command. Use file-backed SQLite and independent pools for concurrency, controllable clock for TTL; do not test only a mocked helper that mirrors implementation. For UI, cover loading/empty/error plus keyboard interaction for new controls, using MSW for component tests and real server for critical E2E.

## Excluded work

Do not implement subsequent steps or change confirmed product decisions. No external-agent spawning, recursive hierarchy, cross-goal dependency, server-wide auth bypass or MVP data converter. Only add dependencies pinned in [dependency choices](../dependencies.md). Never reset or delete the user's existing database to make tests pass.

## Verification

```sh
# Repository root, with Node 26 active.
npm run lint --prefix ui
npm run fmt:check --prefix ui
npm run typecheck --prefix ui
npm test --prefix ui
npm run build --prefix ui
scripts/playwright-e2e.sh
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

Back-filled in step 028 from [#105](https://github.com/apkg-ai/shepherd/pull/105) (squash `9ac6251`) and the current tree.

Files (under `ui/src/`): `lib/useEntityForm.ts` and `components/ConflictView.tsx` (shared by the goal, epic and task forms), `components/{EligibilityPanel,PhaseBadge,ProgressCounts,StatusFilter,ReasonDialog}.tsx`; screens `epics/EpicFormScreen.tsx`, `epics/EpicDetailScreen.tsx`, `tasks/TaskFormScreen.tsx`, `tasks/detail/TaskDetailScreen.tsx`, `tasks/detail/TaskActions.tsx`.

| Acceptance sentence | Test (under `ui/src/`) |
|---|---|
| Required membership cannot be bypassed by form | `submits create with settings fields (type, reviews, planning)` sends the route's `epic_id`; `submits only changed settings in the edit payload` sends no `epic_id` (`screens/tasks/TaskFormScreen.test.tsx`) |
| Multiple block reasons display with links | `renders multiple gate reasons with links` (`components/components.shared.test.tsx`) |
| Description conflict preserves local draft | `shows conflict comparison on 412` keeps the local edit as "Your version" beside the current one (`TaskFormScreen.test.tsx`, `screens/epics/EpicFormScreen.test.tsx`; both forms share `ConflictView`) |
| Busy controls prevent duplicate intent | `busy controls prevent duplicate intent`, `disables other buttons while one action is busy` (`screens/tasks/detail/TaskActions.test.tsx`) |
| Counts distinguish cancelled/waived | `distinguishes cancelled and waived` (`components/components.shared.test.tsx`) |
| No claim or status action is inferred from old task statuses | `renders only allowed_actions buttons — no inference from status` (`TaskActions.test.tsx`) |

Checks at merge (PR description): in `ui/`, `node --run test:unit:cov` (322 tests, 95.31% lines), `node --run typecheck`, `node --run lint`, `node --run fmt:check` and `node --run build`; `scripts/playwright-e2e.sh` (19 tests with WCAG AA audits). Step 028 re-ran the UI and E2E suites on the current tree; see its handoff.

Next eligible steps: [018](018-ui-graphs.md), [019](019-ui-documents-and-reviews.md).
