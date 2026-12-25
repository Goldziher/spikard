import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { launchers } from "../plugin_launchers.mjs";

const plugin = path.resolve(import.meta.dirname, "../../plugin");
const { version } = JSON.parse(readFileSync(path.join(plugin, "plugin.json"), "utf8"));
const commands = launchers(plugin);

const shell = spawnSync("sh", ["-c", "command -v sh"], { encoding: "utf8" }).stdout.trim();

/**
 * Run the command of every client in a directory that is not the plugin, without expanding anything in it. Only the
 * given stubs and `sh` are on PATH.
 */
function launchAll(stubs, verify) {
  for (const [file, [command, ...args]] of commands) {
    const base = realpathSync(mkdtempSync(path.join(tmpdir(), "spikard-launcher-")));
    try {
      const bin = path.join(base, "bin");
      const work = path.join(base, "work");
      mkdirSync(bin);
      mkdirSync(work);
      symlinkSync(shell, path.join(bin, "sh"));
      for (const [name, body] of Object.entries(stubs)) {
        writeFileSync(path.join(bin, name), `#!${shell}\n${body}\n`, { mode: 0o755 });
      }
      const result = spawnSync(command, args, {
        cwd: work,
        encoding: "utf8",
        env: { PATH: bin },
        input: "request\n",
      });
      assert.equal(result.error, undefined, file);
      verify(result, file, work);
    } finally {
      rmSync(base, { recursive: true });
    }
  }
}

// ~keep Every call ends with --help first, which reads the whole input, as a command that is not careful would.
const server = (name) => `case "$*" in
  *--help) while read -r _; do :; done; echo help ;;
  *) read -r line; echo "${name} $* got $line in $PWD" ;;
esac`;

test("every client that supports MCP has a command", () => {
  assert.deepEqual(
    [...commands.keys()],
    [
      ".claude-plugin/plugin.json",
      ".cursor-plugin/plugin.json",
      ".mcp.json",
      ".opencode/ai-rulez-bundle.json",
      "gemini-extension.json",
      "kimi.plugin.json",
      "mcp.json",
    ],
  );
});

test("no command has a variable that a client would replace", () => {
  for (const [file, command] of commands) {
    for (const part of command) assert.doesNotMatch(part, /\$[\w{]/u, file);
  }
});

test("the command on PATH runs first, in the directory of the client", () => {
  launchAll({ spikard: server("path"), npx: server("npm") }, (result, file, work) => {
    assert.equal(result.stdout, `path mcp got request in ${work}\n`, file);
    assert.equal(result.stderr, "", file);
    assert.equal(result.status, 0, file);
  });
});

test("the npm package of the plugin version replaces a missing command, or one without an MCP server", () => {
  const call = `--yes --package=@spikard/cli@${version} -- spikard mcp`;
  for (const stubs of [{}, { spikard: "exit 2" }]) {
    launchAll({ ...stubs, npx: server("npm") }, (result, file, work) => {
      assert.equal(result.stdout, `npm ${call} got request in ${work}\n`, file);
      assert.equal(result.status, 0, file);
    });
  }
});

test("without a CLI, the error names installations that need no cargo", () => {
  for (const stubs of [{}, { npx: 'echo "npm error 404" >&2; exit 1' }]) {
    launchAll(stubs, (result, file) => {
      assert.equal(result.status, 1, file);
      assert.equal(result.stdout, "", file);
      assert.match(result.stderr, /npm install -g @spikard\/cli/u, file);
      assert.match(result.stderr, /brew install goldziher\/tap\/spikard/u, file);
      const packages = ["brew install", "cargo binstall", "npm install"].map((name) => result.stderr.indexOf(name));
      assert.ok(packages[0] < packages[1] && packages[1] < packages[2], file);
      if (stubs.npx) assert.match(result.stderr, /npm error 404/u, file);
    });
  }
});
