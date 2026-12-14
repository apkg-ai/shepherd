# 016 — Browser session and hierarchy navigation

Status: complete — merged in [#101](https://github.com/apkg-ai/shepherd/pull/101) as `471e255`. Requirements: UI-01 AUTH-01.

## Objective and prerequisites

Deliver browser session and hierarchy navigation. Required completed steps: [015](015-rest-integration.md)

Read [execution rules](README.md) first, then:

- [06-frontend.md](../06-frontend.md)
- [07-rest-contract.md](../07-rest-contract.md)
- [08-events-and-history.md](../08-events-and-history.md)

Starting state: prerequisite step completion checks pass and their handoff records describe the actual code. The schemas and transition tables in plan/ are authoritative, not old MVP docs. Any temporary interfaces below must be private to core and backed by tests; no unimplemented success endpoint may be exposed.

## Files and boundaries

- `ui/src/router.tsx`
- `ui/src/api/client.ts`
- `ui/src/screens/AppLayout.tsx`
- `ui/src/screens/identity/LoginScreen.tsx`
- `ui/src/screens/goals/{GoalFormScreen,GoalDetailScreen}.tsx`
- `ui/src/screens/projects/ProjectOverviewScreen.tsx`
- `ui/src/test/{fixtures,msw}.ts`

Tests: `Adjacent component tests / resource HTTP tests named for the changed behavior; retain existing target names used by CI.`. Braces denote concrete sibling filenames, not optional modules. Update related module declarations/imports and only the documented dependency manifests. Never hand-edit generated files. Follow the final backend/frontend module map and retain existing primitives.

## Ordered implementation

1. Read the current scaffold and targeted tests. Identify the reusable plumbing and final modules owned by this step; do not restore removed MVP product behavior.
2. Extend the scaffold fetch client with cookies, CSRF, revisions and idempotency. Add the login/session boundary and project/goal/epic routes, breadcrumbs and hierarchy list screens. Generate Orval models/hooks/Zod from the promoted specification and add fixtures/MSW alongside each screen. Preserve the retained visual primitives; no feature switch or legacy route is required.
3. Implement the negative scenarios below using public domain commands or live HTTP at the appropriate boundary. Include actor, resource revision and expected state in fixtures.
4. Run the checks, repair regressions caused by this change, and update the handoff record with exact results.

## Acceptance tests and expected results

Deep links resolve; login expires cleanly; a project with two goals navigates independently. Empty hierarchy has the correct CTA. Fields never submit before defaults load. Scaffold shell/accessibility checks remain green and the new v1 route tests pass.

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

Back-filled in step 028 from [#101](https://github.com/apkg-ai/shepherd/pull/101) (squash `471e255`) and the current tree.

Files: client foundation (`same-origin` credentials, `X-CSRF-Token` on writes, transport retry, `src/lib/idempotency.ts`); `src/screens/identity/AuthBoundary.tsx` and `LoginScreen.tsx`; `src/components/Breadcrumbs.tsx`; `src/screens/AppLayout.tsx`; `src/screens/projects/ProjectListScreen.tsx` and `ProjectOverviewScreen.tsx`; `src/screens/goals/GoalDetailScreen.tsx` and `GoalFormScreen.tsx`, all under `ui/`.

| Acceptance sentence | Test (under `ui/`) |
|---|---|
| Deep links resolve | `Space Game: plan early, unlock, review and watch it update live` opens goal, epic and review pages by URL (`e2e/v1-acceptance.spec.ts`); `unknown routes show NotFound with a way back home` (`e2e/shell.spec.ts`) |
| Login expires cleanly | `an ended session asks to sign in over the page and keeps the draft` (`e2e/session.spec.ts`); `redirects to /login on 401` (`src/screens/identity/AuthBoundary.test.tsx`) |
| A project with two goals navigates independently | `a project with two goals navigates to each goal and its own epics` (`src/screens/projects/ProjectOverviewScreen.test.tsx`, added in step 028) |
| Empty hierarchy has the correct CTA | `shows the empty state with CTA when no projects exist` (`src/screens/shell.test.tsx`); `shows empty state with CTA when no goals` (`ProjectOverviewScreen.test.tsx`) |
| Fields never submit before defaults load | `shows no form until its defaults load, then submits them` (`src/screens/tasks/TaskFormScreen.test.tsx`, added in step 028); `AppLayout` renders no project page before the project, and its settings, load |
| Scaffold shell/accessibility checks remain green and the new v1 route tests pass | `e2e/shell.spec.ts`, `e2e/a11y.spec.ts` |

Checks at merge (PR description), in `ui/`: `node --run test:unit` (171 tests in 16 files), `node --run typecheck`, `node --run lint` and `node --run build`, all clean. Step 028 re-ran the UI and E2E suites on the current tree; see its handoff.

Next eligible step: [017](017-ui-task-details.md).
