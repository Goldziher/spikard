// Handlers for testing_data/asyncapi_schemas/sse_events.yaml: every channel sends one event.

import type { SseContext, SseEventInput } from "@spikard/node";
import { createApp, type Handlers } from "./routes.js";

async function* one(stream: SseContext): AsyncIterable<SseEventInput> {
  yield { id: "1", data: { parameters: stream.pathParams } };
}

export const handlers: Handlers = {
  userNotifications: one,
  systemEvents: one,
  analyticsEvents: one,
  orderUpdates: one,
  statusPage: one,
};

export const app = createApp(handlers);
