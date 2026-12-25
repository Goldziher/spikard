// Send the messages of the second argument to the project in the first one, and print the answers.
import { cpSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { pathToFileURL } from "node:url";

const ts = createRequire(import.meta.url)(process.env.SPIKARD_TYPESCRIPT);
const [, script, project, messages, mode] = process.argv;
const stubs = path.join(path.dirname(script), "stubs");

writeFileSync(path.join(project, "package.json"), '{ "type": "module" }');
for (const [name, stub] of [
  ["@spikard/node", "spikard-node.mjs"],
  ["zod", "zod.mjs"],
]) {
  const directory = path.join(project, "node_modules", name);
  mkdirSync(directory, { recursive: true });
  writeFileSync(path.join(directory, "package.json"), '{ "exports": "./index.mjs" }');
  cpSync(path.join(stubs, stub), path.join(directory, "index.mjs"));
}

const directory = path.join(project, "api");
for (const file of readdirSync(directory).filter((name) => name.endsWith(".ts"))) {
  const { outputText, diagnostics } = ts.transpileModule(readFileSync(path.join(directory, file), "utf8"), {
    reportDiagnostics: true,
    compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 },
  });
  if (diagnostics.length > 0) {
    throw new Error(`${file}: ${JSON.stringify(diagnostics.map(({ messageText }) => messageText))}`);
  }
  writeFileSync(path.join(directory, file.replace(/ts$/, "js")), outputText);
}

const load = (file) => import(pathToFileURL(path.join(directory, file)).href);
const { JsonRpcError, createApp } = await load("routes.js");
let { app, handlers } = await load("handlers.js");
if (mode === "implemented") {
  app = createApp({
    ...handlers,
    ping: async () => "pong",
    repeat: async ({ text }) => text,
    deny: async () => {
      throw new JsonRpcError(-32001, "Denied", { reason: "test" });
    },
    crash: async () => {
      throw new Error("a secret");
    },
    note: async () => {},
  });
}

console.error = () => {};
const answers = [];
for (const body of JSON.parse(messages)) {
  const { statusCode, content } = await app.handlers["/rpc"]({ body });
  answers.push(content === undefined ? { status: statusCode } : content);
}
console.log(JSON.stringify(answers));
