import type { TaskPhase } from "../api/generated/model/taskPhase";

export const PHASE_LABEL_KEYS: Record<TaskPhase, string> = {
  planning: "common.phase.planning",
  plan_review: "common.phase.planReview",
  execution: "common.phase.execution",
  work_review: "common.phase.workReview",
  complete: "common.phase.complete",
};
