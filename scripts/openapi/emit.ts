import { isMap, type Json } from "./load.ts";

const shortEscapes: Record<string, string> = {
  '"': '\\"',
  "\\": "\\\\",
  "\n": "\\n",
  "\r": "\\r",
  "\t": "\\t",
  "\b": "\\b",
  "\f": "\\f",
};

// Same escaping as Python's json.dumps(ensure_ascii=True), which wrote the published bundle.
function quote(text: string): string {
  const escaped = text.replace(
    /[\\"]|[^ -~]/g,
    (ch) => shortEscapes[ch] ?? `\\u${ch.charCodeAt(0).toString(16).padStart(4, "0")}`,
  );
  return `"${escaped}"`;
}

function write(value: Json, indent: string): string {
  const inner = `${indent}  `;
  if (isMap(value)) {
    if (value.size === 0) return "{}";
    const entries = [...value].map(([key, item]) => `${inner}${quote(key)}: ${write(item, inner)}`);
    return `{\n${entries.join(",\n")}\n${indent}}`;
  }
  if (Array.isArray(value)) {
    if (value.length === 0) return "[]";
    const items = value.map((item) => `${inner}${write(item, inner)}`);
    return `[\n${items.join(",\n")}\n${indent}]`;
  }
  if (typeof value === "string") return quote(value);
  return JSON.stringify(value);
}

export const emit = (value: Json): string => `${write(value, "")}\n`;
