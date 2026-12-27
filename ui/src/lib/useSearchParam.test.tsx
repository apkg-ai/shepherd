import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, useLocation, useNavigationType } from "react-router";
import { describe, expect, it } from "vitest";
import { useSearchParam } from "./useSearchParam";

function Probe() {
  const [value, setValue] = useSearchParam("tab", ["a", "b"], "a");
  const location = useLocation();
  const navigationType = useNavigationType();
  return (
    <>
      <output data-testid="value">{value}</output>
      <output data-testid="search">{location.search}</output>
      <output data-testid="navigation">{navigationType}</output>
      <button type="button" onClick={() => setValue("b")}>
        set b
      </button>
      <button type="button" onClick={() => setValue("a")}>
        set a
      </button>
    </>
  );
}

function renderProbe(entry: string) {
  return render(
    <MemoryRouter initialEntries={[entry]}>
      <Probe />
    </MemoryRouter>,
  );
}

describe("useSearchParam", () => {
  it("falls back for a missing or unknown value", () => {
    renderProbe("/?tab=bogus");
    expect(screen.getByTestId("value")).toHaveTextContent("a");
  });

  it("reads an allowed value from the URL", () => {
    renderProbe("/?tab=b");
    expect(screen.getByTestId("value")).toHaveTextContent("b");
  });

  it("setting a value keeps the other params", async () => {
    const user = userEvent.setup();
    renderProbe("/?tab=bogus&keep=1");

    await user.click(screen.getByRole("button", { name: "set b" }));

    expect(screen.getByTestId("search")).toHaveTextContent("?tab=b&keep=1");
  });

  it("setting the fallback removes the param", async () => {
    const user = userEvent.setup();
    renderProbe("/?tab=b&keep=1");

    await user.click(screen.getByRole("button", { name: "set a" }));

    expect(screen.getByTestId("search")).toHaveTextContent("?keep=1");
    expect(screen.getByTestId("value")).toHaveTextContent("a");
  });

  it("replaces history instead of pushing", async () => {
    const user = userEvent.setup();
    renderProbe("/");

    await user.click(screen.getByRole("button", { name: "set b" }));

    expect(screen.getByTestId("navigation")).toHaveTextContent("REPLACE");
  });
});
