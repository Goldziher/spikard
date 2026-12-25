// The user's file of the project for `testing_data/openapi_schemas/user_crud.yaml`, with every
// operation implemented. The tests of the project have to pass with it.

import type * as models from "./models.js";
import { createApp, type Handlers, type Security } from "./routes.js";

const NIL = "00000000-0000-0000-0000-000000000000";

const user = (id: string, name = "Ada"): models.User => ({
  id,
  email: "ada@example.com",
  name,
  role: "user",
  status: "active",
});

export const handlers: Handlers = {
  async listUsers(_request) {
    return { content: { data: [user(NIL)] } };
  },
  async createUser(request) {
    return { statusCode: 201, content: user(NIL, request.body.name) };
  },
  async getUserById(request) {
    return { content: user(request.params.userId ?? NIL) };
  },
  async updateUser(request) {
    return { content: user(request.params.userId ?? NIL, request.body.name) };
  },
  async deleteUser(_request) {
    return { statusCode: 204 };
  },
  async getUserProfile(request) {
    return { content: { userId: request.params.userId } };
  },
  async updateUserProfile(request) {
    return { content: { userId: request.params.userId, bio: request.body.bio } };
  },
  async login(_request) {
    return { content: { accessToken: "an-opaque-token", expiresIn: 60 } };
  },
  async logout(_request) {
    return { statusCode: 204 };
  },
};

function required(variable: string): string {
  const value = process.env[variable];
  if (!value) {
    throw new Error(`set the environment variable ${variable}`);
  }
  return value;
}

/** What the runtime needs to check credentials, from the environment. */
export const security: Security = {
  bearerAuth: { enabled: true, algorithm: "HS256", leeway: 0, secret: required("BEARER_AUTH_JWT_SECRET") },
};

/** The application. Start it with `app.run()`. */
export const app = createApp(handlers, security);
