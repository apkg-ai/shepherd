/** The screenshot route table, built from the demo workspace ids looked up over the API. */

export interface DemoIds {
  project: string;
  goal: string;
  epic: string;
  learningsEpic: string;
  proposedEpic: string;
  brief: string;
  tasks: Record<string, string>;
  pendingPlan: string;
  pendingWork: string;
}

export interface Route {
  name: string;
  /** Hash path, without the leading `#`. */
  path: string;
  /** Wait for the graph layout to settle before shooting. */
  graph?: boolean;
  /** Also shot at 1920x1080 and 320x800. */
  wide?: boolean;
  /** Also shot in dark mode at 1440x900. */
  dark?: boolean;
  /** Shot in a context that never signs in. */
  anon?: boolean;
  /** The not-found route may render an alert; skip that check. */
  skipAlertCheck?: boolean;
}

/** Task titles the seed creates, keyed by the state they show. */
export const TASK_TITLES = {
  planPending: "Design the token vault schema",
  workPending: "Implement the tokenization endpoint",
  blocked: "Challenge flow UI",
  done: "Partial refunds",
  doneAgentReview: "Refund webhooks",
  cancelled: "Refund reporting export",
  failedClaim: "Warm the price cache on deploy",
  archived: "Send receipts through the queue",
  planApproved: "Receipt templates per locale",
  proposed: "Load test the vault at 2,000 RPS",
  dependency: "Rotate encryption keys",
  planPendingAgent: "Issuer fallback when 3DS times out",
} as const;

export function routes(ids: DemoIds): Route[] {
  const p = `/projects/${ids.project}`;
  const task = (key: keyof typeof TASK_TITLES) => `${p}/tasks/${ids.tasks[key]}`;
  return [
    { name: "01-projects", path: "/" },
    { name: "02-agents", path: "/settings/agents" },
    { name: "03-login", path: "/login", anon: true },
    { name: "04-not-found", path: "/nope", skipAlertCheck: true },
    { name: "05-overview-tree", path: `${p}?view=tree`, wide: true },
    { name: "06-overview-graph", path: `${p}?view=graph`, graph: true },
    { name: "07-overview-cards", path: `${p}?view=cards` },
    { name: "08-overview-tree-completed-hide", path: `${p}?view=tree&completed=hide` },
    { name: "09-tasks-all", path: `${p}/tasks?status=all`, wide: true },
    { name: "10-tasks-done", path: `${p}/tasks?status=done` },
    { name: "11-goal", path: `${p}/goals/${ids.goal}`, graph: true },
    { name: "12-epic", path: `${p}/epics/${ids.epic}`, graph: true },
    { name: "13-epic-proposed-empty", path: `${p}/epics/${ids.proposedEpic}`, graph: true },
    { name: "14-task-plan-pending", path: task("planPending") },
    { name: "15-task-work-pending", path: task("workPending"), wide: true, dark: true },
    { name: "16-task-blocked", path: task("blocked") },
    { name: "17-task-done", path: task("done") },
    { name: "18-task-done-agent-review", path: task("doneAgentReview") },
    { name: "19-task-cancelled", path: task("cancelled") },
    { name: "20-task-failed-claim", path: task("failedClaim") },
    { name: "21-task-archived", path: task("archived") },
    { name: "22-task-plan-approved", path: task("planApproved") },
    { name: "23-task-proposed", path: task("proposed") },
    { name: "24-task-dependency", path: task("dependency") },
    { name: "25-task-plan-pending-agent", path: task("planPendingAgent") },
    { name: "26-goal-new", path: `${p}/goals/new` },
    { name: "27-goal-edit", path: `${p}/goals/${ids.goal}/edit` },
    { name: "28-epic-new", path: `${p}/goals/${ids.goal}/epics/new` },
    { name: "29-epic-edit", path: `${p}/epics/${ids.epic}/edit` },
    { name: "30-task-new", path: `${p}/epics/${ids.epic}/tasks/new` },
    { name: "31-task-edit", path: `${task("workPending")}/edit` },
    {
      name: "32-document-new",
      path: `${p}/documents/new?owner_kind=project&owner_id=${ids.project}`,
    },
    { name: "33-document-edit", path: `${p}/documents/${ids.brief}/edit` },
    { name: "34-knowledge", path: `${p}/knowledge` },
    { name: "35-document", path: `${p}/documents/${ids.brief}` },
    { name: "36-review-proposals", path: `${p}/review?tab=proposals` },
    { name: "37-review-proposals-agent", path: `${p}/review?tab=proposals&policy=agent` },
    { name: "38-review-plans-human", path: `${p}/review?tab=plans&policy=human` },
    { name: "39-review-plans-agent", path: `${p}/review?tab=plans&policy=agent` },
    { name: "40-review-plans-all", path: `${p}/review?tab=plans&policy=all` },
    { name: "41-review-work-human", path: `${p}/review?tab=work&policy=human`, wide: true },
    { name: "42-review-work-agent", path: `${p}/review?tab=work&policy=agent` },
    { name: "43-review-work-all", path: `${p}/review?tab=work&policy=all` },
    { name: "44-submission-plan", path: `${p}/submissions/${ids.pendingPlan}` },
    { name: "45-submission-work", path: `${p}/submissions/${ids.pendingWork}` },
    { name: "46-settings", path: `${p}/settings` },
    { name: "47-history", path: `${p}/history`, wide: true },
    { name: "48-history-reviews", path: `${p}/history?kind=reviews` },
    { name: "49-epic-learnings", path: `${p}/epics/${ids.learningsEpic}`, graph: true },
  ];
}
