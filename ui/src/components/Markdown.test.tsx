import { render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { safeHref } from "../lib/safeHref";
import { Markdown } from "./Markdown";

declare global {
  interface Window {
    __pwned?: number;
  }
}

afterEach(() => {
  delete window.__pwned;
});

function renderMarkdown(source: string) {
  const { container } = render(<Markdown>{source}</Markdown>);
  return container;
}

/** Every element and attribute that could execute or fetch something. */
function activeContent(container: HTMLElement) {
  const elements = container.querySelectorAll("script, iframe, object, embed, style, svg, img");
  const handlers = [...container.querySelectorAll("*")].flatMap((el) =>
    [...el.attributes].filter((attr) => attr.name.toLowerCase().startsWith("on")),
  );
  return { elements: elements.length, handlers: handlers.length };
}

function hrefs(container: HTMLElement) {
  return [...container.querySelectorAll("a")].map((a) => a.getAttribute("href"));
}

describe("Markdown", () => {
  it("shows raw html as inert text, never as elements or handlers", () => {
    const container = renderMarkdown(
      [
        "<script>window.__pwned = 1</script>",
        '<img src="x" onerror="window.__pwned = 1">',
        '<iframe src="https://evil.example/"></iframe>',
        '<div onclick="window.__pwned = 1">click</div>',
        "<style>body { display: none }</style>",
        '<svg onload="window.__pwned = 1"></svg>',
        'Inline <a href="javascript:window.__pwned=1">html link</a> and <b onmouseover="x">bold</b>.',
      ].join("\n\n"),
    );

    expect(activeContent(container)).toEqual({ elements: 0, handlers: 0 });
    expect(hrefs(container)).toEqual([]);
    expect(window.__pwned).toBeUndefined();
    expect(container.textContent).toContain("<script>window.__pwned = 1</script>");
    expect(container.querySelector("b, div[onclick]")).toBeNull();
  });

  it("strips non-http(s) link targets in every encoding", () => {
    const targets = [
      "javascript:window.__pwned=1",
      "JaVaScRiPt:window.__pwned=1",
      "jav&#x61;script:window.__pwned=1",
      "&#106;avascript:window.__pwned=1",
      "data:text/html;base64,PHNjcmlwdD4=",
      "vbscript:msgbox(1)",
      "file:///etc/passwd",
      "/relative/path",
      "#/projects",
      "https://user:secret@example.com/",
    ];
    const source = [
      ...targets.map((target, i) => `[link ${i}](${target})`),
      "<javascript:window.__pwned=1>",
      "[ref link][evil]",
      "",
      "[evil]: javascript:window.__pwned=1",
    ].join("\n\n");

    const container = renderMarkdown(source);

    expect(hrefs(container)).toEqual([]);
    for (let i = 0; i < targets.length; i++) {
      expect(screen.getByText(`link ${i}`)).toBeInTheDocument();
    }
    expect(screen.getByText("ref link")).toBeInTheDocument();
  });

  it("renders images as alt text without a src", () => {
    const container = renderMarkdown(
      [
        "![tracking pixel](https://evil.example/pixel.png)",
        "![inline data](data:image/png;base64,iVBORw0KGgo=)",
        "![ref image][pic]",
        "",
        "[pic]: https://evil.example/ref.png",
      ].join("\n\n"),
    );

    expect(container.querySelectorAll("img")).toHaveLength(0);
    expect(container.querySelectorAll("[src]")).toHaveLength(0);
    expect(screen.getByText("[image not shown: tracking pixel]")).toBeInTheDocument();
    expect(screen.getByText("[image not shown: inline data]")).toBeInTheDocument();
    expect(screen.getByText("[image not shown: ref image]")).toBeInTheDocument();
  });

  it("external links open safely", () => {
    const container = renderMarkdown(
      "See [the spec](https://example.com/spec) or https://example.com/autolink",
    );

    const links = [...container.querySelectorAll("a")];
    expect(links.map((a) => a.getAttribute("href"))).toEqual([
      "https://example.com/spec",
      "https://example.com/autolink",
    ]);
    for (const link of links) {
      expect(link).toHaveAttribute("target", "_blank");
      expect(link).toHaveAttribute("rel", "noopener noreferrer");
    }
    expect(screen.getByRole("link", { name: "the spec (opens in a new tab)" })).toBeInTheDocument();
  });

  it("shifts content headings below the page heading", () => {
    renderMarkdown("# Top\n\n## Second\n\n###### Deepest");

    expect(screen.getByRole("heading", { name: "Top", level: 3 })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Second", level: 4 })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Deepest", level: 6 })).toBeInTheDocument();
  });

  it("keeps rendered elements, and focus, across parent re-renders", () => {
    const source = "## Title\n\n[link](https://example.com)\n\n| a |\n| - |\n| 1 |";
    const { rerender } = render(<Markdown>{source}</Markdown>);
    const heading = screen.getByRole("heading", { name: "Title" });
    const region = screen.getByRole("region", { name: "Table" });
    region.focus();

    rerender(<Markdown>{source}</Markdown>);

    expect(screen.getByRole("heading", { name: "Title" })).toBe(heading);
    expect(screen.getByRole("region", { name: "Table" })).toBe(region);
    expect(region).toHaveFocus();
  });

  it("renders GFM tables and read-only task lists", () => {
    renderMarkdown(
      [
        "| Step | State |",
        "| --- | --- |",
        "| plan | done |",
        "",
        "- [x] write",
        "- [ ] review",
      ].join("\n"),
    );

    const table = screen.getByRole("table");
    expect(within(table).getByRole("cell", { name: "plan" })).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Table" })).toHaveAttribute("tabindex", "0");
    const done = screen.getByRole("checkbox", { name: "Done" });
    expect(done).toBeChecked();
    expect(done).toBeDisabled();
    expect(screen.getByRole("checkbox", { name: "Not done" })).not.toBeChecked();
  });
});

describe("safeHref", () => {
  it("keeps absolute http(s) URLs only", () => {
    expect(safeHref("https://example.com/a?b=1#c")).toBe("https://example.com/a?b=1#c");
    expect(safeHref("HTTP://example.com")).toBe("HTTP://example.com");
    expect(safeHref("ftp://example.com")).toBeUndefined();
    expect(safeHref("java\tscript:alert(1)")).toBeUndefined();
    expect(safeHref("  javascript:alert(1)")).toBeUndefined();
    expect(safeHref("//evil.example/x")).toBeUndefined();
    expect(safeHref("https://:pw@example.com")).toBeUndefined();
    expect(safeHref("not a url")).toBeUndefined();
  });
});
