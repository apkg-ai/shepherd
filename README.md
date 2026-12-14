# shepherd

A local-first hub for long, multi-session agentic projects. It never spawns or orchestrates agents — it is a passive hub (storage + REST API + UI) that agentic tools query for their next task and report back to.

Current state: v1 steps 000–025 and 029 are complete. The daemon serves all 70 operations of [openapi/shepherd.yaml](openapi/shepherd.yaml) — health, identity, the project/goal/epic/task hierarchy, task types, dependencies and graphs, work lookup, claims and leases, sessions, documents, reviews, history, the event stream, and project export and import — plus the built React UI; the `shepherd` CLI calls every one of them, and `shepherd-mcp` gives agents the 40 agent operations as MCP tools. The work is built step by step from the [plan/](plan/steps/README.md) handbook; the remaining steps start at [026 — macOS and Linux packaging](plan/steps/026-release-packaging.md), and contracts live in [plan/contracts/](plan/contracts/).

## Install a release

Download the archive for your platform from [GitHub releases](https://github.com/apkg-ai/shepherd/releases) and follow [docs/install.md](docs/install.md); each archive holds the daemon, the CLI, the MCP server and the UI.

## Build from source

Toolchain pins: Rust from [rust-toolchain.toml](rust-toolchain.toml), Node from [.nvmrc](.nvmrc), and `openapi-to-rust` 0.26.0 for code generation.

```sh
cargo install openapi-to-rust --version 0.26.0 --locked
scripts/regen-generated.sh                  # Rust wire types (gitignored)
npm ci && npm ci --prefix ui
(cd ui && node --run generate:api)          # TS client + MSW mocks (gitignored)
(cd ui && node --run build)
cargo run -p shepherd-server --manifest-path core/Cargo.toml -- serve --ui-dir ui/dist
# → http://127.0.0.1:7437 (override with --port / SHEPHERD_PORT)
```

The first `serve` creates the data directory and prints its path. Sign in to the UI with the owner token in `<data-dir>/owner-token`.

## Data directory

All state lives in one directory: `--data-dir` / `SHEPHERD_DATA_DIR`, else `$XDG_DATA_HOME/shepherd/v1` (absolute values only), else `~/.local/share/shepherd/v1` (macOS: `~/Library/Application Support/Shepherd/v1`). A missing directory is created 0700; an existing one that group or others can reach is refused, never re-permissioned.

| File | Contents |
|---|---|
| `shepherd.db`, `-wal`, `-shm` | SQLite database holding every project, goal, epic, task, claim, session, document, review and event |
| `owner-token` | The owner's bearer credential (0600); rotate it with `serve --reissue-owner-token` |
| `replay-key` | Key that encrypts stored idempotency replies (0600) |
| `daemon.lock` | Held by whichever command owns the directory |
| `recovery-*` | Files a restore replaced, kept for manual recovery |

If the database fails its startup checks (`quick_check`, `foreign_key_check`, every v1 table present, the command-lock and schema-version rows, acyclic dependencies), or an existing install's `replay-key` is missing or cannot open the replies the database stored, the daemon starts in diagnostic mode without migrating anything: `/health` and every API call answer 503 `integrity_failure` (API calls name the first findings), so `curl -f /health` fails. A missing or mismatched `owner-token` stops startup instead; `serve --reissue-owner-token` writes a new one.

## Backup and restore

Both commands are offline: stop the daemon first, since they take `daemon.lock`.

```sh
shepherd-server backup --output <new-dir>      # database snapshot, owner-token, replay-key, manifest.json
shepherd-server restore --from <backup-dir>    # verify, then swap into the data directory
```

A backup requires both credential files. Restore checks the backup's checksums, integrity and foreign keys before any live file moves, keeps the replaced files in a `recovery-*` directory it prints, and journals the swap: an interrupted restore is completed by the next `serve`, `backup` or `restore`.

## Diagnostics

```sh
shepherd-server doctor           # stop the daemon first; exits 1 on any issue
shepherd-server doctor --json    # the same report as one object with "status": "pass" or "fail"
```

Doctor never writes the database or its WAL: it refuses while a daemon holds `daemon.lock` (creating that file if missing), never creates the data directory, leaves an interrupted restore for `serve` to finish, and opens the database read-only. With no WAL present it leaves no other file; with one, SQLite may create or update the `shepherd.db-shm` index beside it. It reports the resolved paths, schema version and migrations, a full `integrity_check`, foreign-key and dependency-cycle findings by resource id, the credential files (present, 0600, the replay key opens stored replies, the owner token matches), active claims past their lease, and database and WAL sizes. Each issue names its fix; a part it cannot read, such as tables behind damaged pages, becomes an issue instead of ending the report. Token and key contents are never printed.

When the startup checks fail, or the replay key is missing, the daemon runs diagnostic-only: `/health` answers 503, the database is opened read-only, reads work with the owner token, and every write answers 503 `integrity_failure`. Export the intact projects before restoring a backup: `shepherd api exportProject --project-id P --output project.json`. Browser login is refused in this mode, and `shepherd-mcp` refuses to start.

Logs are JSON lines on stderr. Each request writes one line with its `request_id` (also the `X-Request-Id` response header), status, Problem `code`, and for storage failures a sanitized `cause` (SQLite code and message, never stored values); tokens and content are never logged. Reading stderr is optional: when nobody reads it, the daemon keeps answering, drops new lines past 1,024 waiting, and a `WARN` line with `dropped` reports how many once it is read again. A locked or exhausted database answers 503 `storage_busy`, which clients retry with the same `Idempotency-Key`.

SIGINT or SIGTERM stops accepting connections and gives in-flight requests 10 s. A command still running then may still commit while the database closes, for at most 4 s more; one still open when the daemon exits is rolled back, and its client retries with the same `Idempotency-Key`. A streamed export or import response that the stop cuts off ends with an error instead of a truncated body. A client that stops reading a stream for 30 s is cut off the same way. A second signal skips the wait. The last log lines get at most 1 s more, so the daemon exits within 15 s and releases `daemon.lock`.

## Agent CLI

Agents, scripts and the owner drive the daemon with `shepherd`. Build it with `cargo build --release -p shepherd-cli --manifest-path core/Cargo.toml` and put it on your `PATH` for the examples below (`export PATH="$PWD/core/target/release:$PATH"` from the repository root); it only talks to a daemon on `127.0.0.1` or `localhost` (`--url`, default `http://127.0.0.1:7437`).

Every call reads its credential from `--token-file PATH` or `SHEPHERD_TOKEN_FILE`; the file must not be group or world readable, and there is no `--token` flag. The owner issues each agent its own token, written only to a new 0600 file:

```sh
echo '{"label": "planner"}' | shepherd --token-file <data-dir>/owner-token api createAgent --body-file - --output planner.token
```

`shepherd api <operationId>` calls any served operation under its contract name. Path and query parameters are kebab-case flags (`--project-id`), the request body comes from `--body-file PATH` (`-` for stdin), and `--if-match`, `--idempotency-key` and `--lease-file` supply the protocol headers; nothing is defaulted, so a missing header comes back as the daemon's 428. Body fields outside the contract are refused before anything is sent. `--json` prints the response as JSON; `--output PATH` writes it to a new file instead.

The work-loop aliases (`work list`, `task get`, `task claim`, `task context`, `claim renew`, `claim release`, `claim report`, `document append`, `submission review`) and how an agent uses them are in the [agent guide](docs/agent-guide.md). `shepherd api getEvents --project-id P` streams one event JSON per line.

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

The owner moves one project between daemons as a single JSON document. The import becomes a new project the caller owns, with fresh ids; imported agents come back revoked, claims are not carried over, and pending reviews come back withdrawn.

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

It refuses to start with the owner's token, a revoked one, or an unreachable daemon, and logs one line to stderr. Tools are named `shepherd_` + the snake_case operationId (`shepherd_list_work`, `shepherd_claim_task`, …); owner decisions such as accepting, cancelling, unblocking and archiving are not tools. The server keeps each lease and the model names the claim by `claim_id`, so no token enters the conversation. Daemon rejections come back as tool errors carrying the Problem. The work loop, leases and retries are in the [agent guide](docs/agent-guide.md). See [plan/10-mcp.md](plan/10-mcp.md).

## Quality gates

Every PR runs the full pipeline (`.github/workflows/`):

| Gate | What it checks |
|---|---|
| Core | `cargo fmt`, Clippy `-D warnings`, tests with llvm-cov |
| Contract | Live responses validated against the served OpenAPI spec |
| UI | oxlint + oxfmt, `tsc -b`, Vitest with coverage, Vite build |
| Spec lint | Spectral (OAS + OWASP + IBM + APIs-You-Won't-Hate) |
| E2E / smoke | Hurl API checks, Playwright + axe WCAG-AA audit, boot smoke |
| Coverage | Line-coverage thresholds per suite (`scripts/coverage-report.ts`) |
| Security | osv-scanner, npm/cargo audit, Semgrep |
| Performance | `scripts/performance-v1.sh` on a release build: 20 projects × 2,000 tasks with 10 agents, p95 ≤ 300 ms for work discovery and paginated reads, the 2,000-node graph answering the keyboard within 2 s, then doctor and the workflow invariants (`performance.yaml`: on demand, and on PRs touching what it measures) |
