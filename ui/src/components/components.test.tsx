import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { useState } from "react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { ShepherdError } from "../api/problem";
import { Button } from "./Button";
import { ConfirmDialog } from "./ConfirmDialog";
import { CopyButton } from "./CopyButton";
import { Dialog } from "./Dialog";
import { FormField } from "./FormField";
import { LoadMore } from "./LoadMore";
import { PageHeader } from "./PageHeader";
import { Tabs } from "./Tabs";
import { ThemeToggle } from "./ThemeToggle";
import { EmptyState, ErrorState, LoadingState } from "./states";
import { ToastProvider, useToast } from "./Toast";

describe("Button", () => {
  it("disables and marks busy", () => {
    render(<Button busy>Save</Button>);
    const button = screen.getByRole("button");
    expect(button).toBeDisabled();
    expect(button).toHaveAttribute("aria-busy", "true");
  });
});

describe("Dialog", () => {
  it("renders nothing when closed", () => {
    render(
      <Dialog open={false} title="Hidden" onClose={() => {}}>
        <p>content</p>
      </Dialog>,
    );
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("closes on Escape and on the close button", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    render(
      <Dialog open title="Visible" onClose={onClose}>
        <p>content</p>
      </Dialog>,
    );
    expect(screen.getByRole("dialog", { name: "Visible" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(1);
    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it("portals the overlay to document.body, outside the render container", () => {
    const { container } = render(
      <Dialog open title="Visible" onClose={() => {}}>
        <p>content</p>
      </Dialog>,
    );
    const dialog = screen.getByRole("dialog", { name: "Visible" });
    expect(container).not.toContainElement(dialog);
    expect(document.body).toContainElement(dialog);
  });
});

describe("ConfirmDialog", () => {
  it("wires confirm and cancel", async () => {
    const user = userEvent.setup();
    const onConfirm = vi.fn();
    const onCancel = vi.fn();
    render(
      <ConfirmDialog
        open
        title="Delete item"
        confirmLabel="Delete"
        danger
        onConfirm={onConfirm}
        onCancel={onCancel}
      >
        Are you sure?
      </ConfirmDialog>,
    );
    await user.click(screen.getByRole("button", { name: "Delete" }));
    expect(onConfirm).toHaveBeenCalledOnce();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onCancel).toHaveBeenCalledOnce();
  });
});

describe("CopyButton", () => {
  it("copies the value and confirms briefly", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText },
      configurable: true,
    });

    render(<CopyButton value="secret-value" label="Copy the value" />);
    const button = screen.getByRole("button", { name: "Copy the value" });
    expect(button).toHaveTextContent("Copy");

    fireEvent.click(button);
    await waitFor(() => expect(button).toHaveTextContent("Copied ✓"));
    expect(writeText).toHaveBeenCalledWith("secret-value");
  });

  it("stays quiet when the clipboard is unavailable", async () => {
    const writeText = vi.fn().mockRejectedValue(new Error("denied"));
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText },
      configurable: true,
    });

    render(<CopyButton value="secret-value" label="Copy the value" />);
    const button = screen.getByRole("button", { name: "Copy the value" });
    fireEvent.click(button);
    await waitFor(() => expect(writeText).toHaveBeenCalled());
    expect(button).toHaveTextContent("Copy");
  });
});

describe("PageHeader", () => {
  it("renders title, description, actions, and children slots", () => {
    render(
      <PageHeader
        title="Shepherd"
        description="v1 scaffold"
        actions={<button type="button">Act</button>}
      >
        <p>slot content</p>
      </PageHeader>,
    );
    expect(screen.getByRole("heading", { name: "Shepherd" })).toBeInTheDocument();
    expect(screen.getByText("v1 scaffold")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Act" })).toBeInTheDocument();
    expect(screen.getByText("slot content")).toBeInTheDocument();
  });

  it("omits the description paragraph when absent", () => {
    render(<PageHeader title="Bare" />);
    expect(screen.getByRole("heading", { name: "Bare" })).toBeInTheDocument();
    expect(screen.queryByRole("paragraph")).not.toBeInTheDocument();
  });
});

describe("FormField", () => {
  it("wires label and error to the control", () => {
    render(
      <FormField label="Title" error="required">
        {(props) => <input {...props} type="text" />}
      </FormField>,
    );
    const input = screen.getByLabelText("Title");
    expect(input).toHaveAttribute("aria-invalid", "true");
    expect(screen.getByText("required")).toBeInTheDocument();
  });

  it("shows the hint only while there is no error", () => {
    const { rerender } = render(
      <FormField label="Title" hint="Keep it short">
        {(props) => <input {...props} type="text" />}
      </FormField>,
    );
    expect(screen.getByText("Keep it short")).toBeInTheDocument();
    rerender(
      <FormField label="Title" hint="Keep it short" error="required">
        {(props) => <input {...props} type="text" />}
      </FormField>,
    );
    expect(screen.queryByText("Keep it short")).not.toBeInTheDocument();
  });
});

describe("LoadMore", () => {
  it("renders nothing without a next page", () => {
    const { container } = render(
      <LoadMore hasNextPage={false} isFetchingNextPage={false} onLoadMore={() => {}} />,
    );
    expect(container).toBeEmptyDOMElement();
  });

  it("loads more on click", async () => {
    const user = userEvent.setup();
    const onLoadMore = vi.fn();
    render(<LoadMore hasNextPage isFetchingNextPage={false} onLoadMore={onLoadMore} />);
    await user.click(screen.getByRole("button", { name: "Load more" }));
    expect(onLoadMore).toHaveBeenCalledOnce();
  });

  it("shows a failed page with a retry that loads it again", async () => {
    const user = userEvent.setup();
    const onLoadMore = vi.fn();
    const error = new ShepherdError({
      type: "urn:shepherd:error:internal-error",
      status: 500,
      title: "Page unavailable",
    });
    const { rerender } = render(
      <LoadMore hasNextPage isFetchingNextPage={false} onLoadMore={onLoadMore} error={error} />,
    );
    expect(screen.getByRole("alert")).toHaveTextContent("Page unavailable");
    expect(screen.queryByRole("button", { name: "Load more" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Retry" }));
    expect(onLoadMore).toHaveBeenCalledOnce();

    rerender(<LoadMore hasNextPage isFetchingNextPage onLoadMore={onLoadMore} error={error} />);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Load more" })).toHaveAttribute("aria-busy", "true");
  });
});

describe("states", () => {
  it("LoadingState exposes a status role", () => {
    render(<LoadingState />);
    expect(screen.getByRole("status")).toHaveTextContent("Loading…");
  });

  it("EmptyState renders title and children", () => {
    render(
      <EmptyState title="Nothing here">
        <p>hint</p>
      </EmptyState>,
    );
    expect(screen.getByText("Nothing here")).toBeInTheDocument();
    expect(screen.getByText("hint")).toBeInTheDocument();
  });

  it("ErrorState renders ShepherdError title/detail and retries", async () => {
    const user = userEvent.setup();
    const onRetry = vi.fn();
    render(
      <ErrorState
        error={
          new ShepherdError({
            type: "urn:shepherd:error:internal-error",
            title: "Server exploded",
            status: 500,
            detail: "Try again later",
          })
        }
        onRetry={onRetry}
      />,
    );
    expect(screen.getByRole("alert")).toHaveTextContent("Server exploded");
    expect(screen.getByText("Try again later")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Retry" }));
    expect(onRetry).toHaveBeenCalledOnce();
  });

  it("ErrorState falls back for unknown errors", () => {
    render(<ErrorState error={new Error("boom")} />);
    expect(screen.getByRole("alert")).toHaveTextContent("Something went wrong");
  });

  it("ErrorState shows the request id of a server fault", () => {
    render(
      <ErrorState
        error={
          new ShepherdError({
            type: "urn:shepherd:error:storage_busy",
            title: "Storage busy",
            status: 503,
            request_id: "0199aa00-0000-7000-8000-0000000000aa",
          })
        }
        onRetry={() => {}}
      />,
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Request ID: 0199aa00-0000-7000-8000-0000000000aa",
    );
    expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
  });

  it("ErrorState explains a missing capability without offering a retry", () => {
    render(
      <ErrorState
        error={
          new ShepherdError({
            type: "urn:shepherd:error:forbidden",
            title: "Forbidden",
            status: 403,
          })
        }
        onRetry={() => {}}
      />,
    );
    expect(screen.getByRole("alert")).toHaveTextContent("You don't have permission for this");
    expect(screen.queryByRole("button", { name: "Retry" })).not.toBeInTheDocument();
  });

  it("ErrorState says the daemon is unreachable on a transport failure", () => {
    render(<ErrorState error={new TypeError("Failed to fetch")} onRetry={() => {}} />);
    expect(screen.getByRole("alert")).toHaveTextContent("Can't reach the Shepherd daemon");
    expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
  });

  it("ErrorState links a missing record back to its project", () => {
    const router = createMemoryRouter(
      [
        {
          path: "/projects/:projectId/tasks/:taskId",
          element: (
            <ErrorState
              error={
                new ShepherdError({
                  type: "urn:shepherd:error:not_found",
                  title: "Not Found",
                  status: 404,
                })
              }
              onRetry={() => {}}
            />
          ),
        },
      ],
      { initialEntries: ["/projects/p1/tasks/t1"] },
    );
    render(<RouterProvider router={router} />);
    expect(screen.getByRole("alert")).toHaveTextContent("Not found");
    expect(screen.getByRole("link", { name: "Back to project" })).toHaveAttribute(
      "href",
      "/projects/p1",
    );
    expect(screen.queryByRole("button", { name: "Retry" })).not.toBeInTheDocument();
  });

  it("ErrorState links a missing record outside a project back home", () => {
    const router = createMemoryRouter(
      [
        {
          path: "/",
          element: (
            <ErrorState
              error={
                new ShepherdError({
                  type: "urn:shepherd:error:not_found",
                  title: "Not Found",
                  status: 404,
                })
              }
            />
          ),
        },
      ],
      { initialEntries: ["/"] },
    );
    render(<RouterProvider router={router} />);
    expect(screen.getByRole("link", { name: "Back home" })).toHaveAttribute("href", "/");
  });
});

describe("Toast", () => {
  function Probe() {
    const { toast } = useToast();
    return (
      <button type="button" onClick={() => toast("Saved!", "success")}>
        fire
      </button>
    );
  }

  it("shows, dismisses manually, and auto-dismisses", () => {
    vi.useFakeTimers();
    try {
      render(
        <ToastProvider>
          <Probe />
        </ToastProvider>,
      );
      fireEvent.click(screen.getByRole("button", { name: "fire" }));
      expect(screen.getByRole("status")).toHaveTextContent("Saved!");

      fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
      expect(screen.queryByRole("status")).not.toBeInTheDocument();

      fireEvent.click(screen.getByRole("button", { name: "fire" }));
      act(() => vi.advanceTimersByTime(5000));
      expect(screen.queryByRole("status")).not.toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it("throws when used outside the provider", () => {
    const spy = vi.spyOn(console, "error").mockImplementation(() => {});
    expect(() => render(<Probe />)).toThrow(/within ToastProvider/);
    spy.mockRestore();
  });
});

describe("ThemeToggle", () => {
  it("applies and persists the picked theme", async () => {
    const user = userEvent.setup();
    render(<ThemeToggle />);

    await user.click(screen.getByRole("button", { name: "Dark" }));
    expect(document.documentElement.dataset["theme"]).toBe("dark");
    expect(localStorage.getItem("shepherd-theme")).toBe("dark");
    expect(screen.getByRole("button", { name: "Dark" })).toHaveAttribute("aria-pressed", "true");

    await user.click(screen.getByRole("button", { name: "Light" }));
    expect(document.documentElement.dataset["theme"]).toBe("light");

    // System resolves to light in jsdom (no matchMedia → not dark).
    await user.click(screen.getByRole("button", { name: "System" }));
    expect(document.documentElement.dataset["theme"]).toBe("light");
    localStorage.clear();
    delete document.documentElement.dataset["theme"];
  });
});

describe("Dialog focus management", () => {
  function Host() {
    const [open, setOpen] = useState(false);
    return (
      <>
        <button type="button" onClick={() => setOpen(true)}>
          opener
        </button>
        <Dialog open={open} title="Trapped" onClose={() => setOpen(false)}>
          <input type="text" aria-label="First field" />
          <button type="button">Last action</button>
        </Dialog>
      </>
    );
  }

  it("traps Tab inside the panel and wraps around", async () => {
    const user = userEvent.setup();
    render(<Host />);
    await user.click(screen.getByRole("button", { name: "opener" }));
    const dialog = screen.getByRole("dialog", { name: "Trapped" });
    expect(dialog).toHaveFocus();

    // Panel DOM order: header Close button, then the children.
    await user.tab();
    expect(screen.getByRole("button", { name: "Close" })).toHaveFocus();
    await user.tab();
    expect(screen.getByLabelText("First field")).toHaveFocus();
    await user.tab();
    expect(screen.getByRole("button", { name: "Last action" })).toHaveFocus();
    // Tab from the last focusable wraps back to the first — never escapes.
    await user.tab();
    expect(screen.getByRole("button", { name: "Close" })).toHaveFocus();
  });

  it("wraps backwards with Shift+Tab from the first element", async () => {
    const user = userEvent.setup();
    render(<Host />);
    await user.click(screen.getByRole("button", { name: "opener" }));
    await user.tab(); // first focusable
    await user.tab({ shift: true }); // back past the start → wraps to last
    expect(screen.getByRole("button", { name: "Last action" })).toHaveFocus();
  });

  it("returns focus to the opener on close", async () => {
    const user = userEvent.setup();
    render(<Host />);
    const opener = screen.getByRole("button", { name: "opener" });
    await user.click(opener);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(opener).toHaveFocus();
  });

  it("closes on outside mousedown but not inside", async () => {
    const user = userEvent.setup();
    render(<Host />);
    await user.click(screen.getByRole("button", { name: "opener" }));
    await user.click(screen.getByLabelText("First field"));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    await user.click(document.body);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("dialog ignores Escape, outside clicks and close while busy", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    render(
      <Dialog open busy title="Committing" onClose={onClose}>
        <p>content</p>
      </Dialog>,
    );
    await user.keyboard("{Escape}");
    await user.click(document.body);
    expect(screen.getByRole("button", { name: "Close" })).toBeDisabled();
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog", { name: "Committing" })).toHaveAttribute("aria-busy", "true");
  });

  /** A trigger that the committed action removes, as a decision button is after a decision. */
  function DisappearingTrigger({ removeAfterClose }: { removeAfterClose: boolean }) {
    const [open, setOpen] = useState(false);
    const [done, setDone] = useState(false);
    const [triggerGone, setTriggerGone] = useState(false);
    const finish = () => {
      setOpen(false);
      setDone(true);
      if (removeAfterClose) setTimeout(() => setTriggerGone(true), 0);
      else setTriggerGone(true);
    };
    return (
      <>
        <PageHeader title={done ? "Decided" : "Pending"} />
        {triggerGone ? null : (
          <button type="button" onClick={() => setOpen(true)}>
            Decide
          </button>
        )}
        <Dialog open={open} title="Decision" onClose={() => setOpen(false)}>
          <button type="button" onClick={finish}>
            Confirm
          </button>
        </Dialog>
      </>
    );
  }

  it("focus falls back to the page heading when the trigger is gone", async () => {
    const user = userEvent.setup();
    render(<DisappearingTrigger removeAfterClose={false} />);
    await user.click(screen.getByRole("button", { name: "Decide" }));
    await user.click(screen.getByRole("button", { name: "Confirm" }));
    expect(screen.getByRole("heading", { name: "Decided" })).toHaveFocus();
  });

  it("focus moves to the page heading when the trigger disappears after closing", async () => {
    const user = userEvent.setup();
    render(<DisappearingTrigger removeAfterClose />);
    await user.click(screen.getByRole("button", { name: "Decide" }));
    await user.click(screen.getByRole("button", { name: "Confirm" }));
    await waitFor(() => expect(screen.getByRole("heading", { name: "Decided" })).toHaveFocus());
  });
});

describe("Tabs", () => {
  function Host() {
    const [tab, setTab] = useState<"a" | "b" | "c">("a");
    return (
      <Tabs
        label="Queues"
        items={[
          { key: "a", label: "Alpha" },
          { key: "b", label: "Beta" },
          { key: "c", label: "Gamma" },
        ]}
        selected={tab}
        onSelect={setTab}
      >
        <p>Panel {tab}</p>
      </Tabs>
    );
  }

  it("exposes tablist, selected tab and its labelled panel", () => {
    render(<Host />);
    expect(screen.getByRole("tablist", { name: "Queues" })).toBeInTheDocument();
    const alpha = screen.getByRole("tab", { name: "Alpha" });
    expect(alpha).toHaveAttribute("aria-selected", "true");
    expect(alpha).toHaveAttribute("tabindex", "0");
    expect(screen.getByRole("tab", { name: "Beta" })).toHaveAttribute("tabindex", "-1");
    expect(screen.getByRole("tabpanel", { name: "Alpha" })).toHaveTextContent("Panel a");
  });

  it("arrow keys, Home and End move focus and select with wraparound", async () => {
    const user = userEvent.setup();
    render(<Host />);
    await user.click(screen.getByRole("tab", { name: "Alpha" }));
    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: "Beta" })).toHaveFocus();
    expect(screen.getByRole("tabpanel")).toHaveTextContent("Panel b");
    await user.keyboard("{End}");
    expect(screen.getByRole("tab", { name: "Gamma" })).toHaveFocus();
    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: "Alpha" })).toHaveFocus();
    await user.keyboard("{ArrowLeft}");
    expect(screen.getByRole("tab", { name: "Gamma" })).toHaveFocus();
    await user.keyboard("{Home}");
    expect(screen.getByRole("tab", { name: "Alpha" })).toHaveAttribute("aria-selected", "true");
    await user.keyboard("{Enter}");
    expect(screen.getByRole("tab", { name: "Alpha" })).toHaveFocus();
  });

  it("selects on click", async () => {
    const user = userEvent.setup();
    render(<Host />);
    await user.click(screen.getByRole("tab", { name: "Gamma" }));
    expect(screen.getByRole("tabpanel")).toHaveTextContent("Panel c");
  });
});

describe("Toast pause (WCAG 2.2.1)", () => {
  function Probe() {
    const { toast } = useToast();
    return (
      <button type="button" onClick={() => toast("Hold me", "info")}>
        fire
      </button>
    );
  }

  it("pauses auto-dismiss on hover and restarts on leave", () => {
    vi.useFakeTimers();
    try {
      render(
        <ToastProvider>
          <Probe />
        </ToastProvider>,
      );
      fireEvent.click(screen.getByRole("button", { name: "fire" }));
      const toast = screen.getByRole("status");

      fireEvent.mouseEnter(toast);
      act(() => vi.advanceTimersByTime(20000));
      expect(screen.getByRole("status")).toBeInTheDocument();

      fireEvent.mouseLeave(toast);
      act(() => vi.advanceTimersByTime(5000));
      expect(screen.queryByRole("status")).not.toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it("pauses while the dismiss button is focused", () => {
    vi.useFakeTimers();
    try {
      render(
        <ToastProvider>
          <Probe />
        </ToastProvider>,
      );
      fireEvent.click(screen.getByRole("button", { name: "fire" }));
      fireEvent.focus(screen.getByRole("button", { name: "Dismiss" }));
      act(() => vi.advanceTimersByTime(20000));
      expect(screen.getByRole("status")).toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it("stays open while hover or focus holds it and dismisses once both release", () => {
    vi.useFakeTimers();
    try {
      render(
        <ToastProvider>
          <Probe />
        </ToastProvider>,
      );
      fireEvent.click(screen.getByRole("button", { name: "fire" }));
      const toast = screen.getByRole("status");
      const dismiss = screen.getByRole("button", { name: "Dismiss" });

      // Keyboard user holding focus, pointer user hovering: moving the
      // pointer away must not dismiss while focus still holds the toast.
      fireEvent.focus(dismiss);
      fireEvent.mouseEnter(toast);
      act(() => vi.advanceTimersByTime(20000));
      fireEvent.mouseLeave(toast);
      act(() => vi.advanceTimersByTime(20000));
      expect(screen.getByRole("status")).toBeInTheDocument();

      // Releasing the last hold restarts the full window — and repeated
      // leave events never leak an earlier timer.
      fireEvent.mouseEnter(toast);
      fireEvent.mouseLeave(toast);
      fireEvent.blur(dismiss);
      act(() => vi.advanceTimersByTime(4999));
      expect(screen.getByRole("status")).toBeInTheDocument();
      act(() => vi.advanceTimersByTime(1));
      expect(screen.queryByRole("status")).not.toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("FormField hint exposure", () => {
  it("links the hint via aria-describedby when no error", () => {
    render(
      <FormField label="Name" hint="Keep it short">
        {(props) => <input {...props} type="text" />}
      </FormField>,
    );
    const input = screen.getByLabelText("Name");
    const hintId = input.getAttribute("aria-describedby");
    expect(hintId).toBeTruthy();
    expect(document.getElementById(hintId!)).toHaveTextContent("Keep it short");
  });

  it("prefers the error id when an error is shown", () => {
    render(
      <FormField label="Name" hint="Keep it short" error="required">
        {(props) => <input {...props} type="text" />}
      </FormField>,
    );
    const input = screen.getByLabelText("Name");
    const describedBy = input.getAttribute("aria-describedby");
    expect(document.getElementById(describedBy!)).toHaveTextContent("required");
  });
});
