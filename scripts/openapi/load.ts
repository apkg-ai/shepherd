import { existsSync, readFileSync } from "node:fs";
import { dirname, relative, resolve } from "node:path";
import { parse } from "yaml";

export type Json = string | number | boolean | null | Json[] | JsonMap;
// Maps, not objects: JS objects reorder integer-like keys such as response statuses.
export type JsonMap = Map<string, Json>;

export const isMap = (value: Json | undefined): value is JsonMap => value instanceof Map;

export function show(file: string): string {
  const path = relative(process.cwd(), file);
  return path.startsWith("..") ? file : path;
}

export function asMap(value: Json | undefined, where: string): JsonMap {
  if (!isMap(value)) throw new Error(`${where}: expected a mapping`);
  return value;
}

function normalize(value: unknown, file: string): Json {
  if (value instanceof Map) {
    const out: JsonMap = new Map();
    for (const [key, item] of value) {
      if (typeof key !== "string" && typeof key !== "number") {
        throw new Error(`${show(file)}: unsupported key ${String(key)}`);
      }
      // YAML keeps 200 and "200" apart; the bundle cannot.
      if (out.has(String(key))) throw new Error(`${show(file)}: duplicate key ${String(key)}`);
      out.set(String(key), normalize(item, file));
    }
    return out;
  }
  if (Array.isArray(value)) return value.map((item) => normalize(item, file));
  if (value === null || typeof value === "string" || typeof value === "boolean") return value;
  if (typeof value === "number" && Number.isFinite(value)) return value;
  throw new Error(`${show(file)}: unsupported value ${String(value)}`);
}

const cache = new Map<string, Json>();

export function readYaml(file: string): Json {
  let value = cache.get(file);
  if (value === undefined) {
    if (!existsSync(file)) throw new Error(`${show(file)}: no such file`);
    value = normalize(parse(readFileSync(file, "utf8"), { mapAsMap: true }), file);
    cache.set(file, value);
  }
  return value;
}

export function follow(doc: Json, pointer: string, where: string): Json {
  let current = doc;
  for (const segment of pointer.split("/").slice(1)) {
    const key = segment.replace(/~1/g, "/").replace(/~0/g, "~");
    const next = isMap(current) ? current.get(key) : Array.isArray(current) ? current[Number(key)] : undefined;
    if (next === undefined) throw new Error(`${where}: ${pointer} not found`);
    current = next;
  }
  return current;
}

// Refs to other source files are inlined; `#/...` refs point into the bundle and stay.
export function inline(value: Json, file: string, seen: readonly string[] = []): Json {
  if (Array.isArray(value)) return value.map((item) => inline(item, file, seen));
  if (!isMap(value)) return value;
  const ref = value.get("$ref");
  if (typeof ref === "string" && !ref.startsWith("#")) {
    const where = `${show(file)}: $ref ${ref}`;
    if (value.size !== 1) throw new Error(`${where} has sibling keys`);
    const [path = "", pointer = ""] = ref.split("#");
    const target = resolve(dirname(file), path);
    const id = `${target}#${pointer}`;
    if (seen.includes(id)) throw new Error(`${where} is circular`);
    return inline(follow(readYaml(target), pointer, where), target, [...seen, id]);
  }
  const out: JsonMap = new Map();
  for (const [key, item] of value) out.set(key, inline(item, file, seen));
  return out;
}
