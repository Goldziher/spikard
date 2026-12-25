/** A route that returns JSON. */

// region: app
import { App, serverConfigDefault } from "@spikard/node";

const app = new App();
const config = serverConfigDefault();
config.port = Number(process.env.PORT ?? 8000);
app.config(config);

app.get("/hello/{name}", async (request) => {
  return { content: { message: `Hello, ${request.params.name}!` } };
});

await app.run();
// endregion
