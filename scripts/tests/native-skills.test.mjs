import assert from "node:assert/strict";

import { readdir, readFile } from "node:fs/promises";
import path from "node:path";
import { pathToFileURL } from "node:url";
import test from "node:test";
import plugin from "../../plugin/.opencode/plugins/spikard.js";
import { launchers } from "../plugin_launchers.mjs";

const sdk = path.resolve(process.env.NATIVE_SDK_DIRECTORY ?? ".native/sdk");

const { Skill } = await import(pathToFileURL(path.join(sdk, "node_modules/@opencode/plugin/dist/promise/index.js")));
const Schema = await import(
  pathToFileURL(process.env.NATIVE_EFFECT_SCHEMA ?? path.join(sdk, "node_modules/effect/dist/Schema.js"))
);
const piEntry = path.join(sdk, "node_modules/@earendil-works/pi-coding-agent/dist/index.js");
const { loadSkillsFromDir } = await import(pathToFileURL(path.join(path.dirname(piEntry), "core/skills.js")));
const root = path.resolve(import.meta.dirname, "../../plugin");

test("Pi discovers one installed skill with the references of its source", async () => {
  const result = loadSkillsFromDir({ dir: path.join(root, ".pi/skills"), source: "local" });
  assert.equal(result.skills.length, 1);
  assert.deepEqual(result.diagnostics, []);
  assert.equal(result.skills[0].name, "spikard");
  const references = await readdir(path.join(root, ".ai-rulez/skills/spikard/references"));
  assert.ok(references.length > 0);
  const installed = path.join(root, ".pi/skills/spikard/references");
  assert.deepEqual((await readdir(installed)).toSorted(), references.toSorted());
  for (const reference of references) {
    assert.ok((await readFile(path.join(installed, reference))).length > 100);
  }
});

test("OpenCode accepts the registered native skill and rejects malformed content", async () => {
  const registered = new Map();
  const servers = new Map();
  await plugin.setup({
    mcp: { transform: (callback) => callback({ set: (name, server) => servers.set(name, server) }) },
    skill: {
      transform(callback) {
        callback({
          get: (id) => registered.get(id),
          add: (skill) => registered.set(skill.id, Schema.decodeUnknownSync(Skill.Info)(skill)),
        });
      },
    },
  });
  assert.equal(registered.size, 1);
  assert.equal(servers.size, 1);
  assert.deepEqual(servers.get("spikard").command, launchers().get(".mcp.json"));
  const skill = registered.get("spikard/spikard");
  assert.equal(skill.name, "spikard");
  assert.throws(() => Schema.decodeUnknownSync(Skill.Info)({ ...skill, content: 42 }));
});
