/** Serve the project that `spikard generate openapi` wrote. The handlers are in `api/handlers.ts`. */

import { registerHooks } from "node:module";

// The generated files import each other as `./routes.js`, the name a compiler gives them. Node.js runs the
// TypeScript files here without a compiler, so point those imports at the `.ts` files.
const project = new URL("./api/", import.meta.url).href;
registerHooks({
  resolve(specifier, context, nextResolve) {
    const isGenerated = specifier.startsWith("./") && context.parentURL?.startsWith(project);
    return nextResolve(isGenerated ? specifier.replace(/\.js$/u, ".ts") : specifier, context);
  },
});

const { app } = await import("./api/handlers.ts");
app.config({ port: Number(process.env.PORT ?? 8000) });
await app.run();
