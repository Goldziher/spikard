/** An application whose handlers can be tested directly. */

// region: app
import { App, serverConfigDefault } from "@spikard/node";
import { add, Numbers } from "./handlers.ts";

const app = new App();
const config = serverConfigDefault();
config.port = Number(process.env.PORT ?? 8000);
app.config(config);

app.post("/sum", { body: Numbers }, add);

await app.run();
// endregion
