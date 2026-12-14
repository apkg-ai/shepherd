# 029 — Project export and import

Status: complete — merged in [#119](https://github.com/apkg-ai/shepherd/pull/119) as `c84bd30`. Requirements: OPS-01 DATA-01 API-01.

## Objective and prerequisites

Serve exportProject and importProject end to end, so the catalog's 70 operations are all served and [020](020-ui-live-settings.md) can add the settings export and registry import controls. Tracked by [#114](https://github.com/apkg-ai/shepherd/issues/114). Required completed steps: [014](014-portability.md), [015](015-rest-integration.md), [022](022-cli.md)

Read [execution rules](README.md) first, then:

- [07-rest-contract.md](../07-rest-contract.md)
- [08-events-and-history.md](../08-events-and-history.md)
- [09-cli.md](../09-cli.md)
- [13-storage-backup-and-release.md](../13-storage-backup-and-release.md)
- [contracts/export.schema.json](../contracts/export.schema.json)

Starting state: the daemon serves 68 operations; `exportProject` and `importProject` are in the plan contract only, and step 014 shipped backup/restore without its planned `export.rs`.

## Files and boundaries

- `core/shepherd-core/src/portability/{mod,section,tables,dag,export}.rs` and `portability/import/{mod,staging,checks,references,transform,merge,row}.rs`
- `core/shepherd-core/src/model/request_hash.rs`, `core/shepherd-core/src/queries/documents.rs`, `core/shepherd-core/migrations/20261201000001_import_id_map.sql`
- `openapi/shepherd.yaml`, `core/shepherd-server/src/{streaming,watchdog}.rs`, `core/shepherd-server/src/convert/portability.rs`, `core/shepherd-server/src/handlers/portability/{mod,export}.rs` and `handlers/portability/import/{mod,parse,schemas,upload}.rs`
- `core/shepherd-client/src/transport/stream.rs`, `core/shepherd-client/src/ops/portability.rs`, `core/shepherd-client/src/streaming.rs`
- `core/shepherd-cli/src/{streamed,ops/portability}.rs`

Tests: `core/shepherd-core/tests/v1_export_import/`, `core/shepherd-server/tests/rest_portability/`, `core/shepherd-client/tests/portability.rs`, `core/shepherd-cli/tests/portability.rs`, the CLI catalog sweep and `tests/hurl/05-portability.hurl`. Never hand-edit generated files.

## Ordered implementation

1. Core foundations: the scoped-DAG cycle finder, a streaming request hash for a body read member by member, and the `invalid_import` (422) and `insufficient_storage` (507) problems.
2. Core export: owner-only `Store::begin_export` pins one read transaction, and `ExportReader` pages every section through the existing row decoders and view builders.
3. Core import: `Store::begin_import` stages records in a 0600 SQLite file under `<data-dir>/staging/`; commit runs the cross-record checks, remaps ids, applies the plan/13 resets and merges in one idempotent transaction with events and the stored id map.
4. Server: serve the verbatim plan contract and add both handwritten streamed routes beside getEvents.
5. Shared client and CLI: byte streams for both operations and their `api` subcommands.
6. A round-trip property test over generated projects.

## Acceptance tests and expected results

A concurrent exporter sees one valid snapshot. Bad scope, cycle or revision references make an import fail atomically. An import never reactivates claims or credentials. The export validates against export.schema.json and imports back to an equal project once ids are mapped. A missing Idempotency-Key is 428, a body that is not JSON 415, malformed JSON 400, an oversized record 413, a schema or cross-record violation 422 with its JSON pointer, an idle upload 408 `import_timeout`, staging exhaustion 507; each leaves no project and no staging file. The same key and body replay the result; a changed body is 409. Only the owner exports or imports. The client and CLI stream both directions without holding the document, and a keyed import retry sends the file again.

## Excluded work

The UI controls stay in [020](020-ui-live-settings.md) ([#75](https://github.com/apkg-ai/shepherd/issues/75)). Events in the export format, manifest signing and online backup stay in [#97](https://github.com/apkg-ai/shepherd/issues/97). MCP does not expose either operation (plan/10). Only format 2.0.0 imports.

## Verification

```sh
# Repository root; activate Node 26 from .nvmrc before npm commands.
python3 plan/validate.py
scripts/check-v1-contracts.sh
scripts/hurl-e2e.sh
# core/
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Completion checklist

- [x] Referenced requirements and every acceptance sentence implemented.
- [x] Schemas, permissions, transitions and clients remain consistent.
- [x] Success and rejection behavior verified at the public boundary.
- [x] Required commands pass; material environmental limitation recorded accurately.
- [x] Temporary code and next-step dependencies documented.
- [x] Handoff below completed; next eligible step linked.

## Implementation handoff record

Branch `v1/029-project-export-import`: `cd91d32` (cycle finder, streaming hash, error codes), `4663099` (export reader), `c5c10ea` (staged import), `0469421` (REST routes), `3305afd` (client streaming), `d1cbc59` (CLI), `097657f` (round trip), then this record.

Delivered:

- Export: one snapshot from first byte to last; sections page by rowid keyset (200 per page). Actors are exactly those an exported row references. Claims, credentials, security audit, events, idempotency rows and browser sessions are never read.
- Import staging: a temp SQLite file under `<data-dir>/staging/` (same filesystem as the database, so 507 reflects real disk), migrated with the main schema, deleted on drop and swept by `Store::open` after a crash. Duplicate ids fail on the staging primary key across all sections.
- Checks before any destination write, each a 422 with a body pointer in input order: version 2.0.0 and every section present; project ownership; every reference, including actor columns; type registry; both scoped DAGs and the same-goal/same-epic scope rule `createDependency` enforces; review rules; revision sequences; selected and accepted plan links; possible terminal hierarchy.
- Transform and merge: fresh UUIDv7s for every id column (a test checks the column table against the schema), historical claim ids included without claim rows; imported actors revoked; pending submissions withdrawn and review phases returned with a revision bump. One transaction copies rows, appends one `*.changed` event per resource with action `system.import`, and stores the old-to-new map in `import_id_map`; the 201 and every replay stream it in pages of 512.
- REST: `GET /api/v1/projects/{project_id}/export` streams 64 KiB chunks and aborts the body on a mid-stream failure, so a client never sees a truncated document that parses. `POST /api/v1/imports` pumps the body to a parser thread that checks each record against its contract schema under a 2 MiB budget; a 30 s idle upload is 408. The served spec equals `plan/contracts/openapi.yaml`.
- Client: `export_project` and `import_project` return a `ByteStream`. The upload is the file itself (reqwest `stream`); only a regular file is accepted, a keyed retry sends it again with the same key, and a retry that cannot reopen it keeps the outcome unknown. The event stream now opens through the same retry loop.
- CLI: `shepherd api exportProject --project-id` and `shepherd api importProject --body-file PATH` stream to a new `--output` file (removed if the body breaks off or cannot be written) or, with `--json`, to stdout; without either, or with a body of `-`, they are refused before the request. Human mode prints the imported `project_id`. A failed write says how to recover: export again, or repeat the import with the same `--idempotency-key`.
- Hurl `05-portability.hurl` covers export, import, replay, owner-only, 415, 400 and 422 on a live daemon; `02-scaffold-boundary.hurl` now expects the real export 404 and the import's 428.

Deviations from the plan, recorded here:

- 415 is checked before the owner check (403), matching the generated routes, which validate the media type first.
- The idle timeout covers the upload and per-record parsing. The cross-record checks and the merge run after the last byte; they are bounded by the data, not by the client.
- A schema violation's message names the failed keyword ("violates the maxLength constraint") or "is required"; unknown top-level members point at the document root.
- The shared client adds `bytes` 1.12.2 (the chunk type) and tokio `fs`; plan/dependencies.md records both.
- With `--json --output`, importProject prints nothing, like every other command whose result goes to `--output`.

Verification (all exit 0, each checked directly): `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (56 test binaries); `python3 plan/validate.py`; `scripts/check-v1-contracts.sh`; `node --run typecheck` and `node --run lint:spec`; UI `generate:api`, `typecheck`, `lint`, `fmt:check`, `test:unit:cov` (591 tests) and `build`; `scripts/smoke.sh`; `scripts/hurl-e2e.sh` with hurl 8.0.1 (5 files); Semgrep 1.177.0 with the CI rule sets (0 findings); osv-scanner 2.6.0 on `core/Cargo.lock` (no issues); the CI coverage commands with cargo-llvm-cov 0.9.1 (core unit 98.2% ≥ 95, integration 94.3% ≥ 70, union 96.8% ≥ 92). Mutation runs against the new code killed every mutant: 13 server, 10 client, 11 CLI and 4 core import mutants under the round-trip property.

Limitations: none temporary. Next eligible step: [020](020-ui-live-settings.md) ([#75](https://github.com/apkg-ai/shepherd/issues/75)), which now requires this step for its export and import controls.
