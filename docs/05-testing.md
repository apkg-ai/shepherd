# 05 — Testing

Every pull request runs the gates in the [README](../README.md#quality-gates). This page shows how to run them locally and where the acceptance evidence lives.

## Run the gates locally

Install the toolchains and the pinned generator from the [README build steps](../README.md#build-from-source): Node from [.nvmrc](../.nvmrc), Rust from [rust-toolchain.toml](../rust-toolchain.toml), and `cargo install openapi-to-rust --version 0.26.0 --locked`, which `scripts/regen-generated.sh` and `scripts/check-v1-contracts.sh` need. Then run `npm ci` at the root and in `ui/`, and generate the wire types and UI client once: `scripts/regen-generated.sh`, then `node --run generate:api` in `ui/`.

| Gate | Command | Run from |
|---|---|---|
| Rust format and lint | `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` | `core/` |
| Rust tests | `cargo test --workspace` | `core/` |
| Property invariants | `cargo test --package shepherd-core --test v1_property_invariants` | `core/` |
| Live contract | `cargo test --package shepherd-server --test api -- contract` | `core/` |
| Contracts and handbook | `scripts/check-v1-contracts.sh` (runs `plan/validate.py`, which also checks every step is complete) | root |
| Spec lint | `node --run lint:spec` (bundle freshness, then Spectral) | root |
| UI | `node --run lint`, `node --run fmt:check`, `node --run typecheck`, `node --run test:unit:cov`, `node --run build` | `ui/` |
| Hurl API suite | `scripts/hurl-e2e.sh` (needs `hurl`) | root |
| Smoke | `scripts/smoke.sh` (needs `ui/dist`) | root |
| Playwright and axe | `scripts/playwright-e2e.sh` (needs `ui/dist` and the Playwright browser) | root |
| Agent handoff | `scripts/v1-agent-handoff-e2e.sh`: proves the [agent guide](agent-guide.md) and the commands in [03 API](03-api.md) against a live daemon | root |
| Coverage thresholds | `node scripts/coverage-report.ts --dir coverage --check` on the CI coverage artifacts | root |
| Shell scripts | `shellcheck scripts/*.sh` | root |
| Performance | `scripts/performance-v1.sh` on a release build | root |
| Release archive | `scripts/release-smoke.sh ARCHIVE` | root |

Check each command's exit status directly: piping it through `tail` or `grep` reports the last command's status instead.

## Acceptance evidence

[plan/14-test-strategy.md](../plan/14-test-strategy.md) defines scenarios A01–A22, one or more per requirement. The [step 027 handoff](../plan/steps/027-acceptance-and-performance.md#implementation-handoff-record) maps each scenario to its tests and records the performance results; each step's own handoff maps its acceptance sentences to named tests. Generated command sequences (`core/shepherd-core/tests/v1_acceptance/`) check every invariant after each command, and cross-adapter parity tests prove that REST, the CLI and MCP return the same errors.

## Writing tests

- Name a test for the behavior it proves, and assert the persisted state after a refusal, not only the status.
- Core and server tests use file-backed SQLite with separate connection pools for races, and an injectable clock for leases.
- UI component tests use MSW; critical flows run in Playwright against a real daemon.
- Before relying on a new test, break the behavior it covers and watch it fail.
