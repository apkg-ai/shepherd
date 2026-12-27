import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

// vitest stubs CSS and runs from ui/, so sources are read from disk (paths relative to ui/).
function sourceFiles(dir: string): string[] {
  const files: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      if (path === join("src", "api", "generated")) continue;
      files.push(...sourceFiles(path));
    } else if (/\.tsx?$/.test(entry.name) && !/\.test\.tsx?$/.test(entry.name)) {
      files.push(path);
    }
  }
  return files;
}

/** Decodes \u{…} and \uXXXX escapes so escaped emoji cannot hide from the scan. */
function codePoints(text: string): number[] {
  const decoded = text.replace(/\\u\{([0-9a-fA-F]+)\}|\\u([0-9a-fA-F]{4})/g, (_, braced, fixed) =>
    String.fromCodePoint(parseInt(braced ?? fixed, 16)),
  );
  return [...decoded].map((char) => char.codePointAt(0)!);
}

const ALLOWED_TEXT_GLYPHS = new Set([0x2713, 0x2717]); // ✓ ✗

function isEmoji(cp: number): boolean {
  return (cp >= 0x1f000 && cp <= 0x1faff) || (cp >= 0x2600 && cp <= 0x27bf);
}

describe("icon sources", () => {
  it("uses SVG icons, not emoji code points", () => {
    const files = sourceFiles("src");
    expect(files.length).toBeGreaterThan(50);
    const hits: string[] = [];
    for (const file of files) {
      for (const cp of codePoints(readFileSync(file, "utf8"))) {
        if (isEmoji(cp) && !ALLOWED_TEXT_GLYPHS.has(cp)) {
          hits.push(`${file}: U+${cp.toString(16).toUpperCase()}`);
        }
      }
    }
    expect(hits).toEqual([]);
  });
});
