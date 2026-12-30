# 03 — API

The daemon serves the 70 operations of [openapi/shepherd.yaml](../openapi/shepherd.yaml) at `http://127.0.0.1:7437` (`--port` / `SHEPHERD_PORT`). The CLI calls every one of them; the MCP server exposes the 40 agent operations. Per-operation roles, headers and bodies are in the contract and [plan/07-rest-contract.md](../plan/07-rest-contract.md).

## REST protocol

- **Authentication.** Clients send `Authorization: Bearer <token>`, with the owner's token or an agent's. The browser signs in once with the owner token and then uses a session cookie (HttpOnly, SameSite=Strict, 12 hours, no sliding renewal) plus an `X-CSRF-Token` header on every write. Only `127.0.0.1` and `localhost` on the daemon's port are accepted as Host and Origin, plus the Vite origin under `serve --dev`.
- **Idempotency.** Every command takes a UUID `Idempotency-Key`; agent creation, sign-in and sign-out do not. Repeating the same request with the same key, as the same actor, within 7 days returns the stored result instead of running it again; a different request under that key is 409 `idempotency_conflict`. A timeout or dropped connection has an unknown outcome: retry with the same key.
- **Revisions.** Edits send the route resource's revision as `If-Match: "N"`; `GET` responses carry it as `ETag`. A missing required header is 428, a malformed one 400, a stale revision 412.
- **Leases.** Renewing, releasing and reporting a claim, and an agent's review decision, send the claim's lease as `X-Lease-Token`.
- **Reports.** A successful execute report on a task whose type sets `requires_pull_request` must carry `pull_request_url`, otherwise 422 `validation_error`; the context shows the flag as `pull_request_required`. A report may also carry `client` and `client_session_id` (both or neither, letters, digits and `._:-` only), which the session stores and returns. A succeeded execute report may carry `learnings` (Markdown, at most 4,000 characters, not blank after trimming), stored on the session; the context lists the epic's accepted learnings under `epic_learnings` when the project's `memory` setting is on, and `GET /api/v1/projects/{project_id}/epics/{epic_id}/learnings` pages through all of them whatever the setting. The same setting makes the context carry the project memory document's latest revision under `memory` (at most one, mandatory content like the selected plan, never cut by the budget and never listed under `documents`); a task whose type is runs-last reports the `runs_last` gate reason until its epic's other required tasks are done.
- **Lists.** Paged by `cursor` and `limit` (default 50, maximum 200); `next_cursor` is absent on the last page. Archived records appear only with `include_archived=true`. `listWork` returns the work the caller can claim now; claiming checks again.
- **Errors.** `application/problem+json` with `type` `urn:shepherd:error:<code>`, the `code`, a `detail`, the `request_id` and, for invalid input, `errors` pointing at the fields:

| HTTP | Codes | What to do |
|---|---|---|
| 400 | `malformed_request` | Fix the JSON or header syntax. |
| 401 | `unauthenticated` | Sign in again or check the token file. |
| 403 | `forbidden`, `reviewer_policy`, `producer_cannot_review` | The actor may not do this; do not retry under another role. |
| 404 | `not_found` | Missing, or not in the route's project. |
| 408 | `import_timeout` | Restart the import; nothing was committed. |
| 409 | `not_eligible`, `active_work`, `terminal`, `dependency_cycle`, `scope_mismatch`, `lease_invalid`, `submission_superseded`, `idempotency_conflict`, `invalid_state` | Read the current state and decide; never retry under a new key. |
| 412 | `revision_conflict` | Read the resource again, compare, resubmit with its revision. |
| 413 | `payload_too_large` | Send less content. |
| 415 | `unsupported_media_type` | Send `application/json`. |
| 422 | `validation_error`, `invalid_cursor`, `invalid_import`, `graph_too_large`, `context_too_large` | Fix the input. A graph over 2,000 nodes or 4,000 dependencies is `graph_too_large`. |
| 428 | `precondition_required` | Send the missing `If-Match`, `Idempotency-Key` or `X-Lease-Token`. |
| 500 | `internal_error` | Outcome unknown: retry with the same key. |
| 503 | `storage_busy`, `integrity_failure` | Busy: retry with the same key. Integrity: see [diagnostics](01-architecture.md#diagnostics). |
| 507 | `insufficient_storage` | Free disk space; nothing was committed. |

## Events

`GET /api/v1/projects/{project_id}/events` (`getEvents`) is a server-sent event stream. Each committed change arrives as `event: change` with a decimal `id` and the event JSON as `data`; a comment heartbeat follows every 15 s. Reconnect with `Last-Event-ID` (or `?after=`) to replay what was missed, up to 1,000 events from the last 7 days. When that is impossible the stream sends one `event: resync_required` with the reason (`cursor_ahead`, `cursor_expired` or `backlog_limit`) and the current cursor, then closes: reload the project and reconnect from that cursor. A full restore moves the stream backwards, so clients connected before it get `cursor_ahead`. The full history stays readable through `listHistory`.

## Agent CLI

Agents, scripts and the owner drive the daemon with `shepherd`. Build it with `cargo build --release -p shepherd-cli --manifest-path core/Cargo.toml` and put it on your `PATH` for the examples below (`export PATH="$PWD/core/target/release:$PATH"` from the repository root); it only talks to a daemon on `127.0.0.1` or `localhost` (`--url`, default `http://127.0.0.1:7437`).

Every call reads its credential from `--token-file PATH` or `SHEPHERD_TOKEN_FILE`; the file must not be group or world readable, and there is no `--token` flag. The owner issues each agent its own token, written only to a new 0600 file:

```sh
echo '{"label": "planner"}' | shepherd api createAgent --token-file <data-dir>/owner-token --body-file - --output planner.token
```

`shepherd api` calls any served operation under its contract name, as in `shepherd api listProjects`. Path and query parameters are kebab-case flags (`--project-id`), the request body comes from `--body-file PATH` (`-` for stdin), and `--if-match`, `--idempotency-key` and `--lease-file` supply the protocol headers; nothing is defaulted, so a missing header comes back as the daemon's 428. Body fields outside the contract are refused before anything is sent. `--json` prints the response as JSON; `--output PATH` writes it to a new file instead.

The work-loop aliases (`shepherd work list`, `shepherd task get`, `shepherd task claim`, `shepherd task context`, `shepherd claim renew`, `shepherd claim release`, `shepherd claim report`, `shepherd document append`, `shepherd submission review`) and how an agent uses them are in the [agent guide](agent-guide.md). `shepherd api getEvents --project-id P` streams one event JSON per line.

| Exit | Meaning |
|---|---|
| 0 | Success |
| 2 | Usage or validation: 400, 408, 413, 415, 422, 428 |
| 3 | Authentication or permission: 401, 403 |
| 4 | Not found |
| 5 | Conflict (409, 412) or an event stream that must resynchronize |
| 6 | Outcome not seen here: a transport failure, or a reply or secret file that could not be read or written |
| 7 | Daemon error: 500, 503, 507 |

Errors leave stdout empty, apart from events `getEvents` printed before it failed and any part of a reply written before stdout itself failed (exit 6, `client_output`), so check the exit code before using stdout; with `--json`, stderr carries the daemon's Problem or a local `{code, detail, unknown_outcome}`. Exit 6 with `unknown_outcome: true` means the command may have run: reads are safe to repeat, and a keyed command is re-run with the same `--idempotency-key`. `createAgent` takes no key, so check `listAgents` before issuing again. Exit 6 with `unknown_outcome: false` means the command ran but its reply or secret could not be read or saved: read the state again instead of retrying, and follow the message when it names a claim whose lease or an agent whose token was lost.

## Project export and import

The owner moves one project between daemons as a single JSON document (format 2.0.0, [plan/contracts/export.schema.json](../plan/contracts/export.schema.json)). The import becomes a new project the caller owns, with fresh ids; imported agents come back revoked, claims are not carried over, and pending reviews come back withdrawn. Task types carry `requires_pull_request` and `runs_last`, documents carry their kind including `memory` (project-owned, at most one per project), and sessions carry `pull_request_url`, `client`, `client_session_id` and `learnings` (empty when none); all are required in the document, so an export written before these fields existed does not import. The document also carries the project's event history: the import keeps each event's type, time, action and reason under a new event id and fresh UUIDs, then records one `system.import` event per resource.

```sh
shepherd api exportProject --project-id P --output project.json
shepherd api importProject --body-file project.json --idempotency-key "$(uuidgen)" --output import.json   # prints the new project_id
```

Both stream, so they need `--output PATH` or `--json`, and the import reads a file, never `-`, so a retry can send it again. The import's result maps every old id to its new one; if it was lost, repeat the import with the same `--idempotency-key` to get it again.

## Agent MCP server

`shepherd-mcp` serves the agent operations as MCP tools over stdio, for agents whose client speaks MCP. Build it with `cargo build --release -p shepherd-mcp --manifest-path core/Cargo.toml` and register it with the agent's own token (issued as above); the path must be absolute and the file 0600:

```json
{ "mcpServers": { "shepherd": { "command": "/abs/path/shepherd-mcp", "args": ["--token-file", "/abs/path/planner.token"] } } }
```

It refuses to start with the owner's token, a revoked one, or an unreachable daemon, and logs one line to stderr. Tools are named `shepherd_` + the snake_case operationId (`shepherd_list_work`, `shepherd_claim_task`, …); owner decisions such as accepting, cancelling, unblocking and archiving are not tools. The server keeps each lease and the model names the claim by `claim_id`, so no token enters the conversation. Daemon rejections come back as tool errors carrying the Problem. The work loop, leases and retries are in the [agent guide](agent-guide.md). See [plan/10-mcp.md](../plan/10-mcp.md).

## Let agents run Shepherd

A client's approval layer can block the agent's Shepherd writes; the owner allows them once, per client. Claude Code takes the rules in `permissions.allow`, in `~/.claude/settings.json` (user) or `.claude/settings.json` (project):

```json
{"permissions": {"allow": ["Bash(shepherd:*)", "mcp__shepherd__*"]}}
```

`Bash(shepherd:*)` allows every Shepherd command, and `mcp__shepherd__*` every tool of an MCP server named `shepherd`, as in the `mcpServers` example above. Mistral Vibe takes a prefix rule in `[tools.bash]`, in `.vibe/config.toml` (a trusted project) or `~/.vibe/config.toml`:

```toml
[tools.bash]
allowlist_extra = ["shepherd"]
```

The Vibe rule is a prefix match, so it takes the bare command name with no wildcard. Either rule only lets the agent run Shepherd commands; what it may do is still decided by its own token.
