import { QueryClientProvider } from "@tanstack/react-query";
import { render, type RenderResult } from "@testing-library/react";
import type { RequestHandler } from "msw";
import { useState, type ReactNode } from "react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { LeaseProvider } from "../components/LeaseProvider";
import { ToastProvider, useToast } from "../components/Toast";
import { createQueryClient } from "../lib/queryClient";
import { routes } from "../router";
import { server } from "./msw";

function TestQueryProvider({
  children,
  keepUnusedQueries,
}: {
  children: ReactNode;
  keepUnusedQueries: boolean;
}) {
  const { toast } = useToast();
  const [client] = useState(() => {
    const queryClient = createQueryClient({
      onMutationError: (message: string) => toast(message, "error"),
    });
    queryClient.setDefaultOptions({
      queries: {
        ...queryClient.getDefaultOptions().queries,
        retry: false,
        gcTime: keepUnusedQueries ? Infinity : 0,
      },
      mutations: { retry: false },
    });
    return queryClient;
  });
  return <QueryClientProvider client={client}>{children}</QueryClientProvider>;
}

export function renderRoute(
  path: string,
  {
    handlers = [],
    keepUnusedQueries = false,
  }: {
    handlers?: RequestHandler[];
    /** Keep unmounted queries cached as the app does, to exercise stale-cache paths. */
    keepUnusedQueries?: boolean;
  } = {},
): RenderResult & { router: ReturnType<typeof createMemoryRouter> } {
  if (handlers.length > 0) server.use(...handlers);
  const router = createMemoryRouter(routes, { initialEntries: [path] });
  const result = render(
    <ToastProvider>
      <TestQueryProvider keepUnusedQueries={keepUnusedQueries}>
        <LeaseProvider>
          <RouterProvider router={router} />
        </LeaseProvider>
      </TestQueryProvider>
    </ToastProvider>,
  );
  return { ...result, router };
}
