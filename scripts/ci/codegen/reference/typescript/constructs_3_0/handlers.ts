// Handlers for the Payments API of `testing_data/openapi_schemas`: every payment exists.

import { createApp, type Handlers } from "./routes.js";

export const handlers: Handlers = {
  async createPayment(_request) {
    return { statusCode: 201 };
  },
  async getPayment(_request) {
    return { content: { kind: "card", amount: 1, payer: { name: "Ada" } } };
  },
};

export const app = createApp(handlers);
