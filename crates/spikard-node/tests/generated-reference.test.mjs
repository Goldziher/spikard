/**
 * The tests that are generated with a project fail with its stubs and pass with real handlers. The
 * project is the snapshot for `testing_data/openapi_schemas/user_crud.yaml`. Its tests call the
 * generated server through the generated client. Needs the compiled binding.
 */

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { afterAll, beforeAll, test } from "vitest";

const PACKAGE = fileURLToPath(new URL("..", import.meta.url));
const TESTS = path.join(PACKAGE, "../spikard-codegen/tests");
const PROJECT = path.join(TESTS, "fixtures/matrix/openapi_3_0/typescript/user_crud.yaml");
/** Each operation of the document has one test. */
const OPERATIONS = 9;
const TIMEOUT_MS = 120_000;

const packageRoot = (name) => path.dirname(createRequire(import.meta.url).resolve(`${name}/package.json`));

let project;

beforeAll(() => {
  project = realpathSync(mkdtempSync(path.join(tmpdir(), "spikard-reference-")));
  for (const name of readdirSync(PROJECT)) {
    copyFileSync(path.join(PROJECT, name), path.join(project, name.replace(/\.txt$/, "")));
  }
  writeFileSync(path.join(project, "package.json"), '{ "type": "module" }');
  const modules = path.join(project, "node_modules");
  mkdirSync(path.join(modules, "@spikard"), { recursive: true });
  symlinkSync(PACKAGE, path.join(modules, "@spikard", "node"), "junction");
  for (const name of ["zod", "vitest"]) {
    symlinkSync(packageRoot(name), path.join(modules, name), "junction");
  }
});

afterAll(() => {
  if (project !== undefined) {
    rmSync(project, { recursive: true, force: true });
  }
});

/** How many of the generated tests passed and how many failed. */
const results = () => {
  const report = path.join(project, "report.json");
  rmSync(report, { force: true });
  // The variables of this runner would make the other one a part of it.
  const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => !name.startsWith("VITEST")));
  const { stdout, stderr } = spawnSync(
    process.execPath,
    [path.join(packageRoot("vitest"), "vitest.mjs"), "run", "--reporter=json", `--outputFile=${report}`],
    { cwd: project, env, encoding: "utf8", timeout: TIMEOUT_MS },
  );
  assert.ok(existsSync(report), `${stdout}\n${stderr}`);
  const { numPassedTests, numFailedTests } = JSON.parse(readFileSync(report, "utf8"));
  return { passed: numPassedTests, failed: numFailedTests };
};

test(
  "the generated tests pass once the handlers are written",
  () => {
    assert.deepEqual(results(), { passed: 0, failed: OPERATIONS });
    copyFileSync(path.join(TESTS, "reference/handlers.ts"), path.join(project, "handlers.ts"));
    assert.deepEqual(results(), { passed: OPERATIONS, failed: 0 });
  },
  2 * TIMEOUT_MS,
);
