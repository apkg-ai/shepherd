# 019 — Document editor and review workflows

Status: complete — merged in [#118](https://github.com/apkg-ai/shepherd/pull/118) as `718ed9f`. Requirements: UI-01 CONTENT-01 REVIEW-02.

## Objective and prerequisites

Deliver document editor and review workflows. Required completed steps: [017](017-ui-task-details.md)

Read [execution rules](README.md) first, then:

- [06-frontend.md](../06-frontend.md)
- [07-rest-contract.md](../07-rest-contract.md)
- [08-events-and-history.md](../08-events-and-history.md)

Starting state: prerequisite step completion checks pass and their handoff records describe the actual code. The schemas and transition tables in plan/ are authoritative, not old MVP docs. Any temporary interfaces below must be private to core and backed by tests; no unimplemented success endpoint may be exposed.

## Files and boundaries

- `ui/src/screens/documents/{DocumentDetailScreen,DocumentEditorScreen}.tsx`
- `ui/src/components/Markdown.tsx`
- `ui/src/screens/review/{ReviewQueueScreen,SubmissionDetailScreen}.tsx`

Tests: `Adjacent component tests / resource HTTP tests named for the changed behavior; retain existing target names used by CI.`. Braces denote concrete sibling filenames, not optional modules. Update related module declarations/imports and only the documented dependency manifests. Never hand-edit generated files. Follow the final backend/frontend module map and retain existing primitives.

## Ordered implementation

1. Read the current scaffold and targeted tests. Identify the reusable plumbing and final modules owned by this step; do not restore removed MVP product behavior.
2. Add Markdown renderer/editor, revision selector, selected-plan panel, immutable submission comparison and proposal/plan/work queues. Use exact submitted revision IDs, never latest document pointer, for review display. Implement pending withdrawal and owner approve/reject with required rejection reason.
3. Implement the negative scenarios below using public domain commands or live HTTP at the appropriate boundary. Include actor, resource revision and expected state in fixtures.
4. Run the checks, repair regressions caused by this change, and update the handoff record with exact results.

## Acceptance tests and expected results

Unsafe Markdown cannot execute HTML/scripts or embed remote images. Revision conflict retains draft. Human queue cannot approve agent-policy review; explains independent agent requirement. Reject→revise→resubmit displays complete history. Keyboard focus returns after dialogs.

For each sentence above create a named regression test with setup → action → expected status/error → persisted state checks. Mutation failures must leave resource revision/history unchanged except an independently committed prior command. Use file-backed SQLite and independent pools for concurrency, controllable clock for TTL; do not test only a mocked helper that mirrors implementation. For UI, cover loading/empty/error plus keyboard interaction for new controls, using MSW for component tests and real server for critical E2E.

## Excluded work

Do not implement subsequent steps or change confirmed product decisions. No external-agent spawning, recursive hierarchy, cross-goal dependency, server-wide auth bypass or MVP data converter. Only add dependencies pinned in [dependency choices](../dependencies.md). Never reset or delete the user's existing database to make tests pass.

## Verification

```sh
# From ui/, with Node 26 active.
node --run lint
node --run fmt:check
node --run typecheck
node --run test:unit:cov
E2E_COVERAGE=1 node --run build
E2E_COVERAGE=1 ../scripts/playwright-e2e.sh
node ../scripts/coverage-report.ts --report ui --dir coverage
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

Branch `v1/019-documents-and-reviews` from `main` at `78ebd2f`: `1b0d08a` (dialogs stay open while committing; one idempotency key per intent; Tabs; useRevisionedSubmit extracted from useEntityForm), `67a14f7` (safe Markdown renderer), `1295ec4` (labelled scrolling tables, safeHref in lib), `6d7790a` (Markdown elements stay mounted across re-renders), `b1283cd` (document screens), `8a06daa` (task plan, report attachments, submission history), `c450f7c` (review queue and submission detail), `2fde63a` (E2E), `6cb4de9` (this record), `8e7c464` (header wraps at 320 px), `7785e3b` (Semgrep findings cleared), `f2f06f4` (record update), `82e3033` (PR review findings), then this update. PR #118.

Issue #74 predated steps 016–018 and 021–023. Reviewed against `main`, it missed that the owner's browser workflow was dead-ended: the report dialog always sent no documents, so a successful plan or execute report could not be sent from the UI. This step therefore also adds plan selection, task documents and report attachments, which the review flow needs.

Delivered:

- Markdown (`components/Markdown.tsx`, `lib/safeHref.ts`): react-markdown 10.1.0 and remark-gfm 4.0.1, no raw HTML plugin. Raw HTML shows as inert text. Only absolute HTTP(S) targets without credentials become links. Images render as their alt text. External links open in a new tab with `noopener noreferrer`. Headings shift two levels; wide tables scroll in a labelled, focusable region.
- Documents (`screens/documents/`): detail with a revision selector and `?revision=` deep links; the editor (create and new revision) with Write/Preview tabs, a counter, client checks that mirror the server's (title, body, links), the 412 view that keeps the draft beside the current revision with Save anyway (new revision, new key) or Discard, and a leave guard (`useBlocker` plus `beforeunload`); Knowledge (project documents, kind filter); Documents sections on epic and task detail.
- Plans and reports (`screens/tasks/detail/`): the task Plan section (the selected revision, its acceptance, the task's plan documents), plan selection from the task or the document (asks first when it would return the task to planning or clear an accepted plan), and the report dialog citing the selected plan for plan reports or a checklist of the task's findings and handoffs for execute reports, plus links.
- Reviews (`screens/review/`):
  - The Review queue: Proposals, Plans and Work tabs and the policy filter (default human), both in the URL. Pending submissions are loaded in full and sorted oldest first; the oldest 1,000 are shown, with a notice when more are pending.
  - The submission page: the producer's report and links, each cited revision exactly as submitted, and the comparison with the newest earlier rejected submission of the same kind (its reason and a `diff` 9.0.0 line diff of each document cited by both).
  - Decisions: Approve and Request changes only when `allowed_actions` has `reviewSubmission`, otherwise the gate reason (independent agent reviewer, an agent reviewing now, producer, wrong phase). Withdraw is always offered.
  - The task's Submissions and reviews history, newest first, with each decision and reason.
- Shared: `Dialog` blocks Escape, outside click and × while busy and falls back to the page heading when its opener is gone; `useIntentKeys` keeps one key per intent until success; `useActorLabels` (owner, agents, short-id fallback); `EligibilityPanel` links gate reasons that name a submission; the overview links to Review and Knowledge.

Deviations from #74 and plan/06:

- The withdrawal reason is stored but not on the Submission model, so the UI cannot show it.
- Raw HTML is shown as escaped text rather than skipped, so reviewers see everything an agent wrote.
- Selecting a different plan asks for confirmation when it would reset progress.
- Task detail uses stacked sections, not tabs; the Sessions view and the project `/history` route belong to [020](020-ui-live-settings.md).
- The comparison has no server link between submissions; it uses the newest earlier rejected submission of the same kind.

Tests and results (from `ui/`, Node 26.13.0):

- `node --run lint`, `fmt:check`, `typecheck`, `build`: exit 0.
- `node --run test:unit:cov`: 591 passed in 56 files; lines 96.4%.
- `E2E_COVERAGE=1 ../scripts/playwright-e2e.sh`: 47 passed, 1 skipped (the `SHEPHERD_PERF` graph benchmark), against a real daemon with a fresh data directory.
- `node ../scripts/coverage-report.ts --report ui --dir coverage`: unit 96.4% (gate 95), E2E 80.7% (gate 50), union 95.8% (gate 92).
- `python3 plan/validate.py` PASS; `npm audit --omit=dev` and `osv-scanner` 2.6.0 on `ui/package-lock.json`: no findings.
- Semgrep 1.177.0 (amd64 build of the CI release) with the CI configs and exclusions: 0 findings. The first CI run flagged three (a literal script tag in a spec, a prop copied into state, a raw right-to-left override in a test); the local run reproduces those on the earlier commit.
- Acceptance sentences:
  - Unsafe Markdown: `Markdown.test.tsx` (raw HTML inert, link targets in every encoding, images without a src, safe external links) and `documents.spec.ts` › `unsafe markdown neither executes nor loads remote images` (no script, dialog, remote request or console error).
  - Revision conflict keeps the draft: `DocumentEditorScreen.test.tsx` (`412 keeps the local draft beside the current revision`, `save anyway retries with the new revision and a new key`, `transport retry reuses the key`) and `documents.spec.ts` › `concurrent revision keeps the draft and adds no revision` (revisions re-read through the API).
  - Agent-policy review: `SubmissionDetailScreen.test.tsx` › `agent-policy submission offers no decision and explains why`, `ReviewQueueScreen.test.tsx` › `agent-policy items are read-only and say who may review them`, and `reviews.spec.ts` › `owner cannot decide an agent-policy submission` (a real agent produces it; the owner's API approve gets 403 and the submission keeps its status and revision).
  - Complete history: `SubmissionHistory.test.tsx` › `submission history lists every submission with its decision`, `SubmissionDetailScreen.test.tsx` › `compares with the last rejected submission`, `review display uses the exact submitted revision`, and `reviews.spec.ts` › `reject, revise and resubmit shows every submission and decision` (the owner drives claim, plan, select, report, request changes, revise, report and approve in the browser; task phase and submission statuses checked through the API).
  - Focus: `components.test.tsx` (busy dialogs ignore Escape; focus falls back to the heading), `SubmissionDetailScreen.test.tsx` › `cancel closes the dialog and returns focus to its button`, and `reviews.spec.ts` › `review dialogs are keyboard operable and restore focus`.
- Accessibility: `a11y.spec.ts` audits Knowledge, document detail, the editor, the Review queue, a pending submission and task detail with documents and history, in both themes.
- Mutation checks: decision gating, the oldest-first sort, the earlier-only comparison, the new key after a 412 and unsafe report links in the submission view were each broken by hand; a named test failed every time.
- PR review (CodeRabbit on #118), fixed in `82e3033`; 20 new or changed tests fail when the earlier sources are restored, and `compare.test.ts` covers the new pairing module:
  - Paged lists (documents, revision history, submission history, proposals, task plans) keep loaded items when a later page fails and retry that page; the task plan list pages.
  - The editor starts a fresh draft when it moves to another document, keeps the draft through a failed background refresh, makes fields read-only while a save is in flight, and keeps the leave dialog in the conflict view.
  - The report dialog reads every page of task documents, cites the revision each checked row shows, and explains a task that fails to load; a changed retry after a recorded report explains that it was recorded and ends the lease on close, without resending under a new key.
  - The capped review queue shows the oldest pending submissions, matching its notice; a task title that fails says so instead of loading forever.
  - The comparison keeps every cited revision when a document is cited more than once (`compare.ts`), and shows rejection-reason, title and cited-revision failures with a retry.

Limitations and temporary interfaces:

- At 320 CSS px the new screens' content fits (it ends at 304 px). The shared header from step 016 was 348 px wide on every route, so pages scrolled sideways; its actions now wrap below the brand, and `shell.spec.ts` › `the shell fits 320 CSS px without horizontal scrolling` fails on the old CSS and passes now.
- Locally, Chromium's system libraries were not installed; the E2E runs used the Debian packages extracted into a private directory via `LD_LIBRARY_PATH`. CI installs them with `playwright install --with-deps`.
- No SSE: the UI invalidates after its own mutations, and other actors' changes appear on refetch or window focus until [020](020-ui-live-settings.md).

Next eligible step: [020](020-ui-live-settings.md).
