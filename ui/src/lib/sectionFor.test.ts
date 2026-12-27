import { describe, expect, it } from "vitest";
import { sectionFor } from "./sectionFor";

describe("sectionFor", () => {
  it.each([
    ["/projects/p1", "overview"],
    ["/projects/p1/goals/x", "overview"],
    ["/projects/p1/goals/x/edit", "overview"],
    ["/projects/p1/epics/x", "overview"],
    ["/projects/p1/epics/x/edit", "overview"],
    ["/projects/p1/epics/x/tasks/new", "overview"],
    ["/projects/p1/tasks", "tasks"],
    ["/projects/p1/tasks/x", "tasks"],
    ["/projects/p1/review", "review"],
    ["/projects/p1/submissions/x", "review"],
    ["/projects/p1/knowledge", "knowledge"],
    ["/projects/p1/documents/new", "knowledge"],
    ["/projects/p1/documents/x", "knowledge"],
    ["/projects/p1/history", "history"],
    ["/projects/p1/settings", "settings"],
    ["/projects/p1/something-else", "overview"],
  ])("maps %s to %s", (pathname, expected) => {
    expect(sectionFor(pathname, "p1")).toBe(expected);
  });
});
