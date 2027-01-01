// Handlers for testing_data/asyncapi_schemas/websocket_chat.json: every channel sends back what a client sends.

import type { WebSocketConnection } from "@spikard/node";
import { createApp, type Handlers } from "./routes.js";

const echo = async (socket: WebSocketConnection): Promise<void> => {
  for await (const message of socket) {
    await socket.send(message);
  }
};

export const handlers: Handlers = { chat: echo, notifications: echo, presence: echo };

export const app = createApp(handlers);
