import { describe, expect, it } from "vitest";
import { BODY_MAX, charCount, draftProblems, isSafeLink, parseLinks } from "./draft";

describe("isSafeLink", () => {
  it("accepts absolute http(s) links with a host", () => {
    expect(isSafeLink("https://example.com")).toBe(true);
    expect(isSafeLink("HTTP://example.com/a?b=1#c")).toBe(true);
    expect(isSafeLink("https://example.com:8443/path")).toBe(true);
  });

  it("rejects what the server rejects", () => {
    for (const link of [
      "javascript:alert(1)",
      "ftp://example.com",
      "https://",
      "https:///path",
      "https://user:pw@example.com",
      "https://user@example.com",
      "https://exa mple.com",
      "https://example.com/\u202e",
      "//example.com",
      "example.com",
    ]) {
      expect(isSafeLink(link), link).toBe(false);
    }
  });
});

describe("draftProblems", () => {
  const ok = { title: "Plan", body: "", links: [] };

  it("requires a title only when one is being created", () => {
    expect(draftProblems({ ...ok, title: "   " })).toEqual([
      { field: "title", key: "document.editor.titleRequired" },
    ]);
    expect(draftProblems({ body: "", links: [] })).toEqual([]);
  });

  it("counts code points, as the server does", () => {
    const emoji = "😀".repeat(BODY_MAX);
    expect(charCount(emoji)).toBe(BODY_MAX);
    expect(draftProblems({ ...ok, body: emoji })).toEqual([]);
    expect(draftProblems({ ...ok, body: `${emoji}x` })[0]?.key).toBe("document.editor.bodyTooLong");
  });

  it("names the first unsafe link", () => {
    expect(draftProblems({ ...ok, links: ["https://ok.example", "file:///etc/passwd"] })).toEqual([
      { field: "links", key: "document.editor.linkUnsafe", values: { link: "file:///etc/passwd" } },
    ]);
  });

  it("limits the number and length of links", () => {
    const many = Array.from({ length: 51 }, (_, i) => `https://example.com/${i}`);
    expect(draftProblems({ ...ok, links: many })[0]?.key).toBe("document.editor.tooManyLinks");
    const long = `https://example.com/${"a".repeat(2048)}`;
    expect(draftProblems({ ...ok, links: [long] })[0]?.key).toBe("document.editor.linkTooLong");
  });

  it("reads one link per non-blank line", () => {
    expect(parseLinks(" https://a.example \n\n  \nhttps://b.example")).toEqual([
      "https://a.example",
      "https://b.example",
    ]);
  });
});
