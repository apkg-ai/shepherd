# shepherd UI

Vite + React + TypeScript app. `node --run dev` proxies `/api` to the shepherd daemon on `127.0.0.1:7437`; `node --run build` emits `dist/`, served by `shepherd-server`. Routing is hash-based so the built app works from the server's static fallback without SPA rewrites.

## Routes

| Route                                                                   | Screen                                                                                                             |
| ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| `#/login`                                                               | Sign in with the owner token                                                                                       |
| `#/`                                                                    | Project list                                                                                                       |
| `#/projects/:projectId`                                                 | Project overview: Needs attention panel, then goals as a tree (default), graph or cards, view kept in the URL      |
| `#/projects/:projectId/tasks`                                           | Task list: search, status, phase, type and epic filters kept in the URL, and who holds each claim                  |
| `#/projects/:projectId/goals/new`, `…/goals/:goalId/edit`               | Goal form                                                                                                          |
| `#/projects/:projectId/goals/:goalId`                                   | Goal detail with its epic graph                                                                                    |
| `#/projects/:projectId/goals/:goalId/epics/new`, `…/epics/:epicId/edit` | Epic form                                                                                                          |
| `#/projects/:projectId/epics/:epicId`                                   | Epic detail with its task graph                                                                                    |
| `#/projects/:projectId/epics/:epicId/tasks/new`, `…/tasks/:taskId/edit` | Task form                                                                                                          |
| `#/projects/:projectId/tasks/:taskId`                                   | Task detail: eligibility, actions, and the owner's claim lease (renew, release, report)                            |
| `#/projects/:projectId/history`                                         | History: rows name what changed, grouped by day, with kind and actor filters over the loaded pages kept in the URL |

Inside a project, a sidebar links the overview, tasks, review queue (with the number of items waiting for you), knowledge, history and settings; below 1024 px it folds into a Project menu button.

Project, epic and task lists page with Load more, except the project Tasks page and the review queue, which load every page and render 200 rows at a time; goal lists and task-type selectors load every page. Graphs above 100 nodes lay out in a Web Worker while the list stays usable, and above 500 edges only edges touching an on-screen node mount. Lease tokens stay in memory only: a reload forgets them and the claim lapses by its TTL.

## Localization

UI strings run through i18next (`src/i18n.ts`, `react-i18next`), English only for now. To add a language: create `src/locales/<lang>.json` (copy `src/locales/en.json`), register it in `src/i18n.ts`, and set `fallbackLng` — translations are isolated JSON, no component changes needed.

## Spec-derived API client

`src/api/generated/` is generated (gitignored) from `../openapi/shepherd.yaml` by [orval](https://orval.dev) (`orval.config.ts`): TanStack Query hooks + fetch client through the `shepherdFetch` mutator (`src/api/client.ts`, which normalizes problem+json errors into `ShepherdError`), MSW mock handlers for tests, and zod schemas for form validation.

Never edit generated files — after changing the spec, run `node --run generate:api`. CI regenerates before every build/test; generated code is lint-ignored (`.oxlintrc.json`) and excluded from the coverage gate.

## Tests

Screen-level integration tests render real routes against MSW: generated handlers serve spec-shaped background noise, and each test seeds the responses it asserts on (`server.use(...)` — handlers registered first win). Coverage gate: ≥95% lines on `ui/src` (`scripts/coverage-report.ts`).

Playwright (`e2e/`) runs against the real Rust server serving `dist/`: shell and theme, hierarchy navigation and forms, graphs and dependency edges, the claim lease lifecycle, and an axe WCAG-AA audit of every route in both themes. `SHEPHERD_PERF=1 scripts/playwright-e2e.sh e2e/graph-scale.spec.ts` measures the maximum graph (2,000 nodes, 4,000 dependencies); it is skipped otherwise. `scripts/performance-v1.sh` runs the same measurement against a loaded release daemon and keeps the runs.

## Demo workspace and screenshots

`scripts/demo.sh` (repo root) builds the debug server, starts it on `127.0.0.1:7437` — the port `node --run dev` proxies to — with a fresh data directory, seeds a demo workspace (three projects, three agents, tasks in every state, one active claim) and prints the URL and the owner token: sign in with that token on the served UI, or run `node --run dev` in `ui/` against the same daemon. It refuses to start without `ui/dist` (run `node --run build` in `ui/` first). Ctrl-C stops the daemon and removes the temporary data directory.

Set `DEMO_DATA_DIR` to keep a workspace between runs (seeding is skipped when "Payments platform" already exists) and `DEMO_PORT` to change the port. If something already answers on the port the script exits 1: stop that daemon to use `node --run dev` (its proxy is fixed at 127.0.0.1:7437), or set `DEMO_PORT` for `--screenshots` and direct API use.

`scripts/demo.sh --screenshots DIR` also runs `ui/scripts/screenshots.ts`, which signs in per browser context, finds the demo data over the API and shoots every route at 1440×900 — the overview, Tasks page, a task, the review queue and History also at 1920×1080 and 320×800, one task in dark mode — into `DIR` as `NN-name-WIDTH.png`. It exits 1 when a route shows an error alert, logs a console error, overflows horizontally, or a wait gives up. The Test (E2E) job runs the same command on every PR and uploads the shots as the `ui-screenshots` artifact.
