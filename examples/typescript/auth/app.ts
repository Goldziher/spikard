/** Per-route authentication with a JWT, a role and an API key. */

// region: app
import { App } from "@spikard/node";

function requiredEnv(name: string): string {
  const value = process.env[name];
  if (!value) {
    console.error(`set the ${name} environment variable`);
    process.exit(1);
  }
  return value;
}

const jwtAuth = { enabled: true, algorithm: "HS256", leeway: 0, secret: requiredEnv("JWT_SECRET") };
const apiKeyAuth = { enabled: true, keys: [requiredEnv("API_KEY")], headerName: "x-api-key" };
const authorization = { requiredRoles: ["admin"] };

const app = new App();

app.get("/account", { jwtAuth }, () => ({ content: { plan: "free" } }));

app.get("/admin", { jwtAuth, authorization }, () => ({ content: { users: 3 } }));

app.get("/report", { apiKeyAuth }, () => ({ content: { orders: 12 } }));

await app.run();
// endregion
