import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { createHashRouter, RouterProvider } from "react-router";
import { LeaseProvider } from "./components/LeaseProvider";
import { ToastProvider } from "./components/Toast";
import { AppQueryProvider } from "./lib/queryClient";
import { routes } from "./router";
import "./i18n";
import "./index.css";

const router = createHashRouter(routes);

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ToastProvider>
      <AppQueryProvider>
        <LeaseProvider>
          <RouterProvider router={router} />
        </LeaseProvider>
      </AppQueryProvider>
    </ToastProvider>
  </StrictMode>,
);
