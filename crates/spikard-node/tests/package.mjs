/**
 * Installs the packed `@spikard/node` tarball into a consumer project in a temporary directory.
 *
 * The native module is replaced by a stub that records the registered routes, so the tests that use
 * this need no compiled binding. `server.test.mjs` covers the same `App` on the real server.
 * Like the `index.js` that napi writes, the stub does not use `binding.cjs`.
 */

import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const TESTS = path.dirname(fileURLToPath(import.meta.url));
const PACKAGE = path.dirname(TESTS);
const require = createRequire(import.meta.url);

const NATIVE_STUB = `
const METHODS = ["Get", "Post", "Put", "Patch", "Delete", "Head", "Options", "Connect", "Trace"];
const Method = Object.fromEntries(METHODS.map((name) => [name, name]));
// The form in which the native module throws: the properties are JSON in the message of the cause.
const nativeError = () =>
  new Error("refused", { cause: new Error('alef:error-info:{"kind":"Server","errorCode":2}') });
const SETTERS = [
  "requestSchemaJson", "paramsSchemaJson", "cors", "compression", "bodyLimit", "requestTimeout",
  "rateLimit", "requestId", "jwtAuth", "apiKeyAuth", "authorization", "lifecycleHooks", "openrpcSpec",
  "multipart", "streamIdleTimeoutMs",
];
class RouteBuilder {
  constructor(method, path, settings = {}) {
    Object.assign(this, { method, path, settings });
  }
}
for (const name of SETTERS) {
  RouteBuilder.prototype[name] = function (value) {
    return new RouteBuilder(this.method, this.path, { ...this.settings, [name]: value });
  };
}
class App {
  constructor() {
    this.routes = [];
  }
  route(builder, handler) {
    this.routes.push({ builder, handler });
  }
  config(json) {
    this.configuration = JSON.parse(json);
  }
  async nativeRun() {
    if (this.configuration?.host === "invalid") throw nativeError();
  }
  nativeIntoRouter() {}
}
// alef has exported the native class under a second name before.
module.exports = {
  App, JsApp: App, Method, RouteBuilder,
  serverConfigDefault: () => ({}),
  schemaFull: () => { throw nativeError(); },
};
`;

/** Directory of an installed package. It does not depend on what the package lists in `exports`. */
function packageDirectory(name) {
  const candidates = (require.resolve.paths(name) ?? []).map((modules) => path.join(modules, name));
  const found = candidates.find((directory) => existsSync(path.join(directory, "package.json")));
  if (found === undefined) {
    throw new Error(`${name} is not installed; run pnpm install`);
  }
  return found;
}

/** Install the packed package and the files of `tests/consumer`; returns the project directory. */
export function installConsumer() {
  const project = mkdtempSync(path.join(tmpdir(), "spikard-consumer-"));
  const modules = path.join(project, "node_modules");
  const target = path.join(modules, "@spikard", "node");
  mkdirSync(target, { recursive: true });

  execFileSync("npm", ["pack", "--ignore-scripts", "--pack-destination", project], {
    cwd: PACKAGE,
    stdio: ["ignore", "ignore", "inherit"],
    shell: process.platform === "win32",
  });
  const tarball = readdirSync(project).find((name) => name.endsWith(".tgz"));
  if (tarball === undefined) {
    throw new Error("npm pack wrote no tarball");
  }
  execFileSync("tar", ["-xzf", tarball, "-C", path.relative(project, target), "--strip-components=1"], {
    cwd: project,
  });
  writeFileSync(path.join(target, "index.js"), NATIVE_STUB);

  symlinkSync(packageDirectory("zod"), path.join(modules, "zod"), "junction");
  cpSync(path.join(TESTS, "consumer"), project, { recursive: true });
  return project;
}

export function removeConsumer(project) {
  rmSync(project, { recursive: true, force: true });
}

/** Run `tsc --noEmit` on one file of the project; returns the compiler output, empty on success. */
export function typecheck(project, file, options = []) {
  const tsc = path.join(packageDirectory("typescript"), "bin", "tsc");
  const args = [
    "--noEmit",
    "--strict",
    "--exactOptionalPropertyTypes",
    "--noUncheckedIndexedAccess",
    "--target",
    "es2022",
    "--module",
    "nodenext",
    "--moduleResolution",
    "nodenext",
  ];
  try {
    execFileSync(process.execPath, [tsc, ...args, ...options, file], { cwd: project, encoding: "utf8", stdio: "pipe" });
    return "";
  } catch (error) {
    return `${error.stdout ?? ""}${error.stderr ?? ""}` || String(error);
  }
}
