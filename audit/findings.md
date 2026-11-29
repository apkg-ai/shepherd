# Findings

This register covers revision `0a287ff080d74eb5ba1614e522a444f89bddf53d`. Each location points to a cause or the code that makes it reachable. The evidence identifies which consequences were observed and which follow from the code. The numbering is stable within this report.

<a id="a01"></a>

## A01 · High · Restore installs a database with broken relationships

**Impact.** An operator can replace a functioning installation with a backup that passes its manifest hashes and SQLite page checks but cannot serve its tasks.

**Evidence.** Twice, a disposable backup with an orphaned task returned “ok” from integrity_check and two rows from foreign_key_check. The release restore command exited 0. After restart the task endpoint returned 503. The restore left a recovery directory.

**Correction.** Run foreign_key_check and required schema/domain checks on the staged snapshot before moving any live file. Cover both the successful restore and rejection with the original database still active.

**Source.** [core/shepherd-core/src/storage/maintenance.rs:305](../core/shepherd-core/src/storage/maintenance.rs#L305) · [core/shepherd-core/src/storage/maintenance.rs:185](../core/shepherd-core/src/storage/maintenance.rs#L185)

<a id="a02"></a>

## A02 · High · An interrupted restore can boot as a new, empty installation

**Impact.** A process interruption between the old-file moves and the new-file installs leaves the live directory empty. On the next start the daemon creates a new identity and database. Subsequent writes can diverge from the preserved project history.

**Evidence.** Modeled the exact on-disk state between those two loops using an ordinary full backup. Two release-daemon restarts reported pass with zero projects and a changed owner token. The original DB was recoverable. This verifies restart behavior at that boundary. Power-loss durability was not measured.

**Correction.** Persist a restore journal before the first rename. At startup finish or roll back the identified swap while holding the daemon lock, before deciding that the directory is new.

**Source.** [core/shepherd-core/src/storage/maintenance.rs:381](../core/shepherd-core/src/storage/maintenance.rs#L381) · [core/shepherd-core/src/storage/maintenance.rs:396](../core/shepherd-core/src/storage/maintenance.rs#L396) · [core/shepherd-server/src/main.rs:122](../core/shepherd-server/src/main.rs#L122)

<a id="a03"></a>

## A03 · Medium · Legacy event revisions are repaired only in a unit test

**Impact.** Upgraded installations can serve session and review history with revision zero, violating the event schema for REST and SSE consumers. Fresh installations conceal the defect.

**Evidence.** The release dep-info and _sqlx_migrations table both contained only five migrations. After actual daemon restart both historical event types still had resource_revision 0 in the live history response. The SQL-file-only unit test passed.

**Correction.** Register migration 20261025000001 in the production migrator. Test a real upgrade through Store::open with legacy rows and validate the returned history.

**Source.** [core/shepherd-core/src/storage/connect.rs:304](../core/shepherd-core/src/storage/connect.rs#L304) · [core/shepherd-core/src/storage/connect.rs:1023](../core/shepherd-core/src/storage/connect.rs#L1023) · [core/shepherd-core/migrations/20261025000001_immutable_event_revision.sql:3](../core/shepherd-core/migrations/20261025000001_immutable_event_revision.sql#L3)

<a id="a04"></a>

## A04 · Medium · The daemon links an affected bundled SQLite

**Impact.** The release embeds libsqlite3-sys 0.37.0 with SQLite 3.51.3. RustSec reports possible local process-memory disclosure when SQLite opens an affected database/WAL pair. Restore opens the source database and the daemon opens installation databases. Exposure depends on the files supplied to those paths.

**Evidence.** cargo-audit and OSV both identified RUSTSEC-2026-0459. The release feature tree contains libsqlite3-sys/bundled and the bundled header identifies 3.51.3. The affected library is present in the release. Exposure requires opening database files from a less trusted source. [RustSec advisory](https://rustsec.org/advisories/RUSTSEC-2026-0459.html)

**Correction.** Upgrade the compatible SQLx/SQLite dependency chain to a binding that bundles the fix (libsqlite3-sys 0.39.0 or later). Verify the embedded version and repeat migration, WAL and restore gates.

**Source.** [core/Cargo.lock:1259](../core/Cargo.lock#L1259) · [core/shepherd-core/Cargo.toml:21](../core/shepherd-core/Cargo.toml#L21) · [core/shepherd-core/src/storage/maintenance.rs:278](../core/shepherd-core/src/storage/maintenance.rs#L278)

<a id="a05"></a>

## A05 · Medium · The graph’s Remove dependency action always fails

**Impact.** The dialog sends an idempotency key and omits the edge revision. A user can create a dependency in the graph but cannot remove it there.

**Evidence.** Against an existing dependency, the browser helper’s headers yielded 428. Adding the edge’s quoted revision to the same operation yielded 200. Repeated on a fresh database. Both scoped and project graphs use this dialog.

**Correction.** Carry the dependency revision from the selected edge into the confirmation and send If-Match. Add a real create → remove graph test asserting that the edge disappears.

**Source.** [ui/src/screens/graph/GraphActions.tsx:56](../ui/src/screens/graph/GraphActions.tsx#L56) · [core/shepherd-server/src/middleware/gate.rs:182](../core/shepherd-server/src/middleware/gate.rs#L182)

<a id="a06"></a>

## A06 · Medium · Hierarchy screens silently stop at the first API page

**Impact.** With the default page size, the 51st project cannot be discovered from Home. The same first-page assumption hides goals, epics, tasks and selectable task types. Filters operate on the fetched subset, so they can display a false empty state. The list fallback for a large graph has the same limit.

**Evidence.** With 51 projects, the live API returned pages of 50 and 1. Chromium displayed 50 project links and zero links to the 51st. Traced the same single-page hooks through ProjectOverviewScreen, ProjectGraphView, GoalDetailScreen, EpicDetailScreen, TabsView and TaskFormScreen.

**Correction.** Expose cursor pagination on each level and in selectors. Apply filters across the requested collection and make further results discoverable when the current page has no matches.

**Source.** [ui/src/screens/projects/ProjectListScreen.tsx:25](../ui/src/screens/projects/ProjectListScreen.tsx#L25) · [ui/src/screens/graph/TabsView.tsx:171](../ui/src/screens/graph/TabsView.tsx#L171) · [ui/src/screens/tasks/TaskFormScreen.tsx:50](../ui/src/screens/tasks/TaskFormScreen.tsx#L50)

<a id="a07"></a>

## A07 · Medium · Task context can exceed the documented 256 KiB wire limit

**Impact.** Budgeting uses empty reason/action arrays and placeholder booleans. HTTP conversion adds the real caller-specific eligibility after budgeting. Clients can receive an oversized successful context.

**Evidence.** Twice, a valid selected plan with 64,954 four-byte Unicode characters returned HTTP 200 and 262,421 response bytes against a 262,144-byte ceiling. One extra character changed the response to 422. The fixture varied body length in an isolated DB after creating and selecting the plan through the API.

**Correction.** Measure the actual serialized caller-specific mandatory fields and optional sections within one snapshot. Recheck the exact boundary on the final HTTP response.

**Source.** [core/shepherd-core/src/queries/context/measure.rs:44](../core/shepherd-core/src/queries/context/measure.rs#L44) · [core/shepherd-server/src/handlers/claims/mod.rs:21](../core/shepherd-server/src/handlers/claims/mod.rs#L21)

<a id="a08"></a>

## A08 · Medium · The maximum supported graph blocks browser interaction for seconds

**Impact.** Synchronous Dagre layout and the mounted graph occupy the main thread. The documented 2-second interactive target was missed before the first node became visible.

**Evidence.** A 2,000-task, 4,000-edge graph returned HTTP 200. Three release-UI runs took 5.59–5.92 s to show a node and 6.68–6.99 s to open its panel by keyboard. Chromium registered a single long task of at least 4.2 s each time. The four-task control accepted the same interaction in 0.91 s. See verification for topology and runner.

**Correction.** Provide a paginated usable view during layout, move layout off the main thread, and limit mounted off-screen nodes and edges. Retest the same keyboard interaction and tracing workload.

**Source.** [ui/src/lib/graphLayout.ts:119](../ui/src/lib/graphLayout.ts#L119) · [ui/src/screens/graph/GraphScreen.tsx:115](../ui/src/screens/graph/GraphScreen.tsx#L115) · [ui/src/screens/graph/GraphScreen.tsx:348](../ui/src/screens/graph/GraphScreen.tsx#L348)

<a id="a09"></a>

## A09 · Medium · Lists and task context mix multiple database snapshots

**Impact.** A concurrent update can make a work item ineligible between filtering and serialization, or pair a newer task with an older selected plan in its context. The duplicate snapshot loading also adds read work.

**Evidence.** Transaction trace: list_work filters inside one transaction and commits. The handler discards its task and eligibility, then opens a second transaction for those IDs. Context assembly completes one read transaction, then fetches task and epic views in two more. The same-row replay exception documented for task mutations does not provide snapshot consistency for these GETs. In an isolated debug build, a scheduling barrier paused the ordinary HTTP context handler after its first read. A second HTTP client selected a new plan before the handler continued. The resulting 200 contained the old selected document and the new task pointer.

**Correction.** Build caller-specific wire inputs before ending the original read transaction. Exercise a paused reader and an intervening writer, and assert relationships, filters and views agree within each response.

**Source.** [core/shepherd-server/src/handlers/claims/mod.rs:20](../core/shepherd-server/src/handlers/claims/mod.rs#L20) · [core/shepherd-server/src/handlers/claims/work.rs:51](../core/shepherd-server/src/handlers/claims/work.rs#L51) · [core/shepherd-server/src/handlers/hierarchy/tasks.rs:74](../core/shepherd-server/src/handlers/hierarchy/tasks.rs#L74) · [core/shepherd-server/src/handlers/hierarchy/epics.rs:69](../core/shepherd-server/src/handlers/hierarchy/epics.rs#L69)

<a id="a10"></a>

## A10 · Medium · A full backup can succeed without the key needed to use it

**Impact.** An owner can archive a degraded installation and discover during recovery that the purported full backup starts only in diagnostic mode.

**Evidence.** Moved the replay key aside in a disposable installation. Backup and restore each exited 0 and the manifest listed only the database and owner token. The restored daemon reported fail. Repeated with a fresh fixture.

**Correction.** Require and validate both credentials for a full recoverable backup. If a degraded snapshot is supported, expose that status explicitly at backup and restore.

**Source.** [core/shepherd-core/src/storage/maintenance.rs:133](../core/shepherd-core/src/storage/maintenance.rs#L133) · [core/shepherd-core/src/storage/maintenance.rs:227](../core/shepherd-core/src/storage/maintenance.rs#L227)

<a id="a11"></a>

## A11 · Medium · A one-component relative backup destination is deleted after creation

**Impact.** Running backup --output daily fails after doing the backup work. The cleanup removes the completed directory, leaving the user without the requested backup.

**Evidence.** Two release runs from fresh temporary working directories returned exit 1 and ENOENT for daily. Both ./daily2 and an absolute destination exited 0. Path::parent yields an empty path for daily and the final directory sync opens it.

**Correction.** Resolve an empty parent to the current directory before syncing. Test all three equivalent destination forms through the CLI.

**Source.** [core/shepherd-core/src/storage/maintenance.rs:162](../core/shepherd-core/src/storage/maintenance.rs#L162) · [core/shepherd-core/src/storage/maintenance.rs:97](../core/shepherd-core/src/storage/maintenance.rs#L97)

<a id="a12"></a>

## A12 · Medium · Startup omits relationship checks and health can report pass on damaged data

**Impact.** Health reflects the startup mode. A monitor can report a functional service while reads return integrity failures.

**Evidence.** After the inconsistent restore in A01, the release server returned 200 with status pass while getTask returned 503 on the damaged task. The normal health branch performs no storage check. A separate missing-key control reported fail. The documented startup integrity checks include foreign keys. The initializer verifies schema identity and runs migrations without checking foreign keys.

**Correction.** Check database readiness and required startup invariants, and expose known integrity failures via health. Keep the probe cheap enough for normal polling.

**Source.** [core/shepherd-server/src/handlers/mod.rs:23](../core/shepherd-server/src/handlers/mod.rs#L23) · [core/shepherd-core/src/storage/connect.rs:343](../core/shepherd-core/src/storage/connect.rs#L343)

<a id="a13"></a>

## A13 · Medium · Expired idempotency records accumulate under normal key usage

**Impact.** Ordinary commands generate a new key. Expired encrypted response bodies therefore continue consuming database and backup space after the seven-day replay window.

**Evidence.** Code search found only a same-actor, same-key expired-row delete. In two fixtures, 60 expired rows remained after a successful new-key command. Lookup correctly ignores them, so this finding concerns retention and disk growth.

**Correction.** Prune expired keys across actors in bounded batches with a suitable expiry index. Test retention of live keys and removal of unrelated expired keys.

**Source.** [core/shepherd-core/src/storage/rows.rs:107](../core/shepherd-core/src/storage/rows.rs#L107) · [core/shepherd-core/src/storage/rows.rs:145](../core/shepherd-core/src/storage/rows.rs#L145)

<a id="a14"></a>

## A14 · Medium · A missing task or epic can leave its edit screen loading indefinitely

**Impact.** For a valid project and a missing child, an absent parent ID or disabled dependent query keeps the loading branch true before the component can display the failed request.

**Evidence.** In Chromium both missing-entity edit routes completed their API request with 404, showed Loading… and rendered zero alerts. The missing-ID predicates remain true after the request settles.

**Correction.** Handle failed upstream queries before testing readiness of dependent queries. Verify a missing child and a failing parent each display a recoverable error.

**Source.** [ui/src/screens/tasks/TaskFormScreen.tsx:55](../ui/src/screens/tasks/TaskFormScreen.tsx#L55) · [ui/src/screens/epics/EpicFormScreen.tsx:44](../ui/src/screens/epics/EpicFormScreen.tsx#L44)

<a id="a15"></a>

## A15 · Medium · Form validation failures can produce no visible message

**Impact.** Schema errors map to keys such as body.name while fields look up name. Domain validation can omit the errors array, and several forms discard the available detail for 422. Users can see a failed submission with no explanation.

**Evidence.** A real empty-name request returned /body/name. A whitespace name and a missing task type returned 422 with detail and no errors array. Traced both shapes into fieldErrors and the form renderers. The create and update paths share this behavior.

**Correction.** Normalize body pointers to form paths, preserve a form-level fallback, and test both kinds of real server response.

**Source.** [ui/src/api/problem.ts:52](../ui/src/api/problem.ts#L52) · [ui/src/lib/useEntityForm.ts:110](../ui/src/lib/useEntityForm.ts#L110) · [core/shepherd-server/src/middleware/problem.rs:55](../core/shepherd-server/src/middleware/problem.rs#L55)

<a id="a16"></a>

## A16 · Medium · Browser task claims leave users without a usable lease action

**Impact.** The UI can acquire an exclusive lease but offers no way to renew, release or report with its returned token. Other workers wait until expiry or administrative intervention.

**Evidence.** The live claim returned an active claim and a lease. The component only invalidates the task after settlement and exposes no token-consuming actions. The source explicitly records this as a deferred follow-up, but the acquisition action already ships.

**Correction.** Deliver the in-memory lease lifecycle and user-visible release/report flow, or defer exposing the acquire action until its consumer exists.

**Source.** [ui/src/screens/tasks/detail/TaskActions.tsx:63](../ui/src/screens/tasks/detail/TaskActions.tsx#L63) · [ui/src/screens/tasks/detail/TaskActions.tsx:76](../ui/src/screens/tasks/detail/TaskActions.tsx#L76)

<a id="a17"></a>

## A17 · Low · An active-claim link navigates to a nonexistent task

**Impact.** The claimed gate carries a claim UUID, which the UI inserts into a task detail URL. Following a blocker link takes the user to a 404.

**Evidence.** After claiming a real task, Chromium rendered the reason link with the claim ID. Fetching that task URL returned 404. The task-prerequisite reason correctly uses a task ID.

**Correction.** Use resource-kind-aware links. Link a claim to a supported claims view or show its reason as plain text.

**Source.** [ui/src/components/EligibilityPanel.tsx:11](../ui/src/components/EligibilityPanel.tsx#L11) · [core/shepherd-core/src/workflow/eligibility.rs:364](../core/shepherd-core/src/workflow/eligibility.rs#L364)

<a id="a18"></a>

## A18 · Low · The production CSP blocks the pre-paint theme script

**Impact.** The browser rejects the theme initializer, so it cannot apply a persisted preference before React starts. This can flash the wrong theme even when the final rendered theme is correct.

**Evidence.** Chromium logged the inline-script CSP error when loading the served release index. Browser tests of the final theme still passed.

**Correction.** Move the initializer into a same-origin external asset loaded before paint, or authorize its exact content with a hash. Keep the existing script policy restrictive.

**Source.** [ui/index.html:8](../ui/index.html#L8) · [core/shepherd-server/src/middleware/gate.rs:55](../core/shepherd-server/src/middleware/gate.rs#L55)

<a id="a19"></a>

## A19 · Low · Standards-compliant CRLF event frames are silently discarded

**Impact.** The Rust client recognizes only a double LF delimiter. It may wait until disconnect and report clean EOF after receiving a valid CRLF event. The bundled daemon uses LF.

**Evidence.** Changed only the framing of the existing split-UTF-8 client fixture to CRLF in the isolated checkout. Twice the unchanged client returned None where the LF control returned the change. [Event stream grammar](https://html.spec.whatwg.org/multipage/server-sent-events.html#parsing-an-event-stream)

**Correction.** Handle LF, CRLF and CR incrementally across chunks and retain an unconsumed scan position. Test equivalent input under all three terminators.

**Source.** [core/shepherd-client/src/streaming.rs:109](../core/shepherd-client/src/streaming.rs#L109)

<a id="a20"></a>

## A20 · Low · Late cursor pages revisit earlier rows in the same index

**Impact.** The expanded OR predicate can stop SQLite from seeking to the sort tuple. Successive pages then do increasing work even when the result size stays fixed.

**Evidence.** With the bundled SQLite source and the production task index, the ID projection took 635 VM instructions at the start and 14,982 at offset 1,800 for 51 rows. A row-value seek used 638 at offset 1,800. With the full production task projection, the late-page counts were 18,212 and 2,068 for identical ordered rows. EXPLAIN showed the tuple constraint only for the second form. End-to-end p95 still passed on the measured workload.

**Correction.** Use a row-value comparison matching the index and sort direction. Verify plans, returned IDs and timing for early and late pages.

**Source.** [core/shepherd-core/src/queries/hierarchy.rs:769](../core/shepherd-core/src/queries/hierarchy.rs#L769) · [core/shepherd-core/src/queries/mod.rs:104](../core/shepherd-core/src/queries/mod.rs#L104)

<a id="a21"></a>

## A21 · Low · Listing claims for a missing project reports success

**Impact.** Clients cannot distinguish an empty claims list from a stale or mistyped project ID. Route membership also loses precedence over cursor errors.

**Evidence.** Twice, listClaims returned 200 and an empty list for both a real empty project and a nonexistent project. listWork on the nonexistent project returned 404. The claims query only scopes rows through a subquery.

**Correction.** Validate the route project within the read transaction before decoding the cursor, consistent with the other project-scoped lists.

**Source.** [core/shepherd-core/src/queries/claims.rs:79](../core/shepherd-core/src/queries/claims.rs#L79) · [core/shepherd-server/src/handlers/claims/leases.rs:123](../core/shepherd-server/src/handlers/claims/leases.rs#L123)

<a id="a22"></a>

## A22 · Low · Resource revisions can wrap negative on the wire

**Impact.** At the signed 32-bit contract limit a valid update can commit while its wire revision becomes negative. A caller using that revision cannot satisfy the next precondition.

**Evidence.** Seeded the maximum valid int32 project revision into a disposable DB. PATCH with the correct quoted revision returned 200 and revision −2147483648 in two release runs. This is a boundary case for long-lived or restored resources.

**Correction.** Use a consistent checked revision type and reject overflow before modifying storage. Apply the same rule to casts and emitted events.

**Source.** [core/shepherd-core/src/model/mod.rs:288](../core/shepherd-core/src/model/mod.rs#L288) · [core/shepherd-server/src/convert/hierarchy.rs:67](../core/shepherd-server/src/convert/hierarchy.rs#L67)

<a id="a23"></a>

## A23 · Medium · Debug formatting of public wire types includes credentials

**Impact.** A library caller that debug-logs a generated login or grant can record an owner credential or usable lease. The ordinary Client and CallOptions redactions do not cover these data objects.

**Evidence.** A disposable Rust test formatted types::SessionLogin with a synthetic sentinel and found it in the result on two runs. Inspected Debug derives and String fields on both generated grant types and the core claim grant. The regenerated client declarations are in `core/shepherd-client/src/generated/types.rs` at lines 1174 (ClaimGrant), 2067 (AgentToken) and 2264 (SessionLogin). No real tokens were logged or observed in daemon logs.

**Correction.** Provide redacted Debug for secret-bearing public types through supported generation or adapter types. Add sentinel assertions covering arguments and returned grants.

**Source.** [core/shepherd-client/src/lib.rs:19](../core/shepherd-client/src/lib.rs#L19) · [openapi/shepherd.yaml:16132](../openapi/shepherd.yaml#L16132) · [core/shepherd-core/src/model/claim.rs:155](../core/shepherd-core/src/model/claim.rs#L155)

<a id="a24"></a>

## A24 · Low · Project-level claim listing scans the global claims table and sorts

**Impact.** Reading a page for one project can cost work proportional to claim history across all projects. Each page also needs a temporary sort.

**Evidence.** EXPLAIN QUERY PLAN for the project-membership and ordering query reported SCAN claims and USE TEMP B-TREE FOR ORDER BY. The partial unique index covers active claims only. This is a query-plan finding without a claimed latency breach.

**Correction.** Design an indexed project/time access path for claim history and confirm the query plan on projects with uneven retained history.

**Source.** [core/shepherd-core/src/queries/claims.rs:89](../core/shepherd-core/src/queries/claims.rs#L89) · [core/shepherd-core/src/queries/claims.rs:123](../core/shepherd-core/src/queries/claims.rs#L123)

<a id="a25"></a>

## A25 · Low · Unrelated writes wake every project event stream

**Impact.** Streams on idle projects perform database work when other projects change. Login and idempotent replays can also wake them even when no new project event exists. The cost grows with subscribers.

**Evidence.** Both transaction success paths broadcast the global watermark. Each awake producer calls replay_events, which checks membership, global high water, age, backlog and rows even for an empty page. Burst coalescing reduces notifications arriving together.

**Correction.** Signal only newly committed events and include their project IDs. Measure idle-project replay query counts with several subscribers.

**Source.** [core/shepherd-core/src/commands/mod.rs:99](../core/shepherd-core/src/commands/mod.rs#L99) · [core/shepherd-server/src/handlers/events.rs:189](../core/shepherd-server/src/handlers/events.rs#L189) · [core/shepherd-core/src/queries/history.rs:170](../core/shepherd-core/src/queries/history.rs#L170) · [core/shepherd-core/src/commands/mod.rs:130](../core/shepherd-core/src/commands/mod.rs#L130)

<a id="a26"></a>

## A26 · Low · Topology caching can retain a deleted dependency ID

**Impact.** If a second client deletes and recreates an edge with the same endpoints between refetches, React can keep the old edge ID. Selection and removal target the old resource even though the layout is still valid.

**Evidence.** In a Chromium recheck, deleting and recreating the edge returned 200 and 201. A subsequent graph refetch contained the replacement ID, while the DOM retained one element for the old ID and zero for the new ID. The dependency portion of the cache key includes endpoint pairs only. The cached layout stores raw edge IDs and edges are later taken directly from layout.edges. Recreating an edge generates a fresh ID in the core.

**Correction.** Cache geometry independently from edge identity and revisions, or include identity in the cache key. Test a refetch with identical endpoints and a replacement ID.

**Source.** [ui/src/lib/graphLayout.ts:152](../ui/src/lib/graphLayout.ts#L152) · [ui/src/screens/graph/GraphScreen.tsx:117](../ui/src/screens/graph/GraphScreen.tsx#L117)

<a id="a27"></a>

## A27 · Low · Transport failures can multiply into twelve browser requests

**Impact.** A GET that repeatedly fails at the transport layer can perform four attempts for each of three query attempts, prolonging the error state and increasing load during an outage.

**Evidence.** The fetch retry loop accepts TypeError and retries three times. The global query retry predicate excludes storage_busy and client errors, but accepts the final TypeError twice. A focused test with a rejecting fetch counted twelve calls.

**Correction.** Assign network retries to one layer and test the combined query-provider and transport path with a fixed attempt budget.

**Source.** [ui/src/api/client.ts:39](../ui/src/api/client.ts#L39) · [ui/src/lib/queryClient.tsx:22](../ui/src/lib/queryClient.tsx#L22)

<a id="a28"></a>

## A28 · Medium · A concurrently edited task policy can be silently reverted on conflict retry

**Impact.** When only the title was edited locally, a conflict refetch changes the initial-policy props while local policy state still holds the earlier values. The next submit treats those stale values as user edits and can undo the other writer’s changes.

**Evidence.** In two Chromium runs, the user changed only the title while a second caller set planning_required to true (HTTP 200). The original save returned 412. After “Save anyway” and resubmission, Chromium sent planning_required=false, the server returned 200 and a fresh GET confirmed false. The conflict view showed only the title and description.

**Correction.** Track dirty state for each setting or freeze the edit baseline and merge fresh values for untouched fields. Cover a remote policy-only change with a local title-only retry.

**Source.** [ui/src/lib/useEntityForm.ts:147](../ui/src/lib/useEntityForm.ts#L147) · [ui/src/screens/tasks/TaskFormScreen.tsx:207](../ui/src/screens/tasks/TaskFormScreen.tsx#L207)

<a id="a29"></a>

## A29 · Low · The project READMEs misstate what the daemon stores and serves

**Impact.** An operator following the quickstart is told that the process writes no user data. That can affect backup and data-directory decisions. The documented route and project stage descriptions are also stale.

**Evidence.** The release binary created a persistent SQLite database and credential files, and the mounted contract contained 68 operations. The production bundle and Playwright exercised hierarchy, identity and graph routes.

**Correction.** Document the actual data directory, persistent contents, supported maintenance commands and currently served surface.

**Source.** [README.md:21](../README.md#L21) · [ui/README.md:5](../ui/README.md#L5)

<a id="a30"></a>

## A30 · Low · The release depends on an unmaintained time library

**Impact.** Chrono 0.4.45 supplies timestamps used by the daemon and participates in the public and generated models. Upstream maintenance status affects future fixes.

**Evidence.** Both scanners reported RUSTSEC-2026-0543. RustSec classifies it as informational and lists no patched release. The release dependency tree contains chrono. No runtime exploit or date-calculation defect is asserted. [RustSec advisory](https://rustsec.org/advisories/RUSTSEC-2026-0543.html)

**Correction.** Track migration of the runtime and generated wire timestamps to a maintained implementation, preserving RFC 3339 and stored timestamp semantics.

**Source.** [core/Cargo.lock:327](../core/Cargo.lock#L327) · [core/shepherd-core/Cargo.toml:16](../core/shepherd-core/Cargo.toml#L16)

<a id="a31"></a>

## A31 · Low · Archived-only scopes appear empty in the graph UI

**Impact.** An operator cannot inspect the graph of a goal or epic once all its children are archived, even though the API retains the nodes and their dependencies.

**Evidence.** Both screens request the default active collection, disable the graph query on an empty page and render the empty-state branch. The core graph query includes archived nodes and the passing graphs_include_archived_nodes_with_their_gate test exercises this behavior. In a release fixture with just one archived task, the default list returned zero tasks and the graph returned one node. Chromium displayed “No tasks yet” and made zero graph requests.

**Correction.** Base graph availability on the graph response or an inclusive count. Test one archived-only goal and one archived-only epic.

**Source.** [ui/src/screens/goals/GoalDetailScreen.tsx:40](../ui/src/screens/goals/GoalDetailScreen.tsx#L40) · [ui/src/screens/epics/EpicDetailScreen.tsx:47](../ui/src/screens/epics/EpicDetailScreen.tsx#L47) · [core/shepherd-core/src/queries/graph.rs:274](../core/shepherd-core/src/queries/graph.rs#L274)

<a id="a32"></a>

## A32 · Low · Project graph expansion fails without explaining the error

**Impact.** A failed expansion, including a graph above the size limit, collapses the goal. The user sees neither the reason nor a direct retry or list fallback for that goal.

**Evidence.** Followed the expanded-goal request from its enabled flag through the effect that clears the ID. Only failure of the top-level goals query renders ErrorState. The scoped graph has a separate error path. In Chromium a controlled 422 on the expanded goal request returned the Show epics button to its collapsed state, with zero alerts.

**Correction.** Keep the selected goal and show the failed operation with its retry and the appropriate list link.

**Source.** [ui/src/screens/graph/ProjectGraphView.tsx:327](../ui/src/screens/graph/ProjectGraphView.tsx#L327) · [ui/src/screens/graph/ProjectGraphView.tsx:353](../ui/src/screens/graph/ProjectGraphView.tsx#L353)

<a id="a33"></a>

## A33 · Low · Repeated IDs in a public batch read report a missing entity

**Impact.** Library callers collecting IDs from overlapping sources cannot use task_views or epic_views to preserve their requested order. One repeated ID fails the entire batch. The current HTTP lists supply unique IDs.

**Evidence.** A core fixture read an existing task and epic individually. Passing each existing ID twice to its batch method then returned DomainError::NotFound. Both methods remove the first occurrence from the map.

**Correction.** Support repeated keys when reconstructing results, or validate duplicates up front and document a clear input error.

**Source.** [core/shepherd-core/src/queries/views.rs:55](../core/shepherd-core/src/queries/views.rs#L55) · [core/shepherd-core/src/queries/views.rs:98](../core/shepherd-core/src/queries/views.rs#L98)

<a id="a34"></a>

## A34 · Low · Wire generation masks formatting errors in handwritten Rust

**Impact.** The pull request gate can pass source that violates the formatting rules. A local developer running regeneration can also acquire unrelated edits.

**Evidence.** In the isolated clone, introduced a spacing change in the client library. cargo fmt --check failed before the composite generation step. After the unmodified generation script the same check passed and the handwritten file matched HEAD.

**Correction.** Format only generated modules during regeneration or check the handwritten diff before formatting. Keep the generator reproducible.

**Source.** [scripts/regen-generated.sh:16](../scripts/regen-generated.sh#L16) · [.github/workflows/quality-gates.yaml:53](../.github/workflows/quality-gates.yaml#L53)

<a id="a35"></a>

## A35 · Low · The generated TypeScript events call attempts to parse SSE as JSON

**Impact.** Consumers of the generated getEvents operation wait for the stream to finish and then get a JSON parse error. The current app does not import this generated operation.

**Evidence.** The generated getEvents at `ui/src/api/generated/events/events.ts:70` returns shepherdFetch<string>. A focused Vitest call with a closed text/event-stream response rejected with SyntaxError. Current release source maps omit this tag module.

**Correction.** Generate a streaming adapter for this operation or exclude it and expose a dedicated typed event consumer.

**Source.** [ui/orval.config.ts:19](../ui/orval.config.ts#L19) · [ui/src/api/client.ts:80](../ui/src/api/client.ts#L80) · [openapi/shepherd.yaml:13388](../openapi/shepherd.yaml#L13388)

<a id="a36"></a>

## A36 · Medium · An empty XDG data setting creates the database under the working directory

**Impact.** An empty XDG_DATA_HOME resolves to a relative path. Starting from a different directory can silently select another installation. Conversely, a service with an explicit absolute XDG_DATA_HOME and no HOME cannot start. This affects the Linux default without --data-dir.

**Evidence.** Two clean release runs created shepherd/v1/owner-token and the database in the temporary working directory with an empty XDG value. Both returned pass from health. With an absolute XDG value and HOME absent, both exited 1 reporting HOME is not set.

**Correction.** Honor absolute, nonempty XDG_DATA_HOME first. Resolve the home fallback only when needed. Test unset, empty, relative and absolute settings.

**Source.** [core/shepherd-server/src/main.rs:61](../core/shepherd-server/src/main.rs#L61) · [core/shepherd-server/src/main.rs:66](../core/shepherd-server/src/main.rs#L66)

<a id="a37"></a>

## A37 · Low · A failed maintenance invocation changes existing directory permissions

**Impact.** A mistyped --data-dir can revoke group and other access to an unrelated directory before the operator learns that it contains no database.

**Evidence.** Twice, backup on an existing empty 0755 test directory exited 1 and left it at 0700. All subcommands resolve and chmod the path before opening the database.

**Correction.** Apply restrictive modes when creating new application directories. Validate pre-existing targets before changing permissions and surface the corrective action to the operator.

**Source.** [core/shepherd-server/src/main.rs:82](../core/shepherd-server/src/main.rs#L82) · [core/shepherd-server/src/main.rs:91](../core/shepherd-server/src/main.rs#L91)

<a id="a38"></a>

## A38 · Low · SIGTERM terminates the daemon without draining requests

**Impact.** A service manager stopping the daemon can cut off responses and event streams immediately. A client may have to determine whether its in-flight write committed by replaying the request.

**Evidence.** Two release daemons exited via signal 15 on SIGTERM. The only serve call awaits Axum directly and has no signal or bounded drain handler. The plan schedules graceful shutdown separately. No committed-data loss was observed.

**Correction.** Handle SIGTERM and SIGINT, stop accepting new work, and drain with the documented deadline. Test a request spanning shutdown.

**Source.** [core/shepherd-server/src/main.rs:191](../core/shepherd-server/src/main.rs#L191)

<a id="a39"></a>

## A39 · Low · The daemon emits no request completion record

**Impact.** Operators cannot correlate a client request ID with its operation, duration and result in daemon logs when investigating a production failure.

**Evidence.** On two boots a completed health request left only startup output on stdout/stderr. Traced the serving layers and found no access logger. The Rust client debug logs only outgoing client requests. Structured daemon logs are planned separately.

**Correction.** Emit one structured completion event with the request ID, operation, duration and result. Test log content using synthetic credentials and user text to ensure sensitive fields stay excluded.

**Source.** [core/shepherd-server/src/main.rs:187](../core/shepherd-server/src/main.rs#L187) · [core/shepherd-server/src/lib.rs:123](../core/shepherd-server/src/lib.rs#L123)

<a id="a40"></a>

## A40 · Low · Rust SSE connections accept an unrelated successful response

**Impact.** An accidental response from the wrong service or route can look like a clean disconnect, leaving consumers unaware that they never opened an event stream.

**Evidence.** A focused contract test used an ordinary 200 application/json response containing {}. The client reported a successful connection and next() returned clean EOF. Inspecting start_events confirmed that the success branch never checks Content-Type.

**Correction.** Require an event-stream media type on connection and resume. Surface an explicit protocol error and test a finite JSON response.

**Source.** [core/shepherd-client/src/transport.rs:278](../core/shepherd-client/src/transport.rs#L278) · [core/shepherd-client/src/streaming.rs:130](../core/shepherd-client/src/streaming.rs#L130)

<a id="a41"></a>

## A41 · Low · The core coverage gate counts the test assertions themselves

**Impact.** The reported core-unit percentage overstates how much compiled product logic the tests exercise. Adding well-covered fixture code can help a regression clear the 95% threshold.

**Evidence.** Inspected the emitted core-unit LCOV. In queries/views.rs, 190 of 264 instrumented lines fall in the trailing test module and all 190 count as hits. The reporter includes those records in the threshold. This example describes denominator composition, not a recomputed project-wide production percentage.

**Correction.** Publish a separate product-source denominator or isolate test code before applying a product coverage threshold. Keep the raw suite coverage available for comparison.

**Source.** [.github/workflows/quality-gates.yaml:97](../.github/workflows/quality-gates.yaml#L97) · [core/shepherd-core/src/queries/views.rs:110](../core/shepherd-core/src/queries/views.rs#L110)

<a id="a42"></a>

## A42 · Low · Release UI artifacts include source maps generated for test coverage

**Impact.** Bundling ui/dist as built adds 3,420,945 bytes of source maps to the 4,196,641-byte UI tree. Operators ship those files alongside the app. Ordinary page loads do not request them automatically.

**Evidence.** Summed file sizes in the release Vite output. Five generated maps include source content. Vite enables mapping unconditionally for a collector used only by the coverage job. The static file service exposes the distribution directory.

**Correction.** Enable source maps in the instrumented build or publish them separately as debugging artifacts. Confirm that the coverage run still maps back to source.

**Source.** [ui/vite.config.ts:8](../ui/vite.config.ts#L8) · [core/shepherd-server/src/lib.rs:116](../core/shepherd-server/src/lib.rs#L116)

<a id="a43"></a>

## A43 · Medium · Idle expired claims have no scheduled state change or event

**Impact.** Polling clients see expiry through calculated status. Event-driven consumers can retain the old active claim until another command touches it, since the daemon never initiates reconciliation on an idle task.

**Evidence.** Twice, a release fixture shortened the deadline of an active claim and then left the daemon idle for 12 seconds. The database row remained active, event count was unchanged and a subsequent listClaims returned expired. Inspected serving tasks and the command-triggered reconciler.

**Correction.** Schedule bounded expiry batches with the same transaction and event rules as command-driven cleanup. Test two sweep intervals on an otherwise idle project.

**Source.** [core/shepherd-core/src/commands/claims.rs:116](../core/shepherd-core/src/commands/claims.rs#L116) · [core/shepherd-server/src/main.rs:191](../core/shepherd-server/src/main.rs#L191) · [plan/04-workflow-state-machines.md:69](../plan/04-workflow-state-machines.md#L69)

<a id="a44"></a>

## A44 · Medium · Work discovery scans every candidate under a blocked epic

**Impact.** A valid empty work queue can be more expensive than a full page. Each request loads and evaluates candidates in batches until the project is exhausted although their shared parent precludes execution.

**Evidence.** In a 2,000-task project, ten concurrent readers of the same first execute page returned 50 tasks before blocking the parent and zero after the real block operation. A 100-request run rose from 88.41 to 752.88 ms p95. The 1,000-sample repeat returned 94.21 and 706.00 ms p95 respectively. [Benchmark controls](verification.md#performance-measurements)

**Correction.** Prefilter shared project and ancestor gates for the requested phase, retaining the evaluator as the final authority. Include empty and sparse queues in the latency gate.

**Source.** [core/shepherd-core/src/queries/work.rs:102](../core/shepherd-core/src/queries/work.rs#L102) · [core/shepherd-core/src/queries/work.rs:155](../core/shepherd-core/src/queries/work.rs#L155)

<a id="a45"></a>

## A45 · Low · Adding dependencies repeatedly reloads the entire scoped edge list

**Impact.** Inserting E valid dependencies into one initially empty scope reads E(E−1)/2 existing edges for cycle detection alone. String UUID parsing and adjacency allocation happen while the serialized writer is held.

**Evidence.** The creation path calls fetch_all before its cycle search and rebuilds an adjacency map over every row, even when the starting vertex has no outgoing dependencies. At 4,000 sequential inserts the count is 7,998,000 previously stored edge rows. This is a source-derived work count. The graph render benchmark bulk-seeded edges and does not measure their insertion latency.

**Correction.** Check reachability from the affected endpoint using indexed traversal and stop on a match. Preserve cycle detection inside the serialized mutation.

**Source.** [core/shepherd-core/src/commands/dependencies.rs:285](../core/shepherd-core/src/commands/dependencies.rs#L285) · [core/shepherd-core/src/dag.rs:19](../core/shepherd-core/src/dag.rs#L19)

<a id="a46"></a>

## A46 · Medium · Lease renewal judges expiry using time sampled before the write transaction

**Impact.** An ordinary writer waiting for another transaction can observe a claim that is already expired at serialization and still accept renewal using its earlier request timestamp. The documented expiry boundary is the transaction clock.

**Evidence.** Followed the HTTP command context into renew_claim. The closure reloads the claim after acquiring the writer, but compares its deadline against a captured ctx.now. Existing exact-expiry tests cover an uncontended writer. The reachable timing window is a source finding.

**Correction.** Read the injected clock after acquiring the transaction for state-sensitive checks. Keep request timestamps separately where needed and test the lock boundary using a controlled clock.

**Source.** [core/shepherd-server/src/convert/mod.rs:39](../core/shepherd-server/src/convert/mod.rs#L39) · [core/shepherd-core/src/commands/claims.rs:351](../core/shepherd-core/src/commands/claims.rs#L351)

<a id="a47"></a>

## A47 · Low · The Rust stream parser repeatedly scans and shifts previously buffered data

**Impact.** A fragmented frame requires an increasing scan of the same prefix on each read. A chunk with multiple complete frames repeatedly shifts the remaining bytes. Both patterns add avoidable copy or scan work.

**Evidence.** The delimiter scan always starts at byte zero after a chunk append. For N one-byte fragments before a terminator the unsuccessful search visits a triangular number of byte pairs. Vec::drain at the front moves the tail on each decoded frame. The per-frame buffer limit bounds absolute cost. No latency figure was inferred.

**Correction.** Keep the delimiter scan position and a consumed offset, then compact periodically. Benchmark ordinary fragmented and coalesced streams while retaining the existing byte cap.

**Source.** [core/shepherd-client/src/streaming.rs:109](../core/shepherd-client/src/streaming.rs#L109) · [core/shepherd-client/src/streaming.rs:110](../core/shepherd-client/src/streaming.rs#L110)
