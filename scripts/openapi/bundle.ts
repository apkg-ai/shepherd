#!/usr/bin/env node
// Builds the published contract from openapi/src (node --run bundle:spec); --check fails if it is stale.
import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { parseArgs } from "node:util";
import { assemble } from "./assemble.ts";
import { emit } from "./emit.ts";

const root = resolve(import.meta.dirname, "../..");
const { values } = parseArgs({ options: { check: { type: "boolean" }, src: { type: "string" } } });
const outputs = ["openapi/shepherd.yaml", "plan/contracts/openapi.yaml"];

let text: string;
try {
  text = emit(assemble(resolve(values.src ?? resolve(root, "openapi/src"))));
} catch (error) {
  console.error(`bundle-spec: ${(error as Error).message}`);
  process.exit(1);
}

if (values.check) {
  const stale = outputs.filter((output) => readFileSync(resolve(root, output), "utf8") !== text);
  if (stale.length > 0) {
    console.error(`bundle-spec: ${stale.join(" and ")} differ from openapi/src; run: node --run bundle:spec`);
    process.exit(1);
  }
  console.log(`PASS: ${outputs.join(" and ")} match openapi/src.`);
} else {
  for (const output of outputs) writeFileSync(resolve(root, output), text);
  console.log(`wrote ${outputs.join(" and ")}`);
}
