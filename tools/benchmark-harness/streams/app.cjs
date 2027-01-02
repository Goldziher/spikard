// The TypeScript app for the stream workloads. README.md lists the endpoints.

const { createRequire } = require("node:module");
const { join } = require("node:path");
const { setTimeout: sleep } = require("node:timers/promises");

// The harness starts the app in e2e/bench/typescript, where the binding is installed.
const { App, serverConfigDefault } = createRequire(join(process.cwd(), "package.json"))("@spikard/node");

const app = new App();
// The number of streams that have not ended.
let openStreams = 0;

app.sse("/streams/sse", async function* events({ query }) {
  const stream = Number(query.stream);
  const count = Number(query.events);
  const interval = Number(query.interval_ms);
  const text = "x".repeat(Number(query.bytes));
  openStreams += 1;
  try {
    for (let sequence = 0; sequence < count; sequence += 1) {
      if (sequence > 0 && interval > 0) await sleep(interval);
      yield { data: { stream, sequence, text }, event: "token", id: String(sequence) };
    }
  } finally {
    openStreams -= 1;
  }
});

app.get("/streams/sse/open", {}, () =>
  Promise.resolve({
    statusCode: 200,
    content: openStreams,
    headers: { "content-type": "application/json" },
  }),
);

app.websocket("/streams/websocket", async (socket) => {
  for await (const message of socket) {
    await socket.sendJson(JSON.parse(message));
  }
});

const config = serverConfigDefault();
config.host = "127.0.0.1";
config.port = Number(process.env.PORT);
app.config(config);
// A rejection ends the process with its error. A CommonJS module has no top-level await.
app.run();
