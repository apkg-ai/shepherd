import { useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { subscribeProjectEvents, type StreamState } from "./events";

/** Follows the project's change feed while mounted; a new project starts out connecting. */
export function useProjectEvents(projectId: string): StreamState {
  const queryClient = useQueryClient();
  const [current, setCurrent] = useState<{ projectId: string; state: StreamState }>({
    projectId,
    state: "connecting",
  });

  useEffect(
    () =>
      subscribeProjectEvents({
        projectId,
        queryClient,
        onState: (state) => setCurrent({ projectId, state }),
      }),
    [projectId, queryClient],
  );

  return current.projectId === projectId ? current.state : "connecting";
}
