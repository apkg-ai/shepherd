import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { Segmented } from "./Segmented";

const options = [
  { value: "active", label: "Active", count: 2 },
  { value: "done", label: "Done", count: 1 },
] as const;

describe("Segmented", () => {
  it("renders a group named by its label", () => {
    render(
      <Segmented label="Filter by status" options={options} value="active" onChange={vi.fn()} />,
    );

    expect(screen.getByRole("group", { name: "Filter by status" })).toBeInTheDocument();
  });

  it("showLabel renders a visible label the group references", () => {
    render(
      <Segmented
        label="Waiting for"
        showLabel
        options={options}
        value="active"
        onChange={vi.fn()}
      />,
    );

    const label = screen.getByText("Waiting for");
    const group = screen.getByRole("group", { name: "Waiting for" });
    expect(group).toHaveAttribute("aria-labelledby", label.id);
    expect(group).not.toHaveAttribute("aria-label");
  });

  it("marks the pressed option with aria-pressed", () => {
    render(<Segmented label="Filter" options={options} value="done" onChange={vi.fn()} />);

    expect(screen.getByRole("button", { name: /Active/ })).toHaveAttribute("aria-pressed", "false");
    expect(screen.getByRole("button", { name: /Done/ })).toHaveAttribute("aria-pressed", "true");
  });

  it("calls onChange with the clicked value", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<Segmented label="Filter" options={options} value="active" onChange={onChange} />);

    await user.click(screen.getByRole("button", { name: /Done/ }));

    expect(onChange).toHaveBeenCalledWith("done");
  });

  it("renders the count after the label", () => {
    render(<Segmented label="Filter" options={options} value="active" onChange={vi.fn()} />);

    const button = screen.getByRole("button", { name: "Active 2" });
    expect(button).toHaveTextContent("Active 2");
    expect(button.lastElementChild).toHaveTextContent("2");
  });
});
