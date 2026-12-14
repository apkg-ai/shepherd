# 020 — Settings, identities and real-time integration

Status: complete — merged in [#123](https://github.com/apkg-ai/shepherd/pull/123) as `ea7f7b1`. Requirements: UI-01 AUTH-01 DATA-01.

## Objective and prerequisites

Deliver settings, identities and real-time integration. Required completed steps: [018](018-ui-graphs.md), [019](019-ui-documents-and-reviews.md), [029](029-project-export-import.md)

Read [execution rules](README.md) first, then:

- [06-frontend.md](../06-frontend.md)
- [07-rest-contract.md](../07-rest-contract.md)
- [08-events-and-history.md](../08-events-and-history.md)

Starting state: prerequisite step completion checks pass and their handoff records describe the actual code. The schemas and transition tables in plan/ are authoritative, not old MVP docs. Any temporary interfaces below must be private to core and backed by tests; no unimplemented success endpoint may be exposed.

## Files and boundaries

- `ui/src/screens/projects/ProjectSettingsScreen.tsx`
- `ui/src/screens/projects/ProjectOverviewScreen.tsx`
- `ui/src/screens/identity/AgentsScreen.tsx`
- `ui/src/lib/events.ts`
- `ui/src/api/invalidate.ts`
- `ui/src/router.tsx`

Tests: `Adjacent component tests / resource HTTP tests named for the changed behavior; retain existing target names used by CI.`. Braces denote concrete sibling filenames, not optional modules. Update related module declarations/imports and only the documented dependency manifests. Never hand-edit generated files. Follow the final backend/frontend module map and retain existing primitives.

## Ordered implementation

1. Read the current scaffold and targeted tests. Identify the reusable plumbing and final modules owned by this step; do not restore removed MVP product behavior.
2. Complete project defaults/type registry and archive/export controls in project settings, the import dialog in the project registry, and the agent credential screen. Implement the durable replay/resynchronization catalog and invalidation map in `events.ts`. An `epic.changed` or epic-scoped `dependency.changed` event invalidates the active goal graph; a `task.changed` or task-scoped `dependency.changed` event invalidates the active epic graph. Claim changes update node style/detail without topology relayout. Add connection/session states and structured error display; all routes are stable-v1 routes added by their owning frontend step. Step 019 handed over two views it did not build: the task Sessions view (listTaskSessions: phase, actor, outcome, summary, failure reason, cited revisions, links) and the project `/history` route (listHistory).
3. Implement the negative scenarios below using public domain commands or live HTTP at the appropriate boundary. Include actor, resource revision and expected state in fixtures.
4. Run the checks, repair regressions caused by this change, and update the handoff record with exact results.

## Acceptance tests and expected results

New token shown once; revoke invalidates claims in UI. Default edits do not change existing task policy. Named regressions prove that epic status/topology changes refresh the active goal graph, task status/topology changes refresh the active epic graph, and claim-only changes preserve graph layout while refreshing style/detail. SSE reconnect updates all affected graphs/counts/queues without losing unsaved editor. No old review_gate/type=epic logic remains.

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

Branch `v1/020-ui-live-settings` from `main` at `0df6f73`: `7da9aac` (structured errors, legacy guard), `e1fe63c` (change feed and invalidation map), `7dbeec3` (sign-in dialog), `b1c3915` (registry: epic progress, archived toggle, import), `18805f5` (project settings and the Rust regression), `ddba784` (agents), `cc095c0` (history, task sessions and timeline), `32cd9c5` (page header wraps at 320 px), `96b2930` (task type buttons named by key), `6e9e2f6` (E2E), `d4beacc` (Semgrep finding cleared), `b5a9110` (epic timeline), then this record.

Delivered:

- Change feed (`lib/events.ts`, `lib/useProjectEvents.ts`, `api/invalidate.ts`):
  - `AppLayout` holds one stream per open project and renders the page once it has opened or failed once, so snapshots load after subscribing.
  - Frames are checked against the generated Zod event schema and batched for 200 ms into one invalidation pass. The rules mirror the plan/08 consumer table (`affected_ids` order), including `graphContaining(id)` for goal-graph counts and claim styling; a lease renewal touches only claims and task context.
  - A drop reconnects with `?after=<last id>` (backoff 1–15 s) and re-reads the browser session. An open without a cursor, an invalid or foreign frame, or `resync_required` invalidates every query of the project plus the registry; queries are never reset, so drafts stay.
  - While a project's feed is live its queries never go stale (events are the refresh path); once it drops, the 5 s default and focus refetch apply again. A `role="status"` notice says Reconnecting; mutations stay enabled.
  - Screens switch to an error view only when their first load fails (`isLoadingError`); a failed background refresh keeps the data.
- Errors (`api/problem.ts`, `components/states.tsx`): `ShepherdError` carries `code` and `requestId`. 403 explains the missing capability without a retry; 404 links back to the project or home; an unreachable daemon says so; 5xx shows Retry and the request id, which the mutation toast also shows.
- Session: an ended session opens a sign-in dialog over the current page (`screens/identity/SignInDialog.tsx`, sharing `SignInForm` with `/login`). Escape and outside clicks do not close it; it links to the sign-in page. After signing in, every query refetches and the user re-submits under the same intent key. A visit with no session still goes to `/login`.
- Registry: cards show epic progress and an Archived badge behind Show archived projects; Import posts the chosen file as the request body (never parsed in the browser) with one Idempotency-Key per file, explains 408, 409, 413, 422 (each pointer), 507, and links the new project.
- Project settings (`/projects/:p/settings`): name, description and the four defaults with the new-work-only notice, If-Match plus the 412 comparison and a leave guard; the task type registry (create with the generated pattern, rename, one-way archive; buttons name the key, since labels need not be unique); export as a plain download link; archive with a reason, explaining `invalid_state` and `active_work`. Archived projects are read-only.
- Agents (`/settings/agents`, linked from the header): status list; the token is shown once in the dialog with Copy and a warning, lives only in the mutation state (`gcTime: 0`, reset on close) and is sent with no Idempotency-Key; revoke asks for a reason, explains that claims are released and refetches every query on screen.
- History: `/projects/:p/history` lists changes newest first: the action in words (raw operation id when unknown), actor (automatic `system.*` changes read as Shepherd), reason and a link to the subject; dependencies have no single page. Task and epic detail gain a Timeline filtered by `resource_id`; task detail gains Sessions (phase, outcome, actor, duration, summary, failure reason, safe links; cited revisions load only when opened).

Deviations from plan/06 (plan/06 updated):

- 401 opens the sign-in dialog over the page instead of navigating to `/login`, so in-memory drafts survive without being copied anywhere.
- Export failures before the first byte are saved by the browser as the problem JSON file, since the download is a plain link that the browser streams to disk.

Tests and results (from `ui/`, Node 26.13.0, unless noted):

- `node --run generate:api`, then `node --run lint` (the 3 baseline warnings), `fmt:check`, `typecheck`, `build`: exit 0.
- `node --run test:unit:cov`: 699 passed in 68 files.
- `E2E_COVERAGE=1 ../scripts/playwright-e2e.sh`: 64 passed, 1 skipped (the `SHEPHERD_PERF` graph benchmark), against a real daemon with a fresh data directory.
- `node ../scripts/coverage-report.ts --report ui --dir coverage`: unit 96.3% (gate 95), E2E 80.5% (gate 50), union 95.6% (gate 92).
- From `core/`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`: exit 0; `cargo test -p shepherd-server --test rest_hierarchy`: 14 passed.
- `python3 plan/validate.py` PASS; `npm audit` (all and `--omit=dev`): 0 vulnerabilities; `osv-scanner` 2.7.1 with `osv-scanner.toml` on all three lockfiles: no issues.
- Semgrep 1.189.0 (amd64 build of the CI release) with the CI configs and exclusions: 0 findings, after `d4beacc` cleared a `react-props-in-state` finding in `useProjectEvents`.
- Acceptance sentences:
  - New token shown once; revoke invalidates claims in UI: `AgentsScreen.test.tsx` › `new token shown once: copied from the dialog, gone after closing, never stored`, `revoke invalidates claims in the UI: refreshes everything on screen`; `agents.spec.ts` › `a new agent's token is shown once, works, and is kept nowhere after closing` (the token authenticates, then is absent from the DOM and storage) and `revoking an agent frees its claimed task on every open page` (a second tab offers Claim execution without reloading; the claim reads `revoked` and the token gets 401 through the API).
  - Default edits do not change existing task policy: `rest_hierarchy.rs` › `project_default_edit_keeps_existing_task_policy` (task revision and policy unchanged, exactly one `project.changed` history entry, a new task takes the new defaults); `settings.spec.ts` › `a default edit leaves the existing task's policy alone and applies to new tasks`; `ProjectSettingsScreen.test.tsx` › `saves with the loaded revision, says defaults apply to new work only, and stays open`.
  - Epic status/topology refreshes the active goal graph: `invalidate.test.ts` › `epic status change refreshes the active goal graph and dependent eligibility`, `epic dependency change refreshes the goal graph and the dependent epic`; `GraphLive.test.tsx` › `epic status change refreshes the active goal graph`, `epic dependency change refreshes the goal graph`; `live.spec.ts` › `an epic status change refreshes the open goal graph`.
  - Task status/topology refreshes the active epic graph: `invalidate.test.ts` › `task status change refreshes the active epic graph and the goal graph counts`, `task dependency change refreshes the active epic graph and eligibility`; `GraphLive.test.tsx` › `task status and dependency changes refresh the active epic graph`; `live.spec.ts` › `a task dependency added elsewhere appears in the open epic graph`.
  - Claim-only changes keep the layout and refresh style/detail: `invalidate.test.ts` › `claim-only change refreshes the graph drawing the task without its list or epic`, `a lease renewal touches only claims and the task context`; `GraphLive.test.tsx` › `claim-only change refreshes the graph without relayout` (above the inline limit, the layout worker receives one request); `live.spec.ts` › `a claim refreshes the selected task's panel without moving any node` (panel and node read Active; every node's transform is unchanged).
  - SSE reconnect updates graphs/counts/queues without losing an unsaved editor: `events.test.ts` › `replays from the last event id after a drop, without a resync`, `resyncs and resumes at the cursor a resync_required frame names` and seven more; `DocumentEditorScreen.test.tsx` › `document change event keeps the unsaved draft`; `AppLayout.test.tsx` › `keeps the page under a reconnecting notice while the feed is down`; `live.spec.ts` › `after a dropped connection each page catches up from its last event and keeps an unsaved draft` (three tabs drop their streams; while reconnects are held, a task is added, an agent submits work and the edited note gets a revision; the held requests carry each tab's last event id; on release the graph gains the node, counts read 0 of 3, the queue lists the submission, and saving the draft shows it beside the new revision).
  - No old review_gate/type=epic logic remains: `legacy.test.ts` › `has no old review_gate or type=epic logic` (scans every source file).
- Session: `SignInDialog.test.tsx` (3 tests) and `session.spec.ts` › `an ended session asks to sign in over the page and keeps the draft` (cookies cleared mid-edit; Escape keeps the dialog; after signing in the draft saves; the owner token is not in storage).
- Accessibility: `a11y.spec.ts` audits the agents screen, the issued-token dialog, project settings, history, the import dialog and the sign-in dialog in both themes, and now waits for each page's heading instead of `networkidle`, which an open event stream never reaches.
- Mutation checks: removing `graphContaining(task)`, changing topology in the claim-only graph test, loading cited revisions eagerly, dropping the epic timeline and seeding a `review_gate` probe file were each made by hand; a named test failed every time.

Limitations and temporary interfaces:

- Locally, Chromium's system libraries were not installed; the E2E runs used the Debian packages extracted into a private directory via `LD_LIBRARY_PATH`. CI installs them with `playwright install --with-deps`.
- Running `test:unit:cov` empties `ui/coverage`, so the E2E suite must run after it for the combined report, as CI's separate jobs do.
- No temporary interfaces.

Next eligible step: [026](026-release-packaging.md) once [025](025-diagnostics.md) is done; this step completes the browser branch (016–020).
