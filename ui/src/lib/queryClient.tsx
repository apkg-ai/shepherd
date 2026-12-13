import { MutationCache, QueryCache, QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState, type ReactNode } from "react";
import { isShepherdError, mutationErrorMessage } from "../api/problem";
import { getGetBrowserSessionQueryKey } from "../api/generated/identity/identity";
import { keyProject } from "../api/queryKeys";
import { isProjectLive } from "./events";
import { useToast } from "../components/Toast";

interface QueryClientOptions {
  onMutationError?: (message: string) => void;
}

const SESSION_KEY = getGetBrowserSessionQueryKey();

const isUnauthenticated = (error: unknown) => isShepherdError(error) && error.status === 401;

const FRESH_MS = 5_000;

export function createQueryClient(options?: QueryClientOptions): QueryClient {
  // A 401 anywhere may mean the session ended: re-reading it lets AuthBoundary ask to sign in.
  const recheckSession = () => void client.invalidateQueries({ queryKey: SESSION_KEY });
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
      onError: (error, query) => {
        if (isUnauthenticated(error) && query.queryKey[0] !== SESSION_KEY[0]) recheckSession();
      },
    }),
    mutationCache: new MutationCache({
      onError: (error, _variables, _context, mutation) => {
        if (isUnauthenticated(error) && mutation.meta?.signIn !== true) {
          recheckSession();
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
    }),
  );
  return <QueryClientProvider client={client}>{children}</QueryClientProvider>;
}
