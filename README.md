# shepherd

A local-first hub for long, multi-session agentic projects. It never spawns or orchestrates agents — it is a passive hub (storage + REST API + UI) that agentic tools query for their next task and report back to.

Current state: v1 steps 000–018 and 021 are complete. The daemon serves all 68 operations of [openapi/shepherd.yaml](openapi/shepherd.yaml) — health, identity, the project/goal/epic/task hierarchy, task types, dependencies and graphs, work lookup, claims and leases, sessions, documents, reviews, history and the event stream — plus the built React UI. The work is built step by step from the [plan/](plan/steps/README.md) handbook; the remaining steps start at [019 — UI documents and reviews](plan/steps/019-ui-documents-and-reviews.md), and contracts live in [plan/contracts/](plan/contracts/).

## Quickstart

Toolchain pins: Rust from [rust-toolchain.toml](rust-toolchain.toml), Node from [.nvmrc](.nvmrc), and `openapi-to-rust` 0.17.0 for code generation.

```sh
cargo install openapi-to-rust --version 0.17.0 --locked
scripts/regen-generated.sh                  # Rust wire types (gitignored)
npm ci && npm ci --prefix ui
(cd ui && node --run generate:api)          # TS client + MSW mocks (gitignored)
(cd ui && node --run build)
cargo run -p shepherd-server --manifest-path core/Cargo.toml -- serve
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

If the database fails its startup integrity check (`quick_check` and `foreign_key_check`) or an existing install has lost its `replay-key`, the daemon starts in diagnostic mode: `/health` reports `fail` and the API answers 503. A missing or mismatched `owner-token` stops startup instead; `serve --reissue-owner-token` writes a new one.

## Backup and restore

Both commands are offline: stop the daemon first, since they take `daemon.lock`.

```sh
shepherd-server backup --output <new-dir>      # database snapshot, owner-token, replay-key, manifest.json
shepherd-server restore --from <backup-dir>    # verify, then swap into the data directory
```

A backup requires both credential files. Restore checks the backup's checksums, integrity and foreign keys before any live file moves, keeps the replaced files in a `recovery-*` directory it prints, and journals the swap: an interrupted restore is completed by the next `serve`, `backup` or `restore`.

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
