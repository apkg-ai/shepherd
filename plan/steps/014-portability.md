# 014 — Snapshot export and full backup/restore

Status: complete — merged in [#98](https://github.com/apkg-ai/shepherd/pull/98) as `9ddf9f5`; snapshot export/import delivered by step [029](029-project-export-import.md) ([#119](https://github.com/apkg-ai/shepherd/pull/119)) in `core/shepherd-core/src/portability/` instead of the `export.rs` listed below. Requirements: OPS-01 DATA-01.

## Objective and prerequisites

Deliver snapshot export and full backup/restore. Required completed steps: [013](013-context-and-history.md)

Read [execution rules](README.md) first, then:

- [03-domain-model.md](../03-domain-model.md)
- [04-workflow-state-machines.md](../04-workflow-state-machines.md)
- [05-backend.md](../05-backend.md)
- [07-rest-contract.md](../07-rest-contract.md)
- [12-security-and-local-identity.md](../12-security-and-local-identity.md)

Starting state: prerequisite step completion checks pass and their handoff records describe the actual code. The schemas and transition tables in plan/ are authoritative, not old MVP docs. Any temporary interfaces below must be private to core and backed by tests; no unimplemented success endpoint may be exposed.

## Files and boundaries

- `core/shepherd-core/src/export.rs`
- `core/shepherd-server/src/maintenance.rs (offline functions only; REST wiring in 015)`
- `core/shepherd-server/src/main.rs`

Tests: `core/shepherd-core/tests/v1_portability.rs` and offline maintenance tests with fresh v1 databases. Braces denote concrete sibling filenames, not optional modules. Update related module declarations/imports and only the documented dependency manifests. Never hand-edit generated files. Follow the final backend/frontend module map and retain existing primitives.

## Ordered implementation

1. Read the current scaffold and targeted tests. Identify the reusable plumbing and final modules owned by this step; do not restore removed MVP product behavior.
2. Implement core format-2 export/import (REST streaming wiring is step 015) per schema and invariants, UUID remapping and normalization of active states. Implement offline server backup/restore maintenance with replay-key/owner-token inclusion. Treat the full backup as equivalent to the live credential store: create its directory as 0700 and files as 0600; keep token contents out of manifests and logs; allow only filenames and SHA-256 digests in the manifest. Refuse a live daemon lock and an existing output destination.
3. Implement the negative scenarios below using public domain commands or live HTTP at the appropriate boundary. Include actor, resource revision and expected state in fixtures.
4. Run the checks, repair regressions caused by this change, and update the handoff record with exact results.

## Acceptance tests and expected results

Concurrent exporter sees one valid snapshot. Bad scope/cycle/revision refs cause atomic import failure. Import never reactivates claims/credentials. Full backup restores completed state, credential contents and modes, identities and idempotent replay; wrong checksum or group/world-readable credential files fail before replacement. Backup manifests and logs contain no token content, and backup directories/files are created with 0700/0600 modes.

For each sentence above create a named regression test with setup → action → expected status/error → persisted state checks. Mutation failures must leave resource revision/history unchanged except an independently committed prior command. Use file-backed SQLite and independent pools for concurrency, controllable clock for TTL; do not test only a mocked helper that mirrors implementation. For UI, cover loading/empty/error plus keyboard interaction for new controls, using MSW for component tests and real server for critical E2E.

## Excluded work

Do not implement subsequent steps or change confirmed product decisions. No external-agent spawning, recursive hierarchy, cross-goal dependency, server-wide auth bypass or MVP data converter. Only add dependencies pinned in [dependency choices](../dependencies.md). Never reset or delete the user's existing database to make tests pass.

## Verification

```sh
# Repository root; activate Node 26 from .nvmrc before npm commands.
python3 plan/validate.py
# core/ (for new Rust behavior)
cargo fmt --check
cargo test --workspace
cargo clippy --all-targets -- -D warnings
```

Run Rust commands from core/, not the repository root. Keep the minimal scaffold contract until step 015 wires the complete v1 REST surface; never expose successful placeholder operations. Run scripts/regen-generated.sh only when the owning contract step requires generated application files, knowing it formats Rust. For UI generation run npm run generate:api --prefix ui before typecheck when the contract changed. Hurl/Playwright need a fresh isolated database and their installed tools; use existing scripts rather than a personal running daemon.

Expected: zero exit status, all named acceptance cases pass, no changes outside this step's scope. These are future implementation checks, not claims that tests ran during document creation.

## Completion checklist

- [x] Referenced requirements and every acceptance sentence implemented.
- [x] Schemas, permissions, transitions and clients remain consistent.
- [x] Success and rejection behavior verified at the public boundary.
- [x] Required commands pass; material environmental limitation recorded accurately.
- [x] Temporary code and next-step dependencies documented.
- [x] Handoff below completed; next eligible step linked.

## Implementation handoff record

Back-filled in step 028 from [#98](https://github.com/apkg-ai/shepherd/pull/98) (squash `9ddf9f5`), step [029](029-project-export-import.md) ([#119](https://github.com/apkg-ai/shepherd/pull/119)) and the current tree.

Backup and restore ([#98](https://github.com/apkg-ai/shepherd/pull/98)): offline `shepherd-server backup --output` and `restore --from` subcommands in `core/shepherd-core/src/storage/maintenance/` (`backup.rs`, `restore.rs`, `journal.rs`); `VACUUM INTO` snapshot, 0700 directory and 0600 files, a manifest of version, creation time, file names and SHA-256 digests only, staged restore with a recovery directory and a journal that the next `serve`, `backup` or `restore` completes. Export and import shipped in step 029 under `core/shepherd-core/src/portability/`.

| Acceptance sentence | Test |
|---|---|
| Concurrent exporter sees one valid snapshot | `export_reads_one_snapshot_while_commands_write` (shepherd-core `v1_export_import`) |
| Bad scope/cycle/revision refs cause atomic import failure | `invalid_imports_are_rejected_and_create_nothing` (cases include "dependency across goals", "dependency cycle", "revision numbering gap"), `failure_during_merge_commits_nothing` (`v1_export_import`) |
| Import never reactivates claims/credentials | `imported_actors_are_revoked_and_cannot_authenticate_or_claim`, `import_keeps_terminal_and_active_work_unclaimed_and_recomputes_views` (`v1_export_import`) |
| Full backup restores completed state, credential contents and modes, identities and idempotent replay | `restore_preserves_completed_state_and_credentials` (shepherd-core `v1_portability`; step 028 added a task finished through claim, work document and successful report before the backup, whose status, revision, attempt count and session it checks after restore, and the 0600 check on the restored files); `a_full_restore_keeps_credentials_and_streams_ask_clients_to_resync` (shepherd-server `v1_acceptance`: owner and agent tokens still authenticate) |
| Wrong checksum or group/world-readable credential files fail before replacement | `restore_rejects_wrong_checksum`, `restore_rejects_group_readable_credential` (`v1_portability`) |
| Backup manifests and logs contain no token content | `backup_manifest_contains_valid_checksums_no_secrets` (`v1_portability`); `backup_and_restore_print_no_credential_content` (shepherd-server `boot`, added in step 028) |
| Backup directories/files are created with 0700/0600 modes | `backup_creates_directory_and_files_with_correct_modes` (`v1_portability`) |

Checks at merge (PR description, from `core/`): `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace` (669 passed); `python3 plan/validate.py`. Step 028 re-ran them on the current tree; see its handoff.

Next eligible step: [015](015-rest-integration.md).
