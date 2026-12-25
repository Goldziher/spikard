import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import process from "node:process";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { binaryPath } from "../lib/platform.js";

const source = fileURLToPath(new URL("..", import.meta.url));
const root = mkdtempSync(path.join(tmpdir(), "spikard-npm-"));
after(() => rmSync(root, { recursive: true, force: true }));

/** Install the package below `root`, with a script in place of the binary of every platform. */
function install(name, script) {
  const modules = path.join(root, name, "node_modules", "@spikard");
  cpSync(source, path.join(modules, "cli"), { recursive: true });
  const { optionalDependencies } = JSON.parse(readFileSync(path.join(source, "package.json"), "utf8"));
  for (const platformPackage of script === undefined ? [] : Object.keys(optionalDependencies)) {
    const directory = path.join(root, name, "node_modules", platformPackage);
    mkdirSync(path.join(directory, "bin"), { recursive: true });
    writeFileSync(path.join(directory, "package.json"), JSON.stringify({ name: platformPackage, version: "0.0.0" }));
    writeFileSync(path.join(directory, "bin", "spikard"), script, { mode: 0o755 });
  }
  return path.join(modules, "cli", "lib", "spikard.js");
}

const supported = process.platform !== "win32" && ["arm64", "x64"].includes(process.arch);
const options = { skip: supported ? false : "the stand-in for the binary is a shell script" };

test("every optional dependency is the package of one platform", () => {
  const { optionalDependencies } = JSON.parse(readFileSync(path.join(source, "package.json"), "utf8"));
  const platforms = [
    ["darwin", "arm64"],
    ["linux", "arm64"],
    ["linux", "x64"],
    ["win32", "x64"],
  ];
  const packages = platforms.map(([platform, arch]) =>
    binaryPath(platform, arch, (name) => name)
      .split("/")
      .slice(0, 2)
      .join("/"),
  );
  assert.deepEqual(packages.toSorted(), Object.keys(optionalDependencies).toSorted());
  assert.equal(
    binaryPath("win32", "x64", (name) => name),
    "@spikard/cli-win32-x64-msvc/bin/spikard.exe",
  );
});

test("an unsupported platform is named", () => {
  assert.throws(() => binaryPath("freebsd", "x64", String), /no prebuilt spikard for freebsd-x64.*cargo install/u);
});

test("arguments, input, output and the exit code pass through", options, () => {
  const launcher = install("pass", '#!/bin/sh\nread -r line\necho "$# $1 $2 $line"\necho note >&2\nexit 4\n');
  const result = spawnSync(process.execPath, [launcher, "mcp", "a b"], { input: "request\n", encoding: "utf8" });
  assert.equal(result.stdout, "2 mcp a b request\n");
  assert.equal(result.stderr, "note\n");
  assert.equal(result.status, 4);
});

test("a signal reaches the binary and ends the launcher", options, async () => {
  const launcher = install(
    "signal",
    '#!/bin/sh\ntrap "echo stopped; exit 3" TERM\necho ready\nwhile :; do sleep 0.1; done\n',
  );
  const child = spawn(process.execPath, [launcher], { stdio: ["ignore", "pipe", "inherit"] });
  let output = "";
  child.stdout.setEncoding("utf8").on("data", (chunk) => {
    output += chunk;
    if (chunk.includes("ready")) {
      child.kill("SIGTERM");
    }
  });
  const code = await new Promise((resolve) => {
    child.on("close", resolve);
  });
  assert.equal(output, "ready\nstopped\n");
  assert.equal(code, 3);
});

test("a missing platform package is explained", options, () => {
  const result = spawnSync(process.execPath, [install("missing")], { encoding: "utf8" });
  assert.equal(result.status, 1);
  assert.equal(result.stdout, "");
  assert.match(result.stderr, /^spikard: The package @spikard\/cli-.* is not installed/u);
});
