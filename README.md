# shepherd

A local-first hub for long, multi-session agentic projects. It never spawns or orchestrates agents — it is a passive hub (storage + REST API + UI) that agentic tools query for their next task and report back to.

Stable v1 is complete: the daemon serves the 70 operations of [openapi/shepherd.yaml](openapi/shepherd.yaml) and the React UI, the `shepherd` CLI calls every one of them, and `shepherd-mcp` gives agents the 40 agent operations as MCP tools. Release steps and compatibility notes are in [docs/06-roadmap.md](docs/06-roadmap.md).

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

## Documentation

| Read | For |
|---|---|
| [docs/install.md](docs/install.md) | Installing, running, backing up and upgrading a release |
| [docs/agent-guide.md](docs/agent-guide.md) | Agents: the work loop over the CLI or MCP |
| [docs/00-scope.md](docs/00-scope.md) | What Shepherd does and does not do |
| [docs/01-architecture.md](docs/01-architecture.md) | Components, data directory, backup and restore, diagnostics, logs |
| [docs/02-domain-model.md](docs/02-domain-model.md) | Hierarchy, statuses, eligibility, claims, documents, reviews, events |
| [docs/03-api.md](docs/03-api.md) | REST protocol and errors, events, the CLI, export and import, MCP |
| [docs/04-ui.md](docs/04-ui.md) | Screens, graphs, live updates, accessibility, UI development |
| [docs/05-testing.md](docs/05-testing.md) | Running the gates locally and the acceptance evidence |
| [docs/06-roadmap.md](docs/06-roadmap.md) | Release checklist, compatibility, work after v1 |

## Quality gates

Every PR runs the full pipeline (`.github/workflows/`):

| Gate | What it checks |
|---|---|
| Commits | Every commit in the PR against the commit-sentinel `hardened` preset (`commit-sentinel.config.json`) |
| Core | `cargo fmt`, Clippy `-D warnings`, tests with llvm-cov |
| Contract | Live responses validated against the served OpenAPI spec; `scripts/check-v1-contracts.sh` checks the contract examples, generator, operation freeze and `plan/validate.py` (handbook links, step DAG, every step complete) |
| UI | oxlint + oxfmt, `tsc -b`, Vitest with coverage, Vite build |
| Spec lint | The bundled contract matches `openapi/src`, then Spectral (OAS + OWASP + IBM + APIs-You-Won't-Hate) |
| E2E / smoke | Hurl API checks, Playwright + axe WCAG-AA audit, boot smoke, and the agent handoff run that proves the agent guide and docs/03-api.md against a live daemon |
| Coverage | Line-coverage thresholds per suite (`scripts/coverage-report.ts`) |
| Shell | shellcheck 0.12.0 on `scripts/*.sh` |
| Security | osv-scanner, npm/cargo audit, Semgrep |
| Performance | `scripts/performance-v1.sh` on a release build: 20 projects × 2,000 tasks with 10 agents, p95 ≤ 300 ms for work discovery and paginated reads, the 2,000-node graph answering the keyboard within 2 s, then doctor and the workflow invariants (`performance.yaml`: on demand, and on PRs touching what it measures) |

## Contributing

Read [AGENTS.md](AGENTS.md) for the working conventions. [plan/](plan/README.md) is the build handbook: the specification each step implemented, its contracts in [plan/contracts/](plan/contracts/), and one record per step of what shipped and how it was tested. Work after v1 is listed in [docs/06-roadmap.md](docs/06-roadmap.md#after-v1). Change the REST contract in [openapi/src/](openapi/src/) and rebuild it with `node --run bundle:spec` ([layout](docs/01-architecture.md#contract)). For UI work, `scripts/demo.sh` starts a daemon with a demo workspace ([ui/README.md](ui/README.md#demo-workspace-and-screenshots)).
