# 026 — macOS and Linux packaging

Status: complete — merged in [#129](https://github.com/apkg-ai/shepherd/pull/129) as `cddc432`; its Release run proves the macOS archives. Requirements: OPS-01.

## Objective and prerequisites

Deliver macos and linux packaging. Required completed steps: [020](020-ui-live-settings.md), [022](022-cli.md), [023](023-mcp.md), [025](025-diagnostics.md)

Read [execution rules](README.md) first, then:

- [13-storage-backup-and-release.md](../13-storage-backup-and-release.md)
- [14-test-strategy.md](../14-test-strategy.md)

Starting state: prerequisite step completion checks pass and their handoff records describe the actual code. The schemas and transition tables in plan/ are authoritative, not old MVP docs. Any temporary interfaces below must be private to core and backed by tests; no unimplemented success endpoint may be exposed.

## Files and boundaries

- `.github/workflows/release.yaml`
- `scripts/package-release.sh`
- `core/shepherd-server/src/main.rs`
- `docs/install.md`

Tests: `Adjacent component tests / resource HTTP tests named for the changed behavior; retain existing target names used by CI.`. Braces denote concrete sibling filenames, not optional modules. Update related module declarations/imports and only the documented dependency manifests. Never hand-edit generated files. Follow the final backend/frontend module map and retain existing primitives.

## Ordered implementation

1. Read the current scaffold and targeted tests. Identify the reusable plumbing and final modules owned by this step; do not restore removed MVP product behavior.
2. Add release workflow for three target triples, matching UI/static assets and client binaries, version manifest, checksums and local installation guide. Resolve assets relative to executable. Pin artifact-building actions/tools following existing CI practice.
3. Implement the negative scenarios below using public domain commands or live HTTP at the appropriate boundary. Include actor, resource revision and expected state in fixtures.
4. Run the checks, repair regressions caused by this change, and update the handoff record with exact results.

## Acceptance tests and expected results

Extract in clean temp directory and launch from unrelated cwd. UI/login/API/CLI/MCP health scenario passes per platform. Checksums verify. Missing UI assets fail with actionable error. No signing/notarization claim is made.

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

Branch `v1/026-release-packaging`: `3fc1c90` (UI beside the executable, `shepherd-server version`), `ef3090a` (package and smoke scripts, install guide, D21), `a63b692` (release workflow), `17c58ec` (README), then this record.

Decisions with the owner: the Linux minimum is glibc 2.39 / Ubuntu 24.04 ([D21](../15-decisions.md)), because GitHub deprecated the ubuntu-22.04 runner; releases are created by hand on GitHub, and `release.yaml` runs on `release: published` and attaches the archives and `SHA256SUMS` to that release. Pull requests touching packaging, and `workflow_dispatch`, run everything except the upload.

Files: `core/shepherd-server/src/{main.rs,ui_assets.rs,ui_assets/tests.rs}`, `core/shepherd-server/tests/{packaging.rs,daemon/mod.rs}`, `scripts/{package-release.sh,release-smoke.sh}`, `tests/release-smoke.ts`, `.github/workflows/release.yaml`, `docs/install.md`, `README.md`, `plan/13`, `plan/15`. `scripts/hurl-e2e.sh` and `scripts/v1-agent-handoff-e2e.sh` now pass a stub UI directory, since the daemon refuses to start without `index.html` and those CI jobs build no UI.

Behavior: without `--ui-dir`/`SHEPHERD_UI_DIR`, `serve` uses `share/shepherd/ui` beside the canonical executable's `bin/`, never the working directory. A missing `index.html` stops startup before the data directory is created, naming the path and `--ui-dir`. `shepherd-server version` prints `{version, schema_version, export_version, commit}`; the package script embeds the commit and writes this output as `version.json`. macOS builds set `MACOSX_DEPLOYMENT_TARGET=11.0`. The archives are not signed or notarized.

| Acceptance sentence | Check |
|---|---|
| Extract in clean temp directory and launch from unrelated cwd | `packaged_layout_serves_ui_from_unrelated_cwd` (`tests/packaging.rs`); `release-smoke.sh` `launch_from_unrelated_cwd` |
| UI/login/API/CLI/MCP health scenario per platform | `tests/release-smoke.ts`: `ui_serves_every_asset`, `owner_signs_in`, `cli_builds_hierarchy`, `mcp_reads_task`; then `backup_restore_restart` in the script |
| Checksums verify | `release-smoke.sh` `checksums_verify`, which also rejects a tampered copy; the `checksums` job runs `sha256sum -c SHA256SUMS`, compares each build's own checksum, and runs the install guide's verification line |
| Missing UI assets fail with actionable error | `missing_ui_assets_fail_with_actionable_error`, `explicit_ui_dir_without_index_fails`, the `ui_assets` unit tests; `release-smoke.sh` `missing_ui_assets_fail` on the real archive |
| No signing/notarization claim | `docs/install.md` states the archives are not signed or notarized; `release-smoke.sh` checks the archived `INSTALL.md` says so |

Local results (Debian 13 x86_64, Node 26.13.0, Rust 1.100.1):

- `core/`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test --workspace` pass: 1,076 tests in 66 suites, 0 failed.
- `scripts/package-release.sh --target x86_64-unknown-linux-gnu --ui-dir ui/dist --out <tmp>` builds a 13.8 MB archive. All three binaries need at most `GLIBC_2.34`.
- `scripts/release-smoke.sh` on that archive: PASS through every step above. With a wrong `.sha256` it fails with "does not match its checksum".
- `scripts/smoke.sh`, `scripts/hurl-e2e.sh` (5 passed) and `scripts/v1-agent-handoff-e2e.sh` pass.
- ShellCheck 0.12.0 on `scripts/*.sh`, `node --run typecheck` and `python3 plan/validate.py` pass. Semgrep 1.189.0 with the CI configuration reports 0 findings; `current_exe` carries a `nosemgrep` with its reason (it only locates the UI).

Limitation: macOS cannot be built or run here. The PR's [Release run 49134012556](https://github.com/apkg-ai/shepherd/actions/runs/49134012556) is the per-platform evidence: the three package jobs and `Checksums` passed; `Attach to release` is skipped on pull requests.

Next eligible step: [027](027-acceptance-and-performance.md) ([#18](https://github.com/apkg-ai/shepherd/issues/18)) Cross-interface and performance acceptance.
