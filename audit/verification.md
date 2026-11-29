# Verification record

Revision `0a287ff080d74eb5ba1614e522a444f89bddf53d`, November 20, 2026. The build, dependency installation, instrumentation and focused checks ran in an isolated clone. HTTP and browser fixtures used loopback, disposable databases and synthetic credentials. A fixture change to on-disk data is identified below wherever it determines the result.

## Executed gates

Commands are relative to the repository root unless the directory is named. Native tools used the repository's pinned versions. The generator used openapi-to-rust 0.17.0 installed with its own lockfile. The project used Rust 1.98.1, Node 26.13.0, npm 11.20.0, Orval 8.39.0 and Vite 8.3.5.

| Area | Command or gate | Result |
|---|---|---|
| Dependency installation | `npm ci` at root and in `ui/` | Passed both lockfile installs |
| Generation | `scripts/regen-generated.sh` and, in `ui/`, `node --run generate:api` | Passed. Regenerated a second time and compared SHA-256 for every output. All 175 matched and tracked files had no diff |
| Rust release | In `core/`, `cargo build --release --locked --workspace` | Passed. Ran the resulting daemon for focused HTTP, maintenance and performance checks |
| Rust static checks | In `core/`, `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` | Passed. The separate formatting control in A34 found a sequencing problem in CI |
| Rust behavior | In `core/`, `cargo test --workspace` and the workspace doc-test gate | Passed, 766 tests. 381 were library/binary unit tests and 385 were integration tests. The doc-test harnesses contained zero examples |
| Focused contract and properties | `cargo test --package shepherd-server --test api -- contract` and `cargo test --package shepherd-core --test v1_property_invariants` | Passed, five contract cases and two property cases, counted in the workspace total |
| Contract and script quality | `node --run typecheck`, `node --run lint:spec`, `scripts/check-v1-contracts.sh`, `shellcheck scripts/*.sh` | Passed. Both served specs linted. The planning gate compiled generated Rust and TypeScript and rejected all four intentionally broken fixtures |
| Browser production build | In `ui/`, `node --run typecheck`, `node --run fmt:check`, `node --run lint`, `node --run build` | Passed. Lint reported three Fast Refresh warnings and two synchronous state-update warnings in ProjectGraphView |
| Browser unit tests | In `ui/`, `node --run test:unit:cov` | 409 passed across 36 test files |
| HTTP smoke and Hurl | `scripts/smoke.sh` and `scripts/hurl-e2e.sh` | Passed. Health, spec and served index checked. All four Hurl suites passed, 30 requests total |
| Chromium and accessibility | `scripts/playwright-e2e.sh`, repeated with `E2E_COVERAGE=1` | 28 passed in each completed run, including axe checks. The initial launch failed because the runner lacked Chromium shared libraries. Reran with those libraries installed in an isolated directory |
| Repository coverage | CI's two Cargo LLVM coverage commands, Vitest coverage, Playwright coverage and `node scripts/coverage-report.ts --dir coverage --check` | Passed all repository thresholds |
| npm security | `scripts/npm-audit.sh` and `scripts/npm-audit.sh ui` | Both passed under the project's configured advisory filter |
| Rust security | `cargo-audit audit --file core/Cargo.lock` | Failed with one vulnerability and three advisory warnings. See below |
| Cross-ecosystem security | `osv-scanner --config=osv-scanner.toml --lockfile=package-lock.json --lockfile=ui/package-lock.json --lockfile=core/Cargo.lock` | Failed. One medium and two unscored entries after policy filtering |
| Static security scan | Semgrep 1.177.0, with the rule packs and exclusions from the SAST workflow | 303 applicable rules, 277 tracked targets, zero findings. The native x86-64 CLI replaced the workflow's ARM64 Docker image on this runner |
| Generated-source scan | Semgrep `--no-git-ignore --config p/rust --config p/typescript` on all three generated directories | 85 rules, 173 generated Rust/TypeScript targets, zero findings and zero scanner errors. The remaining two generated files are dependency manifests |

The core unit LCOV gate scoped coverage to shepherd-core. The integration gate excluded the core, main.rs and generated sources. The browser unit configuration also excludes generated sources and the entry point. Reported line coverage was 95.9% for Rust unit, 92.3% for Rust integration and 95.4% for their union. Browser unit was 95.5%, end-to-end 66.8% and union 94.2%. The raw denominator contains test code in places, as demonstrated in A41. [Coverage configuration](../.github/workflows/quality-gates.yaml) · [A41](findings.md#a41)

## Dependency results

Cargo-audit 0.22.2 scanned 277 Cargo entries using RustSec advisory database revision `074ea9a7ed619f511b5b7374c7a97e98d1e98be4`. OSV Scanner 2.6.0 extracted 277 Cargo packages, 263 root npm packages and 395 UI npm packages. Lockfile entries, normal dependency resolution and actual bundled code have different denominators. They are distinguished in the ledger. [Dependencies](dependencies.tsv)

| Component | Assessment |
|---|---|
| libsqlite3-sys 0.37.0 | Affected bundled SQLite 3.51.3 is selected through SQLx. The binding's advisory fix begins at 0.39.0. The documented local disclosure condition requires opening a database and WAL from a less trusted source. Source and feature resolution establish exposure. [A04](findings.md#a04) · [RustSec](https://rustsec.org/advisories/RUSTSEC-2026-0459.html) |
| chrono 0.4.45 | The daemon and client use this unmaintained library. The advisory is informational and lists no fixed version. [A30](findings.md#a30) · [RustSec](https://rustsec.org/advisories/RUSTSEC-2026-0543.html) |
| rustix 1.1.5 | The lock contains the xattr advisory. Reverse resolution leads through tempfile in development dependencies. The inspected normal daemon/client trees did not contain rustix. The advisory lists 1.1.6 as fixed. [RustSec](https://rustsec.org/advisories/RUSTSEC-2026-0486.html) |
| unsafe-libyaml 0.2.11 | Unmaintained, present through serde_yaml in shepherd-server development dependencies. Cargo-audit warned and the repository OSV policy suppressed it. The server contract tests parse repository-owned inputs. [RustSec](https://rustsec.org/advisories/RUSTSEC-2024-0449.html) |
| Unused policy entries | OSV reported unused ignores for GHSA-vfj7-8cjw-p6xm and GHSA-qwgh-2vcv-g2f7. The npm script also allows the former. These are scanner-policy observations for this resolution. [OSV configuration](../osv-scanner.toml) · [npm filter](../scripts/npm-audit.sh) |

## Performance measurements

The runner was Debian 13, Linux 6.12.113, Intel Core i7-7700K at 4.2 GHz, eight logical CPUs and approximately 62 GiB RAM. The database and build lived on tmpfs. Chromium Headless Shell was 153.0.8010.12. The release specification names a four-vCPU, eight-GiB SSD runner. The following comparisons apply to the measured machine. [Release targets](../plan/13-storage-backup-and-release.md)

Created 20 projects, their goals and epics, ten agent identities and a representative task in each project through the API. In an offline SQLite fixture, cloned the valid task row to 2,000 tasks per project. Assigned distinct IDs and retained the source task's timestamp, which also exercises cursor tie-breaking. The graph project had 1,000 prerequisite tasks and 1,000 dependents with four prerequisites each. The result contained 40,000 tasks and 4,000 edges, with zero foreign key violations. Bulk seeding excludes setup and edge-insertion cost from these read benchmarks.

Ten agent clients used separate projects for the paginated reads, authenticated on each request, cycling through successive 50-item pages. Each run used 100 warmups and 1,000 measured requests per endpoint. Timing covers loopback request, response read and JSON decoding. Both runs returned 50 items on all measured pages.

| Endpoint | Run | p50 ms | p95 ms | Maximum ms |
|---|---:|---:|---:|---:|
| listTasks | 1 | 24.31 | 29.95 | 37.43 |
| listTasks | 2 | 25.07 | 29.51 | 36.70 |
| listWork, execution | 1 | 75.94 | 95.89 | 120.59 |
| listWork, execution | 2 | 77.03 | 98.44 | 147.33 |

A separate paired experiment isolated eligibility. Ten concurrent requests used the same owner identity and the first execute page of one 2,000-task project. A real command blocked its single epic between measurements. With 100 warmups and 1,000 samples per condition, the eligible page returned 50 items in 74.81 ms p50 and 94.21 ms p95. The empty page took 505.77 ms p50 and **706.00 ms p95**. An earlier 100-sample run measured 88.41 and 752.88 ms p95 respectively. The check isolates a different workload from the ten-agent, rotating-page test. [A44](findings.md#a44)

For graph timing, a fresh authenticated Chromium page navigated to the epic in the built application. Time started immediately before navigation. The first milestone was a visible task node. The interaction milestone required focusing it, pressing Enter and seeing the focusable side panel. The graph response was 2,382,981 bytes and contained 2,000 nodes and 4,000 dependencies. The browser mounted 2,002 nodes including synthetic endpoints. CDP tracing was enabled on the small and large runs.

| Scope | First visible node ms | Panel after Enter ms | Longest main-thread task ms |
|---|---:|---:|---:|
| 4-task control | 862 | 910 | No observed task over 50 ms |
| Maximum graph, run 1 | 5,683 | 6,931 | 4,349 |
| Maximum graph, run 2 | 5,593 | 6,681 | 4,205 |
| Maximum graph, run 3 | 5,918 | 6,986 | 4,564 |

SQLite plan checks used a library compiled from the same 3.51.3 amalgamation as the daemon. The cursor experiment projected task IDs in production index order, counted virtual machine instructions with SQLite's progress handler and asserted that both predicates returned the same 51 ordered IDs. At the leading cursor, the existing predicate took 635 instructions and a row-value comparator 661. At offset 1,800 the counts were 14,982 and 638. The full production task projection also gave identical ordered rows. Its early-page counts were 2,065 and 2,091, and its late-page counts were 18,212 and 2,068. The full claims projection, including calculated status, separately produced a full claims scan and a temporary B-tree. These are plan and instruction measurements, distinct from endpoint wall time. [A20](findings.md#a20) · [A24](findings.md#a24)

## Finding-by-finding recheck

The checks below use the same source revision. “Trace” identifies a conclusion supported by the actual release call order, data structures or query construction. The stated outcome for a trace is narrower than a measured occurrence on a running service.

| Finding | Final check |
|---|---|
| [A01](findings.md#a01) | Used a disposable backup with a missing parent reference and a manifest hash matching the altered database. SQLite page integrity returned ok, foreign_key_check returned two violations, restore exited 0 and an affected task read returned 503 on restart. Repeated with a fresh installation. |
| [A02](findings.md#a02) | Created an ordinary full backup. Modeled the state after the live files had been moved to recovery and before the verified stage had been installed. On two restarts, health passed, the project list was empty, the owner identity file changed and the old DB remained available in recovery. |
| [A03](findings.md#a03) | Compared release dep-info, production migration registration, the sixth SQL file and the migration table after a real daemon restart. Two legacy event kinds still returned zero revisions. The unit test invokes the repair independently. |
| [A04](findings.md#a04) | Matched two scanner results to the resolved SQLx feature tree, bundled SQLite header and the advisory's prerequisites. |
| [A05](findings.md#a05) | Compared the headers sent by the graph action with the contract middleware. On the same existing edge, deletion with the UI headers returned 428. Adding its current revision returned 200. |
| [A06](findings.md#a06) | Created 51 projects. The API produced two pages of 50 and 1. Chromium rendered 50 project cards and omitted the last. Traced the other first-page hooks and the unused LoadMore component. |
| [A07](findings.md#a07) | Created and selected a task plan through HTTP. Varied its stored Unicode body around the budget boundary. At 64,954 four-byte characters, two runs returned 262,421 bytes with status 200. One further character returned 422. |
| [A08](findings.md#a08) | Ran the same keyboard interaction on the four-task control and three maximum-size graphs. All three large runs exceeded two seconds before a single node was visible. |
| [A09](findings.md#a09) | Traced the end of the core read transaction and subsequent task/epic view loads in HTTP handlers. The work handler reconstructs its wire tasks from returned IDs using a new snapshot. In a separate debug build, added only a reversible scheduling barrier after its first context read. Selected a different plan through HTTP during the pause. The 200 response contained the old selected document alongside the new task pointer. No incidence rate was measured. |
| [A10](findings.md#a10) | Removed the replay key from a disposable installation. Backup and restore both exited successfully, the manifest omitted the key and the restored daemon reported fail. Repeated from a clean fixture. |
| [A11](findings.md#a11) | From the same temporary working directory, a one-component backup destination failed and disappeared. An explicit current-directory prefix and an absolute path both succeeded. |
| [A12](findings.md#a12) | Checked health and the affected task on the same running daemon following A01. The responses were pass and 503 respectively. Compared with the missing-key diagnostic control, where health reported fail. |
| [A13](findings.md#a13) | Moved the expiry timestamps of test replay records into the past, then issued a successful new-key command. All 60 expired rows remained. Checked the available delete paths. |
| [A14](findings.md#a14) | In the served app, visited missing task and epic edit URLs within an existing project. Each upstream request settled with 404. Both screens kept their loading state and displayed zero alerts. |
| [A15](findings.md#a15) | Captured the real /body/name pointer for an empty name and a detail-only 422 for a whitespace name. A missing task type also produced a detail-only 422. Traced these shapes into field lookup, silent mutation handling and form rendering. |
| [A16](findings.md#a16) | Acquired a real execute claim and checked the returned grant. The UI action invalidates the detail query without preserving the lease for a subsequent user action. Reviewed the full task action dispatch table. |
| [A17](findings.md#a17) | After a real acquisition, the rendered blocker link ended in the claim UUID. An authenticated GET of that task path returned 404. |
| [A18](findings.md#a18) | Chromium logged an inline-script CSP violation while loading the static release index. Reviewed the header, the script and the subsequent React theme implementation. |
| [A19](findings.md#a19) | Adapted only event line endings in the passing Rust split-UTF-8 fixture. The two CRLF runs both reached clean EOF before yielding a change. The intentionally failing assertions identified the same mismatch both times. |
| [A20](findings.md#a20) | Repeated the early/late cursor comparison against the bundled SQLite version and asserted ordered ID equality between the two projections. The difference persisted in VM steps and index constraints. |
| [A21](findings.md#a21) | Compared existing empty and nonexistent projects. listClaims returned 200/empty for both, while listWork on a missing project returned 404. Repeated on a fresh database. |
| [A22](findings.md#a22) | Seeded a disposable project to the highest valid int32 revision. A normal PATCH with that ETag succeeded and returned −2147483648. Confirmed on a second run. |
| [A23](findings.md#a23) | Formatted a generated SessionLogin containing a sentinel in a disposable Rust test. Two runs found the sentinel in its Debug representation. Verified generated and handwritten grant field types and derives. |
| [A24](findings.md#a24) | Inspected the claims schema and project filter, then used EXPLAIN on the membership and ordering query. SQLite scanned claims and used a temporary sort. No claims-list latency target is inferred. |
| [A25](findings.md#a25) | Traced both successful transaction notification paths, the shared broadcast receiver, burst coalescing and the idle-project replay query. The finding describes unnecessary work per delivered wakeup. |
| [A26](findings.md#a26) | Compared the topology cache key, dependency identity, React memo dependencies and the actual edges passed to React Flow. Deleted and recreated an edge through the API while the served graph stayed open. A focus-triggered refetch returned the new ID. Chromium retained one edge element with the old ID and zero with the replacement. |
| [A27](findings.md#a27) | Ran the actual query client and transport with a mock fetch rejecting with TypeError. The focused test counted precisely 12 fetch attempts on each of two runs. |
| [A28](findings.md#a28) | Ran two independent browser fixtures. A separate client changed planning_required to true. The title-only browser save got 412, the retry sent false, and a fresh GET confirmed the policy was reverted. |
| [A29](findings.md#a29) | Compared both quickstarts with the release daemon's files, successful browser workflows and 68 mounted contract operations. |
| [A30](findings.md#a30) | Checked chrono's version, normal daemon/client dependency paths, advisory classification and absence of an upstream patched version. |
| [A31](findings.md#a31) | A fixture with one archived task returned list size zero and graph size one. Chromium displayed “No tasks yet” and issued zero graph requests. Checked the equivalent goal-screen condition and the passing core archived-node test. |
| [A32](findings.md#a32) | In Chromium, returned a controlled graph_too_large 422 for a goal expansion. The expand button returned to its collapsed state and no alert was rendered. |
| [A33](findings.md#a33) | Built and ran a focused core fixture. One existing ID succeeded for both entity types. Repeating that same ID caused both batch methods to return NotFound. |
| [A34](findings.md#a34) | In the isolated checkout, a handwritten spacing change failed rustfmt. Running the unmodified generation step eliminated the diff and let the subsequent CI-format command pass. |
| [A35](findings.md#a35) | Called generated getEvents with a closed successful text/event-stream fixture. It rejected with SyntaxError. Checked that the module is absent from the current app's release maps. |
| [A36](findings.md#a36) | Two boots with empty XDG_DATA_HOME placed the DB and owner token relative to the working directory. An absolute XDG path with HOME unset failed before startup. |
| [A37](findings.md#a37) | Twice ran backup on an existing empty 0755 directory. The command failed and the directory subsequently had mode 0700. |
| [A38](findings.md#a38) | Sent SIGTERM to two running release processes. Both exited via signal 15. Reviewed the serve call for a bounded drain or signal handler. |
| [A39](findings.md#a39) | Captured stdout and stderr from two boots and successful health requests. No request completion record appeared. Checked the middleware stack and client-side tracing separately. |
| [A40](findings.md#a40) | A focused Rust contract test supplied an ordinary 200 JSON response. Opening the stream succeeded, then the first next() returned clean EOF. |
| [A41](findings.md#a41) | Joined the raw unit LCOV record to the trailing test module in queries/views.rs. Its 190 covered test lines are included in the file's 264-line denominator. |
| [A42](findings.md#a42) | Counted five emitted source maps and summed their actual sizes. Compared the normal production Vite settings with the browser coverage consumer and ServeDir root. |
| [A43](findings.md#a43) | Set a test claim's deadline one second ahead and left the release daemon idle for 12 seconds. Twice, the DB remained active and no event was added, while the API correctly calculated expired. |
| [A44](findings.md#a44) | Compared the same work query before and after a real parent block. Repeated the small run at 100 warmups and 1,000 samples per condition. Both showed a slower empty queue. |
| [A45](findings.md#a45) | Traced the fetch_all scope predicate, per-row UUID parsing, adjacency construction and enclosing serialized transaction. Summed the existing edge count over 4,000 sequential successful inserts. |
| [A46](findings.md#a46) | Matched the HTTP clock sample to the captured renewal timestamp, writer reservation and expiry comparison. Verified the documented transaction-time rule. The hold-time window is established by source order. |
| [A47](findings.md#a47) | Followed incomplete fragments through the loop back to a fresh delimiter scan and complete frames into the front drain. The triangular scan count follows from revisiting each preceding byte pair. |

The results above record ordinary behavior, controlled boundary fixtures, dependency exposure and source-derived costs separately. For example, the invalid-port document-link control was rejected by generated HTTP validation, and an ordinary successful LF event fixture decoded correctly. Neither control was reported as a live server failure.

## Final consistency check

Reconciled all 605 ledger paths and SHA-256 digests with the Git objects or generated/build outputs, including the Git representation of the repository symlink. Independently joined all 68 operations to the contract, mounted methods and paths, server methods and client symbols. Checked all 942 dependency entries against their respective lockfiles. Verified that each of the 47 findings has an impact, evidence, corrective action, at least one file and line, and a corresponding recheck above. All 189 local Markdown links and line or section targets resolved.
