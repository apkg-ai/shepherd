import { MutationCache, QueryCache, QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState, type ReactNode } from "react";
import { isShepherdError, mutationErrorMessage } from "../api/problem";
import { setCsrfToken } from "../api/client";
import { keyProject } from "../api/queryKeys";
import { isProjectLive } from "./events";
import { useToast } from "../components/Toast";

interface QueryClientOptions {
  onMutationError?: (message: string) => void;
  onAuthExpired?: () => void;
}

const FRESH_MS = 5_000;

export function createQueryClient(options?: QueryClientOptions): QueryClient {
  const client: QueryClient = new QueryClient({
    defaultOptions: {
      queries: {
        // client.ts owns retries (network failures, storage_busy); a second layer multiplies them.
        retry: false,
        // A live project feed invalidates what changes, so its queries never age out on their own.
        staleTime: (query) => {
          const project = keyProject(query.queryKey);
          return project !== null && isProjectLive(client, project) ? Infinity : FRESH_MS;
        },
        refetchOnWindowFocus: true,
      },
      mutations: { retry: false },
    },
    queryCache: new QueryCache({
      onError: (error) => {
        if (isShepherdError(error) && error.status === 401) {
          options?.onAuthExpired?.();
        }
      },
    }),
    mutationCache: new MutationCache({
      onError: (error, _variables, _context, mutation) => {
        if (isShepherdError(error) && error.status === 401) {
          options?.onAuthExpired?.();
          return;
        }
        if (mutation.meta?.silent === true) return;
        options?.onMutationError?.(mutationErrorMessage(error));
      },
    }),
  });
  return client;
}

export function AppQueryProvider({ children }: { children: ReactNode }) {
  const { toast } = useToast();
  const [client] = useState(() =>
    createQueryClient({
      onMutationError: (message) => toast(message, "error"),
      onAuthExpired: () => {
        setCsrfToken(undefined);
        window.location.hash = "#/login";
      },
    }),
  );
  return <QueryClientProvider client={client}>{children}</QueryClientProvider>;
}
