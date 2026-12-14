# 018 — Navigable scoped dependency graphs

Status: complete — merged in [#106](https://github.com/apkg-ai/shepherd/pull/106) as `0a287ff`. Requirements: UI-01 DEP-01.

## Objective and prerequisites

Deliver navigable scoped dependency graphs. Required completed steps: [017](017-ui-task-details.md)

Read [execution rules](README.md) first, then:

- [06-frontend.md](../06-frontend.md)
- [07-rest-contract.md](../07-rest-contract.md)
- [08-events-and-history.md](../08-events-and-history.md)

Starting state: prerequisite step completion checks pass and their handoff records describe the actual code. The schemas and transition tables in plan/ are authoritative, not old MVP docs. Any temporary interfaces below must be private to core and backed by tests; no unimplemented success endpoint may be exposed.

## Files and boundaries

- `ui/src/screens/graph/{GraphScreen,GraphSidePanel,GraphActions}.tsx (retain existing .ts where applicable)`
- `ui/src/lib/graphLayout.ts`
- `ui/src/lib/taskTree.ts (remove after imports migrated)`

Tests: `Adjacent component tests / resource HTTP tests named for the changed behavior; retain existing target names used by CI.`. Braces denote concrete sibling filenames, not optional modules. Update related module declarations/imports and only the documented dependency manifests. Never hand-edit generated files. Follow the final backend/frontend module map and retain existing primitives.

## Ordered implementation

1. Read the current scaffold and targeted tests. Identify the reusable plumbing and final modules owned by this step; do not restore removed MVP product behavior.
2. Replace taskTree/decomposition adapter with getGoalGraph/getEpicGraph. Reuse React Flow/Dagre canvas, focus and neighbor highlighting. Implement create/remove dependency dialogs, arrows prerequisite→dependent, selected side panel and drill-down. Cache viewport per route and relayout only on topology change.
3. Implement the negative scenarios below using public domain commands or live HTTP at the appropriate boundary. Include actor, resource revision and expected state in fixtures.
4. Run the checks, repair regressions caused by this change, and update the handoff record with exact results.

## Acceptance tests and expected results

Branch/join/disconnected graphs render; cross-scope candidates absent and server rejection displayed. Double-click/Enter drills down, breadcrumb returns. Claim heartbeat does not reset viewport. Cycles/active-work failures preserve selection. Large graph limit shows list fallback.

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

Back-filled in step 028 from [#106](https://github.com/apkg-ai/shepherd/pull/106) (squash `0a287ff`) and the current tree.

Files (under `ui/src/`): `screens/graph/` (`GraphScreen`, `GraphNode`, `GraphSidePanel`, `GraphActions`, `GraphToolbar`), `lib/graphLayout.ts` (Dagre layout recomputed only on topology change), the goal and epic detail screens' graph/list toggle. Dependencies `@xyflow/react` and `@dagrejs/dagre`.

Step 028 found that double-clicking a node that was not yet selected never drilled down: the first click opened the side panel under the pointer, so the second click landed on the panel. The panel's column now stays in place on wide screens, with a hint when nothing is selected.

| Acceptance sentence | Test (under `ui/`) |
|---|---|
| Branch/join/disconnected graphs render | `lays prerequisites above their dependents`, `places disconnected nodes at finite positions` (`src/lib/graphLayout.test.ts`); the branching fixture of `e2e/graph.spec.ts` |
| Cross-scope candidates absent and server rejection displayed | `lists other nodes as prerequisite candidates` (`src/screens/graph/GraphActions.test.tsx`: candidates come from the scoped graph only); `a refused cycle keeps the selection and adds no edge` shows the refusal (`e2e/graph.spec.ts`, added in step 028) |
| Double-click/Enter drills down, breadcrumb returns | `double-click and Enter drill into a node, and the breadcrumb returns` (`e2e/graph.spec.ts`, added in step 028) |
| Claim heartbeat does not reset viewport | `claim-only change refreshes the graph without relayout` (`src/screens/graph/GraphLive.test.tsx`) |
| Cycles/active-work failures preserve selection | `a refused cycle keeps the selection and adds no edge` and `a dependency refused for active work keeps the selection and adds no edge` (`e2e/graph.spec.ts`, against the real daemon); `keeps dialog open on error` (`GraphActions.test.tsx`) |
| Large graph limit shows list fallback | `shows graph_too_large fallback when server rejects` (`src/screens/graph/GraphScreen.test.tsx`) |

Checks at merge (PR description): in `ui/`, `node --run test:unit` (387 tests), `node --run typecheck`, `node --run lint` and `node --run build`; `scripts/playwright-e2e.sh` (6 graph tests with WCAG AA audits). Step 028 re-ran the UI and E2E suites on the current tree; see its handoff.

Next eligible steps: [019](019-ui-documents-and-reviews.md), [020](020-ui-live-settings.md).
