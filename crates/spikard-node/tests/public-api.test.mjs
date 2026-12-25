/**
 * Compares the public API of the packed package with the committed snapshots.
 *
 * A difference is a change that every user sees. When it is intended, update the snapshot in the same
 * change; the failed assertion shows the new text.
 */

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { installConsumer, removeConsumer } from "./package.mjs";

const snapshot = (name) => readFileSync(new URL(`public-api/${name}`, import.meta.url), "utf8");

let project;
let require;

beforeAll(() => {
  project = installConsumer();
  require = createRequire(path.join(project, "package.json"));
});

afterAll(() => {
  removeConsumer(project);
});

const declarations = (name) =>
  readFileSync(path.join(project, "node_modules", "@spikard", "node", name), "utf8")
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/^\s*\/\/.*$/gm, "");

/** The exported declarations without comments and layout, one statement on a line, so a formatter changes nothing. */
const signatures = (source) =>
  source
    .replaceAll("'", '"')
    .replace(/\s+/g, " ")
    .replace(/ ?([(){}<>[\]|&,;:=?]) ?/g, "$1")
    .replace(/,(?=[)}>\]])/g, "")
    .replaceAll("=|", "=")
    .replace(/import type\{[^}]*\}from "[^"]*";/g, "")
    .replace(/([;{])/g, "$1\n")
    .replaceAll("}export", "}\nexport")
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line !== "")
    .join("\n")
    .concat("\n");

/** The names in the `export { ... }` and `export type { ... }` lists of a declaration file. */
const exportedNames = (source) =>
  [...source.matchAll(/export (type )?\{([^}]*)\}/g)].flatMap(([, type, names]) =>
    names
      .split(",")
      .map((name) => name.trim())
      .filter((name) => name !== "")
      .map((name) => ({ name, type: type !== undefined })),
  );

const lines = (names) => `${[...names].sort().join("\n")}\n`;

test("the package root exports the names of the snapshot", () => {
  assert.equal(lines(Object.keys(require("@spikard/node"))), snapshot("exports.txt"));
});

test("import, require and the types export the same names", () => {
  const names = Object.keys(require("@spikard/node"));
  const { names: imported } = JSON.parse(
    execFileSync(process.execPath, ["esm.mjs"], { cwd: project, encoding: "utf8" }),
  );
  assert.equal(lines(imported), lines([...names, "default"]));

  const declared = exportedNames(declarations("entry.d.ts"));
  assert.equal(lines(declared.filter(({ type }) => !type).map(({ name }) => name)), lines(names));
  assert.equal(lines(declared.filter(({ type }) => type).map(({ name }) => name)), snapshot("types.txt"));
});

test("the package root exports one App", () => {
  const root = require("@spikard/node");
  const typed = root.App;
  const lowLevel = new typed().getServiceApp();
  const others = [lowLevel.constructor, lowLevel._app.constructor];
  assert.equal(new Set([typed, ...others]).size, 3);

  // `binding.cjs` puts a proxy around a class, so compare the prototypes.
  const prototypes = others.map(({ prototype }) => prototype);
  const apps = Object.keys(root).filter((name) => name.endsWith("App") || prototypes.includes(root[name]?.prototype));
  assert.deepEqual(apps, ["App"]);
  const declared = exportedNames(declarations("entry.d.ts")).filter(({ name, type }) => !type && name.endsWith("App"));
  assert.deepEqual(declared, [{ name: "App", type: false }]);
});

test("an error of the native module has the properties of its payload", async () => {
  const { App, schemaFull } = require("@spikard/node");
  const expected = { message: "refused", kind: "Server", errorCode: 2 };
  assert.throws(() => schemaFull(), expected);
  await assert.rejects(new App().config({ host: "invalid" }).run(), expected);
});

test("app.d.ts has the signatures of the snapshot", () => {
  assert.equal(signatures(declarations("app.d.ts")), snapshot("app.d.ts.txt"));
});
