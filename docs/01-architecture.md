# 01 — Architecture

One daemon owns one SQLite database and serves the REST API, the event stream and the built UI on 127.0.0.1. Every client, including the UI, goes through that API.

```mermaid
flowchart LR
  UI[Browser UI] -- cookie + CSRF --> S
  CLI[shepherd CLI] -- bearer --> S
  MCP[shepherd-mcp] -- bearer --> S
  S[shepherd-server] --> C[shepherd-core] --> DB[(shepherd.db)]
```

| Component | Path | Role |
|---|---|---|
| `shepherd-core` | `core/shepherd-core` | Domain commands, eligibility, storage, migrations, backup/restore, export/import. No HTTP types. |
| `shepherd-server` | `core/shepherd-server` | The daemon (`serve`) and maintenance (`backup` online or offline; `restore`, `doctor` offline): REST and SSE handlers, authentication, logging, the claim sweeper, UI assets. |
| `shepherd-client` | `core/shepherd-client` | Typed Rust REST client shared by the CLI and the MCP server. |
| `shepherd-cli` | `core/shepherd-cli` | The `shepherd` binary: every operation plus work-loop aliases. |
| `shepherd-mcp` | `core/shepherd-mcp` | MCP stdio server exposing the agent operations as tools. |
| UI | `ui/` | React, TanStack Query and React Flow, built with Vite and served by the daemon. |

The served contract is [openapi/shepherd.yaml](../openapi/shepherd.yaml), with events in [openapi/shepherd-events.asyncapi.yaml](../openapi/shepherd-events.asyncapi.yaml). Rust wire types (`scripts/regen-generated.sh`) and the UI's client and MSW mocks (`node --run generate:api` in `ui/`) are generated from it and not committed. Handlers parse the request, build a command context, make one core call and convert the result; core never sees wire types.

Writes are serialized: each command takes the database's command lock before reading, commits its changes and their events in one transaction, and only then notifies event-stream subscribers. The database runs in WAL mode.

## Contract

The contract is written in [openapi/src/](../openapi/src/) and built by `node --run bundle:spec` into `openapi/shepherd.yaml` and its copy `plan/contracts/openapi.yaml`. Edit the sources, never the bundle: `node --run lint:spec` fails while the bundle is stale.

Routes live in `paths/`, one file per tag, and schemas in `schemas/`, one file per resource family; [shepherd.yaml](../openapi/src/shepherd.yaml) lists their order in the bundle. Shared parameters, shared examples and the paginated list template have their own files. [errors.yaml](../openapi/src/errors.yaml) holds the `Problem` schema and the rules that add problem responses: 400, 401, 403, 404, 409, 413, 422, 500 and 503 on every operation, 415 and 428 on every non-GET one, and 412 on those taking `If-Match`. An operation declares only its success responses and statuses of its own, such as 408 and 507 on `importProject`.

## Data directory

All state lives in one directory: `--data-dir` / `SHEPHERD_DATA_DIR`, else `$XDG_DATA_HOME/shepherd/v1` (absolute values only), else `~/.local/share/shepherd/v1` (macOS: `~/Library/Application Support/Shepherd/v1`). A missing directory is created 0700; an existing one that group or others can reach is refused, never re-permissioned.

| File | Contents |
|---|---|
| `shepherd.db`, `-wal`, `-shm` | SQLite database holding every project, goal, epic, task, claim, session, document, review and event |
| `owner-token` | The owner's bearer credential (0600); rotate it with `serve --reissue-owner-token` |
| `replay-key` | Key that encrypts stored idempotency replies (0600) |
| `daemon.lock` | Held by whichever command owns the directory |
| `recovery-*` | Files a restore replaced, kept for manual recovery |

The daemon refuses a database it did not create: the archived MVP database (`~/.shepherd/shepherd.db`) and any other nonempty non-v1 file are left byte-for-byte untouched.

If the database fails its startup checks (`quick_check`, `foreign_key_check`, every v1 table present, the command-lock and schema-version rows, acyclic dependencies), or an existing install's `replay-key` is missing or cannot open the replies the database stored, the daemon starts in diagnostic mode without migrating anything: `/health` answers 503 `integrity_failure`, so `curl -f /health` fails, and every write answers 503 naming the first findings. Reads still work while the database itself can be read; when it cannot, every API call except the OpenAPI document answers 503. A missing or mismatched `owner-token` stops startup instead; `serve --reissue-owner-token` writes a new one.

## Backup and restore

Backup runs whether or not the daemon holds `daemon.lock`; against a running daemon it snapshots the live database and verifies the copied owner-token and replay-key against that snapshot, failing before it writes the manifest when they changed mid-backup, so restore refuses anything left behind. Restore is offline: stop the daemon first, since it takes `daemon.lock`.

```sh
shepherd-server backup --output <new-dir>      # database snapshot, owner-token, replay-key, manifest.json
shepherd-server restore --from <backup-dir>    # verify, then swap into the data directory
```

A backup requires both credential files. Restore checks the backup's checksums, integrity and foreign keys before any live file moves, keeps the replaced files in a `recovery-*` directory it prints, and journals the swap: an interrupted restore is completed by the next `serve`, `restore` or offline `backup`.

## Diagnostics

```sh
shepherd-server doctor           # stop the daemon first; exits 1 on any issue
shepherd-server doctor --json    # the same report as one object with "status": "pass" or "fail"
```

Doctor never writes the database or its WAL: it refuses while a daemon holds `daemon.lock` (creating that file if missing), never creates the data directory, leaves an interrupted restore for `serve` to finish, and opens the database read-only. With no WAL present it leaves no other file; with one, SQLite may create or update the `shepherd.db-shm` index beside it. It reports the resolved paths, schema version and migrations, a full `integrity_check`, foreign-key and dependency-cycle findings by resource id, the credential files (present, 0600, the replay key opens stored replies, the owner token matches), active claims past their lease, and database and WAL sizes. Each issue names its fix; a part it cannot read, such as tables behind damaged pages, becomes an issue instead of ending the report. Token and key contents are never printed.

When the startup checks fail, or the replay key is missing, the daemon runs diagnostic-only: `/health` answers 503, the database is opened read-only, and every write answers 503 `integrity_failure`. If the database can still be read, reads work with the owner token and `/health` says so: export the intact projects before restoring a backup with `shepherd api exportProject --project-id P --output project.json` (a damaged project's export answers 503). If it cannot be read, every API call except the OpenAPI document answers 503, and only a backup can recover it. Browser login is refused in this mode, and `shepherd-mcp` refuses to start.

## Logs and shutdown

Logs are JSON lines on stderr. Each request writes one line with its `request_id` (also the `X-Request-Id` response header), status, Problem `code`, and for storage failures a sanitized `cause` (SQLite code and message, never stored values); tokens and content are never logged. Reading stderr is optional: when nobody reads it, the daemon keeps answering, drops new lines past 1,024 waiting, and a `WARN` line with `dropped` reports how many once it is read again. A locked or exhausted database answers 503 `storage_busy`, which clients retry with the same `Idempotency-Key`.

SIGINT or SIGTERM stops accepting connections and gives in-flight requests 10 s. A command still running then may still commit while the database closes, for at most 4 s more; one still open when the daemon exits is rolled back, and its client retries with the same `Idempotency-Key`. A streamed export or import response that the stop cuts off ends with an error instead of a truncated body. A client that stops reading a stream for 30 s is cut off the same way. A second signal skips the wait. The last log lines get at most 1 s more, so the daemon exits within 15 s and releases `daemon.lock`.
