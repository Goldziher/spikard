// region: test
import { spawn } from "node:child_process";
import { once } from "node:events";
import { createServer } from "node:net";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { App, TestClient } from "@spikard/node";
import { expect, onTestFinished, test } from "vitest";
import { add, Numbers } from "./handlers.ts";

test("the handler adds the numbers", async () => {
  expect(await add({ body: { numbers: [1, 2, 3] } })).toEqual({ content: { sum: 6 } });
});

async function freePort(): Promise<number> {
  const probe = createServer().listen(0, "127.0.0.1");
  await once(probe, "listening");
  const address = probe.address();
  probe.close();
  await once(probe, "close");
  if (address === null || typeof address === "string") {
    throw new Error("no port");
  }
  return address.port;
}

async function startApp(): Promise<string> {
  const port = await freePort();
  const app = spawn(process.execPath, [join(import.meta.dirname, "app.ts")], {
    env: { ...process.env, PORT: String(port) },
    stdio: "inherit",
  });
  const exited = once(app, "exit");
  onTestFinished(async () => {
    app.kill();
    await exited;
  });

  const url = `http://127.0.0.1:${port}`;
  for (let attempt = 0; attempt < 300; attempt += 1) {
    if (app.exitCode !== null) {
      throw new Error(`the app exited with ${app.exitCode} before it was ready`);
    }
    try {
      await (await fetch(url)).text();
      return url;
    } catch {
      await sleep(100);
    }
  }
  throw new Error("the app did not start in time");
}

test("the route adds the numbers", async () => {
  const url = await startApp();

  const response = await fetch(`${url}/sum`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ numbers: [4, 5] }),
  });

  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({ sum: 9 });
});
// endregion

test("the client sends a request", async () => {
  const app = new App();
  app.post("/sum", { body: Numbers }, add);

  // region: client
  const client = await TestClient.fromApp(app);
  onTestFinished(() => client.close());

  const response = await client.post("/sum", { json: { numbers: [4, 5] } });

  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({ sum: 9 });
  // endregion
});
