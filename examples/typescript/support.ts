/** Run an example on a free port. */

import { spawn } from "node:child_process";
import { once } from "node:events";
import { createConnection, createServer } from "node:net";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { onTestFinished } from "vitest";

const HOST = "127.0.0.1";
const STARTUP_MS = 30_000;
const POLL_MS = 50;
const STOP_MS = 10_000;

async function freePort(): Promise<number> {
  const probe = createServer().listen(0, HOST);
  await once(probe, "listening");
  const address = probe.address();
  probe.close();
  await once(probe, "close");
  if (address === null || typeof address === "string") {
    throw new Error("the operating system gave no port");
  }
  return address.port;
}

async function accepts(port: number): Promise<boolean> {
  const socket = createConnection({ host: HOST, port });
  try {
    await once(socket, "connect");
    return true;
  } catch {
    return false;
  } finally {
    socket.destroy();
  }
}

/**
 * Start `app.ts` of the example in `directory`, with `variables` added to its environment, and return its base URL.
 * The process stops when the test ends.
 */
export async function start(directory: string, variables: Record<string, string> = {}): Promise<string> {
  const port = await freePort();
  const app = spawn(process.execPath, [join(directory, "app.ts")], {
    env: { ...process.env, ...variables, PORT: String(port) },
    stdio: ["ignore", "inherit", "inherit"],
  });
  const exited = once(app, "exit");
  onTestFinished(async () => {
    let stuck = false;
    // Only so that a stuck example does not outlive the test, which then fails.
    const timer = setTimeout(() => {
      stuck = true;
      app.kill("SIGKILL");
    }, STOP_MS);
    app.kill();
    await exited;
    clearTimeout(timer);
    if (stuck) {
      throw new Error("the example did not stop on SIGTERM");
    }
  });

  const deadline = Date.now() + STARTUP_MS;
  while (Date.now() < deadline) {
    if (app.exitCode !== null || app.signalCode !== null) {
      throw new Error(`the example exited with ${app.exitCode ?? app.signalCode} before it was ready`);
    }
    if (await accepts(port)) {
      return `http://${HOST}:${port}`;
    }
    await sleep(POLL_MS);
  }
  throw new Error("the example did not start in time");
}
