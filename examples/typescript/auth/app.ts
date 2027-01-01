/** Per-route authentication with a JWT, a role and an API key. */

// region: app
import { App, type JwtConfig } from "@spikard/node";

function requiredEnv(name: string): string {
  const value = process.env[name];
  if (!value) {
    console.error(`set the ${name} environment variable`);
    process.exit(1);
  }
  return value;
}

// The secret needs at least 32 bytes.
const jwtAuth: JwtConfig = { key: { type: "secret", secret: requiredEnv("JWT_SECRET") } };
const apiKeyAuth = { keys: [requiredEnv("API_KEY")], headerName: "x-api-key" };
const authorization = { requiredRoles: ["admin"] };

const app = new App();
app.config({ port: Number(process.env.PORT ?? 8000) });

app.get("/account", { middleware: { jwtAuth } }, () => ({ content: { plan: "free" } }));

app.get("/admin", { middleware: { jwtAuth, authorization } }, () => ({ content: { users: 3 } }));

app.get("/report", { middleware: { apiKeyAuth } }, () => ({ content: { orders: 12 } }));

await app.run();
// endregion
