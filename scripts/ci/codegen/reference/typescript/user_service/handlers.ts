// Handlers for `testing_data/openrpc_schemas/user_service.json`: a service with one user.

import { createApp, type Handlers, JsonRpcError } from "./routes.js";

export const USER_ID = "550e8400-e29b-41d4-a716-446655440000";

export const handlers: Handlers = {
  async usersList(_params) {
    throw JsonRpcError.notImplemented("users.list");
  },
  async usersGetById({ userId }) {
    if (userId !== USER_ID) {
      throw new JsonRpcError(-32001, "User not found");
    }
    return { id: USER_ID, email: "ada@example.com", name: "Ada", role: "admin", status: "active" };
  },
  async usersCreate(_params) {
    throw JsonRpcError.notImplemented("users.create");
  },
  async usersUpdate(_params) {
    throw JsonRpcError.notImplemented("users.update");
  },
  async usersDelete(_params) {
    throw JsonRpcError.notImplemented("users.delete");
  },
  async usersUpdateProfile(_params) {
    throw JsonRpcError.notImplemented("users.updateProfile");
  },
  async usersChangePassword(_params) {
    throw JsonRpcError.notImplemented("users.changePassword");
  },
  async usersSendVerificationEmail(_params) {
    throw JsonRpcError.notImplemented("users.sendVerificationEmail");
  },
};

export const app = createApp(handlers);
