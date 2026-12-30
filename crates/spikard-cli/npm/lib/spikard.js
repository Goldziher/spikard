#!/usr/bin/env node
import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import process from "node:process";
import { binaryPath } from "./platform.js";

const FORWARDED_SIGNALS = ["SIGINT", "SIGTERM", "SIGHUP"];
const FAILURE = 1;

function fail(error) {
  process.stderr.write(`spikard: ${error.message}\n`);
  process.exitCode = FAILURE;
}

function run(binary) {
  // stdio is inherited, because an MCP client talks to the server through it.
  const child = spawn(binary, process.argv.slice(2), { stdio: "inherit" });
  const forward = (signal) => child.kill(signal);
  for (const signal of FORWARDED_SIGNALS) {
    process.on(signal, forward);
  }
  child.on("error", fail);
  child.on("exit", (code, signal) => {
    if (signal === null) {
      process.exitCode = code ?? FAILURE;
      return;
    }
    for (const forwarded of FORWARDED_SIGNALS) {
      process.off(forwarded, forward);
    }
    process.kill(process.pid, signal);
  });
}

try {
  run(binaryPath(process.platform, process.arch, createRequire(import.meta.url).resolve));
} catch (error) {
  fail(error);
}
