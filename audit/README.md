# Shepherd production audit

**47 findings at commit `0a287ff080d74eb5ba1614e522a444f89bddf53d`** · 2 high · 20 medium · 25 low. Reviewed on 2026-11-20. The scope includes the daemon, core and client libraries, database migrations, generated interfaces, shipped browser application and their build inputs.

**Fix restore first.** The release binary accepted a checksum-consistent backup with broken foreign keys and replaced the live database. Its next health check reported pass while reading an affected task returned 503. Separately, restarting at a modeled interruption point in the multi-file restore produced a new owner and an empty database while the old data remained in recovery. These failures require different corrections. [Restore validation](findings.md#a01) · [Interrupted restore](findings.md#a02) · [Startup health](findings.md#a12)

| Area | Observed effect |
|---|---|
| Dependency security | Both RustSec and OSV flagged the bundled SQLite version in the release dependency tree. The advisory requires opening database files from a less trusted source. [A04](findings.md#a04) |
| Workflow correctness | The graph cannot remove an edge because its request omits the required revision. A title-only conflict retry can also undo another user's task policy change. [A05](findings.md#a05) · [A28](findings.md#a28) |
| Data visibility | Home omitted the 51st project. A context response exceeded the 256 KiB contract and an upgraded database still returned revision zero for historical events. [A06](findings.md#a06) · [A07](findings.md#a07) · [A03](findings.md#a03) |
| Performance | A 2,000-node graph took 6.68–6.99 seconds to respond to a keyboard selection. Work discovery p95 rose from 94 to 706 ms after blocking the shared parent of 2,000 tasks. [A08](findings.md#a08) · [A44](findings.md#a44) |

The existing suites passed 766 Rust tests, 409 UI unit tests and 28 browser tests. The cargo-audit and OSV security gates returned failures. The separate audit checks used release binaries, clean synthetic data, actual HTTP responses, Chromium interaction, SQL query plans, generated output and source traces. Each finding identifies its evidence and the limits of that evidence. [Verification and workload](verification.md)

## Read the report

| Document | What it answers |
|---|---|
| [Findings](findings.md) | What breaks, where it originates, how the evidence supports it and how to correct it |
| [Verification](verification.md) | Which commands passed or failed, how the fixtures were constructed, and how results held up on recheck |
| [Coverage](coverage.md) | What can ship, how reachability was determined and which behaviors remain unverified |
| [File ledger](files.tsv) | All 412 tracked paths, 175 regenerated files and 18 built UI artifacts, with scope, representative symbols, source hashes and available instrumented line counts |
| [Operation ledger](operations.tsv) | Every served operation, its method, path, role, mounted handler, implementation, Rust client and generated TypeScript function |
| [Dependency ledger](dependencies.tsv) | Every Cargo lock entry and npm installation entry with version and dependency scope |

High severity denotes a credible path to substituting or losing access to the working installation. Medium covers affected security components, incorrect state or protocol results, broken user workflows and measured failures against release targets. Low covers narrower conditions, interoperability, operational visibility, maintenance and efficiency. The dependency advisories retain their upstream classifications in the verification record.
