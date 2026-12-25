/// <reference lib="deno.ns" />
import * as wasm from "../pkg/deno/spikard_wasm.js";
import { assertEveryExportHasACase, assertNoRequestDispatcher, cases, type SpikardWasm } from "./cases.ts";

const module = wasm as unknown as SpikardWasm;

Deno.test("has a case for every export, validator and codec", () => {
  assertEveryExportHasACase(module);
});

Deno.test("exports no request dispatcher", () => {
  assertNoRequestDispatcher(module);
});

for (const [name, run] of Object.entries(cases)) {
  Deno.test(name, () => run(module));
}
