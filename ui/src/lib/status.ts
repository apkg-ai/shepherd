import type { EntityStatus } from "../api/generated/model/entityStatus";

export function isClosed({ status }: { status: EntityStatus }): boolean {
  return status === "done" || status === "cancelled";
}
