/** An application whose handlers can be tested directly. */

// region: app
import { App } from "@spikard/node";
import { add, Numbers } from "./handlers.ts";

const app = new App();
app.config({ port: Number(process.env.PORT ?? 8000) });

app.post("/sum", { body: Numbers }, add);

await app.run();
// endregion
