/** A route that returns JSON. */

// region: app
import { App } from "@spikard/node";

const app = new App();

app.get("/hello/{name}", {}, async (request) => {
  return { content: { message: `Hello, ${request.params.name}!` } };
});

await app.run();
// endregion
