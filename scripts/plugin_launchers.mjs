// Reads the command with which each client starts the MCP server of the generated plugin.
//
// usage: node plugin_launchers.mjs VERSION
//
// Checks with every command that it starts the CLI of VERSION and that this lists its tools.
import { spawnSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";

const repository = path.resolve(import.meta.dirname, "..");
const CHECK = path.join(repository, "crates/spikard-cli/scripts/check_installation.sh");

/** The commands, each with its arguments, by the path of the configuration in the plugin. */
export function launchers(plugin = path.join(repository, "plugin")) {
  const found = new Map();
  for (const file of readdirSync(plugin, { recursive: true }).toSorted()) {
    if (!file.endsWith(".json") || file.startsWith(".ai-rulez")) continue;
    const { mcpServers, mcp } = JSON.parse(readFileSync(path.join(plugin, file), "utf8"));
    const server = mcpServers?.spikard ?? mcp?.spikard;
    if (server) found.set(file.replaceAll(path.sep, "/"), [server.command, server.args ?? []].flat());
  }
  return found;
}

function check(version) {
  const commands = launchers();
  if (commands.size === 0) throw new Error("no configuration of the plugin names the MCP server");
  for (const [file, command] of commands) {
    if (command.at(-1) !== "mcp") throw new Error(`${file}: the last argument is not mcp`);
    // ~keep The check adds the subcommand itself, and its working directory is an empty project.
    const { status, error } = spawnSync("sh", [CHECK, version, ...command.slice(0, -1)], {
      stdio: ["ignore", "ignore", "inherit"],
    });
    if (error) throw error;
    if (status !== 0) throw new Error(`${file}: the command does not start the MCP server`);
    process.stdout.write(`${file}: starts the MCP server of spikard ${version}\n`);
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === import.meta.filename) {
  const version = process.argv[2];
  if (!version) throw new Error("usage: node plugin_launchers.mjs VERSION");
  check(version);
}
