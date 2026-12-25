import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { expect, it } from "vitest";
import { assertEveryExportHasACase, assertNoRequestDispatcher, cases, type SpikardWasm } from "./cases.ts";

// ~keep Node resolves the package's own name through `exports` in package.json, as it does for a consumer.
// ~keep `require` keeps Vite from transforming the CommonJS output of wasm-pack.
const packageRequire = createRequire(import.meta.url);
const wasm = packageRequire("@spikard/node-wasm") as SpikardWasm;

it("has a case for every export, validator and codec", () => {
  assertEveryExportHasACase(wasm);
});

it("exports no request dispatcher", () => {
  assertNoRequestDispatcher(wasm);
  const declarations = readFileSync(packageRequire.resolve("@spikard/node-wasm").replace(/\.js$/u, ".d.ts"), "utf8");
  expect(declarations).toContain("export class WasmProblemDetails");
  expect(declarations).not.toMatch(/handle_?request|set_?router/iu);
});

it.each(Object.entries(cases))("%s", (_name, run) => {
  run(wasm);
});
