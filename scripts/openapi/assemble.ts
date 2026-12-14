import { readdirSync } from "node:fs";
import { join } from "node:path";
import { asMap, follow, inline, isMap, type Json, type JsonMap, readYaml, show } from "./load.ts";
import { pageSchemas, problemRules, type Problems, withProblems } from "./rules.ts";

interface Defined {
  value: Json;
  file: string;
}

function define(pool: Map<string, Defined>, name: string, value: Json, file: string): void {
  const earlier = pool.get(name);
  if (earlier) throw new Error(`${name} is defined in both ${show(earlier.file)} and ${show(file)}`);
  pool.set(name, { value, file });
}

function collect(dir: string, pool: Map<string, Defined> = new Map()): Map<string, Defined> {
  for (const name of readdirSync(dir).filter((entry) => entry.endsWith(".yaml")).sort()) {
    const file = join(dir, name);
    for (const [key, value] of asMap(readYaml(file), show(file))) define(pool, key, inline(value, file), file);
  }
  return pool;
}

// The root lists every route and schema in bundle order; each must be defined exactly once.
function ordered(index: Json | undefined, pool: Map<string, Defined>, kind: string, root: string): JsonMap {
  if (!Array.isArray(index)) throw new Error(`${show(root)}: ${kind} must be a list`);
  const out: JsonMap = new Map();
  for (const name of index) {
    const entry = pool.get(String(name));
    if (!entry) throw new Error(`${show(root)} lists ${kind} ${String(name)}, which no source file defines`);
    if (out.has(String(name))) throw new Error(`${show(root)} lists ${kind} ${String(name)} twice`);
    out.set(String(name), entry.value);
  }
  for (const [name, { file }] of pool) {
    if (!out.has(name)) throw new Error(`${kind} ${name} (${show(file)}) is missing from ${show(root)}`);
  }
  return out;
}

function withRouteProblems(paths: JsonMap, problems: Problems): JsonMap {
  const out: JsonMap = new Map();
  for (const [route, item] of paths) {
    const methods: JsonMap = new Map();
    for (const [method, operation] of asMap(item, route)) {
      methods.set(method, withProblems(method, asMap(operation, `${method} ${route}`), problems, `${method} ${route}`));
    }
    out.set(route, methods);
  }
  return out;
}

function checkRefs(value: Json, bundle: Json): void {
  if (Array.isArray(value)) value.forEach((item) => checkRefs(item, bundle));
  if (!isMap(value)) return;
  const ref = value.get("$ref");
  if (typeof ref === "string") follow(bundle, ref.slice(1), `unresolved $ref ${ref}`);
  for (const item of value.values()) checkRefs(item, bundle);
}

export function assemble(src: string): JsonMap {
  const rootFile = join(src, "shepherd.yaml");
  const errorsFile = join(src, "errors.yaml");
  const pagesFile = join(src, "pages.yaml");
  const root = asMap(readYaml(rootFile), show(rootFile));
  const errors = asMap(inline(readYaml(errorsFile), errorsFile), show(errorsFile));
  const problems = problemRules(errors, show(errorsFile));

  const schemas = collect(join(src, "schemas"));
  for (const [name, value] of asMap(errors.get("schemas"), `${show(errorsFile)} schemas`)) {
    define(schemas, name, value, errorsFile);
  }
  const pages = asMap(inline(readYaml(pagesFile), pagesFile), show(pagesFile));
  for (const [name, value] of pageSchemas(pages, show(pagesFile))) define(schemas, name, value, pagesFile);

  const bundle: JsonMap = new Map();
  for (const [key, value] of root) {
    if (key === "paths") {
      bundle.set(key, withRouteProblems(ordered(value, collect(join(src, "paths")), "route", rootFile), problems));
    } else if (key === "components") {
      const components: JsonMap = new Map();
      for (const [kind, entry] of asMap(value, `${show(rootFile)} components`)) {
        components.set(kind, kind === "schemas" ? ordered(entry, schemas, "schema", rootFile) : inline(entry, rootFile));
      }
      bundle.set(key, components);
    } else {
      bundle.set(key, inline(value, rootFile));
    }
  }
  checkRefs(bundle, bundle);
  return bundle;
}
