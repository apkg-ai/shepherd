/** Checks that what docs/agent-guide.md names exists: CLI commands and flags, MCP tools, errors. */
import assert from "node:assert/strict";

export interface Help {
  status: number | null;
  stdout: string;
  stderr: string;
}

/** Every `shepherd_*` tool is served, and every `shepherd …` command and flag is accepted. */
export function guideNamesExist(
  guide: string,
  tools: Set<string>,
  help: (path: string[]) => Help,
): void {
  const cited = new Set(guide.match(/\bshepherd_[a-z_]+/g));
  assert.ok(cited.size > 0, "the guide cites MCP tools");
  for (const name of cited) {
    assert.ok(tools.has(name), `guide cites MCP tool ${name}, which shepherd-mcp does not serve`);
  }
  let checked = 0;
  for (const [line, rest] of guide.matchAll(/\bshepherd((?:[ \t]+[^\s`|#]+)+)/g)) {
    const words = rest
      .trim()
      .split(/\s+/)
      .filter((word) => word !== "--json");
    const firstFlag = words.findIndex((word) => word.startsWith("--"));
    const path = firstFlag === -1 ? words : words.slice(0, firstFlag);
    const usage = help(path);
    assert.equal(
      usage.status,
      0,
      `guide command "${line}" is not a shepherd command: ${usage.stderr}`,
    );
    for (const flag of words.filter((word) => /^--[a-z-]+$/.test(word))) {
      assert.ok(
        usage.stdout.includes(flag),
        `guide command "${line}" uses ${flag}, which it does not take`,
      );
    }
    checked += 1;
  }
  assert.ok(checked > 0, "the guide cites CLI commands");
}

/** Every "NNN code" the guide names is a status and Problem code that one Hurl entry asserts. */
export function guideErrorsAsserted(guide: string, hurl: string): void {
  const entries = hurl.split(/\n\s*\n/);
  const cited = [...guide.matchAll(/`(\d{3}) ([a-z_]+)`/g)];
  assert.ok(cited.length > 0, "the guide cites errors");
  for (const [, status, code] of cited) {
    const asserted = entries.some(
      (entry) =>
        entry.includes(`HTTP ${status}\n`) && entry.includes(`jsonpath "$.code" == "${code}"`),
    );
    assert.ok(
      asserted,
      `guide cites ${status} ${code}, which no entry of the handoff Hurl file asserts`,
    );
  }
}
