import type { ReviewRow } from "./useReviewQueue";

export const KIND_KEY: Record<ReviewRow["kind"], string> = {
  epicProposal: "review.table.kindEpicProposal",
  taskProposal: "review.table.kindTaskProposal",
  plan: "review.table.kindPlan",
  work: "review.table.kindWork",
};
