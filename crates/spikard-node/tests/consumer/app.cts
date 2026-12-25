import { App } from "@spikard/node";

const app = new App();
app.get("/health", async () => ({ content: "ok" }));
void app.run();
