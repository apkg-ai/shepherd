/**
 * The plan/13 envelope: one project of 4 goals × 5 epics × 100 tasks seeded over REST,
 * then copied through export and import until there are `projects` of them.
 */
import { type Api, pooled } from "./perf-http.ts";

const GOALS = 4;
const EPICS = 5;
const TASKS = 100;
/** Each epic holds chains of this many tasks, so most work waits on a prerequisite. */
const CHAIN = 4;

export interface Seeded {
  projects: string[];
  timings: { seedMs: number; exportMs: number; importMs: number[] };
  tasksPerProject: number;
}

async function seedOne(owner: Api): Promise<string> {
  const settings = {
    proposal_gate: false,
    planning_required: false,
    plan_review: "agent",
    work_review: "agent",
    // Memory off: the plan/13 envelope is exactly 2,000 tasks per project.
    memory: false,
  };
  const project = await owner.ok("POST", "/api/v1/projects", {
    body: { name: "Performance", settings },
  });
  const p = `/api/v1/projects/${project.id}`;
  for (let g = 0; g < GOALS; g++) {
    const goal = await owner.ok("POST", `${p}/goals`, { body: { title: `Goal ${g}` } });
    const epics = [];
    for (let e = 0; e < EPICS; e++) {
      const epic = await owner.ok("POST", `${p}/epics`, {
        body: { goal_id: goal.id, title: `Goal ${g} epic ${e}` },
      });
      epics.push(epic.id as string);
    }
    // Epic 2 joins epics 0 and 1; epic 3 follows it; epic 4 stands alone.
    for (const [dependent, prerequisite] of [
      [2, 0],
      [2, 1],
      [3, 2],
    ] as const) {
      await owner.ok("POST", `${p}/dependencies`, {
        body: {
          level: "epic",
          dependent_id: epics[dependent],
          prerequisite_id: epics[prerequisite],
        },
      });
    }
    for (const [e, epic] of epics.entries()) {
      const tasks = await pooled(TASKS, 16, (t) =>
        owner.ok("POST", `${p}/tasks`, {
          body: {
            epic_id: epic,
            title: `G${g} E${e} task ${t}`,
            type_key: "code",
            work_review: t % 2 === 0 ? "agent" : "none",
          },
        }),
      );
      const links = tasks.flatMap((task, t) =>
        t % CHAIN === 0 ? [] : [[task.id as string, tasks[t - 1]!.id as string]],
      );
      await pooled(links.length, 16, (i) =>
        owner.ok("POST", `${p}/dependencies`, {
          body: { level: "task", dependent_id: links[i]![0], prerequisite_id: links[i]![1] },
        }),
      );
    }
  }
  return project.id as string;
}

export async function seed(owner: Api, projects: number): Promise<Seeded> {
  let started = performance.now();
  const first = await seedOne(owner);
  const seedMs = performance.now() - started;

  started = performance.now();
  const exported = await owner.ok("GET", `/api/v1/projects/${first}/export`);
  const exportMs = performance.now() - started;

  const ids = [first];
  const importMs = [];
  for (let copy = 1; copy < projects; copy++) {
    started = performance.now();
    const imported = await owner.ok("POST", "/api/v1/imports", { body: exported });
    importMs.push(Math.round(performance.now() - started));
    ids.push(imported.project_id as string);
  }
  return {
    projects: ids,
    timings: { seedMs: Math.round(seedMs), exportMs: Math.round(exportMs), importMs },
    tasksPerProject: GOALS * EPICS * TASKS,
  };
}
