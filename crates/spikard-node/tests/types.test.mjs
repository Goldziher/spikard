import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { installConsumer, removeConsumer, typecheck } from "./package.mjs";

let project;

beforeAll(() => {
  project = installConsumer();
});

afterAll(() => {
  removeConsumer(project);
});

test("an ESM consumer type-checks against the packed tarball", () => {
  assert.equal(typecheck(project, "app.ts"), "");
});

test("a CommonJS consumer type-checks against the packed tarball", () => {
  assert.equal(typecheck(project, "app.cts"), "");
});

test("a consumer with bundler resolution type-checks against the packed tarball", () => {
  assert.equal(typecheck(project, "app.ts", ["--module", "esnext", "--moduleResolution", "bundler"]), "");
});

test("the tarball holds every file that package.json exports", () => {
  const root = path.join(project, "node_modules", "@spikard", "node");
  const manifest = JSON.parse(readFileSync(path.join(root, "package.json"), "utf8"));
  const targets = Object.values(manifest.exports).flatMap((conditions) => Object.values(conditions));
  assert.ok(targets.length >= 8);
  for (const target of [manifest.main, manifest.types, ...targets]) {
    assert.ok(existsSync(path.join(root, target)), `missing ${target}`);
  }
});

test("the typed and the low-level App import from an ES module", () => {
  const output = execFileSync(process.execPath, ["esm.mjs"], { cwd: project, encoding: "utf8" });
  assert.deepEqual(JSON.parse(output), {
    typed: true,
    service: true,
    sameService: true,
    method: "Get",
    builder: "function",
  });
});
