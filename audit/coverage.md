# Scope and coverage

The audited source is `0a287ff080d74eb5ba1614e522a444f89bddf53d`. A clean clone supplied the release artifacts. The starting point was the Git tree and the actual Cargo and Vite outputs. This matters here because a checked-in migration is absent from the daemon, and several generated client modules are absent from the browser bundle. [File inventory](files.tsv) · [Migration omission](findings.md#a03)

## File accounting

| Inventory | Count | Evidence |
|---|---:|---|
| Tracked paths at the audited commit | 412 | Git tree, including source, migrations, contracts, tooling, tests, documentation, plans and earlier reviews |
| Regenerated files | 175 | Rust server and client generation plus Orval operations, models, validators and mocks. All 175 individual hashes matched on a second generation |
| Built and servable UI files | 18 | Complete Vite distribution, including the HTML, favicon, JavaScript, CSS and five source maps |
| First-party daemon compiler inputs | 100 | Native release binary dep-info, including Rust module trees, embedded SQL and the served OpenAPI document |
| First-party inputs across release Rust products | 106 | Union of daemon and three library dep-info files, including the independent public Rust client |
| UI source or type-import dependencies | 222 | Transitive relative imports from main.tsx, including side-effect CSS, routes, dynamic imports, type imports, generated dependencies and locale data |
| First-party sources named in JavaScript maps | 80 | Production source maps, including scoped CSS mappings. Tree-shaken types and CSS-only inputs can be reachable without appearing here |
| HTTP contract | 68 | 67 generated routes joined to a mounted Axum router plus the handwritten event stream |

The three file populations in the first three rows are disjoint and total 605 ledger entries. The remaining counts describe overlapping views of those entries. Each file has its SHA-256, byte size, scope and representative symbols or content. The line column is the union of available LCOV line observations after mapping suite paths to files. Empty cells mean the reports supplied no instrumented line denominator for that file. A line hit records execution only. [File ledger](files.tsv)

## Paths through the system

| Surface | Review and checks |
|---|---|
| Daemon startup and maintenance | Followed data-directory selection, modes and locking, identity provisioning and rotation, missing-key diagnostics, SQLite header/schema checks, migration registration, backup, staging, rollback and restart. Checked offline operations against temporary directories and the release binary. |
| Domain and persistence | Traced typed IDs, revisions, clocks, actor/lease handling, SQL parameter binding, command serialization, idempotency lookup and sealing, replay, scope guards, lifecycle transitions, dependencies, documents, reviews, counts and event emission. Compared transactions with the reads used to construct wire responses. Workspace tests cover concurrent claims, migrations, replay, workflow invariants and portability fixtures. |
| Read paths | Examined filtering, keyset pagination, caller-specific eligibility, graph size, archived nodes, context budgeting, work discovery, history and event streaming. Compared selective and sparse results, early and late cursors, small and maximum-size graphs. |
| HTTP boundary | Matched each contract method and path to its actual mount and trait implementation. Reviewed loopback binding, Host/Origin checks, CORS, bearer/session authentication, CSRF, conditional and idempotency headers, problem shaping, static fallback and generated body validation. Hurl, contract and browser suites exercise positive and negative paths. |
| Rust client | Matched all 68 operations to public entry points. Inspected URL restrictions, redirect/proxy configuration, credential representation, query and header construction, error decoding, retry policy, streamed frame buffering, disconnect and resume behavior. Focused fixtures checked Debug formatting and stream interoperability. |
| Browser | Followed session acquisition and expiry, route guards, shared query and mutation behavior, translations, form helpers and conflict handling, hierarchy screens, graph layout and interactions, CSS, theme, keyboard paths and error states. Checked the actual built application against the daemon as well as the component tests and axe suite. |
| Generated code | Compared the served spec, generated wire models, validation layer, route table, implementation signatures, generated browser calls and handwritten transport. Validated deterministic generation and compilation. Applied shared-pattern inspection to repetitive generated declarations. Manually traced module-specific exceptions including the streaming operation and secret-bearing types. |
| Build and release inputs | Reviewed Cargo/npm manifests and locks, generator configuration, Vite production options, JavaScript and CSS chunks, source maps, shipped static files, shell scripts and CI gate definitions. Distinguished the 70-operation planning contract from the 68-operation served contract. |

The operation ledger gives exact source positions for the contract, mounted route, server implementation and both client surfaces. These checks establish route coverage across all methods. A named reference in the handwritten UI identifies a symbol occurring in app source, which need not represent a distinct browser test. Generated files can be recreated with the two commands in the verification record. [Operations](operations.tsv) · [Verification](verification.md)

## Dependencies and boundaries

The dependency ledger records 277 Cargo entries, 269 root npm install entries and 396 UI npm install entries. npm may install a package at multiple logical paths. OSV's package counts use its own extraction and deduplication rules. Cargo scope comes from resolved normal and build graphs. Proc macros execute on the build host. Platform-conditional entries in the npm locks may be absent from a particular installation. The root npm production install tree was empty. The UI has nine declared production dependencies. Browser source maps and the installed production tree were also inspected. [Dependency ledger](dependencies.tsv)

The first-party review encompasses the configured release features and public client surface. The dependency review covers locked versions, selected features and targets, build/runtime use and published advisories. Third-party implementation internals received dependency-level review. Vendored browser code is represented by its package resolution and bundle evidence. Historical plans, previous reports and test-only helpers are identified separately in the ledger. Future CLI, MCP and portability HTTP operations have no corresponding mount at this revision.

Runtime observations were made on Linux x86-64 and Chromium. Other architecture resolutions were inspected through Cargo. Native macOS behavior, ARM binaries, other browsers, filesystem power-loss behavior and long-running production traffic remain unmeasured. The interrupted restore check modeled a precise on-disk boundary. Transaction and complexity findings identify the reachable ordering or amount of work in source where the report gives no measured incidence or latency. The inventory accounts for every first-party path. It cannot establish the absence of further defects.
