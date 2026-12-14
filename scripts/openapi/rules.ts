import { asMap, isMap, type Json, type JsonMap } from "./load.ts";

const takesHeader = (operation: JsonMap, name: string): boolean =>
  Array.isArray(operation.get("parameters")) &&
  (operation.get("parameters") as Json[]).some(
    (parameter) => isMap(parameter) && parameter.get("in") === "header" && parameter.get("name") === name,
  );

const ruleApplies: Record<string, (method: string, operation: JsonMap) => boolean> = {
  every: () => true,
  writes: (method) => method !== "get",
  if_match: (_, operation) => takesHeader(operation, "If-Match"),
};

export interface Problems {
  response: JsonMap;
  rules: Map<string, JsonMap>;
  order: string[];
}

export function problemRules(errors: JsonMap, where: string): Problems {
  const rules = asMap(errors.get("rules"), `${where} rules`) as Map<string, Json>;
  const order = errors.get("order");
  if (!Array.isArray(order)) throw new Error(`${where}: order must be a list`);
  const problems: Problems = {
    response: asMap(errors.get("response"), `${where} response`),
    rules: new Map(),
    order: order.map(String),
  };
  for (const [name, statuses] of rules) {
    if (!Object.hasOwn(ruleApplies, name)) throw new Error(`${where}: unknown rule ${name}`);
    for (const status of asMap(statuses, `${where} rules.${name}`).keys()) {
      if (!problems.order.includes(status)) throw new Error(`${where}: ${status} is missing from order`);
      const earlier = [...problems.rules].find(([, added]) => added.has(status));
      if (earlier) throw new Error(`${where}: ${status} is in both rules ${earlier[0]} and ${name}`);
    }
    problems.rules.set(name, statuses as JsonMap);
  }
  return problems;
}

export function withProblems(method: string, operation: JsonMap, problems: Problems, where: string): JsonMap {
  const declared = asMap(operation.get("responses"), `${where} responses`);
  const responses: JsonMap = new Map(declared);
  for (const [rule, statuses] of problems.rules) {
    if (!ruleApplies[rule](method, operation)) continue;
    for (const [status, description] of statuses) {
      if (declared.has(status)) throw new Error(`${where} declares ${status}, which errors.yaml rule ${rule} adds`);
      responses.set(status, new Map([["description", description], ...problems.response]));
    }
  }
  const success = [...responses].filter(([status]) => status.startsWith("2"));
  const failure = [...responses].filter(([status]) => !status.startsWith("2"));
  for (const [status] of failure) {
    if (!problems.order.includes(status)) throw new Error(`${where}: ${status} is missing from errors.yaml order`);
  }
  failure.sort(([a], [b]) => problems.order.indexOf(a) - problems.order.indexOf(b));
  const out: JsonMap = new Map();
  for (const [key, value] of operation) out.set(key, key === "responses" ? new Map([...success, ...failure]) : value);
  return out;
}

function substitute(value: Json, item: string): Json {
  if (typeof value === "string") return value.split("{item}").join(item);
  if (Array.isArray(value)) return value.map((entry) => substitute(entry, item));
  if (isMap(value)) return new Map([...value].map(([key, entry]) => [key, substitute(entry, item)]));
  return value;
}

export function pageSchemas(pages: JsonMap, where: string): Map<string, Json> {
  const name = pages.get("name");
  const items = pages.get("items");
  const template = asMap(pages.get("template"), `${where} template`);
  if (typeof name !== "string" || !Array.isArray(items)) throw new Error(`${where}: needs name and items`);
  return new Map(items.map((item) => [substitute(name, String(item)) as string, substitute(template, String(item))]));
}
