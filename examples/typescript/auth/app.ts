/** Per-route authentication with a JWT, a role and an API key. */

// region: app
import { App, serverConfigDefault } from "@spikard/node";

function requiredEnv(name: string): string {
  const value = process.env[name];
  if (!value) {
    console.error(`set the ${name} environment variable`);
    process.exit(1);
  }
  return value;
}

// The secret needs at least 32 bytes.
const jwtAuth = { key: { type: "secret", secret: requiredEnv("JWT_SECRET") } };
const apiKeyAuth = { keys: [requiredEnv("API_KEY")], headerName: "x-api-key" };
const authorization = { requiredRoles: ["admin"] };

const app = new App();
const config = serverConfigDefault();
config.port = Number(process.env.PORT ?? 8000);
app.config(config);

app.get("/account", { jwtAuth }, () => ({ content: { plan: "free" } }));

app.get("/admin", { jwtAuth, authorization }, () => ({ content: { users: 3 } }));

app.get("/report", { apiKeyAuth }, () => ({ content: { orders: 12 } }));

await app.run();
// endregion
