# Retained and added dependencies

Retain current package manifests and lockfiles for existing functionality. New additions only at their owning step:

| Package | Pin | Purpose | Evidence |
|---|---|---|---|
| reqwest | =0.13.5, default-features=false, features=[json,stream] | Shared Rust local REST client; `stream` sends an import file as the body without buffering it | [Crate documentation](https://docs.rs/reqwest/0.13.5/reqwest/) |
| bytes | 1.12.2 | The chunk type of a streamed export or import result in the shared client | version already in lockfile; core/Cargo.lock inspected |
| rmcp | =3.17.0, default-features=false, features=[server,transport-io] | Official Rust stdio MCP server; its HTTP/auth features stay off so the workspace reqwest keeps plain HTTP | [Crate documentation](https://docs.rs/rmcp/3.17.0/rmcp/) |
| react-markdown | 10.1.0 | Safe Markdown preview without raw HTML | [Release](https://github.com/remarkjs/react-markdown/releases/tag/10.1.0) |
| remark-gfm | 4.0.1 | GFM tables, task lists, strikethrough and autolinks in Markdown preview; adds no HTML | [Release](https://github.com/remarkjs/remark-gfm/releases/tag/4.0.1) |
| diff | 10.0.1 | Line diff of a resubmitted document against the last rejected submission; no dependencies, shown as text | [Tag](https://github.com/kpdecker/jsdiff/tree/v10.0.1) |
| getrandom | =0.4.4 | Random token bytes; per-process cursor-MAC key | [Crate documentation](https://docs.rs/getrandom/0.4.4/getrandom/) |
| sha2 | =0.11.3 | Credential/request hashes; cursor payload HMAC-SHA256 (RFC 4231 construction); existing lockfile version | core/Cargo.lock inspected |
| aes-gcm | =0.11.1, default-features=false, features=[aes,alloc] | Encrypted idempotency response cache | [Crate documentation](https://docs.rs/aes-gcm/0.11.1/aes_gcm/) |
| subtle | =2.6.1 | Constant-time credential digest and cursor-MAC comparison | Verify via pinned crate resolution; no custom crypto comparison |
| tracing | =0.1.45 | Structured diagnostic events; existing lockfile version | core/Cargo.lock inspected |
| serde | =1.0.230, features=[derive] | ProjectSettings snapshot and cursor payload (de)serialization | version already in lockfile; core/Cargo.lock inspected |
| serde_json | =1.0.157 | Settings/affected_ids JSON text and cursor payloads; 1.0.157 fixes RUSTSEC-2026-0649, -0650 and -0659 | [Crate documentation](https://docs.rs/serde_json/1.0.157/serde_json/) |
| base64 | =0.23.1 | base64url no-pad cursor codec | version already in lockfile; core/Cargo.lock inspected |
| tokio-stream | 0.1.19 | `ReceiverStream` adapts the SSE producer channel for axum's stream body | version already in lockfile; core/Cargo.lock inspected |

The daemon file lock uses `std::fs::File::try_lock` (stable since Rust 1.89; the pinned toolchain is newer): identical flock semantics to the originally selected fs2 0.4.3, which is unmaintained (last release 2018) — owner-approved substitution recorded in the step 007 handoff.

Use an internal tracing Subscriber that writes the documented JSON log fields if no subscriber is already available; no tracing-subscriber dependency is needed for v1's fixed format. Existing clap handles CLI arguments. Add Tokio io-std/io-util/signal features where required, and `fs` in the shared client to open an import file. The new crates are selected; this documentation task does not install or compile them. Owner step must resolve lockfile and prove compatibility on Rust 1.98.1 before merging. Do not silently substitute another SDK/framework on failure; document a reproduced incompatibility.

MCP references: [2026-07-28 changelog](https://modelcontextprotocol.io/specification/2026-07-28/changelog) and [stdio transport](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports). rmcp negotiates both the 2025-11-25 `initialize` lifecycle and the 2026-07-28 stateless one; tools only, no sampling, roots, logging, prompts, resources or MCP Tasks extension. stdout carries protocol messages only; stderr diagnostics.

Orval scratch generation must set override.query.version=5 or output.packageJson to ui/package.json; otherwise generation outside ui/ defaults to TanStack Query v4. The actual UI already declares v5. This was observed during planning checks.
