import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { FilterSelect } from "./FilterSelect";

const options = [
  { value: "all", label: "Any type" },
  { value: "code", label: "Code" },
  { value: "research", label: "Research" },
] as const;

describe("FilterSelect", () => {
  it("names the select by its visible label", () => {
    render(<FilterSelect label="Type" value="all" options={options} onChange={vi.fn()} />);

    expect(screen.getByRole("combobox", { name: "Type" })).toBeInTheDocument();
  });

  it("renders every option, the any value first", () => {
    render(<FilterSelect label="Type" value="all" options={options} onChange={vi.fn()} />);

    const select = screen.getByRole("combobox", { name: "Type" });
    const rendered = Array.from(select.querySelectorAll("option")).map(
      (option) => option.textContent,
    );
    expect(rendered).toEqual(["Any type", "Code", "Research"]);
  });

  it("calls onChange with the selected value", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<FilterSelect label="Type" value="all" options={options} onChange={onChange} />);

    await user.selectOptions(screen.getByRole("combobox", { name: "Type" }), "code");

    expect(onChange).toHaveBeenCalledWith("code");
  });
});
