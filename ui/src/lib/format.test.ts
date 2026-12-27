import { describe, expect, it } from "vitest";
import {
  dayKey,
  formatDateTime,
  formatDay,
  formatDuration,
  formatRelative,
  formatTime,
} from "./format";

describe("formatDateTime", () => {
  it("formats ISO timestamps", () => {
    expect(formatDateTime("2026-09-01T10:00:00Z")).toMatch(/2026/);
  });

  it("passes through unparseable input", () => {
    expect(formatDateTime("not-a-date")).toBe("not-a-date");
  });
});

describe("dayKey", () => {
  it("gives the local calendar date", () => {
    expect(dayKey(new Date(2026, 11, 23, 11, 59).toISOString())).toBe("2026-12-23");
    expect(dayKey(new Date(2026, 0, 1, 0, 5).toISOString())).toBe("2026-01-01");
  });

  it("passes through unparseable input", () => {
    expect(dayKey("not-a-date")).toBe("not-a-date");
  });
});
describe("formatDay", () => {
  const now = new Date(2026, 11, 23, 12).getTime();

  it("formats the weekday, month and day within now's year", () => {
    expect(formatDay(new Date(2026, 11, 23, 11, 59).toISOString(), now, "en-US")).toBe(
      "Wednesday, December 23",
    );
  });

  it("adds the year when it differs from now's", () => {
    expect(formatDay(new Date(2025, 11, 23, 12).toISOString(), now, "en-US")).toBe(
      "Tuesday, December 23, 2025",
    );
  });

  it("passes through unparseable input", () => {
    expect(formatDay("not-a-date", now, "en-US")).toBe("not-a-date");
  });
});

describe("formatTime", () => {
  it("gives hours and minutes only", () => {
    expect(formatTime(new Date(2026, 11, 23, 13, 5).toISOString(), "en-US")).toBe("1:05 PM");
    expect(formatTime(new Date(2026, 11, 23, 0, 5).toISOString(), "en-US")).toBe("12:05 AM");
  });

  it("passes through unparseable input", () => {
    expect(formatTime("not-a-date", "en-US")).toBe("not-a-date");
  });
});

describe("formatDuration", () => {
  it("formats sub-minute durations as seconds", () => {
    expect(formatDuration("2026-09-01T10:00:00Z", "2026-09-01T10:00:42Z")).toBe("42s");
  });

  it("formats minutes with padded seconds", () => {
    expect(formatDuration("2026-09-01T10:00:00Z", "2026-09-01T10:04:05Z")).toBe("4m 05s");
  });

  it("formats hours with padded minutes", () => {
    expect(formatDuration("2026-09-01T10:00:00Z", "2026-09-01T12:14:00Z")).toBe("2h 14m");
  });

  it("returns a dash for negative or invalid ranges", () => {
    expect(formatDuration("2026-09-01T10:00:00Z", "2026-09-01T09:00:00Z")).toBe("—");
    expect(formatDuration("bad", "2026-09-01T09:00:00Z")).toBe("—");
  });
});

describe("formatRelative", () => {
  const now = Date.parse("2026-09-01T12:00:00Z");
  const ago = (ms: number) => new Date(now - ms).toISOString();
  const cases: Array<[string, number, string]> = [
    ["59 s", 59_000, "now"],
    ["30 s in the future", -30_000, "now"],
    ["5 min in the future", -300_000, "now"],
    ["60 s", 60_000, "1 minute ago"],
    ["59 min", 59 * 60_000, "59 minutes ago"],
    ["60 min", 60 * 60_000, "1 hour ago"],
    ["23 h", 23 * 3_600_000, "23 hours ago"],
    ["24 h", 24 * 3_600_000, "1 day ago"],
    ["29 days", 29 * 86_400_000, "29 days ago"],
    ["30 days", 30 * 86_400_000, "1 month ago"],
    ["364 days", 364 * 86_400_000, "12 months ago"],
    ["365 days", 365 * 86_400_000, "1 year ago"],
  ];

  it.each(cases)("formats %s as %s", (_label, age, expected) => {
    expect(formatRelative(ago(age), now, "en")).toBe(expected);
  });

  it("passes through unparseable input", () => {
    expect(formatRelative("not-a-date", now, "en")).toBe("not-a-date");
  });
});
