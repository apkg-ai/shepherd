# MCP adapter

## Transport and dependencies

Use the [official Rust SDK rmcp](https://docs.rs/rmcp/3.12.0/rmcp/) pinned in [dependencies](dependencies.md), stdio transport only. Startup: `shepherd-mcp --url http://127.0.0.1:7437 --token-file /absolute/path/agent-token` (or `SHEPHERD_URL`/`SHEPHERD_TOKEN_FILE`). The token file path must be absolute because MCP clients choose the working directory, and it must not be group or world readable. Before serving, the adapter calls getPrincipal through the shared REST client and refuses to start, with one stderr line and a non-zero exit, when the credential is the owner's, revoked or rejected, or when the daemon is unreachable. Exit classes follow the CLI: 2 usage, 3 authentication or owner credential, 6 transport, 7 daemon error. No tool exposes owner credentials, login or token issuance.

Both MCP lifecycles are served: the 2025-11-25 `initialize` handshake, and the [2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/changelog) stateless flow with protocol metadata in each request's `_meta` and an optional `server/discover`. Capabilities are tools only (`listChanged` false). No sampling, roots, logging, prompts, resources, MCP Tasks extension or hosted transport. stdout carries only JSON-RPC frames (enforced by a `clippy::print_stdout` deny); diagnostics go to stderr and nothing is logged during a served session. On stdin EOF, rmcp gives in-flight calls up to 5 seconds to reply, then cancels them; dropping a call aborts its HTTP request. Claims are never reported on the agent's behalf; unrenewed claims expire.

## Tool inventory and shape

[adapter-map.json](contracts/adapter-map.json) is the exact inventory: the 40 non-null `mcp` entries, in its order. Tool name is `shepherd_` + snake_case(operationId); `title` is the contract summary and `description` a short agent-facing sentence. The server `instructions` describe the work loop, idempotency keys and the lease handle. `tools/list` carries a public cache scope and a one-day TTL, since the list only changes with the binary.

Input schemas derive from the served contract at build time. One flat object holds path parameters (required), query parameters (required only where the contract says so) and the request body's fields, with `$ref`s inlined and prose keywords dropped; types, formats, enums and bounds stay the REST ones. A required If-Match becomes `expected_revision` (integer ≥ 1) and a required Idempotency-Key becomes `idempotency_key` (UUID). Every schema has `additionalProperties: false`, and an argument outside it is refused before anything is sent. No actor, owner token, bearer token or lease parameters exist.

`idempotency_key` is supplied by the caller: a fresh UUID per intent, the same one to retry. A key minted by the server could not deduplicate a client's retry of identical arguments after a lost reply or a restart.

## Leases

The lease never reaches the model. `shepherd_claim_task` returns `{claim, context}`; the adapter keeps the lease in process memory under the claim's id. `shepherd_renew_claim`, `release_claim`, `report_claim` (path `claim_id`) and `review_submission` (body `claim_id`, required because the adapter is agent-only) look the lease up and send it as `X-Lease-Token`. The lease is kept after its claim ends: the daemon replays a same-key retry before it checks the lease, so a release or report whose reply the client lost still returns its stored result, and a new command on the ended claim gets the daemon's `lease_invalid`. An unknown claim, or one from another project, is a `client_usage` tool error whose detail explains recovery: after a restart, repeating `shepherd_claim_task` with the same `idempotency_key` and arguments replays the stored grant and re-attaches its lease. That lease works only while the claim is active; once it has expired, the task is claimed again with a new key. There is no automatic renewal or task selection.

## Results and errors

Success returns `structuredContent` equal to the REST response and the same JSON as text, except `shepherd_claim_task`, whose `{claim, context}` leaves out the grant's lease. Daemon rejections are tool results with `isError: true` and the exact Problem, request id included. Arguments that fail the schema or decoding are `isError` `client_usage` results, so the model can correct them; only an unknown tool name is a JSON-RPC error (-32602). A transport failure is `client_transport` with `unknown_outcome: true` and a retry rule for that tool: reads are safe to repeat, and keyed commands repeat with the same key, which the daemon replays within its 7-day retention. An unreadable 2xx reply is `unknown_outcome: false` with advice to re-read. No path turns a rejection into a success result.

At most 8 daemon calls run at once per process; further calls wait for a slot.

## Annotations

Every tool sets `openWorldHint: false`. Reads set `readOnlyHint: true`. Every mutation states `readOnlyHint: false`, `destructiveHint` (true only for block epic, block task and withdraw submission, which only a human can undo) and `idempotentHint: true`, since every mutation takes a key and the daemon replays a same-key retry (the hierarchy family included, since step 015). Annotations are client hints, not authorization.

## Deliberate exclusions

Human-only project/goal administration, acceptance/cancellation/waivers/unblocking, type administration, dependency removal, credential/session management, import/export and SSE are absent. The owner uses the UI, CLI or REST for these. Agent tools still read projects and goals, create and edit epics and tasks within policy, add dependencies, block, write documents, claim plan/execute/review, report, renew and release, read history, and review or withdraw when allowed. getHealth and getPrincipal are startup calls, not tools. No tool reads a file or fetches a URL, so text an agent reads cannot steer the adapter's I/O.

## Acceptance

The real binary runs over stdio pipes against a live file-backed daemon, driven by raw JSON-RPC so every stdout byte is checked: both lifecycles, tools/list against the adapter map (no omissions or extras, no human or public role), each input schema against the REST samples, smuggled secret and identity fields refused with history unchanged, self-review and human-policy review Problems identical to REST, lost replies reported as unknown outcomes whose same-key retry makes one session or one task, cancellation and the concurrency cap, and the planning handoff with planner, reviewer and executor processes on distinct tokens.

## Deviations from issue #14

- M1: rmcp `=3.12.0` with `server` and `transport-io` only (was `=3.3.0` with `macros` and `schemars`); schemas come from the contract, not derives.
- M2: both the 2025-11-25 and 2026-07-28 lifecycles are served and tested.
- M3: argument validation failures are `isError` tool results, as the current tools specification requires, not JSON-RPC errors.
- M4: leases are held by the adapter and named by `claim_id`, following plan/12 (no tokens in MCP tool arguments) instead of returning `lease_token`.
- M5: `destructiveHint` is set explicitly on every mutation, since the specification defaults it to true.
- M6: body fields are flattened into the arguments instead of a nested `body`.
- M7: stdin EOF drains in-flight calls for up to 5 seconds before cancelling them (rmcp's shutdown), instead of cancelling at once.
- M8: module layout by responsibility (`args`, `catalog`, `config`, `dispatch/`, `leases`, `result`, `server`) instead of `src/{main,tools,error}.rs`.
